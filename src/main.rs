#[cfg(target_os = "linux")]
mod desktop;
mod dock;
mod mcp;
mod output;
mod panel;
use gpui::*;
use gpui_component::{Root, Theme, ThemeMode};
use std::{sync::Arc, time::Duration};
use zhifan::History;

#[derive(PartialEq)]
enum Content {
    Text(String),
    Png(Image),
}
fn read(cx: &App) -> Option<Content> {
    let item = cx.read_from_clipboard()?;
    if let Some(text) = item.text() {
        return (!text.trim().is_empty() && text.len() <= 262144).then_some(Content::Text(text));
    }
    item.into_entries().find_map(|entry| match entry {
        ClipboardEntry::Image(image)
            if image.format == ImageFormat::Png && image.bytes.len() <= 8 * 1024 * 1024 =>
        {
            Some(Content::Png(image))
        }
        _ => None,
    })
}

struct Model {
    output: output::ImageWriter,
    db: History,
    recording: bool,
    last: Option<Content>,
    icon: Arc<Image>,
    status: String,
}
impl Model {
    fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.recording {
            return;
        }
        let value = read(cx);
        if self.last == value {
            return;
        }
        if let Some(content) = &value {
            let result = match content {
                Content::Text(body) => self.db.save(None, body, ""),
                Content::Png(image) => self.db.save_png(&image.bytes, "图片 PNG", ""),
            };
            match result {
                Ok(_) => self.status.clear(),
                Err(e) => {
                    self.status = e.to_string();
                    self.recording = false;
                }
            }
            cx.notify()
        }
        self.last = value;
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

fn open(model: Entity<Model>, history: bool, query: String, cx: &mut App) -> anyhow::Result<()> {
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
        let panel = cx.new(|cx| panel::Panel::new(model, history, side, query, w, cx));
        cx.new(|cx| Root::new(panel, w, cx))
    })?;
    Ok(())
}
fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return mcp::run();
    }
    let db = History::open(rusqlite::Connection::open(zhifan::path()?)?)?;
    db.expire()?;
    Application::new().run(move |cx| {
        gpui_component::init(cx);
        let model = cx.new(|cx| {
            cx.spawn(async move |weak, cx| {
                loop {
                    Timer::after(Duration::from_millis(500)).await;
                    if weak.update(cx, |m: &mut Model, cx| m.poll(cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |weak, cx| {
                loop {
                    Timer::after(Duration::from_secs(3600)).await;
                    if weak
                        .update(cx, |m: &mut Model, cx| match m.db.expire() {
                            Ok(0) => (),
                            Ok(_) => cx.notify(),
                            Err(e) => {
                                m.status = e.to_string();
                                cx.notify()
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
                output: Default::default(),
                db,
                recording: false,
                last: None,
                status: String::new(),
                icon: Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec(),
                )),
            }
        });
        Theme::change(model.read(cx).mode(), None, cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        if let Err(e) = open(model, false, String::new(), cx) {
            eprintln!("{e:#}");
            cx.quit()
        }
    });
    Ok(())
}
