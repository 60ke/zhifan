#[cfg(target_os = "linux")]
mod desktop;
mod dock;
#[cfg(target_os = "linux")]
mod instance;
mod mcp;
mod output;
mod panel;
mod paste;
mod recording;
mod self_test;
use recording::{Action as RecordAction, Session};
#[cfg(target_os = "linux")]
mod sway;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11_capture;
use gpui::*;
use gpui_component::{Root, Theme, ThemeMode};
use std::{
    hash::{BuildHasher, RandomState},
    sync::Arc,
    time::Duration,
};
use zhifan::History;

#[derive(PartialEq, Clone)]
enum Content {
    Text(String),
    Png(Arc<zhifan::CheckedPng>),
}
// A deduplication hint only. Direct paste must compare the actual bytes.
#[derive(Default)]
struct Dedup {
    key: RandomState,
    last: Option<u64>,
}

impl Dedup {
    fn changed(&mut self, value: Option<&Content>) -> bool {
        let next = value.map(|item| item.fingerprint(&self.key));
        std::mem::replace(&mut self.last, next) != next
    }
}

impl Content {
    fn fingerprint(&self, key: &RandomState) -> u64 {
        match self {
            Self::Text(text) => key.hash_one((0u8, text.as_bytes())),
            Self::Png(image) => key.hash_one((1u8, image.bytes())),
        }
    }

    fn png(bytes: Vec<u8>) -> anyhow::Result<Self> {
        Ok(Self::Png(Arc::new(zhifan::CheckedPng::new(bytes)?)))
    }
    fn save(&self, db: &History) -> anyhow::Result<i64> {
        match self {
            Self::Text(body) => db.save(None, body, ""),
            Self::Png(image) => db.save_checked_png(image, "图片 PNG", ""),
        }
    }
}
fn read(cx: &App) -> Option<Content> {
    let item = cx.read_from_clipboard()?;
    if let Some(text) = item.text() {
        return (!text.trim().is_empty() && text.len() <= 262144).then_some(Content::Text(text));
    }
    item.into_entries().find_map(|entry| match entry {
        ClipboardEntry::Image(image) if image.format == ImageFormat::Png => {
            Content::png(image.bytes).ok()
        }
        _ => None,
    })
}

struct DayChanged;
impl EventEmitter<DayChanged> for Model {}

struct Model {
    db_path: std::path::PathBuf,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    shortcut: Option<zhifan_native::Registration>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    revision: Option<u64>,
    #[cfg(target_os = "linux")]
    wayland: Option<wayland::Watch>,
    #[cfg(target_os = "linux")]
    x11: Option<x11_capture::Watch>,
    windows: [Option<(AnyWindowHandle, WeakEntity<panel::Panel>)>; 2],
    output: output::ClipboardWriter,
    db: History,
    version: Option<i64>,
    day: chrono::NaiveDate,
    recording: Session,
    dedup: Dedup,
    icon: Arc<Image>,
    status: String,
    check: self_test::State,
}
impl Model {
    // Compare PRAGMA data_version only on the connection that produced it.
    // On wake, a failed check must also invalidate the cached selection.
    fn sync_external(&mut self, cx: &mut Context<Self>) -> bool {
        // Reuse the visible-window tick and the synchronous wake check.
        let day = chrono::Local::now().date_naive();
        if day != self.day {
            self.day = day;
            cx.emit(DayChanged);
        }
        let current = self.db.data_version().ok();
        if current.is_some() && current == self.version {
            return false;
        }
        self.version = current;
        cx.notify();
        true
    }

    fn has_visible_panel(&self, cx: &App) -> bool {
        self.windows
            .iter()
            .flatten()
            .any(|(_, weak)| weak.upgrade().is_some_and(|panel| !panel.read(cx).hidden))
    }

    fn expire_recording(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.recording.expired() {
            return false;
        }
        self.set_recording(RecordAction::Pause, cx);
        self.status = "限时记录已结束".into();
        true
    }

    fn set_recording(&mut self, action: RecordAction, cx: &mut Context<Self>) {
        let next = self.recording.next(action);
        if next == self.recording {
            return;
        }
        self.status.clear();
        self.dedup = Dedup::default();
        self.recording = next;
        cx.notify();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.revision = if self.recording.active() {
                zhifan_native::revision().map(|n| n as u64)
            } else {
                None
            };
        }
        #[cfg(target_os = "linux")]
        {
            self.x11 = None;
            self.wayland = None;
        }
        #[cfg(target_os = "linux")]
        if wayland::display().is_some() {
            if self.recording.active() {
                match wayland::start(self.recording, cx) {
                    Ok(watch) => self.wayland = Some(watch),
                    Err(e) => {
                        self.recording = Session::Paused;
                        self.status = e.to_string();
                    }
                }
            }
        } else if self.recording.active() {
            match x11_capture::Watch::start(self.recording, cx) {
                Ok(watch) => self.x11 = Some(watch),
                Err(e) => {
                    self.recording = Session::Paused;
                    self.status = e.to_string();
                }
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        if self.recording.active() {
            self.dedup.changed(read(cx).as_ref());
        }
    }
    #[cfg(not(target_os = "linux"))]
    fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.recording.active() {
            return;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let Some(seq) = zhifan_native::revision() else {
                return;
            };
            // If startup could not read a sequence, establish a baseline
            // on the first successful poll without saving pre-session data.
            if self.revision.is_none() {
                self.revision = Some(seq as u64);
                return;
            }
            if self.revision == Some(seq as u64)
                || !zhifan_native::allows_history()
                || zhifan_native::revision() != Some(seq)
            {
                return;
            }
            let value = read(cx);
            if zhifan_native::revision() == Some(seq) {
                self.revision = Some(seq as u64);
                self.capture(value, cx);
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        self.capture(read(cx), cx);
    }
    fn remember_copy(&mut self, content: &Content) {
        if self.recording.active() {
            self.dedup.changed(Some(content));
        }
    }

    fn capture(&mut self, value: Option<Content>, cx: &mut Context<Self>) {
        if self.expire_recording(cx)
            || !self.recording.active()
            || !self.dedup.changed(value.as_ref())
        {
            return;
        }
        if let Some(content) = &value {
            let before = self.db.local_changes();
            let capture = match content {
                Content::Text(body) => self.db.capture(zhifan::capture::Item::Text(body)),
                Content::Png(image) => self.db.capture_checked_png(image),
            };
            match capture {
                // Notifying observers would replace both windows' active searches.
                Ok(_) if self.db.local_changes() == before && self.status.is_empty() => return,
                Ok(_) => self.status.clear(),
                Err(e) => {
                    self.status = e.to_string();
                    self.recording = Session::Paused;
                    self.dedup = Dedup::default();
                    #[cfg(target_os = "linux")]
                    {
                        self.wayland = None;
                        self.x11 = None;
                    }
                }
            }
            cx.notify()
        }
    }
    fn theme(&self) -> usize {
        match self.db.setting("theme").as_deref() {
            Some("浮岛") => 1,
            Some("夜航") => 2,
            _ => 0,
        }
    }
    fn mode(&self) -> ThemeMode {
        if self.theme() == 0 {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Launch {
    Panel,
    History,
    Summon,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Hotkey,
}

fn open(
    model: Entity<Model>,
    mode: Launch,
    view: Option<panel::HistoryView>,
    cx: &mut App,
) -> anyhow::Result<()> {
    let history = mode == Launch::History;
    #[cfg(target_os = "linux")]
    let target = if mode == Launch::Summon {
        sway::Target::capture()
    } else {
        None
    };
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let mut native = if mode == Launch::Hotkey {
        zhifan_native::Target::capture(
            model.read(cx).db.setting("native_paste").as_deref() == Some("on"),
        )
    } else {
        None
    };
    let index = usize::from(history);
    let previous = model.read(cx).windows[index].clone();
    if let Some((window, weak)) = previous
        && let Some(panel) = weak.upgrade()
        && window
            .update(cx, |_, w, cx| {
                panel.update(cx, |p, cx| {
                    #[cfg(any(target_os = "windows", target_os = "macos"))]
                    if mode == Launch::Hotkey && native.is_none() && p.toggle_native(w, cx) {
                        return;
                    }
                    p.present(view.clone(), w, cx);
                    #[cfg(any(target_os = "windows", target_os = "macos"))]
                    {
                        p.arm_native(native.take(), w, cx);
                    }
                    #[cfg(target_os = "linux")]
                    p.arm_sway(target, w, cx);
                })
            })
            .is_ok()
    {
        return Ok(());
    }
    let db = &model.read(cx).db;
    let dock = dock::Dock::load(db);
    let side = !history && dock.side();
    let display = cx
        .primary_display()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.))));
    let (width, height) = (display.size.width, display.size.height);
    let bounds = if history {
        Bounds::centered(None, size((width * 0.85).min(px(1200.)), height * 0.8), cx)
    } else {
        let [x, y, w, h] = dock.rect(width.into(), height.into());
        Bounds::new(display.origin + point(px(x), px(y)), size(px(w), px(h)))
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("zhifan".into()),
        ..Default::default()
    };
    let options = if history {
        options
    } else {
        WindowOptions {
            titlebar: None,
            #[cfg(target_os = "linux")]
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Blurred,
            kind: WindowKind::Floating,
            ..options
        }
    };
    cx.open_window(options, move |w, cx| {
        w.set_window_title(if history {
            "知返 · 全部历史"
        } else {
            "知返"
        });
        let panel = cx.new(|cx| panel::Panel::new(model.clone(), history, side, view, w, cx));
        #[cfg(target_os = "linux")]
        panel.update(cx, |p, cx| p.arm_sway(target, w, cx));
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        panel.update(cx, |p, cx| p.arm_native(native, w, cx));
        model.update(cx, |m, _| {
            m.windows[index] = Some((w.window_handle(), panel.downgrade()))
        });
        let weak = panel.downgrade();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |p, cx| p.can_close(cx)).unwrap_or(true)
        });
        cx.new(|cx| Root::new(panel, w, cx))
    })?;
    Ok(())
}
#[derive(Clone, Copy, PartialEq)]
enum ArchiveAction {
    Import,
    Export,
    Recoverable,
    Verify,
}

fn archive(action: ArchiveAction, path: &std::path::Path) -> anyhow::Result<String> {
    if action == ArchiveAction::Verify {
        let r = zhifan::archive::verify(path)?;
        let status = if r.omitted == 0 {
            "校验通过".into()
        } else {
            format!("部分备份 · 原库遗漏 {} 张图片", r.omitted)
        };
        return Ok(format!(
            "{status} · 文本 {} 条，图片 {} 张，文件内重复 {} 条，跳过 {} 条",
            r.added - r.images,
            r.images,
            r.duplicates,
            r.skipped
        ));
    }
    let recovery = action == ArchiveAction::Recoverable;
    let db = if recovery {
        History::reader(&zhifan::path()?)?
    } else {
        History::open(rusqlite::Connection::open(zhifan::path()?)?)?
    };
    if action == ArchiveAction::Import {
        return Ok(db.import_archive(path)?.to_string());
    }
    let zhifan::archive::ExportReport {
        count,
        omitted,
        expired,
    } = db.write_archive(path, recovery)?;
    let mut message = match omitted.first() {
        Some(id) => format!(
            "部分备份 · 已导出 {count} 条，跳过 {} 张图片，首个本地 ID {id}，完整清单见文件末尾",
            omitted.len()
        ),
        None if recovery => format!("已导出 {count} 条，未跳过图片"),
        None => format!("已导出 {count} 条"),
    };
    if expired > 0 {
        message.push_str(&format!(" · 已跳过过期记录 {expired} 条"));
    }
    Ok(message)
}

const HELP: &str = "知返 · Zhifan

用法  zhifan [选项]

  无参数                         打开快捷面板
  --history                      打开全部历史
  --summon                       唤醒面板（Sway 快捷键）
  --mcp                          启动本地 MCP 标准输入输出服务
  --verify FILE                  校验 JSON 备份，不导入
  --import FILE                  合并导入 JSON 备份
  --export FILE                  导出到新的 JSON 文件
  --export-recoverable FILE      导出可恢复的记录并列出遗漏项
  -h, --help                     查看帮助
  -V, --version                  查看版本
  --self-test                    使用临时数据离线自检
  --build-info                   查看版本及构建信息

导出文件含明文剪贴板内容，请妥善保管。";

fn build_info() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match option_env!("ZHIFAN_DEB_VERSION") {
        Some(deb) => format!("zhifan {version} (deb {deb})"),
        None => match option_env!("ZHIFAN_NATIVE_REVISION") {
            Some(sha) if sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_hexdigit()) => {
                format!("zhifan {version} (git {})", &sha[..12])
            }
            _ => format!("zhifan {version}"),
        },
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let option = args.next();
    let mode = if let Some(option) = option {
        let Some(flag) = option.to_str() else {
            anyhow::bail!("选项编码无效，请运行 zhifan --help")
        };
        let action = match flag {
            "--verify" => Some(ArchiveAction::Verify),
            "--export-recoverable" => Some(ArchiveAction::Recoverable),
            "--export" => Some(ArchiveAction::Export),
            "--import" => Some(ArchiveAction::Import),
            _ => None,
        };
        if let Some(action) = action {
            let Some(path) = args.next() else {
                anyhow::bail!("请提供 JSON 文件路径")
            };
            anyhow::ensure!(args.next().is_none(), "只支持一个文件路径");
            anyhow::ensure!(
                !path.is_empty() && !path.as_encoded_bytes().starts_with(b"-"),
                "请提供文件路径（以 - 开头的文件名请加 ./ 前缀）"
            );
            println!("{}", archive(action, std::path::Path::new(&path))?);
            return Ok(());
        }
        anyhow::ensure!(args.next().is_none(), "参数过多，请运行 zhifan --help");
        match flag {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("zhifan {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--self-test" => {
                self_test::run()?;
                println!("zhifan self-test OK");
                return Ok(());
            }
            "--build-info" => {
                println!("{}", build_info());
                return Ok(());
            }
            "--mcp" => return mcp::run(),
            "--history" => Launch::History,
            "--summon" => Launch::Summon,
            _ => anyhow::bail!("未知选项，请运行 zhifan --help"),
        }
    } else {
        Launch::Panel
    };
    #[cfg(target_os = "linux")]
    desktop::select_panel_backend()?;
    let path = zhifan::path()?;
    #[cfg(target_os = "linux")]
    let startup = instance::Request::new(mode);
    #[cfg(target_os = "linux")]
    let Some(requests) = instance::acquire(&path, &startup)? else {
        return Ok(());
    };
    let db = History::open(rusqlite::Connection::open(&path)?)?;
    db.expire()?;
    db.clear_expired_shares()?;
    db.expire_drafts()?;
    Application::new().run(move |cx| {
        gpui_component::init(cx);
        panel::bind_settings_keys(cx);
        let model = cx.new(|cx| {
            // Linux monitors run only while recording. Database synchronization
            // must still work while paused, independently of the clipboard owner.
            cx.spawn(async move |weak, cx| {
                let mut delay = 500;
                loop {
                    Timer::after(Duration::from_millis(delay)).await;
                    let Ok(next) = weak.update(cx, |m: &mut Model, cx| {
                        m.expire_recording(cx);
                        #[cfg(not(target_os = "linux"))]
                        m.poll(cx);
                        if matches!(m.db.clear_expired_shares(), Ok(1..)) {
                            cx.notify();
                        }
                        // A hidden panel checks synchronously when it wakes. Keep
                        // recording deadlines and share expiry independent of visibility.
                        if m.has_visible_panel(cx) {
                            m.sync_external(cx);
                        }
                        if cfg!(target_os = "linux") || !m.recording.active() {
                            1000
                        } else {
                            500
                        }
                    }) else {
                        break;
                    };
                    delay = next;
                }
            })
            .detach();
            cx.spawn(async move |weak, cx| {
                loop {
                    Timer::after(Duration::from_secs(3600)).await;
                    if weak
                        .update(cx, |m: &mut Model, cx| {
                            match m
                                .db
                                .expire_drafts()
                                .and_then(|n| m.db.expire().map(|k| n + k))
                            {
                                Ok(0) => (),
                                Ok(_) => cx.notify(),
                                Err(e) => {
                                    m.status = e.to_string();
                                    cx.notify()
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            Model {
                db_path: path,
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                shortcut: None,
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                revision: None,
                #[cfg(target_os = "linux")]
                wayland: None,
                #[cfg(target_os = "linux")]
                x11: None,
                windows: Default::default(),
                output: Default::default(),
                version: db.data_version().ok(),
                day: chrono::Local::now().date_naive(),
                db,
                recording: Session::Paused,
                dedup: Dedup::default(),
                status: String::new(),
                check: self_test::State::Idle,
                icon: Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec(),
                )),
            }
        });
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        match zhifan_native::install() {
            Ok((mut registration, events)) => {
                model.update(cx, |m, _| {
                    let binding =
                        zhifan_native::Binding::load(m.db.setting("native_shortcut").as_deref());
                    // Keep the manager available to retry even if the initial key is busy.
                    let _ = registration.change(binding, || Ok(()));
                    m.shortcut = Some(registration);
                });
                let model = model.clone();
                cx.spawn(async move |cx| {
                    while let Ok(id) = events.recv().await {
                        if cx
                            .update(|cx| {
                                if !model
                                    .read(cx)
                                    .shortcut
                                    .as_ref()
                                    .is_some_and(|r| r.accepts(id))
                                {
                                    return;
                                }
                                if let Err(err) = open(model.clone(), Launch::Hotkey, None, cx) {
                                    eprintln!("快捷键唤醒失败 · {err}");
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(err) => eprintln!("快捷键注册失败 · {err}"),
        }
        Theme::change(model.read(cx).mode(), None, cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        #[cfg(target_os = "linux")]
        {
            let model = model.clone();
            cx.spawn(async move |cx| {
                while let Ok(request) = requests.recv().await {
                    if cx
                        .update(|cx| {
                            if let Err(e) = open(model.clone(), request.mode, None, cx) {
                                eprintln!("无法打开知返: {e}");
                            } else {
                                wayland::activate(&model, request, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        if let Err(e) = open(
            model.clone(),
            if mode == Launch::Summon {
                mode
            } else {
                Launch::Panel
            },
            None,
            cx,
        ) {
            eprintln!("{e:#}");
            cx.quit()
        } else if mode == Launch::History
            && let Err(e) = open(model.clone(), Launch::History, None, cx)
        {
            eprintln!("{e:#}")
        }
        #[cfg(target_os = "linux")]
        wayland::activate(&model, startup, cx);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Arc, Content, Dedup};
    #[test]
    fn dedup_does_not_retain_the_clipboard_image() {
        let mut dedup = Dedup::default();
        let image = Arc::new(
            zhifan::CheckedPng::new(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec())
                .unwrap(),
        );
        let weak = Arc::downgrade(&image);
        let png = Content::Png(image);
        assert!(dedup.changed(Some(&png)));
        assert!(!dedup.changed(Some(&png)));
        drop(png);
        assert!(weak.upgrade().is_none());
        let same =
            Content::png(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec()).unwrap();
        assert!(!dedup.changed(Some(&same)));
        let text = Content::Text("知返".into());
        assert!(dedup.changed(Some(&text)));
        assert!(!dedup.changed(Some(&text)));
        assert!(dedup.changed(None));
        assert!(dedup.changed(Some(&text)));
    }
}
