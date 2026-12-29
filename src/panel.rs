mod calendar;
mod merge;
mod picker;
mod pictures;
mod reader;
mod seek;
mod selection;
mod settings;
mod viewer;
use super::*;
use gpui::prelude::FluentBuilder;
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState, MoveDown, MovePageDown, MovePageUp, MoveUp},
};
use selection::{Action as Bulk, Mode, Selection};
pub(crate) use settings::bind_settings_keys;
use zhifan::batch::Change;
use zhifan::{
    Clip,
    search::{Filter as Kind, Search},
    sharing::{Review, Term},
};

const TYPES: [(&str, Kind); 6] = [
    ("所有类型", Kind::All),
    ("文本", Kind::Text),
    ("图片", Kind::Images),
    ("有标签", Kind::Tagged),
    ("已共享", Kind::Shared),
    ("无标签", Kind::Untagged),
];

enum ListMenu {
    Calendar(chrono::NaiveDate, f32),
    Types(usize),
    Tags {
        snapshot: zhifan::edit::TagSnapshot,
        names: Vec<String>,
        matches: usize,
        index: usize,
    },
}

enum Dismissal {
    Cancel,
    Copied(Content),
    #[cfg(target_os = "linux")]
    X11Paste(crate::output::Selection),
}

#[derive(Clone, Copy, PartialEq)]
enum PreviewMode {
    Text,
    Image,
    Caption,
}

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Manage(Bulk),
    Pick(picker::Action),
    Home,
    Starred,
    SwitchWindow,
    Settings,
    Section(settings::Tab),
    SaveClipboard,
    Record(RecordAction),
    Close,
    Quit,
    Back,
    Copy(i64),
    CopyOnly(i64),
    Favorite(i64, bool),
    Edit(i64, bool),
    Save(bool),
    Recover,
    Protect,
    Remove,
    Discard,
    Share(i64, bool),
    Grant(Term),
    Mcp(bool),
    CopyMcp(crate::mcp::ConfigFormat),
    CopyBuild,
    SelfTest,
    Archive(ArchiveAction),
    ToggleCaption,
    RetryImage(i64),
    Repair(i64),
    ResolveRepair(bool),
    Cleanup(&'static str),
    ConfirmCleanup,
    CancelCleanup,
    Set(&'static str, &'static str),
    Locate(i64),
    ReturnResults,
    ToggleRestored,
    Jump(usize),
    Preview(i64),
    Zoom(viewer::Zoom),
    Read(reader::Action),
    ChooseType,
    CardTags(i64),
    ClearTagFilter,
    Filter(Kind),
}

#[derive(PartialEq)]
enum Prompt {
    Protect,
    Discard,
    Delete(zhifan::deletion::Review),
}

// Keep position relative to the viewport, independent of result indices
// and the pixel sizes of the dock and history windows.
#[derive(Clone)]
struct Anchor {
    id: i64,
    origin: Option<Arc<str>>,
    fraction: f64,
}

impl Anchor {
    fn centered(mut self) -> Self {
        self.fraction = 0.5;
        self
    }

    fn matches(&self, db: &History) -> bool {
        self.origin
            .as_deref()
            .is_some_and(|key| db.same_clip(self.id, key).unwrap_or(false))
    }
}

#[derive(Clone)]
struct RestoreOrigin {
    criteria: Search,
    anchor: Option<Anchor>,
}

// Explicit switches carry the source view. Tray and IPC launches keep the destination view.
#[derive(Clone, Default)]
pub(crate) struct HistoryView {
    criteria: Search,
    anchor: Option<Anchor>,
    saved_results: Vec<(Search, Anchor)>,
    missing: bool,
    before_restore: Option<RestoreOrigin>,
}

struct Editor {
    original: zhifan::edit::Snapshot,
    body: Entity<InputState>,
    tags: Entity<InputState>,
    prompt: Option<Prompt>,
    protected: bool,
    pending: Option<Task<()>>,
    saving_image: Option<Task<()>>,
    _changes: [Subscription; 2],
    status: String,
}

impl Editor {
    fn checkpoint(&mut self, db: &History, history: bool, cx: &App) {
        self.status = match db.checkpoint(
            history,
            &mut self.original,
            &self.body.read(cx).value(),
            &self.tags.read(cx).value(),
        ) {
            Ok(()) if self.dirty(cx) => "已在本机明文暂存 · 24 小时内可恢复".into(),
            Ok(()) => "草稿保护已开启 · 内容未修改".into(),
            Err(e) => format!("暂存失败 · {e}"),
        };
    }
    fn dirty(&self, cx: &App) -> bool {
        self.body.read(cx).value().as_ref() != self.original.body.as_str()
            || self.tags.read(cx).value().as_ref() != self.original.tags.as_str()
    }
}

#[derive(Clone, Copy)]
enum ListMove {
    First,
    Last,
    Backward(usize),
    Forward(usize),
}

impl ListMove {
    fn from_key(key: &str, page: usize) -> Option<Self> {
        Some(match key {
            "home" => Self::First,
            "end" => Self::Last,
            "left" | "up" => Self::Backward(1),
            "right" | "down" => Self::Forward(1),
            "pageup" => Self::Backward(page),
            "pagedown" => Self::Forward(page),
            _ => return None,
        })
    }

    fn apply(self, index: usize, last: usize) -> usize {
        match self {
            Self::First => 0,
            Self::Last => last,
            Self::Backward(n) => index.saturating_sub(n),
            Self::Forward(n) => index.saturating_add(n).min(last),
        }
    }
}

enum PendingStep {
    All,
    Move(ListMove),
    Extend(ListMove),
    Toggle(bool),
}

enum PendingView {
    CardTags,
    Merge,
    OtherWindow,
    Locate,
    Preview,
    Body,
    Tags,
}

impl PendingView {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "g" => Some(Self::CardTags),
            "l" => Some(Self::Locate),
            "space" => Some(Self::Preview),
            "e" => Some(Self::Body),
            "t" => Some(Self::Tags),
            _ => None,
        }
    }

    fn command(self, id: Option<i64>) -> Option<Command> {
        Some(match self {
            Self::Merge if id.is_some() => Manage(Bulk::Combine),
            Self::Merge => return None,
            Self::OtherWindow => SwitchWindow,
            Self::CardTags => CardTags(id?),
            Self::Locate => Locate(id?),
            Self::Preview => Preview(id?),
            Self::Body => Edit(id?, false),
            Self::Tags => Edit(id?, true),
        })
    }
}

#[derive(Clone, Copy)]
enum ListCopy {
    Activate,
    KeepOpen,
    Visible(usize),
}

impl ListCopy {
    fn from_key(key: &str, mods: &Modifiers) -> Option<Self> {
        if key == "enter" && *mods == Modifiers::default() {
            Some(Self::Activate)
        } else if key == "c" && (mods.control || mods.platform) && !mods.alt {
            Some(Self::KeepOpen)
        } else if mods.alt
            && !mods.control
            && !mods.platform
            && !mods.shift
            && let Ok(n @ 1..=9) = key.parse::<usize>()
        {
            Some(Self::Visible(n - 1))
        } else {
            None
        }
    }
}

// Input belongs to exactly one scan. Apply each step separately when the
// result length is known: at the last row, Down followed by Up moves back.
struct SearchTask {
    _alive: Arc<()>,
    accept_list_keys: bool,
    from_selection: bool,
    moves: Vec<PendingStep>,
    view: Option<PendingView>,
    submit: Option<(std::time::Instant, FocusHandle, ListCopy)>,
}

impl SearchTask {
    fn picking(&self) -> bool {
        self.moves
            .iter()
            .any(|m| matches!(m, PendingStep::Extend(_) | PendingStep::All))
    }

    fn submit(&mut self, focus: FocusHandle, action: ListCopy) {
        self.submit = Some((std::time::Instant::now(), focus, action));
    }
}

pub struct Panel {
    pending_paste: paste::Pending,
    selection: Selection,
    seek: seek::Seek,
    undo: Option<(zhifan::deletion::Undo, Task<()>)>,
    picker: Option<picker::Picker>,
    review: Option<Review>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    native_target: Option<zhifan_native::Target>,
    model: Entity<Model>,
    history: bool,
    side: bool,
    realign: bool,
    starred: bool,
    filter: Kind,
    list_menu: Option<ListMenu>,
    preview: Option<(i64, reader::Reader, PreviewMode)>,
    preview_favorite: Option<bool>,
    span: f64,
    list_height: Option<Pixels>,
    settings: bool,
    section: settings::Tab,
    navigation: settings::Navigation,
    search: Entity<InputState>,
    tags: Entity<InputState>,
    editing: Option<Editor>,
    recoverable: [bool; 2],
    archiving: bool,
    pending: Option<zhifan::cleanup::Plan>,
    images: pictures::Pictures,
    ids: Vec<i64>,
    times: Vec<i64>,
    recent_until: Option<(i64, Task<()>)>,
    origins: Arc<zhifan::search::Origins>,
    visible_origins: std::collections::HashMap<i64, String>,
    cards: std::collections::HashMap<i64, Clip>,
    criteria: Search,
    matcher: zhifan::search::Matcher,
    // IDs stay stable when clipboard entries arrive during an async search.
    saved_results: Vec<(Search, Anchor)>,
    pending_location: Option<Anchor>,
    deferred_first: Option<Anchor>,
    saved_anchor: Option<Anchor>,
    recent_restore: Option<zhifan::search::Identities>,
    before_restore: Option<RestoreOrigin>,
    location_missing: bool,
    searching: Option<SearchTask>,
    selected: usize,
    // Retain subpixel motion past 2^24 logical pixels in long histories.
    offset: f64,
    gesture: ScrollGesture,
    wheel_line: f32,
    wheel_velocity: f64,
    following_wheel: bool,
    last_frame: Option<std::time::Instant>,
    target: f64,
    step: f64,
    extent: f64,
    #[cfg(target_os = "linux")]
    desktop: Option<crate::desktop::Desktop>,
    #[cfg(target_os = "linux")]
    sway_target: Option<sway::Target>,
    #[cfg(target_os = "linux")]
    _tray: Option<Task<()>>,
    tray_ready: bool,
    pub(super) hidden: bool,
    refresh_on_show: bool,
    focus: FocusHandle,
    message: String,
}
impl Panel {
    // set_value simulates an edit and starts the caret timer even on an
    // unfocused input. A fresh default value avoids idle repaints and keeps
    // undo scoped to the current search.
    fn search_field(query: String, w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let search = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("搜索 · #标签 @日期 关键词")
                .default_value(query)
        });
        cx.subscribe_in(&search, w, |p, _, event, w, cx| match event {
            InputEvent::Focus => {
                p.stop_wheel();
                p.images.list_copy = None;
            }
            InputEvent::Change => p.search_changed(w, cx),
            InputEvent::PressEnter { .. } => {
                if p.selection.mode != Mode::Off
                    || p.pending_location.is_some()
                    || p.location_missing
                {
                    p.focus.focus(w);
                    return;
                }
                if let Some(task) = &mut p.searching {
                    task.submit(p.search.read(cx).focus_handle(cx), ListCopy::Activate);
                } else if let Some(&id) = p.ids.get(p.selected) {
                    p.trigger(Command::Copy(id), w, cx)
                }
            }
            _ => (),
        })
        .detach();
        search
    }

    // Single-line inputs consume vertical movement even though they have
    // no other line. Leave composition and horizontal caret movement alone.
    fn search_move(&mut self, movement: ListMove, w: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).focus_handle(cx).is_focused(w)
            || self
                .search
                .update(cx, |s, cx| s.marked_text_range(w, cx).is_some())
        {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        self.focus.focus(w);
        self.cancel_submit();
        if !self.ids.is_empty() {
            self.trigger(
                Jump(movement.apply(self.selected, self.ids.len() - 1)),
                w,
                cx,
            );
        } else if let Some(task) = &mut self.searching
            && task.accept_list_keys
            && !self.location_missing
            && (task.from_selection || self.pending_location.is_none())
        {
            task.moves.push(PendingStep::Move(movement));
        }
        cx.notify();
    }

    fn page_size(&self) -> usize {
        ((self.span / self.step) as usize).max(1)
    }

    fn search_changed(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.stop_wheel();
        self.gesture = ScrollGesture::default();
        self.forget_location();
        self.message.clear();
        self.selected = 0;
        self.target = 0.;
        self.offset = 0.;
        self.start_search(w, cx, true)
    }

    fn cancel_submit(&mut self) {
        self.images.pending_copy = None;
        self.images.list_copy = None;
        if let Some(task) = &mut self.searching {
            task.submit = None;
            task.moves.clear();
            task.view = None;
        }
    }

    pub fn new(
        model: Entity<Model>,
        history: bool,
        side: bool,
        view: Option<HistoryView>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = view.unwrap_or_default();
        let search = Self::search_field(view.criteria.text, w, cx);
        let tags = cx.new(|cx| InputState::new(w, cx).placeholder("添加标签，用空格分隔"));
        cx.subscribe_in(&tags, w, |p, _, event, w, cx| {
            if p.selection.mode == Mode::Tags && matches!(event, InputEvent::PressEnter { .. }) {
                p.manage(Bulk::Apply(Change::AddTags), w, cx);
            }
        })
        .detach();
        // Only reconfigure the floating panel, even when settings were changed
        // from the history window. Ordinary clipboard notifications keep it still.
        let mut applied = (!history).then(|| dock::Dock::load(&model.read(cx).db));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(initial) = applied.clone() {
            w.defer(cx, move |w, _| {
                Self::position_native(w, &initial);
            });
        }
        cx.subscribe_in(&model, w, |p, _, _: &self_test::Changed, _, cx| {
            if p.settings {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&model, w, |p, _, _: &DayChanged, w, cx| {
            if !p.hidden {
                cx.notify();
            }
            if p.criteria.rolling() {
                // Do not retarget a queued copy to the new day's first row.
                p.cancel_submit();
                p.defer_refresh();
                if p.pending_location.is_none() && !p.location_missing {
                    p.pending_location = p.deferred_first.take();
                }
                if !p.hidden {
                    p.refresh(w, cx);
                }
            }
        })
        .detach();
        cx.subscribe_in(&model, w, |p, _, event: &pictures::Repaired, w, cx| {
            p.images.invalidate(event.0, w);
            cx.notify();
        })
        .detach();
        cx.observe_in(&model, w, move |p, model, w, cx| {
            p.wheel_line = wheel_line(model.read(cx).db.setting("wheel_step").as_deref());
            if let Some(previous) = &mut applied {
                let next = dock::Dock::load(&model.read(cx).db);
                if *previous != next {
                    p.apply_dock(&next, w, cx);
                    *previous = next;
                }
            }
            p.refresh(w, cx)
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(w);
        cx.observe_window_activation(w, |p, w, cx| {
            if w.is_window_active() {
                p.resume(w, cx);
                return;
            }
            p.cancel_submit();
            if p.list_menu.take().is_some() || p.seek.number.is_some() || p.seek.dragging() {
                p.seek.clear();
                cx.notify();
            }
            #[cfg(target_os = "linux")]
            {
                // Sway may queue a leave during scratchpad restoration.
                if p.sway_target.is_some() && !sway::panel_focused() {
                    p.sway_target = None;
                }
                if let Some(d) = &mut p.desktop {
                    d.blur();
                }
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                p.native_target = None;
            }
        })
        .detach();
        cx.on_release(|p, cx| p.images.release(cx)).detach();
        let mut p = Self {
            pending_paste: Default::default(),
            selection: Selection::default(),
            seek: Default::default(),
            undo: None,
            review: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            native_target: None,
            #[cfg(target_os = "linux")]
            sway_target: None,
            #[cfg(target_os = "linux")]
            desktop: crate::desktop::Desktop::install(
                history,
                model.read(cx).db.setting("x11_shortcut"),
                w,
                cx,
            ),
            #[cfg(target_os = "linux")]
            _tray: (!history).then(|| crate::tray::install(&model, w, cx)),
            tray_ready: false,
            hidden: false,
            refresh_on_show: false,
            wheel_line: wheel_line(model.read(cx).db.setting("wheel_step").as_deref()),
            wheel_velocity: 0.,
            model,
            history,
            side,
            realign: false,
            starred: view.criteria.favorites,
            filter: view.criteria.filter,
            list_menu: None,
            preview: None,
            preview_favorite: None,
            span: 0.,
            list_height: None,
            settings: false,
            section: settings::Tab::Appearance,
            navigation: settings::Navigation::default(),
            search,
            tags,
            editing: None,
            picker: None,
            recoverable: [false; 2],
            pending: None,
            archiving: false,
            images: Default::default(),
            ids: vec![],
            times: vec![],
            recent_until: None,
            origins: Arc::default(),
            visible_origins: Default::default(),
            cards: Default::default(),
            criteria: Search {
                restored: view.criteria.restored,
                ..Search::default()
            },
            recent_restore: None,
            before_restore: view.before_restore,
            matcher: Default::default(),
            saved_results: view.saved_results,
            pending_location: view.anchor,
            deferred_first: None,
            saved_anchor: None,
            location_missing: view.missing,
            searching: None,
            selected: 0,
            offset: 0.,
            gesture: ScrollGesture::default(),
            following_wheel: false,
            last_frame: None,
            target: 0.,
            step: 1.,
            extent: 0.,
            focus,
            message: String::new(),
        };
        #[cfg(target_os = "linux")]
        if let Some(desktop) = &p.desktop {
            // Correct the platform's initial frame offset on the pointer display.
            let _ = desktop.reposition(&dock::Dock::load(&p.model.read(cx).db), w.scale_factor());
        }
        #[cfg(target_os = "linux")]
        if !history && !sway::available() {
            // The compositor can finish initial placement after the first configure.
            // A native Wayland output can also become known only after mapping.
            cx.spawn_in(w, async move |weak, cx| {
                Timer::after(Duration::from_millis(180)).await;
                let _ = weak.update_in(cx, |p, w, cx| {
                    if p.hidden {
                        return;
                    }
                    let dock = dock::Dock::load(&p.model.read(cx).db);
                    if let Some(desktop) = &p.desktop {
                        let _ = desktop.reposition(&dock, w.scale_factor());
                    } else if let Some(display) = w.display(cx) {
                        let bounds = display.bounds().size;
                        let [_, _, width, height] =
                            dock.rect(bounds.width.into(), bounds.height.into());
                        w.resize(size(px(width), px(height)));
                    }
                });
            })
            .detach();
        }
        #[cfg(target_os = "linux")]
        if !history && sway::available() {
            cx.spawn_in(w, async move |weak, cx| {
                for ms in [50, 150, 350, 600] {
                    Timer::after(Duration::from_millis(ms)).await;
                    let Ok(false) = weak.update_in(cx, |p, _, cx| {
                        p.hidden
                            || sway::place(&dock::Dock::load(&p.model.read(cx).db), false).is_ok()
                    }) else {
                        break;
                    };
                }
            })
            .detach();
        }
        p.refresh(w, cx);
        p
    }
    #[cfg(target_os = "linux")]
    pub fn arm_sway(
        &mut self,
        target: Option<sway::Target>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sway_target =
            target.filter(|_| !self.history && !self.settings && self.editing.is_none());
        if self.sway_target.is_some() {
            self.focus.focus(w);
            self.message = if self.model.read(cx).db.setting("sway_paste").as_deref() == Some("on")
            {
                "回车粘贴"
            } else {
                "回车复制"
            }
            .into();
            cx.notify();
        }
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn toggle_native(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.history || self.hidden || !w.is_window_active() || !zhifan_native::is_foreground(w)
        {
            return false;
        }
        self.dismiss(w, Dismissal::Cancel, cx);
        true
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn arm_native(
        &mut self,
        target: Option<zhifan_native::Target>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native_target =
            target.filter(|_| !self.history && !self.settings && self.editing.is_none());
        if let Some(target) = &self.native_target {
            self.focus.focus(w);
            self.message =
                if self.model.read(cx).db.setting("native_paste").as_deref() != Some("on") {
                    "回车复制"
                } else if target.can_paste() {
                    "回车粘贴"
                } else {
                    #[cfg(target_os = "macos")]
                    let reason = "无法确认焦点控件 · 仅复制，请检查辅助功能权限";
                    #[cfg(target_os = "windows")]
                    let reason = "无法确认焦点控件 · 仅复制";
                    reason
                }
                .into();
            cx.notify();
        }
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn position_native(w: &Window, dock: &dock::Dock) -> bool {
        zhifan_native::reposition(w, w.scale_factor(), |width, height| {
            dock.layout(width, height, 0.)
        })
        .is_some()
    }

    fn apply_dock(&mut self, dock: &dock::Dock, w: &mut Window, cx: &mut Context<Self>) {
        self.side = dock.side();
        self.realign = true;
        cx.notify();
        #[cfg(target_os = "linux")]
        if self
            .desktop
            .as_ref()
            .is_some_and(|desktop| desktop.reposition(dock, w.scale_factor()).is_ok())
            || (sway::available() && (self.hidden || sway::place(dock, false).is_ok()))
        {
            return;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if Self::position_native(w, dock) {
            return;
        }
        // Standard Wayland toplevels can request a size, not absolute positioning.
        if let Some(display) = w.display(cx).or_else(|| cx.primary_display()) {
            let bounds = display.bounds().size;
            let [_, _, width, height] = dock.rect(bounds.width.into(), bounds.height.into());
            w.resize(size(px(width), px(height)));
            self.message = "已请求调整尺寸，位置由窗口管理器决定".into();
        }
    }
    // Keep the input and editing state alive, but never decode images or
    // rescan the history for each clipboard change behind a hidden window.
    fn suspend(&mut self, w: &mut Window) {
        self.seek.clear();
        self.hidden = true;
        self.pending_paste.cancel();
        self.list_menu = None;
        self.cancel_submit();
        self.gesture = ScrollGesture::default();
        self.last_frame = None;
        self.images.retain(&[], &[], w);
        self.images.close_preview(w);
        self.cards.clear();
        if self.searching.is_some() {
            self.defer_refresh();
        }
    }

    fn defer_refresh(&mut self) {
        self.searching = None;
        if !self.refresh_on_show {
            // Keep the old head across coalesced refreshes. A new arrival can
            // take its place, but a deleted head must not transfer a queued copy.
            if self.selected == 0
                && let Some(&id) = self.ids.first()
            {
                self.deferred_first = Some(self.anchor_for(id));
            }
            if (self.selected > 0 || !self.saved_results.is_empty() || self.preview.is_some())
                && self.pending_location.is_none()
                && !self.location_missing
            {
                self.pending_location = self.ids.get(self.selected).map(|&id| self.anchor_for(id));
            }
            // A quick Enter on wake must not copy a stale first row.
            self.ids = Vec::new();
            self.times = Vec::new();
            self.recent_until = None;
            if self.selection.ids.is_empty() {
                self.origins = Arc::default();
            }
            self.selected = 0;
            self.offset = 0.;
            self.target = 0.;
            self.refresh_on_show = true;
        }
    }

    fn resume(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.hidden {
            return;
        }
        self.pending_paste.cancel();
        let previous_day = self.model.read(cx).day;
        let changed = self.model.update(cx, |m, cx| m.sync_external(cx));
        // The day-change subscriber needs the deferred anchor before we scan.
        let rolling_over = previous_day != self.model.read(cx).day && self.criteria.rolling();
        if changed {
            // Invalidate IDs before accepting keys. The model observer will
            // apply dock settings and issue one refresh for this window.
            self.defer_refresh();
        }
        self.hidden = false;
        if self.refresh_on_show && !changed && !rolling_over {
            self.refresh(w, cx);
        }
        cx.notify();
    }

    pub fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        self.picker = None;
        if let Some(editor) = &mut self.editing {
            editor.saving_image = None;
            if editor.dirty(cx) {
                editor.prompt = Some(Prompt::Discard);
                self.message.clear();
            } else if let Err(e) = self.model.read(cx).db.forget_draft(&editor.original) {
                self.message = format!("清除暂存失败 · {e}");
            } else {
                return true;
            }
            cx.notify();
            return false;
        }
        true
    }

    fn request_quit(&self, cx: &mut Context<Self>) {
        let model = self.model.clone();
        // The tray event may itself be running inside one of these windows.
        cx.defer(move |cx| {
            let windows = model.read(cx).windows.clone();
            for (window, weak) in windows.into_iter().flatten() {
                if let Some(panel) = weak.upgrade()
                    && panel.read(cx).editing.is_some()
                    && let Ok(false) = window.update(cx, |_, w, cx| {
                        panel.update(cx, |p, cx| {
                            if p.can_close(cx) {
                                return true;
                            }
                            p.present(None, w, cx);
                            false
                        })
                    })
                {
                    return;
                }
            }
            cx.quit();
        });
    }

    pub fn present(&mut self, view: Option<HistoryView>, w: &mut Window, cx: &mut Context<Self>) {
        self.resume(w, cx);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.native_target = None;
            if !self.history {
                Self::position_native(w, &dock::Dock::load(&self.model.read(cx).db));
            }
            cx.activate(true);
        }
        #[cfg(target_os = "linux")]
        {
            self.sway_target = None;
        }
        if let Some(view) = view
            && self.picker.is_none()
            && self.editing.is_none()
            && self.review.is_none()
            && self.images.candidate.is_none()
            && self.images.checking.is_none()
            && !self.settings
            && self.selection.mode == Mode::Off
        {
            self.restore_view(view, w, cx);
        }
        cx.notify();
        #[cfg(target_os = "linux")]
        if let Some(d) = &mut self.desktop {
            d.cancel();
            d.retry_shortcut();
            let _ = d.reposition(&dock::Dock::load(&self.model.read(cx).db), w.scale_factor());
            if d.show(w).is_ok() {
                return;
            }
        }
        #[cfg(target_os = "linux")]
        if !self.history
            && sway::available()
            && sway::place(&dock::Dock::load(&self.model.read(cx).db), true).is_ok()
        {
            return;
        }
        w.activate_window()
    }
    #[cfg(target_os = "linux")]
    pub fn tray_event(
        &mut self,
        event: crate::tray::Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::tray::Event;
        match event {
            Event::Available(ready) => {
                self.tray_ready = ready;
                if !ready && self.hidden {
                    self.tray_event(Event::Show, w, cx);
                }
            }
            Event::Show => self.present(None, w, cx),
            Event::History => {
                if let Err(e) = open(self.model.clone(), Launch::History, None, cx) {
                    self.message = e.to_string();
                }
            }
            Event::Record(action) => {
                self.act(Record(action), w, cx);
            }
            Event::Quit => self.request_quit(cx),
            Event::Recording(_) => {}
        }
        cx.notify();
    }
    #[cfg(target_os = "linux")]
    pub fn summon(&mut self, key: u8, target: u32, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.desktop {
            // Ignore an event queued just before a successful shortcut change.
            if !d.accepts(key) {
                return;
            }
            let dock = dock::Dock::load(&self.model.read(cx).db);
            if d.reposition(&dock, w.scale_factor()).is_ok() {
                self.side = dock.side();
            }
            match d.summon(target, w) {
                Ok(true) => (),
                Ok(false) => return self.hide(w),
                Err(_) => return,
            }
            if self.settings || self.editing.is_some() {
                d.cancel();
            }
            let armed = d.armed();
            self.resume(w, cx);
            if armed {
                self.focus.focus(w);
                self.message =
                    if self.model.read(cx).db.setting("paste").as_deref() == Some("on") {
                        "回车粘贴"
                    } else {
                        "回车复制"
                    }
                    .into();
            }
            cx.notify()
        }
    }
    fn hide(&mut self, w: &mut Window) {
        if self.tray_ready {
            self.suspend(w);
            #[cfg(target_os = "linux")]
            if sway::available() && sway::hide().is_ok() {
                return;
            }
            #[cfg(target_os = "linux")]
            if let Some(d) = &mut self.desktop
                && d.hide().is_ok()
            {
                return;
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        self.suspend(w);
        w.minimize_window()
    }
    fn disarm_paste(&mut self) {
        // Switching to a management surface ends the direct-paste session.
        self.pending_paste.cancel();
        #[cfg(target_os = "linux")]
        {
            if let Some(d) = &mut self.desktop {
                d.cancel();
            }
            self.sway_target = None;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.native_target = None;
        }
    }
    fn dismiss(&mut self, w: &mut Window, action: Dismissal, cx: &mut Context<Self>) {
        let copy = !matches!(action, Dismissal::Cancel);
        #[cfg(target_os = "linux")]
        if let Some(d) = &mut self.desktop
            && d.armed()
        {
            let paste = match action {
                Dismissal::X11Paste(selection) => Some(selection),
                _ => None,
            };
            if let Err(err) = d.dismiss(paste) {
                self.message = if copy {
                    format!("请核对剪贴板 · {err}")
                } else {
                    err.to_string()
                };
                cx.notify();
                return;
            }
            self.hide(w);
            return;
        }
        #[cfg(target_os = "linux")]
        if let Some(target) = self.sway_target.take() {
            let started = std::time::Instant::now();
            let paste =
                copy && self.model.read(cx).db.setting("sway_paste").as_deref() == Some("on");
            if let Err(e) = target.leave_panel() {
                if copy {
                    self.message = format!("已复制，请手动粘贴 · {e}");
                    cx.notify();
                }
                return;
            }
            self.suspend(w);
            if paste && let Dismissal::Copied(expected) = action {
                let ticket = self.pending_paste.begin(started);
                cx.spawn_in(w, async move |weak, cx| {
                    Timer::after(Duration::from_millis(85)).await;
                    if !ticket.valid() {
                        return;
                    }
                    let worker = ticket.clone();
                    let result = cx
                        .background_spawn(async move { target.paste(expected, worker) })
                        .await;
                    if let Err(e) = result {
                        // A failed delayed operation must not reclaim focus.
                        let _ = weak.update(cx, |p, _| {
                            if p.hidden && ticket.current() {
                                p.message = format!("已取消直接粘贴 · {e}");
                            }
                        });
                    }
                })
                .detach();
            }
            return;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(target) = self.native_target.take() {
            let started = std::time::Instant::now();
            let m = self.model.read(cx);
            let paste =
                copy && target.can_paste() && m.db.setting("native_paste").as_deref() == Some("on");
            let seq = zhifan_native::revision();
            if !w.is_window_active() || !zhifan_native::is_foreground(w) || !target.restore() {
                if copy {
                    self.message = "已复制，请手动粘贴".into();
                    cx.notify();
                } else {
                    self.hide(w);
                }
                return;
            }
            self.hide(w);
            if paste && let Dismissal::Copied(expected) = action {
                let ticket = self.pending_paste.begin(started);
                cx.spawn_in(w, async move |weak, cx| {
                    Timer::after(Duration::from_millis(100)).await;
                    let _ = weak.update_in(cx, |p, w, cx| {
                        if !ticket.current() || !p.hidden || w.is_window_active() {
                            return;
                        }
                        if !ticket.valid()
                            || p.model.read(cx).db.setting("native_paste").as_deref() != Some("on")
                            || seq.is_none()
                            || seq != zhifan_native::revision()
                            || read(cx).as_ref() != Some(&expected)
                            || !seq.is_some_and(|seq| target.paste(seq, || ticket.valid()))
                        {
                            p.message = "无法确认原窗口、剪贴板或权限，已取消直接粘贴".into();
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            return;
        }
        if !copy {
            self.hide(w)
        }
    }
    fn card_origin(&self, id: i64) -> Option<&str> {
        self.visible_origins
            .get(&id)
            .map(String::as_str)
            .or_else(|| self.origins.get(id))
    }

    fn active_clip(&self) -> Option<i64> {
        if self.location_missing || self.pending_location.is_some() {
            return None;
        }
        self.preview
            .as_ref()
            .map(|v| v.0)
            .or_else(|| self.ids.get(self.selected).copied())
    }

    fn row_index(&self, id: i64) -> Option<usize> {
        if self.ids.get(self.selected) == Some(&id) {
            Some(self.selected)
        } else {
            self.ids.iter().position(|&v| v == id)
        }
    }

    fn card_gap(&self) -> f64 {
        if self.history || self.side { 6. } else { 10. }
    }

    fn card_center(&self, index: usize) -> f64 {
        (index as f64 + 0.5) * self.step - self.card_gap() / 2.
    }

    fn anchor_for(&self, id: i64) -> Anchor {
        let fraction = self
            .row_index(id)
            .map(|index| (self.card_center(index) - self.offset) / self.span)
            .filter(|v| (0.0..1.0).contains(v))
            .unwrap_or(0.5);
        Anchor {
            id,
            origin: self.card_origin(id).map(Arc::from),
            fraction,
        }
    }

    // Queued commands can run before the first dock frame has loaded any
    // cards. Read just this key, never the bodies of the search results.
    fn navigation_anchor(&self, id: i64, cx: &App) -> Anchor {
        if let Some(saved) = &self.saved_anchor
            && saved.id == id
        {
            return saved.clone();
        }
        let mut anchor = self.anchor_for(id);
        if anchor.origin.is_none() {
            anchor.origin = self.model.read(cx).db.clip_origin(id).ok().map(Arc::from);
        }
        anchor
    }

    fn reset_position(&mut self, anchor: Option<Anchor>) {
        // Until the new query finishes, the previous rows are unsafe to copy.
        self.searching = None;
        self.deferred_first = None;
        self.pending_location = anchor;
        self.saved_anchor = None;
        self.location_missing = false;
        self.ids.clear();
        self.times.clear();
        self.cards.clear();
        self.gesture = ScrollGesture::default();
        self.following_wheel = false;
        self.last_frame = None;
        self.selected = 0;
        self.offset = 0.;
        self.target = 0.;
    }

    fn finish_editor_delete(&mut self) {
        self.editing = None;
        // Don't let a second keypress copy a neighbour after the row disappears.
        self.location_missing = true;
        self.saved_anchor = None;
        self.pending_location = None;
    }

    fn follow_save(&mut self, id: i64, cx: &App) {
        if self.criteria != Search::default() {
            // Only the fresh filtered query can tell if the write still matches.
            let anchor = self.navigation_anchor(id, cx);
            self.reset_position(Some(anchor.clone()));
            self.saved_anchor = Some(anchor);
            return;
        }
        // In the unfiltered list the committed row is immediately actionable.
        // Keep the viewport on in-place edits, even before SQLite refreshes.
        self.searching = None;
        self.pending_location = None;
        self.saved_anchor = None;
        self.cards.remove(&id);
        let index = self.row_index(id).unwrap_or_else(|| {
            self.ids.insert(0, id);
            let created = self
                .model
                .read(cx)
                .db
                .created_at(id)
                .unwrap_or_else(|_| chrono::Local::now().timestamp());
            self.times.insert(0, created);
            0
        });
        self.jump(index);
        self.offset = self.target;
        self.last_frame = None;
    }

    fn saved_outside_filter(&self) -> Option<i64> {
        self.saved_anchor
            .as_ref()
            .map(|a| a.id)
            .filter(|_| self.location_missing && self.criteria != Search::default())
    }

    fn offer_restored(&self) -> bool {
        self.recent_restore.is_some()
            && self.criteria.restored.is_none()
            && self.undo.is_none()
            && self.selection.mode == Mode::Off
            && self.saved_results.is_empty()
            && self.saved_outside_filter().is_none()
    }

    fn forget_location(&mut self) {
        self.deferred_first = None;
        self.recent_restore = None;
        self.saved_anchor = None;
        self.saved_results.clear();
        self.pending_location = None;
        self.location_missing = false;
    }

    fn remember_results(&mut self, anchor: &Anchor) {
        if self.saved_results.len() == 32 {
            self.saved_results.remove(0);
        }
        self.saved_results
            .push((self.criteria.clone(), anchor.clone()));
    }

    fn reject_stale_menu(&mut self) {
        self.list_menu = None;
        self.location_missing = true;
        self.message = "记录或标签已变化，请重新选择".into();
    }

    fn tag_menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ListMenu::Tags {
            snapshot,
            names,
            index,
            ..
        }) = &mut self.list_menu
        else {
            return;
        };
        let last = names.len().saturating_sub(1);
        let page = tag_page(names, *index, w.viewport_size().width.into());
        let key = if let Some(slot) = TAG_KEYS.iter().position(|&digit| digit == key) {
            let Some(chosen) = page.clone().nth(slot) else {
                return;
            };
            *index = chosen;
            "enter"
        } else {
            key
        };
        match key {
            "pageup" if page.start > 0 => {
                *index = tag_page(names, page.start - 1, w.viewport_size().width.into()).start
            }
            "pagedown" if page.end < names.len() => *index = page.end,
            "escape" => self.list_menu = None,
            "left" | "up" => *index = index.saturating_sub(1),
            "right" | "down" => *index = (*index + 1).min(last),
            "home" => *index = 0,
            "end" => *index = last,
            "t" | "enter" | "space" => {
                let id = snapshot.id();
                let tag = names.get(*index).cloned();
                if self.active_clip() != Some(id) {
                    self.reject_stale_menu();
                } else if key == "t" {
                    // trigger checks the exact snapshot it will open for editing.
                    self.trigger(Edit(id, true), w, cx);
                } else {
                    let Some(ListMenu::Tags { snapshot, .. }) = self.list_menu.take() else {
                        return;
                    };
                    if self.model.read(cx).db.tag_snapshot(id).ok().as_ref() != Some(&snapshot) {
                        self.reject_stale_menu();
                    } else if let Some(tag) = tag {
                        self.browse_tag(id, &tag, w, cx);
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn browse_tag(&mut self, id: i64, tag: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection.mode != Mode::Off || self.row_index(id).is_none() {
            return;
        }
        let criteria = Search {
            text: format!("#{tag}"),
            restored: self.criteria.restored.clone(),
            ..Search::default()
        };
        self.cancel_submit();
        self.stop_wheel();
        let anchor = self.navigation_anchor(id, cx);
        if self.criteria != criteria {
            self.remember_results(&anchor);
        }
        let view = HistoryView {
            criteria,
            anchor: Some(anchor.centered()),
            saved_results: std::mem::take(&mut self.saved_results),
            before_restore: self.before_restore.take(),
            missing: false,
        };
        self.restore_view(view, w, cx);
    }

    fn navigate(&mut self, action: Command, w: &mut Window, cx: &mut Context<Self>) {
        if action == ToggleRestored {
            let view = if self.criteria.restored.is_some() {
                let Some(origin) = self.before_restore.take() else {
                    return;
                };
                HistoryView {
                    criteria: origin.criteria,
                    // An empty or invalid selection must stay unselected even
                    // if other records appeared while reviewing the restore.
                    missing: origin.anchor.is_none(),
                    anchor: origin.anchor,
                    ..HistoryView::default()
                }
            } else if let Some(rows) = self.recent_restore.take() {
                HistoryView {
                    criteria: Search {
                        restored: Some(rows),
                        ..Search::default()
                    },
                    before_restore: Some(RestoreOrigin {
                        criteria: self.criteria.clone(),
                        anchor: self.pending_location.clone().or_else(|| {
                            self.active_clip().map(|id| self.navigation_anchor(id, cx))
                        }),
                    }),
                    ..HistoryView::default()
                }
            } else {
                return;
            };
            self.restore_view(view, w, cx);
            return;
        }
        let (criteria, anchor) = match action {
            Locate(id)
                if self.criteria != Search::default()
                    && (self.row_index(id).is_some()
                        || self.saved_outside_filter() == Some(id)) =>
            {
                let anchor = self.navigation_anchor(id, cx);
                self.remember_results(&anchor);
                (Search::default(), anchor.centered())
            }
            ReturnResults => {
                let Some(saved) = self.saved_results.pop() else {
                    return;
                };
                saved
            }
            _ => return,
        };
        let view = HistoryView {
            criteria,
            anchor: Some(anchor),
            saved_results: std::mem::take(&mut self.saved_results),
            before_restore: self.before_restore.take(),
            missing: false,
        };
        self.restore_view(view, w, cx);
    }

    fn restore_view(&mut self, view: HistoryView, w: &mut Window, cx: &mut Context<Self>) {
        self.seek.clear();
        self.preview = None;
        self.list_menu = None;
        self.reset_position(view.anchor);
        self.focus.focus(w);
        self.search = Self::search_field(view.criteria.text, w, cx);
        self.starred = view.criteria.favorites;
        self.filter = view.criteria.filter;
        self.saved_results = view.saved_results;
        self.recent_restore = None;
        self.before_restore = view.before_restore;
        self.criteria.restored = view.criteria.restored;
        self.location_missing = view.missing;
        self.message = if view.missing {
            "请重新选择记录".into()
        } else {
            String::new()
        };
        // Explicit navigation can receive input while its anchor is resolving.
        // Background refreshes and post-edit reloads must not queue actions.
        self.start_search(w, cx, self.pending_location.is_some());
    }

    fn refresh(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.start_search(w, cx, false);
    }

    fn start_search(&mut self, w: &Window, cx: &mut Context<Self>, interactive: bool) {
        if self.pending_location.is_none() && !self.location_missing {
            self.saved_anchor = None;
        }
        if self.hidden {
            self.defer_refresh();
            return;
        }
        if self.editing.is_none() {
            self.recoverable =
                [false, true].map(|slot| self.model.read(cx).db.has_draft(slot).unwrap_or(false));
        }
        let criteria = Search {
            text: self.search.read(cx).value().trim().to_string(),
            favorites: self.starred,
            filter: self.filter,
            restored: self.criteria.restored.clone(),
        };
        let changed = self.criteria != criteria;
        if changed {
            self.cancel_submit();
            self.seek.clear();
            self.selection.reset();
            self.ids.clear();
            self.times.clear();
            self.cards.clear();
            self.preview = None;
            self.criteria = criteria.clone();
        }
        // Only the latest request owns a strong reference. Superseded SQLite
        // scans stop at their next progress callback and never replace the list.
        let current = Arc::new(());
        let alive = Arc::downgrade(&current);
        let waking = std::mem::take(&mut self.refresh_on_show);
        let from_selection = waking || (interactive && self.pending_location.is_some());
        self.searching = Some(SearchTask {
            _alive: current,
            accept_list_keys: from_selection || (interactive && changed),
            from_selection,
            moves: Vec::new(),
            view: None,
            submit: None,
        });
        // An applied tag filter is already complete, unlike a phrase mid-typing.
        let history = self.history;
        let debounce = changed && !criteria.text.is_empty() && self.picker.is_none();
        let path = self.model.read(cx).db_path.clone();
        cx.spawn_in(w, async move |weak, cx| {
            if debounce {
                Timer::after(Duration::from_millis(55)).await;
            }
            if alive.strong_count() == 0 {
                return;
            }
            let cancel = alive.clone();
            let result = cx
                .background_spawn(async move {
                    let mut times = Vec::new();
                    criteria
                        .run_timed(&path, cancel, history, Some(&mut times))
                        .map(|result| (result, times))
                })
                .await;
            let _ = weak.update_in(cx, |p, w, cx| {
                if alive.strong_count() == 0 {
                    return;
                }
                let Some(task) = p.searching.take() else {
                    return;
                };
                // Enter in a refocused search field targets the visible selection.
                // A background refresh may move it, even from the very first slot.
                let submitted_selection = task.submit.is_some() && !p.ids.is_empty();
                p.cards.clear();
                if let Some((id, _, _)) = &p.preview {
                    p.preview_favorite = p.model.read(cx).db.is_favorite(*id).ok();
                }
                match result {
                    Ok(((ids, matcher, origins), times)) => {
                        p.matcher = matcher;
                        let previous_head = p.deferred_first.take();
                        let focus_id = p
                            .pending_location
                            .as_ref()
                            .map(|a| a.id)
                            .or_else(|| p.ids.get(p.selected).copied())
                            .or_else(|| previous_head.as_ref().map(|a| a.id));
                        // The dock scans only numeric keys. Recheck the handful
                        // of displayed cards, including a suspended preview.
                        let db = &p.model.read(cx).db;
                        let mut replaced = false;
                        p.visible_origins.retain(|&id, origin| {
                            let same = if p.history {
                                origins.get(id) == Some(origin.as_str())
                            } else {
                                db.same_clip(id, origin).unwrap_or(false)
                            };
                            if !same {
                                p.images.invalidate(id, w);
                                replaced |= Some(id) == focus_id;
                            }
                            same
                        });
                        if let Some(anchor) = p.pending_location.take() {
                            let Anchor { id, fraction, .. } = anchor;
                            if !anchor.matches(db) {
                                p.saved_anchor = None;
                                p.location_missing = true;
                                p.preview = None;
                                p.message = "原记录已删除或替换，请重新选择".into();
                            } else if let Some(index) = ids.iter().position(|&v| v == id) {
                                p.saved_anchor = None;
                                if p.recent_restore
                                    .as_deref()
                                    .is_some_and(|rows| rows.len() == 1)
                                {
                                    p.recent_restore = None;
                                }
                                p.selected = index;
                                let center = p.card_center(index) - p.span * fraction;
                                p.target =
                                    center.clamp(0., (ids.len() as f64 * p.step - p.span).max(0.));
                                p.offset = p.target;
                                p.last_frame = None;
                            } else {
                                p.location_missing = true;
                                p.preview = None;
                                p.message = "原记录已删除或不再匹配".into();
                            }
                        } else if let Some(id) = p
                            .ids
                            .get(p.selected)
                            .copied()
                            .or_else(|| previous_head.map(|anchor| anchor.id))
                        {
                            let old = p.selected;
                            let follow_head = old == 0
                                && !submitted_selection
                                && p.selection.mode == Mode::Off
                                && p.saved_results.is_empty()
                                && !matches!(
                                    p.list_menu,
                                    Some(ListMenu::Tags { .. } | ListMenu::Calendar(..))
                                )
                                && p.preview.is_none()
                                && p.editing.is_none();
                            let located = ids.iter().position(|&i| i == id).filter(|_| !replaced);
                            if located.is_none() && p.preview.is_some() {
                                p.preview = None;
                                p.location_missing = true;
                                p.message = "预览记录已删除或不再匹配，请重新选择".into();
                            } else if located.is_none() && !p.location_missing {
                                p.location_missing = true;
                                p.message = "原记录已删除或不再匹配，请重新选择".into();
                            }
                            p.selected = if follow_head {
                                0
                            } else {
                                located.unwrap_or_else(|| old.min(ids.len().saturating_sub(1)))
                            };
                            let shift = (p.selected as f64 - old as f64) * p.step;
                            p.offset = (p.offset + shift).max(0.);
                            p.target = (p.target + shift).max(0.);
                        }
                        if p.selection.mode == Mode::Picking && ids != p.ids {
                            p.selection.finish_range();
                        }
                        if !matches!(p.selection.mode, Mode::Saving | Mode::Off)
                            && p.selection.ids.iter().any(|&id| {
                                origins.get(id).is_some() && p.origins.get(id) != origins.get(id)
                            })
                        {
                            p.selection.reset();
                            p.selection.mode = Mode::Picking;
                            p.message = "选中记录已替换，请重新选择".into();
                        }
                        p.selection.reconcile(&ids);
                        p.origins = Arc::new(origins);
                        p.ids = ids;
                        p.times = times;
                    }
                    Err(e) => {
                        p.selection.reset();
                        p.ids.clear();
                        p.times.clear();
                        p.selected = 0;
                        if p.preview.take().is_some() {
                            p.location_missing = true;
                        }
                        p.message = format!("读取历史失败 · {e}");
                    }
                }
                if p.seek.number.is_some() {
                    // The Enter that confirms a jump cannot also submit a copy.
                    p.finish_number();
                } else if w.is_window_active()
                    && !p.settings
                    && p.editing.is_none()
                    && p.picker.is_none()
                    && p.review.is_none()
                    && p.preview.is_none()
                    && p.selection.mode == Mode::Off
                    && p.pending_location.is_none()
                    && !p.location_missing
                {
                    let mut index = if task.from_selection || submitted_selection {
                        p.selected
                    } else {
                        0
                    };
                    if !p.ids.is_empty() && !task.moves.is_empty() && p.focus.is_focused(w) {
                        let last = p.ids.len() - 1;
                        for step in task.moves {
                            match step {
                                PendingStep::All => p.selection.toggle_all(&p.ids),
                                PendingStep::Move(movement) => {
                                    p.selection.finish_range();
                                    index = movement.apply(index, last);
                                }
                                PendingStep::Extend(movement) => {
                                    let next = movement.apply(index, last);
                                    p.selection.extend(&p.ids, index, next);
                                    index = next;
                                }
                                PendingStep::Toggle(shift) => {
                                    p.selection.finish_range();
                                    p.selection.toggle(&p.ids, p.ids[index], shift);
                                }
                            }
                        }
                        p.selected = index;
                        p.realign = true;
                    }
                    let id = p.ids.get(index).copied();
                    if let Some(view) = task.view {
                        if p.focus.is_focused(w)
                            && let Some(action) = view.command(id)
                        {
                            p.trigger(action, w, cx);
                        }
                    } else if p.selection.mode == Mode::Off
                        && let Some(id) = id
                        && let Some((pressed, focus, copy)) = task.submit
                        && focus.is_focused(w)
                    {
                        if pressed.elapsed() >= Duration::from_millis(500) {
                            p.message = "刷新完成，请重新复制".into();
                        } else {
                            match copy {
                                ListCopy::Activate => p.trigger(Copy(id), w, cx),
                                ListCopy::KeepOpen => p.trigger(CopyOnly(id), w, cx),
                                ListCopy::Visible(slot) => {
                                    // The new selection hasn't been laid out yet. Resolve
                                    // Alt numbers using the same offset as the next frame.
                                    let offset = if p.realign {
                                        p.aligned_offset(p.step)
                                    } else {
                                        p.offset
                                    };
                                    if let Some(i) = p.shortcuts_at(offset).nth(slot) {
                                        p.trigger(Copy(p.ids[i]), w, cx);
                                    }
                                }
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn act(&mut self, a: Command, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.message.clear();
        let result = self.execute(a, w, cx);
        cx.notify();
        match result {
            Ok(()) => true,
            Err(e) => {
                self.message = e.to_string();
                false
            }
        }
    }
    fn stop_wheel(&mut self) {
        if self.following_wheel {
            self.target = self.offset;
            self.following_wheel = false;
            self.last_frame = None;
        }
    }

    fn jump(&mut self, index: usize) {
        self.stop_wheel();
        self.location_missing = false;
        self.selected = index.min(self.ids.len().saturating_sub(1));
        let left = self.selected as f64 * self.step;
        self.target = self
            .target
            .clamp((left + self.step - self.span).max(0.).min(left), left)
            .min(self.extent);
        if (self.target - self.offset).abs() > self.span * 2. {
            self.offset = self.target;
            self.last_frame = None;
        }
    }

    fn finish_copy(
        &mut self,
        content: Content,
        dismiss: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let action = self.model.update(cx, |m, cx| -> anyhow::Result<_> {
            #[cfg(target_os = "linux")]
            if dismiss
                && self.desktop.as_ref().is_some_and(|d| d.armed())
                && m.db.setting("paste").as_deref() == Some("on")
            {
                let selection = m.output.write_x11(&content)?;
                m.remember_copy(&content);
                return Ok(Dismissal::X11Paste(selection));
            }
            match &content {
                Content::Png(image) => m.output.write(image.bytes(), cx)?,
                Content::Text(body) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(body.clone()))
                }
            }
            m.remember_copy(&content);
            Ok(Dismissal::Copied(content))
        })?;
        self.message = "已复制".into();
        if dismiss {
            self.preview = None;
            self.dismiss(w, action, cx);
        }
        Ok(())
    }

    fn execute(
        &mut self,
        a: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        use Command::*;
        let model = self.model.clone();
        // The history window can change the wake/paste policy while the
        // hidden dock still owns a delayed paste. Revoke it before writing.
        if self.history
            && matches!(a, Settings | Set(..) | CopyMcp(_) | CopyBuild)
            && let Some(dock) = model.read(cx).windows[0]
                .as_ref()
                .and_then(|(_, weak)| weak.upgrade())
        {
            dock.update(cx, |panel, _| panel.disarm_paste());
        }
        let db = &model.read(cx).db;
        match a {
            Copy(id) | CopyOnly(id) => {
                // Keep the current frame, including its Alt numbering, after a copy.
                self.stop_wheel();
                // A preview owns the displayed version even when the stored
                // bytes or the record type changes in another window.
                let content = match &self.preview {
                    Some((shown, reader, PreviewMode::Text | PreviewMode::Caption))
                        if *shown == id =>
                    {
                        Content::Text(reader.full_text().to_owned())
                    }
                    Some((shown, _, PreviewMode::Image)) if *shown == id => {
                        let photo = self
                            .images
                            .full(id)
                            .ok_or_else(|| anyhow::anyhow!("图片加载中，请稍后再复制"))?
                            .as_ref()
                            .map_err(|reason| anyhow::anyhow!("未复制 · {reason}"))?;
                        Content::Png(photo.original.clone())
                    }
                    _ => {
                        let (body, image, origin) = db.card_content(id, self.card_origin(id))?;
                        // A queued Enter can hide the dock before its first frame.
                        // Keep the identity returned with the copy for the next wake.
                        self.visible_origins
                            .entry(id)
                            .or_insert_with(|| origin.clone());
                        if image {
                            self.copy_list_image(id, origin, matches!(a, Copy(_)), w, cx);
                            return Ok(());
                        }
                        Content::Text(body)
                    }
                };
                return self.finish_copy(content, matches!(a, Copy(_)), w, cx);
            }
            Favorite(id, on) => {
                db.set_card_favorite(id, on, self.card_origin(id))?;
                if self.preview.as_ref().is_some_and(|v| v.0 == id) {
                    self.preview_favorite = Some(on);
                }
                if let Some(card) = self.cards.get_mut(&id) {
                    card.favorite = on;
                }
                self.message = if on { "已收藏" } else { "已取消收藏" }.into();
                // A second keystroke can precede the asynchronous search refresh.
                // Remove the row now, keeping the adjacent card under the cursor.
                if self.starred
                    && !on
                    && let Some(index) = self.ids.iter().position(|&v| v == id)
                {
                    self.ids.remove(index);
                    self.times.remove(index);
                    if self.preview.as_ref().is_some_and(|v| v.0 == id) {
                        self.preview = None;
                    }
                    if index < self.selected {
                        self.selected -= 1;
                        self.offset = (self.offset - self.step).max(0.);
                        self.target = (self.target - self.step).max(0.);
                    }
                    self.selected = self.selected.min(self.ids.len().saturating_sub(1));
                }
            }
            Share(id, on) => {
                // Only a rendered history card can start or revoke a grant.
                let origin = self
                    .visible_origins
                    .get(&id)
                    .ok_or_else(|| anyhow::anyhow!("记录已刷新，请重新选择"))?;
                if on {
                    self.review = Some(db.review_card(id, Some(origin))?);
                    return Ok(());
                }
                db.revoke_card(id, Some(origin))?;
                self.message = "已撤销共享".into();
            }
            Grant(term) => {
                let Some(review) = &self.review else {
                    return Ok(());
                };
                db.grant(review, term)?;
                self.review = None;
                self.message = match term {
                    Term::QuarterHour => "已共享 15 分钟",
                    Term::Hour => "已共享 1 小时",
                    Term::UntilRevoked => "已共享至手动撤销",
                }
                .into();
            }
            Protect => {
                let Some(editor) = &mut self.editing else {
                    return Ok(());
                };
                if editor.protected {
                    db.forget_draft(&editor.original)?;
                    editor.protected = false;
                    editor.pending = None;
                    editor.status.clear();
                    self.message = "已停止暂存并清除本份恢复副本".into();
                } else if editor.prompt == Some(Prompt::Protect) {
                    editor.prompt = None;
                    editor.protected = true;
                    editor.checkpoint(db, self.history, cx);
                } else {
                    anyhow::ensure!(
                        !db.has_draft(self.history)?,
                        "本窗口已有草稿，请先处理「恢复草稿」"
                    );
                    editor.prompt = Some(Prompt::Protect);
                }
                return Ok(());
            }
            Discard => {
                if let Some(e) = &self.editing
                    && e.prompt == Some(Prompt::Discard)
                {
                    db.forget_draft(&e.original)?;
                    self.editing = None;
                    model.update(cx, |_, cx| cx.notify());
                }
                return Ok(());
            }
            Remove => {
                self.disarm_paste();
                let Some(editor) = &mut self.editing else {
                    return Ok(());
                };
                let Some(Prompt::Delete(review)) = editor.prompt.take() else {
                    editor.prompt = Some(Prompt::Delete(db.review_deletion(&editor.original)?));
                    return Ok(());
                };
                db.confirm_deletion(&editor.original, review)?;
                self.finish_editor_delete();
                self.message = "已删除".into();
            }
            Save(new) => {
                let Some(editor) = &mut self.editing else {
                    return Ok(());
                };
                editor.prompt = None;
                let body = editor.body.read(cx).value();
                let tags = editor.tags.read(cx).value();
                if new && editor.original.image {
                    let id = editor.original.id();
                    let path = model.read(cx).db_path.clone();
                    editor.saving_image = Some(cx.spawn(async move |weak, cx| {
                        let result = cx
                            .background_spawn(async move {
                                let bytes = History::reader(&path)?.png(id)?;
                                zhifan::CheckedPng::new(bytes)
                            })
                            .await;
                        let _ = weak.update(cx, |p, cx| {
                            let Some(editor) = &mut p.editing else {
                                return;
                            };
                            editor.saving_image = None;
                            let saved = result.and_then(|image| {
                                p.model.read(cx).db.copy_checked_edit(
                                    &editor.original,
                                    &body,
                                    &tags,
                                    Some(&image),
                                )
                            });
                            match saved {
                                Ok(copy) => {
                                    p.editing = None;
                                    p.follow_save(copy, cx);
                                    p.message = "已另存为新记录".into();
                                    p.model.update(cx, |_, cx| cx.notify());
                                }
                                Err(err) => p.message = format!("未另存 · {err}"),
                            }
                            cx.notify();
                        });
                    }));
                    return Ok(());
                }
                let (id, message) = if new {
                    (
                        db.copy_edit(&editor.original, &body, &tags)?,
                        "已另存为新记录",
                    )
                } else {
                    let message = match db.commit_edit(&editor.original, &body, &tags)? {
                        zhifan::edit::EditOutcome::Saved => "已保存",
                        zhifan::edit::EditOutcome::MergedTags => "已保存并合并新增标签",
                    };
                    (editor.original.id(), message)
                };
                self.editing = None;
                self.follow_save(id, cx);
                self.message = message.into();
            }
            Cleanup(value) => {
                self.pending = Some(db.preview_cleanup(value)?);
                return Ok(());
            }
            CancelCleanup => {
                self.pending = None;
                return Ok(());
            }
            ConfirmCleanup => {
                if let Some(plan) = self.pending.take() {
                    let action = plan.action();
                    let count = db.confirm_cleanup(plan)?;
                    self.message = if action == "revoke" {
                        format!("已撤销 {count} 条共享")
                    } else {
                        format!("已清理 {count} 条记录")
                    };
                }
            }
            Section(tab) => {
                self.section = tab;
                return Ok(());
            }
            SelfTest => {
                self.model.update(cx, self_test::start);
                return Ok(());
            }
            CopyBuild => {
                self.finish_copy(Content::Text(build_info()), false, w, cx)?;
                self.message = settings::BUILD_COPIED.into();
                return Ok(());
            }
            CopyMcp(format) => {
                self.finish_copy(Content::Text(format.client_config()?), false, w, cx)?;
                self.message = settings::MCP_COPIED.into();
                return Ok(());
            }
            Mcp(on) => db.set("mcp", if on { "on" } else { "off" })?,
            #[cfg(target_os = "linux")]
            Set("x11_shortcut", value) => {
                let change = |panel: &mut Panel, cx: &mut Context<Panel>| -> anyhow::Result<()> {
                    let desktop = panel
                        .desktop
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("快捷面板不可用"))?;
                    desktop.set_shortcut(value, &panel.model.read(cx).db)?;
                    cx.notify();
                    Ok(())
                };
                if self.history {
                    let panel = model.read(cx).windows[0]
                        .as_ref()
                        .and_then(|(_, weak)| weak.upgrade())
                        .ok_or_else(|| anyhow::anyhow!("请先打开快捷面板"))?;
                    panel.update(cx, change)?;
                } else {
                    change(self, cx)?;
                }
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Set("native_shortcut", value) => {
                let binding = zhifan_native::Binding::load(Some(value));
                model.update(cx, |m, _| {
                    let registration = m
                        .shortcut
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("系统快捷键服务不可用"))?;
                    registration
                        .change(binding, || {
                            m.db.set("native_shortcut", binding.value())
                                .map_err(|e| e.to_string())
                        })
                        .map_err(anyhow::Error::msg)
                })?;
                self.disarm_paste();
            }
            Set(key, value) => {
                db.set(key, value)?;
                if key == "theme" {
                    Theme::change(model.read(cx).mode(), None, cx);
                    cx.refresh_windows()
                }
            }
            SaveClipboard => {
                let content =
                    read(cx).ok_or_else(|| anyhow::anyhow!("请先复制文本或完整的静态 PNG"))?;
                let id = content.save(db)?;
                self.follow_save(id, cx);
                self.message = "已存到本地".into();
                model.update(cx, |m, _| m.remember_copy(&content));
            }
            Record(action) => model.update(cx, |m, cx| m.set_recording(action, cx)),
            SwitchWindow | Settings => {
                self.disarm_paste();
                if a == SwitchWindow {
                    self.stop_wheel();
                    let view = HistoryView {
                        criteria: self.criteria.clone(),
                        anchor: if self.location_missing {
                            None
                        } else {
                            self.pending_location.clone().or_else(|| {
                                self.ids
                                    .get(self.selected)
                                    .map(|&id| self.navigation_anchor(id, cx).centered())
                            })
                        },
                        saved_results: self.saved_results.clone(),
                        before_restore: self.before_restore.clone(),
                        missing: self.location_missing,
                    };
                    let destination = if self.history {
                        Launch::Panel
                    } else {
                        Launch::History
                    };
                    open(model, destination, Some(view), cx)?;
                    return Ok(());
                }
                self.navigation = settings::Navigation::default();
                self.settings = true
            }
            ChooseType => {
                self.stop_wheel();
                self.list_menu = TYPES
                    .iter()
                    .position(|(_, kind)| *kind == self.filter)
                    .map(ListMenu::Types);
                return Ok(());
            }
            CardTags(id) => {
                self.stop_wheel();
                let snapshot = db.card_tags(id, self.card_origin(id))?;
                let (labels, hits) = self.matcher.card_tags(&snapshot.tags);
                let names = labels
                    .split_whitespace()
                    .filter_map(|label| label.strip_prefix('#'))
                    .map(str::to_owned)
                    .collect();
                self.list_menu = Some(ListMenu::Tags {
                    snapshot,
                    names,
                    matches: hits.len(),
                    index: 0,
                });
                return Ok(());
            }
            ClearTagFilter => {
                let (_, phrase) = self.criteria.tag_prefix();
                let query = zhifan::tags::query(&[], phrase)?;
                self.search = Self::search_field(query, w, cx);
                self.search_changed(w, cx);
                return Ok(());
            }
            Filter(filter) => {
                if filter != self.filter {
                    self.filter = filter;
                    self.search_changed(w, cx);
                }
                return Ok(());
            }
            Read(action) => {
                if let Some((_, reader, PreviewMode::Text | PreviewMode::Caption)) =
                    &mut self.preview
                {
                    if action == reader::Action::Copy {
                        let selected = reader.selected();
                        if selected.is_empty() {
                            self.message = "请先选择文字".into();
                        } else {
                            let text = selected.to_owned();
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            model.update(cx, |m, _| m.remember_copy(&Content::Text(text)));
                            self.message = "已复制选区".into();
                        }
                    } else {
                        reader.act(action);
                    }
                }
                return Ok(());
            }
            ToggleCaption => {
                if let Some((_, _, mode)) = &mut self.preview {
                    *mode = match *mode {
                        PreviewMode::Image => PreviewMode::Caption,
                        PreviewMode::Caption => PreviewMode::Image,
                        PreviewMode::Text => return Ok(()),
                    };
                }
                return Ok(());
            }
            RetryImage(id) => {
                if matches!(self.preview, Some((shown, _, PreviewMode::Image)) if shown == id)
                    && matches!(self.images.full(id), Some(Err(_)))
                {
                    // Drop the cached failure and thumbnail. The next render
                    // requests a fresh read without replaying a prior copy.
                    self.images.invalidate(id, w);
                }
                return Ok(());
            }
            Zoom(action) => {
                self.images.viewer.change(action);
                return Ok(());
            }
            Preview(id) => {
                // A mouse click can open a different row from the keyboard selection.
                let index = self
                    .row_index(id)
                    .ok_or_else(|| anyhow::anyhow!("记录已不在当前列表"))?;
                let (body, image, origin) = db.card_content(id, self.card_origin(id))?;
                self.visible_origins.insert(id, origin);
                let reader = reader::Reader::new(body, &self.matcher);
                self.jump(index);
                self.offset = self.target;
                self.last_frame = None;
                self.images.close_preview(w);
                self.images.viewer = viewer::Viewer::default();
                self.preview_favorite = db.is_favorite(id).ok();
                self.preview = Some((
                    id,
                    reader,
                    if image {
                        PreviewMode::Image
                    } else {
                        PreviewMode::Text
                    },
                ));
                self.message.clear();
                return Ok(());
            }
            Back => {
                if let Some(editor) = &mut self.editing {
                    if editor.prompt.take().is_some() {
                        return Ok(());
                    }
                    if editor.dirty(cx) {
                        editor.prompt = Some(Prompt::Discard);
                        return Ok(());
                    }
                    db.forget_draft(&editor.original)?;
                }
                if self.pending.take().is_some() {
                    return Ok(());
                }
                self.review = None;
                self.preview = None;
                self.settings = false;
                self.editing = None
            }
            Starred | Home => {
                self.starred = matches!(a, Starred);
                self.search_changed(w, cx);
                return Ok(());
            }
            Jump(index) => {
                self.selection.finish_range();
                self.jump(index);
                return Ok(());
            }
            Locate(_) | ReturnResults | ToggleRestored | Pick(_) | Manage(_) | Edit(..)
            | Recover | Close | Quit | Archive(_) | Repair(_) | ResolveRepair(_) => {
                unreachable!()
            }
        }
        model.update(cx, |_, cx| cx.notify());
        Ok(())
    }
    fn choose_archive(&mut self, action: ArchiveAction, cx: &mut Context<Self>) {
        if self.archiving {
            return;
        }
        let saving = matches!(action, ArchiveAction::Export | ArchiveAction::Recoverable);
        let input = (!saving).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(
                    if action == ArchiveAction::Verify {
                        "校验 JSON 备份"
                    } else {
                        "导入 JSON 备份"
                    }
                    .into(),
                ),
            })
        });
        let output = saving.then(|| {
            let home = directories::BaseDirs::new()
                .map(|d| d.home_dir().to_owned())
                .unwrap_or_default();
            let filename = if action == ArchiveAction::Recoverable {
                "zhifan-recoverable.json"
            } else {
                "zhifan-history.json"
            };
            cx.prompt_for_new_path(&home, Some(filename))
        });
        self.archiving = true;
        self.message = "请选择文件".into();
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let result: anyhow::Result<String> = async {
                let selected = match (input, output) {
                    (Some(rx), _) => rx.await??.and_then(|paths| paths.into_iter().next()),
                    (_, Some(rx)) => rx.await??,
                    _ => None,
                };
                let Some(path) = selected else {
                    return Ok("已取消".into());
                };
                weak.update(cx, |p, cx| {
                    p.message = "正在处理备份…".into();
                    cx.notify()
                })?;
                cx.background_spawn(async move { archive(action, &path) })
                    .await
            }
            .await;
            let _ = weak.update(cx, |p, cx| {
                p.archiving = false;
                p.message = result.unwrap_or_else(|e| format!("备份操作失败 · {e}"));
                if action == ArchiveAction::Import {
                    p.model.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn schedule_checkpoint(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editing else {
            return;
        };
        if editor.saving_image.take().is_some() {
            self.message = "内容已变化，请重新另存".into();
            cx.notify();
        }
        if matches!(editor.prompt, Some(Prompt::Delete(_))) {
            editor.prompt = None;
            cx.notify();
        }
        if !editor.protected {
            return;
        }
        editor.status = "等待暂存…".into();
        editor.pending = Some(cx.spawn(async move |weak, cx| {
            Timer::after(Duration::from_millis(450)).await;
            let _ = weak.update(cx, |p, cx| {
                if let Some(e) = &mut p.editing
                    && e.protected
                {
                    e.checkpoint(&p.model.read(cx).db, p.history, cx);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
    fn trigger(&mut self, a: Command, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editing {
            if a == Save(true) && editor.saving_image.is_some() {
                return;
            }
            editor.saving_image = None;
        }
        self.seek.clear();
        let menu = self.list_menu.take();
        // Resolve rapid navigation against the source window's page size and result IDs
        // before transferring the selection. Never forward a pending copy.
        if a == SwitchWindow
            && self.focus.is_focused(w)
            && let Some(task) = &mut self.searching
            && !task.moves.is_empty()
        {
            task.submit = None;
            task.view = Some(PendingView::OtherWindow);
            self.disarm_paste();
            return;
        }
        self.cancel_submit();
        if self.selection.mode == Mode::Saving {
            return;
        }
        if a != ToggleRestored {
            self.recent_restore = None;
        }
        if self.settings {
            self.navigation.reset(a);
        }
        if let ResolveRepair(confirm) = a {
            self.resolve_repair(confirm, w, cx);
            return;
        }
        if let Repair(id) = a {
            self.disarm_paste();
            self.choose_image_backup(id, cx);
            return;
        }
        if let Pick(action) = a {
            self.pick(action, w, cx);
            return;
        }
        if let Manage(action) = a {
            self.manage(action, w, cx);
            return;
        }
        if self.selection.mode != Mode::Off {
            match a {
                Copy(id) => {
                    self.manage(Bulk::Toggle(id, false), w, cx);
                    return;
                }
                Jump(_) => (),
                _ => self.selection.reset(),
            }
        }
        if matches!(a, Locate(_) | ReturnResults | ToggleRestored) {
            self.navigate(a, w, cx);
        } else if let Command::Archive(action) = a {
            self.choose_archive(action, cx)
        } else if matches!(a, Edit(..) | Recover) {
            let db = &self.model.read(cx).db;
            let result = if let Edit(id, _) = a {
                db.card_edit(id, self.card_origin(id)).map(|old| {
                    let body = old.body.clone();
                    let tags = old.tags.clone();
                    (old, body, tags)
                })
            } else {
                db.load_draft(self.history)
            };
            if let Some(ListMenu::Tags { snapshot, .. }) = menu
                && !result
                    .as_ref()
                    .is_ok_and(|(original, _, _)| snapshot.matches(original))
            {
                self.reject_stale_menu();
                cx.notify();
                return;
            }
            let (original, text, labels) = match result {
                Ok(v) => v,
                Err(e) => {
                    self.message = e.to_string();
                    cx.notify();
                    return;
                }
            };
            if let Some(index) = self.row_index(original.id()) {
                self.jump(index);
            }
            let protected = matches!(a, Recover);
            // Separate entities keep undo/redo local to this draft.
            let body = cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .rows(4)
                    .default_value(text)
            });
            let tags = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder("添加标签，用空格分隔")
                    .default_value(labels.clone())
            });
            if matches!(a, Edit(_, true)) {
                tags.update(cx, |s, cx| {
                    s.set_value(labels, w, cx);
                    s.focus(w, cx)
                });
            } else {
                body.update(cx, |s, cx| s.focus(w, cx));
            }
            self.preview = None;
            let changes = [&body, &tags].map(|input| {
                cx.subscribe(input, |p, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        p.schedule_checkpoint(cx)
                    }
                })
            });
            self.editing = Some(Editor {
                protected,
                pending: None,
                saving_image: None,
                _changes: changes,
                status: if protected {
                    "已恢复草稿 · 后续修改将在本机明文暂存 24 小时".into()
                } else {
                    String::new()
                },
                original,
                body,
                tags,
                prompt: None,
            });
            self.message.clear();
            cx.notify()
        } else if matches!(a, Command::Quit) {
            self.request_quit(cx)
        } else if matches!(a, Command::Close) {
            if self.tray_ready {
                self.dismiss(w, Dismissal::Cancel, cx)
            } else {
                w.remove_window()
            }
        } else {
            self.focus.focus(w);
            if let Copy(id) | CopyOnly(id) = a
                && matches!(self.preview, Some((shown, _, PreviewMode::Image)) if shown == id)
                && self.images.full(id).is_none()
            {
                self.images.pending_copy = Some((a, std::time::Instant::now()));
                cx.notify();
                return;
            }
            if !self.act(a, w, cx) {
                return;
            }
            if matches!(a, Back | Protect)
                && let Some(editor) = &self.editing
                && editor.prompt.is_none()
            {
                editor.body.update(cx, |s, cx| s.focus(w, cx));
            }
        }
    }
}

use Command::*;

fn danger_color(theme: usize) -> u32 {
    if theme == 0 { 0xb92740 } else { 0xffaabb }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.hidden || self.preview.is_none() {
            self.images.clear_repair(w);
        }
        if self.hidden {
            return div();
        }
        let date = self.timeline_label(cx);
        let m = self.model.read(cx);
        let theme = m.theme();
        let (back, surface, edge, glow) = [
            (
                (0xddeefaf4, 0xfafcfff7),
                (0xffffffff, 0xfdfdffff),
                0xcddbe8ff,
                0x218cff35,
            ),
            (
                (0x24295ddf, 0x4c307ade),
                (0x718fd844, 0x111938a0),
                0xdedbff55,
                0xbc76ffaf,
            ),
            (
                (0x10181df9, 0x060a0dfb),
                (0x1c2428ff, 0x101517ff),
                0x8394a23b,
                0x38edab42,
            ),
        ][theme];
        let gradient = |(a, b)| {
            linear_gradient(
                145.,
                linear_color_stop(rgba(a), 0.),
                linear_color_stop(rgba(b), 1.),
            )
        };
        let (_, card, ink, muted, accent) = [
            (0xeaf3fd, 0xffffff, 0x18263a, 0x526783, 0x116cdd),
            (0x241e51, 0x53478a, 0xffffff, 0xc9c6f0, 0xe3aeff),
            (0x0c1014, 0x191f24, 0xf4f8fc, 0xacc0ce, 0x4bf7be),
        ][theme];
        let btn = |label: &str, a: Command| {
            div()
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .text_size(px(13.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x77889935)).text_color(rgb(accent)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        w.prevent_default();
                        p.trigger(a, w, cx);
                    }),
                )
                .when(!label.is_empty(), |s| s.child(label.to_owned()))
        };
        let line = || div().flex().items_center().gap_1();
        let root = div()
            .size_full()
            .bg(gradient(back))
            .border_1()
            .border_color(rgba(edge))
            .rounded_xl()
            .text_color(rgb(ink))
            .text_size(px(14.))
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                let key = e.keystroke.key.as_str();
                let mods = &e.keystroke.modifiers;
                let type_index = key.parse::<usize>().ok().filter(|i| *i < TYPES.len());
                if let Some(ListMenu::Calendar(day, _)) = p.list_menu {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.calendar_key(day, key, e.is_held, cx);
                    return;
                }
                if let Some(ListMenu::Tags { .. }) = p.list_menu {
                    w.prevent_default();
                    cx.stop_propagation();
                    if !mods.alt
                        && !mods.control
                        && !mods.platform
                        && !mods.shift
                        && (!e.is_held
                            || (!matches!(key, "enter" | "space") && !TAG_KEYS.contains(&key)))
                    {
                        p.tag_menu_key(key, w, cx);
                    }
                    return;
                }
                if let Some(ListMenu::Types(index)) = p.list_menu {
                    w.prevent_default();
                    cx.stop_propagation();
                    match key {
                        "escape" => p.list_menu = None,
                        "left" | "up" => {
                            p.list_menu = Some(ListMenu::Types(index.saturating_sub(1)))
                        }
                        "right" | "down" => {
                            p.list_menu = Some(ListMenu::Types((index + 1).min(TYPES.len() - 1)))
                        }
                        "enter" | "space" if !e.is_held => p.trigger(Filter(TYPES[index].1), w, cx),
                        _ if !mods.alt && !mods.shift && !e.is_held => {
                            if let Some(i) = type_index {
                                p.trigger(Filter(TYPES[i].1), w, cx);
                            }
                        }
                        _ => (),
                    }
                    cx.notify();
                    return;
                }
                let movement = ListMove::from_key(key, p.page_size());
                let pending_view = PendingView::from_key(key);
                let copy = ListCopy::from_key(key, mods);
                let extend =
                    p.history && mods.shift && !mods.alt && !mods.control && !mods.platform;
                let select_all = p.history && key == "a" && (mods.control || mods.platform);
                let picking = p.searching.as_ref().is_some_and(SearchTask::picking);
                if (copy.is_some()
                    || select_all
                    || (key == "escape"
                        && p.searching
                            .as_ref()
                            .is_some_and(|task| matches!(task.view, Some(PendingView::CardTags))))
                    || (extend && movement.is_some())
                    || (picking && matches!(key, "escape" | "space" | "enter"))
                    || ((movement.is_some() || pending_view.is_some())
                        && *mods == Modifiers::default()))
                    && !p.location_missing
                    && !p.seek.dragging()
                    && p.seek.number.is_none()
                    && p.focus.is_focused(w)
                    && p.ids.is_empty()
                    && p.selection.mode == Mode::Off
                    && !p.settings
                    && p.editing.is_none()
                    && p.picker.is_none()
                    && p.review.is_none()
                    && p.preview.is_none()
                    && let Some(task) = &mut p.searching
                    && task.accept_list_keys
                    && (task.from_selection || p.pending_location.is_none())
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    // Don't let keys meant for a pending overlay accidentally
                    // navigate or copy a row in the underlying list.
                    if matches!(task.view, Some(PendingView::Merge | PendingView::CardTags)) {
                        if key == "escape" {
                            task.view = None;
                        }
                        return;
                    }
                    if select_all {
                        if !e.is_held {
                            task.submit = None;
                            task.view = None;
                            task.moves.push(PendingStep::All);
                        }
                    } else if let Some(movement) = movement {
                        task.submit = None;
                        task.view = None;
                        if extend {
                            task.moves.push(PendingStep::Extend(movement));
                        } else {
                            if !picking && matches!(movement, ListMove::First | ListMove::Last) {
                                task.moves.clear();
                            }
                            task.moves.push(PendingStep::Move(movement));
                        }
                    } else if picking {
                        // Never let a pending multi-selection fall through to
                        // the single-item clipboard or preview shortcuts.
                        task.submit = None;
                        if !e.is_held {
                            task.view = None;
                            match key {
                                "escape" => task.moves.clear(),
                                "space" | "enter"
                                    if !mods.control && !mods.platform && !mods.alt =>
                                {
                                    task.moves.push(PendingStep::Toggle(mods.shift));
                                }
                                "c" if !mods.shift => task.view = Some(PendingView::Merge),
                                _ => (),
                            }
                        }
                    } else if !e.is_held {
                        if let Some(copy) = copy {
                            task.submit(p.focus.clone(), copy);
                        } else {
                            task.submit = None;
                            task.view = pending_view;
                        }
                    }
                    return;
                }
                let switch_key = key == "h"
                    && mods.control
                    && !mods.alt
                    && !mods.shift
                    && p.selection.mode == Mode::Off;
                if key != "enter" && !switch_key {
                    p.cancel_submit();
                }
                if p.images.candidate.is_some() || p.images.checking.is_some() {
                    w.prevent_default();
                    cx.stop_propagation();
                    if key == "escape" {
                        p.resolve_repair(false, w, cx);
                    }
                    return;
                }
                if p.seek.dragging() || p.seek.number.is_some() || p.list_menu.is_some() {
                    w.prevent_default();
                    cx.stop_propagation();
                    if p.seek.number.is_some()
                        && key == "v"
                        && (mods.control || mods.platform)
                        && !mods.alt
                        && !mods.shift
                        && !e.is_held
                    {
                        p.paste_number(cx);
                    } else if !mods.control && !mods.alt && !mods.platform {
                        p.seek_key(key, cx);
                    }
                    return;
                }
                if key == "enter" && e.is_held && p.focus.is_focused(w) {
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if p.picker.is_some() {
                    if key == "escape" {
                        p.pick(picker::Action::Cancel, w, cx);
                    } else if key == "f2"
                        && p.history
                        && p.editing.is_none()
                        && p.selection.mode == Mode::Off
                        && !e.is_held
                    {
                        p.pick(picker::Action::Rename, w, cx);
                    }
                    return;
                }
                if key == "g"
                    && (mods.control || mods.platform)
                    && !mods.alt
                    && !mods.shift
                    && !p.settings
                    && p.review.is_none()
                    && p.preview.is_none()
                    && matches!(p.selection.mode, Mode::Off | Mode::Tags)
                    && p.editing.as_ref().is_none_or(|e| e.prompt.is_none())
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    p.pick(picker::Action::Open, w, cx);
                    return;
                }
                if p.editing.is_some() && key == "s" && (mods.control || mods.platform) && !mods.alt
                {
                    cx.stop_propagation();
                    p.trigger(Save(mods.shift), w, cx);
                    return;
                }
                if p.review.is_some() {
                    if key == "escape" {
                        p.trigger(Back, w, cx);
                    }
                    return;
                }
                if p.selection.mode == Mode::Saving {
                    return;
                }
                if key == "escape" && p.selection.mode != Mode::Off {
                    p.trigger(Manage(Bulk::Cancel), w, cx);
                    return;
                }
                if key == "escape" {
                    if p.settings || p.editing.is_some() || p.preview.is_some() {
                        p.trigger(Back, w, cx)
                    } else if !p.focus.is_focused(w) {
                        p.focus.focus(w)
                    } else if !p.saved_results.is_empty() {
                        p.trigger(ReturnResults, w, cx)
                    } else if p.criteria.restored.is_some() {
                        p.trigger(ToggleRestored, w, cx)
                    } else {
                        p.dismiss(w, Dismissal::Cancel, cx)
                    }
                    return;
                }
                if p.settings {
                    p.settings_key(e, w, cx);
                    return;
                }
                if !p.focus.is_focused(w) || p.editing.is_some() {
                    return;
                }
                if let Some(i) = type_index
                    && (mods.control || mods.platform)
                    && !mods.shift
                    && !mods.alt
                    && p.preview.is_none()
                    && p.selection.mode == Mode::Off
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    if !e.is_held {
                        p.trigger(Filter(TYPES[i].1), w, cx);
                    }
                    return;
                }
                if switch_key && !e.is_held {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.trigger(SwitchWindow, w, cx);
                    return;
                }
                if key == "f" && !mods.alt && p.selection.mode == Mode::Off {
                    if mods.control || mods.platform {
                        if mods.shift && p.preview.is_none() {
                            w.prevent_default();
                            cx.stop_propagation();
                            if !e.is_held {
                                p.trigger(if p.starred { Home } else { Starred }, w, cx);
                            }
                            return;
                        }
                    } else {
                        w.prevent_default();
                        cx.stop_propagation();
                        if !e.is_held
                            && let Some(id) = p.active_clip()
                        {
                            p.trigger(Favorite(id, !mods.shift), w, cx);
                        }
                        return;
                    }
                }
                // Copying for inspection must not dismiss the panel or synthesize
                // a paste. The text reader owns plain Ctrl+C for its selection.
                if matches!(copy, Some(ListCopy::KeepOpen))
                    && p.selection.mode == Mode::Off
                    && p.preview
                        .as_ref()
                        .is_none_or(|(_, _, mode)| *mode == PreviewMode::Image || mods.shift)
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    if !e.is_held
                        && let Some(id) = p.active_clip()
                    {
                        p.trigger(CopyOnly(id), w, cx);
                    }
                    return;
                }
                if key == "d"
                    && (mods.control || mods.platform)
                    && !mods.alt
                    && !e.is_held
                    && p.preview.is_none()
                    && p.selection.mode == Mode::Off
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    let today = chrono::Local::now().date_naive();
                    let day = if mods.shift {
                        today.pred_opt().unwrap_or(today)
                    } else {
                        today
                    };
                    let query = p.criteria.toggle_day(day);
                    p.search = Self::search_field(query, w, cx);
                    p.search_changed(w, cx);
                    return;
                }
                if key == "j"
                    && (mods.control || mods.platform)
                    && !mods.alt
                    && !mods.shift
                    && !e.is_held
                    && p.preview.is_none()
                    && matches!(p.selection.mode, Mode::Off | Mode::Picking)
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.begin_number(w, cx);
                    return;
                }
                if key == "l"
                    && !e.is_held
                    && (p.location_missing || p.ids.is_empty())
                    && p.offer_restored()
                    && *mods == Modifiers::default()
                {
                    p.trigger(ToggleRestored, w, cx);
                    return;
                }
                if key == "l"
                    && !e.is_held
                    && e.keystroke.modifiers == Modifiers::default()
                    && p.selection.mode == Mode::Off
                    && p.criteria != Search::default()
                    && let Some(id) = p.active_clip().or_else(|| p.saved_outside_filter())
                {
                    p.trigger(Locate(id), w, cx);
                    return;
                }
                if let Some((id, _, mode)) = &p.preview {
                    if key == "i" && *mode != PreviewMode::Text && *mods == Modifiers::default() {
                        w.prevent_default();
                        cx.stop_propagation();
                        if !e.is_held {
                            p.trigger(ToggleCaption, w, cx);
                        }
                        return;
                    }
                    if mods.alt
                        && !mods.control
                        && !mods.platform
                        && !mods.shift
                        && matches!(key, "left" | "right")
                    {
                        cx.stop_propagation();
                        w.prevent_default();
                        let delta = if key == "left" { -1 } else { 1 };
                        if let Some(index) = p.selected.checked_add_signed(delta)
                            && let Some(&next) = p.ids.get(index)
                        {
                            p.trigger(Preview(next), w, cx);
                        }
                        return;
                    }
                    if *mode != PreviewMode::Image
                        && let Some(action) = reader::Reader::key(key, mods)
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        p.trigger(Read(action), w, cx);
                        return;
                    }
                    if *mode == PreviewMode::Image
                        && !mods.alt
                        && !mods.control
                        && !mods.platform
                        && p.images.viewer.key(key)
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    let action = match key {
                        "f5" if *mode == PreviewMode::Image
                            && !e.is_held
                            && *mods == Modifiers::default()
                            && matches!(p.images.full(*id), Some(Err(_))) =>
                        {
                            RetryImage(*id)
                        }
                        "space" => Back,
                        "enter"
                            if *mods == Modifiers::default() && *mode == PreviewMode::Caption =>
                        {
                            CopyOnly(*id)
                        }
                        "enter" if *mods == Modifiers::default() => Copy(*id),
                        "e" => Edit(*id, false),
                        "t" if *mods == Modifiers::default() => Edit(*id, true),
                        _ => return,
                    };
                    p.trigger(action, w, cx);
                    return;
                }
                let mods = &e.keystroke.modifiers;
                if (mods.control || mods.platform)
                    && !mods.alt
                    && !mods.shift
                    && !e.is_held
                    && p.selection.mode == Mode::Off
                    && key == ","
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.trigger(Settings, w, cx);
                    return;
                }
                if p.undo.is_some()
                    && key == "z"
                    && (mods.control || mods.platform)
                    && !mods.shift
                    && !mods.alt
                    && !e.is_held
                    && p.selection.mode == Mode::Off
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    p.trigger(Manage(Bulk::Restore), w, cx);
                    return;
                }
                if p.selection.mode == Mode::Merging {
                    cx.stop_propagation();
                    w.prevent_default();
                    let Some(merge) = p.selection.merge.as_ref() else {
                        return;
                    };
                    if matches!(key, "home" | "end" | "up" | "down" | "pageup" | "pagedown") {
                        merge.scroll_key(key);
                        cx.notify();
                    } else if !e.is_held && !mods.control && !mods.platform && !mods.alt {
                        let action = match key {
                            "enter" => Bulk::CopyMerged,
                            "r" => Bulk::Format(None),
                            "1" | "2" | "3" | "4" | "5" | "6" => {
                                Bulk::Format(Some((key.as_bytes()[0] - b'1') as usize))
                            }
                            _ => return,
                        };
                        p.trigger(Manage(action), w, cx);
                    }
                    return;
                }
                if p.selection.mode == Mode::Picking
                    && key == "c"
                    && (mods.control || mods.platform)
                    && !mods.alt
                    && !mods.shift
                    && !e.is_held
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.trigger(Manage(Bulk::Combine), w, cx);
                    return;
                }
                if select_all
                    && p.selection.mode != Mode::Confirm
                    && p.selection.mode != Mode::Tags
                    && !e.is_held
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    p.trigger(Manage(Bulk::All), w, cx);
                    return;
                }
                if p.selection.mode == Mode::Confirm || p.selection.mode == Mode::Tags {
                    return;
                }
                if p.selection.mode == Mode::Picking && movement.is_none() {
                    if !e.is_held
                        && let Some(action) = p.select_key(key, mods.shift)
                    {
                        p.trigger(action, w, cx);
                    }
                    return;
                }
                if key == "v"
                    && mods.shift
                    && (mods.control || mods.platform)
                    && !mods.alt
                    && !e.is_held
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    p.trigger(SaveClipboard, w, cx);
                    return;
                }
                if key == "r"
                    && *mods == Modifiers::default()
                    && p.recoverable[usize::from(p.history)]
                {
                    p.trigger(Recover, w, cx);
                    return;
                }
                if key == "/"
                    || (key == "f"
                        && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform))
                {
                    p.search.update(cx, |s, cx| s.focus(w, cx));
                    w.prevent_default();
                    return;
                }
                if let Some(ListCopy::Visible(slot)) = copy {
                    if !e.is_held
                        && let Some(index) = p.shortcut_range().nth(slot)
                    {
                        p.trigger(Copy(p.ids[index]), w, cx);
                    }
                    return;
                }
                if p.location_missing && movement.is_none() {
                    return;
                }
                if let Some(&id) = p.ids.get(p.selected) {
                    if key == "delete" && !e.is_held && *mods == Modifiers::default() {
                        w.prevent_default();
                        cx.stop_propagation();
                        p.trigger(Edit(id, false), w, cx);
                        if p.editing.is_some() {
                            p.trigger(Remove, w, cx);
                        }
                        return;
                    }
                    if let Some(movement) = movement {
                        let index = movement.apply(p.selected, p.ids.len() - 1);
                        if extend {
                            w.prevent_default();
                            cx.stop_propagation();
                            if p.active_clip().is_some() {
                                p.trigger(Manage(Bulk::Extend(index)), w, cx);
                            }
                        } else {
                            p.trigger(Jump(index), w, cx);
                        }
                        return;
                    }
                    let action = match key {
                        "g" if *mods == Modifiers::default() && !e.is_held => CardTags(id),
                        "space" => Preview(id),
                        "enter" if *mods == Modifiers::default() => Copy(id),
                        "e" => Edit(id, false),
                        "t" => Edit(id, true),
                        _ => return,
                    };
                    p.trigger(action, w, cx)
                }
            }));
        #[cfg(target_os = "linux")]
        let unavailable = crate::wayland::display().is_none()
            && self.desktop.as_ref().is_some_and(|d| !d.shortcut_ready());
        #[cfg(not(target_os = "linux"))]
        let unavailable = false;
        let msg: &str = if self.images.list_copy.is_some() {
            "正在校验图片…"
        } else if self.message.is_empty() && unavailable && m.status.is_empty() {
            "唤醒键不可用 · 请查看设置"
        } else if self.message.is_empty() {
            &m.status
        } else {
            &self.message
        };
        let picker = self.picker.as_ref().map(|view| {
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .rounded_xl()
                .bg(rgba(0x101a305c))
                .p_1()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, w, cx| {
                        cx.stop_propagation();
                        w.prevent_default();
                        p.pick(picker::Action::Cancel, w, cx);
                    }),
                )
                .child(
                    view.render(btn, card, accent, muted, w.viewport_size().width < px(640.))
                        .w(px(700.))
                        .max_w_full()
                        .max_h_full()
                        .p_3()
                        .bg(gradient(back))
                        .rounded_xl()
                        .shadow_lg()
                        .border_1()
                        .border_color(rgba(edge))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
        });
        if let Some(review) = &self.review {
            return root.child(div().flex().flex_col().size_full().min_h_0().p_3().gap_2()
                .child(line().child(btn("‹ 取消",Back)).child("确认共享给 MCP"))
                .child("所有连接此数据库的本机 MCP 客户端都能读取以下全文、标签、时间和收藏状态。到期或撤销后，已读取的副本无法收回。")
                .child(div().id("review-share").flex_1().min_h_0().overflow_y_scroll().rounded_lg().p_3().bg(gradient(surface))
                    .child(div().text_color(rgb(accent)).child(format!("标签 · {}",if review.tags.is_empty(){"无"}else{&review.tags})))
                    .child(div().mt_2().child(review.body.clone())))
                .child(div().text_color(rgb(accent)).child(msg.to_owned()))
                .child(line().flex_wrap().child("共享时长")
                    .child(btn("15 分钟",Grant(Term::QuarterHour)).text_color(rgb(accent)))
                    .child(btn("1 小时",Grant(Term::Hour)))
                    .child(btn("直到手动撤销",Grant(Term::UntilRevoked)))));
        }
        let count = self.selection.ids.len();
        if self.selection.mode == Mode::Merging {
            let mut bar = line()
                .flex_wrap()
                .child(btn("‹ 返回", Manage(Bulk::Cancel)))
                .child(format!("合并 {count} 条"));
            let Some(merge) = self.selection.merge.as_ref() else {
                return root.child(bar.child("正在读取文本…"));
            };
            let valid = merge.ready() && merge.output.len() <= zhifan::batch::MERGE_BYTES;
            bar = bar
                .child(
                    btn(
                        if merge.reversed {
                            "倒序 ↑"
                        } else {
                            "列表顺序 ↓"
                        },
                        Manage(Bulk::Format(None)),
                    )
                    .bg(rgb(card))
                    .text_color(rgb(accent)),
                )
                .child(div().flex_1())
                .when(merge.ready() && w.viewport_size().width >= px(560.), |s| {
                    s.child(
                        div()
                            .text_color(rgb(muted))
                            .text_size(px(12.))
                            .child(format!("{} 字节", merge.output.len())),
                    )
                })
                .when(valid, |s| {
                    s.child(
                        btn("确认复制  ↵", Manage(Bulk::CopyMerged))
                            .bg(rgb(accent))
                            .text_color(rgb(if theme == 0 { 0xffffff } else { 0x18192a })),
                    )
                });
            let formats = line()
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(muted))
                        .child("分隔符"),
                )
                .children(merge::SEPARATORS.iter().enumerate().map(|(i, (label, _))| {
                    btn(label, Manage(Bulk::Format(Some(i)))).when(i == merge.separator, |s| {
                        s.bg(rgb(card)).text_color(rgb(accent))
                    })
                }));
            return root
                .child(bar)
                .child(formats)
                .when(!merge.ready(), |s| s.child("正在读取文本…"))
                .when(merge.ready() && !valid, |s| {
                    s.child(
                        div()
                            .text_color(rgb(danger_color(theme)))
                            .child("加入分隔符后超过 256 KiB，请更换分隔符或减少选择"),
                    )
                })
                .child(
                    div()
                        .id("merge-preview")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&merge.scroll)
                        .rounded_lg()
                        .bg(gradient(surface))
                        .p_3()
                        .child(merge.output.clone()),
                );
        }
        if matches!(
            self.selection.mode,
            Mode::Confirm | Mode::Tags | Mode::Saving
        ) {
            let page = div()
                .m_auto()
                .w(px(520.))
                .max_w_full()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded_xl()
                .bg(gradient(surface));
            let page =
                match self.selection.mode {
                    Mode::Saving if count == 0 => page.child("正在恢复记录…"),
                    Mode::Saving => page.child(format!("正在处理 {count} 条记录…")),
                    Mode::Confirm => {
                        if let Some(plan) = &self.selection.review {
                            let blocked = if self.undo.is_some() {
                                Some("上一批仍可撤销，暂不能再次暂存")
                            } else {
                                plan.undo_blocker()
                            };
                            page.child(format!("删除选中的 {count} 条记录？"))
                            .child(plan.summary())
                            .child(div().text_size(px(13.)).text_color(rgb(muted)).child(
                                blocked.unwrap_or(
                                    "可撤销删除仅在内存中暂存 60 秒，退出即失效。恢复后不再共享。",
                                ),
                            ))
                            .child(
                                line()
                                    .flex_wrap()
                                    .child(btn("取消", Manage(Bulk::Cancel)))
                                    .when(blocked.is_none(), |s| {
                                        s.child(
                                            btn("可撤销删除", Manage(Bulk::Reversible))
                                                .text_color(rgb(accent)).bg(rgb(card)),
                                        )
                                    })
                                    .child(div().flex_1())
                                    .child(
                                        btn("确认永久删除", Manage(Bulk::Apply(Change::Delete)))
                                            .text_color(rgb(danger_color(theme))),
                                    ),
                            )
                        } else {
                            page.child(format!("正在核对 {count} 条记录…"))
                                .child(line().child(btn("取消", Manage(Bulk::Cancel))))
                        }
                    }
                    _ => page
                        .child(line().child(format!("整理 {count} 条记录的标签")).child(
                            btn("已有标签", Pick(picker::Action::Open)).text_color(rgb(accent)),
                        ))
                        .child(Input::new(&self.tags))
                        .child("用空格或逗号分隔，修改标签会撤销对应记录的 MCP 共享。")
                        .child(
                            line()
                                .child(btn("取消", Manage(Bulk::Cancel)))
                                .child(btn("移除标签", Manage(Bulk::Apply(Change::RemoveTags))))
                                .child(
                                    btn("添加标签", Manage(Bulk::Apply(Change::AddTags)))
                                        .text_color(rgb(accent)),
                                ),
                        ),
                };
            return root.child(page.child(msg.to_owned())).children(picker);
        }
        if self.preview.is_none() {
            self.images.close_preview(w);
        }
        if let Some(candidate) = &self.images.candidate {
            return root
                .child(
                    line()
                        .flex_wrap()
                        .child(btn("取消", ResolveRepair(false)))
                        .child(btn("确认恢复原图", ResolveRepair(true)).text_color(rgb(accent)))
                        .child(format!(
                            "本地 ID {} · {}",
                            candidate.plan.id(),
                            candidate.size
                        )),
                )
                .child(
                    div().text_size(px(13.)).text_color(rgb(muted)).child(
                        "请核对备份图片。确认后将替换损坏的 PNG，保留当前说明、标签和收藏。",
                    ),
                )
                .child(
                    img(candidate.thumbnail.clone())
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .object_fit(ObjectFit::Contain),
                );
        }
        if self.images.checking.is_some() {
            return root.child(
                line()
                    .child(btn("取消", ResolveRepair(false)))
                    .child(msg.to_owned()),
            );
        }
        let filtered = self.criteria != Search::default();
        if let Some((id, body, mode)) = &mut self.preview {
            let mut bar = line().flex_wrap().child(btn("‹ 返回", Back));
            if self.ids.len() > 1 {
                let adjacent = |label: &str, delta| match self
                    .selected
                    .checked_add_signed(delta)
                    .and_then(|i| self.ids.get(i))
                {
                    Some(&next) => btn(label, Preview(next)),
                    None => div()
                        .px_2()
                        .py_1()
                        .text_size(px(13.))
                        .opacity(0.45)
                        .child(label.to_owned()),
                };
                bar = bar.child(
                    line()
                        .flex_none()
                        .child(adjacent("上一条", -1))
                        .child(
                            div()
                                .w(px(16. * (self.ids.len().ilog10() + 1) as f32 + 7.))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(rgb(muted))
                                .child(format!("{}/{}", self.selected + 1, self.ids.len())),
                        )
                        .child(adjacent("下一条", 1)),
                );
            }
            bar = bar
                .child(btn("编辑", Edit(*id, false)))
                .child(btn("标签", Edit(*id, true)));
            if let Some(favorite) = self.preview_favorite {
                bar = bar.child(
                    btn(if favorite { "★" } else { "☆" }, Favorite(*id, !favorite))
                        .w(px(32.))
                        .text_center()
                        .text_color(rgb(if favorite { accent } else { muted })),
                );
            }
            bar = bar
                .child(btn(
                    match mode {
                        PreviewMode::Text => "复制全文",
                        PreviewMode::Image => "复制",
                        PreviewMode::Caption => "复制说明",
                    },
                    CopyOnly(*id),
                ))
                .when(!self.history, |s| s.child(btn("全部历史", SwitchWindow)))
                .when(filtered, |s| s.child(btn("定位", Locate(*id))));
            if *mode == PreviewMode::Image {
                use viewer::Zoom::*;
                bar = bar
                    .child(btn("适应", Zoom(Fit)))
                    .child(btn("宽度", Zoom(Width)))
                    .child(btn("高度", Zoom(Height)))
                    .child(btn("1:1", Zoom(Actual)))
                    .child(btn("−", Zoom(Out)))
                    .child(btn("+", Zoom(In)))
                    .child(btn("从备份修复", Repair(*id)).text_color(rgb(accent)))
                    .child(btn("说明 · I", ToggleCaption).text_color(rgb(accent)));
                if let Some(Ok(photo)) = self.images.full(*id)
                    && w.viewport_size().width >= px(720.)
                {
                    bar = bar.child(div().text_size(px(12.)).text_color(rgb(muted)).child(
                        format!(
                            "{} × {}   ·   {}",
                            photo.width,
                            photo.height,
                            self.images.viewer.mode()
                        ),
                    ));
                }
            } else {
                use reader::Action;
                if *mode == PreviewMode::Caption {
                    bar = bar.child(btn("原图 · I", ToggleCaption).text_color(rgb(accent)));
                }
                bar = bar.child(btn("复制选区", Read(Action::Copy)));
                if let Some(count) = body.counter() {
                    bar = bar
                        .child(btn("上一处", Read(Action::Previous)))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(accent))
                                .child(count),
                        )
                        .child(btn("下一处", Read(Action::Next)));
                }
            }
            if self.history {
                bar = bar.child(btn("快捷面板", SwitchWindow));
            }
            if !msg.is_empty() {
                bar = bar.child(msg.to_owned());
            }
            let content = div()
                .flex_1()
                .min_h_0()
                .bg(gradient(surface))
                .rounded_lg()
                .p_2();
            return root.child(bar).child(if *mode == PreviewMode::Image {
                if let Some(origin) = self.visible_origins.get(id) {
                    self.images.request(*id, origin, None, &m.db_path, w, cx);
                }
                match self.images.full(*id) {
                    Some(Ok(image)) => content.child(self.images.viewer.render(image.clone(), cx)),
                    Some(Err(reason)) => content
                        .flex()
                        .flex_col()
                        .justify_center()
                        .items_center()
                        .gap_2()
                        .child(format!("无法读取图片 · 本地 ID {id}"))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(muted))
                                .child(reason.clone()),
                        )
                        .child(btn("重新加载 · F5", RetryImage(*id)).text_color(rgb(accent))),
                    None => content.child("正在加载图片…"),
                }
                .into_any_element()
            } else {
                body.render(content, accent, w, cx).into_any_element()
            });
        }
        if self.settings {
            let palette = settings::Palette {
                accent,
                muted,
                card,
                edge,
                surface,
            };
            return settings::keyboard(root, cx)
                .child(self.settings_view(btn, palette, msg, w, cx));
        }
        if let Some(editor) = &self.editing {
            let undo_blocker = |review: &zhifan::deletion::Review| {
                if editor.dirty(cx) {
                    Some("请先保存或放弃修改，再使用可撤销删除")
                } else if self.undo.is_some() {
                    Some("上一批仍可撤销，暂不能再次暂存")
                } else {
                    review.undo_blocker()
                }
            };
            let actions = match &editor.prompt {
                Some(Prompt::Protect) => line()
                    .child(btn("取消", Back))
                    .child(btn("确认开启", Protect).text_color(rgb(accent))),
                Some(Prompt::Discard) => line()
                    .child(btn("继续编辑", Back))
                    .child(btn("保存", Save(false)).text_color(rgb(accent)))
                    .child(btn("放弃修改", Discard).text_color(rgb(danger_color(theme)))),
                Some(Prompt::Delete(review)) => line()
                    .child(btn("继续编辑", Back))
                    .when(undo_blocker(review).is_none(), |s| {
                        s.child(
                            btn("可撤销删除", Manage(Bulk::Reversible))
                                .text_color(rgb(accent))
                                .bg(rgb(card)),
                        )
                    })
                    .child(div().flex_1())
                    .child(btn("确认永久删除", Remove).text_color(rgb(danger_color(theme)))),
                None => line()
                    .child(btn("取消", Back))
                    .child(btn("保存", Save(false)).text_color(rgb(accent)))
                    .child(btn("另存为新记录", Save(true)))
                    .child(btn("删除", Remove).text_color(rgb(danger_color(theme))))
                    .child(btn(
                        if editor.protected {
                            "停止并清除暂存"
                        } else {
                            "草稿保护"
                        },
                        Protect,
                    )),
            };
            let h = (f32::from(w.viewport_size().height) - 130.).clamp(72., 520.);
            return root
                .child(
                    div()
                        .id("editor")
                        .overflow_y_scroll()
                        .flex_1()
                        .child(actions.flex_wrap())
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .text_size(px(13.))
                                .text_color(rgb(if self.message.is_empty() {
                                    muted
                                } else {
                                    accent
                                }))
                                .child(if editor.saving_image.is_some() {
                                    "正在校验原图…".into()
                                } else if !self.message.is_empty() {
                                    self.message.clone()
                                } else if let Some(Prompt::Delete(review)) = &editor.prompt {
                                    format!(
                                        "{} · {} · 永久删除同时丢弃草稿",
                                        review.summary(),
                                        undo_blocker(review)
                                            .unwrap_or("内存暂存 60 秒，恢复不共享")
                                    )
                                } else if editor.prompt == Some(Prompt::Discard) {
                                    "有未保存的修改，按 Esc 继续编辑".into()
                                } else if editor.prompt == Some(Prompt::Protect) {
                                    "仅本次编辑 · 原文和修改将在本机明文暂存 24 小时，不共享给 MCP"
                                        .into()
                                } else if editor.protected && editor.prompt.is_none() {
                                    editor.status.clone()
                                } else if editor.original.image {
                                    "编辑图片说明和标签，保留原图".into()
                                } else {
                                    "修改正文或标签后，原有 MCP 共享将撤销".into()
                                }),
                        )
                        .child(Input::new(&editor.body).h(px(h)))
                        .child(
                            line()
                                .mt_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Input::new(&editor.tags).small()),
                                )
                                .when(editor.prompt.is_none(), |s| {
                                    s.child(
                                        btn("已有标签", Pick(picker::Action::Open))
                                            .text_color(rgb(accent)),
                                    )
                                }),
                        ),
                )
                .children(picker);
        }
        let vertical = self.side || self.history;
        let size = w.viewport_size();
        // The client-side window shadow sits outside the panel's content.
        let padding = gpui_component::window_paddings(w);
        let height = f32::from(size.height - padding.top - padding.bottom);
        let width = f32::from(size.width - padding.left - padding.right);
        let compact = self.side || width < 880.;
        let narrow = width < 480.;
        let control =
            |label: &str, action| btn(label, action).when(narrow, |s| s.px_1().text_size(px(12.)));
        let single_line = self.history && !compact;
        let extra_undo_row =
            self.undo.is_some() && self.selection.mode == Mode::Off && width < 740.;
        // Wrapped actions, undo and status text all affect the vertical viewport.
        // Only estimate until GPUI has measured the list for the first time.
        let span = if vertical {
            self.list_height.map(f32::from).unwrap_or_else(|| {
                let toolbar = if compact { 92. } else { 56. };
                height - toolbar - if self.history { 36. } else { 0. }
            })
        } else {
            width - 16.
        };
        let span = f64::from(span.max(1.));
        let previous_step = self.step;
        let previous_span = self.span;
        self.span = span;
        let card_h = if vertical {
            if single_line { 54. } else { 72. }
        } else {
            let estimate = (height - if compact { 94. } else { 60. }).max(115.);
            self.list_height
                .map(f32::from)
                .unwrap_or(estimate)
                .min(estimate)
                .max(1.)
        };
        self.step = if vertical {
            f64::from(card_h + 6.)
        } else {
            f64::from((card_h * 1.05).max(186.) + 10.)
        };
        self.extent = (self.ids.len() as f64 * self.step - span).max(0.);
        if self.realign || self.step != previous_step || self.span != previous_span {
            self.realign = false;
            self.target = self.aligned_offset(previous_step);
            self.offset = self.target;
            self.last_frame = None;
        }
        self.target = self.target.clamp(0., self.extent);
        if (self.target - self.offset).abs() > 0.6 {
            let now = std::time::Instant::now();
            let elapsed = self
                .last_frame
                .replace(now)
                .map(|previous| now.duration_since(previous))
                .unwrap_or(Duration::from_secs_f32(1. / 60.));
            self.offset = if self.following_wheel {
                wheel_frame(self.offset, self.target, &mut self.wheel_velocity, elapsed)
            } else {
                ease(self.offset, self.target, elapsed)
            };
            w.request_animation_frame()
        } else {
            self.last_frame = None;
            self.offset = self.target
        }
        self.offset = self.offset.min(self.extent);
        let start = (self.offset / self.step) as usize;
        let total = self.ids.len();
        let shortcuts = self.shortcut_range();
        if self.following_wheel {
            // Keep keyboard actions aligned with this frame, not a future wheel destination.
            if !shortcuts.is_empty() {
                self.selected = self.selected.clamp(shortcuts.start, shortcuts.end - 1);
            }
            self.following_wheel = self.offset != self.target;
        }
        let end = (((self.offset + span) / self.step).ceil() as usize).min(total);
        let visible = &self.ids[start.min(end)..end];
        // Avoid starting decodes for cards that are just passing through.
        let destination =
            (self.target / self.step) as usize..((self.target + span) / self.step).ceil() as usize;
        self.cards.retain(|id, _| visible.contains(id));
        // Keep the suspended selection through the empty frame on wake.
        if !visible.is_empty() || self.searching.is_none() {
            self.visible_origins.retain(|id, _| visible.contains(id));
        }
        self.images
            .retain(visible, pictures::nearby(&self.ids, start.min(end)..end), w);
        let selected = self
            .selected
            .checked_sub(start)
            .filter(|_| !self.location_missing);
        for i in pictures::load_order(visible.len(), selected) {
            let id = visible[i];
            if let std::collections::hash_map::Entry::Vacant(entry) = self.cards.entry(id)
                && let Ok((card, origin)) = self.matcher.card(&m.db, id)
            {
                self.visible_origins.insert(id, origin);
                entry.insert(card);
            }
            if let Some(card) = self.cards.get(&id)
                && let Some(origin) = self.visible_origins.get(&id)
                && let Some(spec) = self.images.check_card(card, origin, vertical, w)
                && destination.contains(&(start + i))
            {
                self.images
                    .request(id, origin, Some(spec), &m.db_path, w, cx);
            }
        }
        let root = self.seek_events(root, cx);
        let date_width = if narrow { 88. } else { 112. };
        let date_button = || self.date_button(date.clone(), date_width, cx);
        // The wide dock dedicates about a fifth of the display to scrubbing.
        // Reserve room for search and actions at smaller widths.
        let rail_width = (width * 0.20 + 16.).min(width - 790.).clamp(120., 480.);
        let ruler = line()
            .flex_none()
            .when(width >= 1280., |s| s.ml(px(12.)).gap(px(12.)))
            .child(
                btn("", Jump(0)).child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            let middle = b.center();
                            let mut arrow = PathBuilder::stroke(px(1.6));
                            arrow.move_to(middle + point(px(8.), px(0.)));
                            arrow.line_to(middle - point(px(8.), px(0.)));
                            arrow.move_to(middle - point(px(1.), px(7.)));
                            arrow.line_to(middle - point(px(8.), px(0.)));
                            arrow.line_to(middle + point(px(-1.), px(7.)));
                            if let Ok(path) = arrow.build() {
                                w.paint_path(path, rgb(ink));
                            }
                        },
                    )
                    .size(px(20.)),
                ),
            )
            .child(self.track(rail_width, theme, cx))
            .child(date_button().text_size(px(13.)));
        let mut types = TYPES;
        if narrow {
            types[0].0 = "不限";
        }
        let list_menu = self.list_menu.as_ref().map(|menu| {
            let bar = line()
                .p_1()
                .rounded_lg()
                .shadow_lg()
                .bg(gradient(back))
                .border_1()
                .border_color(rgba(edge));
            let content = match menu {
                ListMenu::Calendar(day, _) => {
                    self.calendar(*day, bar.bg(rgb(card)), accent, muted, cx)
                }
                ListMenu::Types(index) => {
                    bar.children(types.into_iter().enumerate().map(|(i, (name, kind))| {
                        control(name, Filter(kind))
                            .when(i == *index, |s| s.bg(rgb(card)).text_color(rgb(accent)))
                    }))
                }
                ListMenu::Tags {
                    names,
                    index,
                    matches,
                    ..
                } => {
                    let item = |label: String, key: &'static str| {
                        div()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba((accent << 8) | 0x24)).text_color(rgb(accent)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, w, cx| {
                                    cx.stop_propagation();
                                    w.prevent_default();
                                    p.tag_menu_key(key, w, cx);
                                }),
                            )
                            .child(label)
                    };
                    if !names.is_empty() {
                        let page = tag_page(names, *index, width);
                        let multiple = page.len() < names.len();
                        let controls = if narrow { 156. } else { 200. };
                        let limit = (width - controls).clamp(92., 820.);
                        bar.bg(rgb(card))
                            .when(multiple, |s| {
                                s.child(
                                    item("‹".into(), "pageup")
                                        .when(page.start == 0, |s| s.opacity(0.4)),
                                )
                            })
                            .children(page.clone().enumerate().map(|(slot, i)| {
                                let key = TAG_KEYS[slot];
                                let mut style = w.text_style();
                                if i < *matches {
                                    style.font_weight = FontWeight::SEMIBOLD;
                                }
                                let label = tag_caption(&names[i], |name| {
                                    let text = format!("{key}  #{name}");
                                    let run = style.to_run(text.len());
                                    w.text_system()
                                        .shape_line(text.into(), px(13.), &[run], None)
                                        .width
                                        <= px(limit - 18.)
                                });
                                item(format!("{key}  #{label}"), key)
                                    .max_w(px(limit))
                                    .truncate()
                                    .text_size(px(13.))
                                    .when(i < *matches, |s| {
                                        s.bg(rgba((accent << 8) | 0x24))
                                            .text_color(rgb(accent))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(i == *index, |s| {
                                        s.bg(rgb(accent)).text_color(rgb(if theme == 0 {
                                            0xffffff
                                        } else {
                                            0x141725
                                        }))
                                    })
                            }))
                            .when(multiple, |s| {
                                s.child(
                                    item("›".into(), "pagedown")
                                        .when(page.end == names.len(), |s| s.opacity(0.4)),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(muted))
                                    .child(format!("{}/{}", index + 1, names.len())),
                            )
                            .when(!narrow, |s| {
                                s.child(
                                    item("编辑 T".into(), "t")
                                        .text_size(px(12.))
                                        .text_color(rgb(muted)),
                                )
                            })
                            .child(item("×".into(), "escape"))
                    } else {
                        bar.child(item("暂无标签 · 按 T 编辑".into(), "t"))
                            .child(item("×".into(), "escape"))
                    }
                }
            };
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_start()
                .map(|s| match menu {
                    ListMenu::Calendar(_, x) => s
                        .pl(px((x - 124.).clamp(0., (width - 252.).max(0.))))
                        .pt(px(
                            (height - 180.).clamp(0., if compact { 76. } else { 40. })
                        )),
                    _ => s.justify_center().pt(px(44.)),
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        p.list_menu = None;
                        cx.notify();
                    }),
                )
                .child(content)
        });
        let search = line()
            .capture_action(
                cx.listener(|p, _: &MoveDown, w, cx| p.search_move(ListMove::Forward(1), w, cx)),
            )
            .capture_action(
                cx.listener(|p, _: &MoveUp, w, cx| p.search_move(ListMove::Backward(1), w, cx)),
            )
            .capture_action(cx.listener(|p, _: &MovePageDown, w, cx| {
                p.search_move(ListMove::Forward(p.page_size()), w, cx)
            }))
            .capture_action(cx.listener(|p, _: &MovePageUp, w, cx| {
                p.search_move(ListMove::Backward(p.page_size()), w, cx)
            }))
            .flex_1()
            .when(!compact, |s| s.max_w(px(410.)))
            .bg(rgba(if theme == 0 { 0xffffffbe } else { 0xffffff16 }))
            .rounded_full()
            .border_1()
            .border_color(rgba(edge))
            .px_3()
            .when(!self.history, |s| {
                let active = self.filter != Kind::All;
                let label = types
                    .iter()
                    .find(|(_, kind)| *kind == self.filter && active)
                    .map_or("类型 ▾", |(name, _)| *name);
                s.child(control(label, ChooseType).px_1().text_color(rgb(if active {
                    accent
                } else {
                    muted
                })))
                .when(active, |s| {
                    s.child(
                        control("×", Filter(Kind::All))
                            .px_1()
                            .text_color(rgb(accent)),
                    )
                })
            })
            .child(if self.seek.dragging() {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(rgb(accent))
                    .child("松开定位，Esc 取消")
                    .into_any_element()
            } else {
                Input::new(&self.search)
                    .appearance(false)
                    .cleanable(true)
                    .small()
                    .into_any_element()
            });
        let history_label = match (narrow, self.recoverable[1]) {
            (true, true) => "历史·草稿",
            (true, false) => "历史",
            (false, true) => "全部历史 · 有草稿",
            (false, false) => "全部历史",
        };
        let tabs = || {
            if self.criteria.restored.is_some() && self.saved_results.is_empty() {
                return line()
                    .child(control("‹ 返回筛选", ToggleRestored).text_color(rgb(accent)))
                    .child(div().text_size(px(12.)).child("本次恢复"));
            }
            if !self.saved_results.is_empty() {
                return line()
                    .child(control("‹ 返回结果", ReturnResults).text_color(rgb(accent)))
                    .when(!self.history && !compact, |s| {
                        s.child(control(history_label, SwitchWindow))
                    });
            }
            line()
                .child(
                    control("全部", Home)
                        .when(!self.starred, |s| s.bg(rgb(card)).text_color(rgb(accent))),
                )
                .child(
                    control("收藏", Starred)
                        .when(self.starred, |s| s.bg(rgb(card)).text_color(rgb(accent))),
                )
                .when(!self.history, |s| {
                    s.child(control(history_label, SwitchWindow))
                })
        };
        let actions = line()
            .when(self.recoverable[usize::from(self.history)], |s| {
                s.child(
                    control(if narrow { "草稿" } else { "恢复草稿" }, Recover)
                        .text_color(rgb(accent)),
                )
            })
            .when(!m.recording.active() && !compact, |s| {
                s.child(control("手动保存", SaveClipboard))
            })
            .child(control(
                &match m.recording.end_time() {
                    Some(end) => format!("至 {end} · 暂停"),
                    None if m.recording.active() => "暂停".into(),
                    None => "开启记录".into(),
                },
                Record(m.recording.button()),
            ))
            .child(control("设置", Settings))
            .child(control(if self.tray_ready { "收起" } else { "×" }, Close));
        let undo_button = || {
            self.undo.as_ref().map(|(undo, _)| {
                let seconds = undo.remaining().as_secs_f32().ceil() as u64;
                control(&format!("撤销删除 · {seconds}s"), Manage(Bulk::Restore))
                    .text_color(rgb(accent))
                    .bg(rgb(card))
            })
        };
        let dock_undo = !self.history && self.undo.is_some();
        let offer_restored = self.offer_restored();
        let status = || {
            if let Some(id) = self.saved_outside_filter() {
                control("查看已保存 · L", Locate(id))
                    .text_color(rgb(accent))
                    .bg(rgb(card))
            } else if offer_restored {
                control(
                    if self.location_missing || self.ids.is_empty() {
                        "查看已恢复 · L"
                    } else {
                        "查看已恢复"
                    },
                    ToggleRestored,
                )
                .text_color(rgb(accent))
                .bg(rgb(card))
            } else if dock_undo {
                line()
                    .when(compact, |s| s.flex_1().min_w_0())
                    .children(undo_button())
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(180.))
                            .truncate()
                            .child(msg.to_owned()),
                    )
            } else if compact {
                div().flex_1().min_w_0().truncate().child(msg.to_owned())
            } else {
                div().text_color(rgb(accent)).child(msg.to_owned())
            }
        };
        let top = line()
            .justify_between()
            .when(!narrow && (compact || self.history), |s| {
                s.child(img(m.icon.clone()).size(px(28.)))
            })
            .when(!compact, |s| s.child(ruler).child(status()))
            .child(search)
            .when(!compact, |s| s.child(tabs()))
            .child(actions);
        let mut root = if let Some(value) = &self.seek.number {
            root.child(self.number_bar(value, narrow, accent, card, cx))
        } else {
            root.child(top)
        };
        if compact {
            // Budget for the longest date, so dragging never moves the track.
            let reserved = if narrow { 174. } else { 280. }
                + if self.history {
                    -36.
                } else if self.recoverable[1] {
                    44.
                } else {
                    0.
                };
            let track_width = (width - reserved - date_width).min(164.);
            root = root.child(
                line()
                    .child(tabs())
                    .when(!m.recording.active(), |s| {
                        s.child(control(
                            if narrow { "保存" } else { "手动保存" },
                            SaveClipboard,
                        ))
                    })
                    .when(
                        self.seek.number.is_none()
                            && msg.is_empty()
                            && self.saved_outside_filter().is_none()
                            && !dock_undo
                            && !offer_restored
                            && track_width >= 64.,
                        |s| s.child(self.track(track_width, theme, cx)),
                    )
                    .child(status())
                    .when(
                        self.seek.number.is_none()
                            && self.saved_outside_filter().is_none()
                            && !dock_undo
                            && !offer_restored,
                        |s| s.child(date_button().text_size(px(12.))),
                    ),
            )
        }
        if self.selection.mode == Mode::Picking {
            root = root.child(
                line()
                    .flex_wrap()
                    .child(btn("完成", Manage(Bulk::Cancel)))
                    .child(btn(
                        if count == total && count > 0 {
                            "清空选择"
                        } else {
                            "全选"
                        },
                        Manage(Bulk::All),
                    ))
                    .child(
                        div()
                            .text_color(rgb(accent))
                            .child(format!("已选 {count} / {total}")),
                    )
                    .child(btn("合并复制", Manage(Bulk::Combine)).text_color(rgb(accent)))
                    .child(btn("标签", Manage(Bulk::Tags)))
                    .child(btn("收藏", Manage(Bulk::Apply(Change::Favorite(true)))))
                    .child(btn(
                        "取消收藏",
                        Manage(Bulk::Apply(Change::Favorite(false))),
                    ))
                    .child(btn("撤销共享", Manage(Bulk::Apply(Change::Revoke))))
                    .child(
                        btn("删除", Manage(Bulk::AskDelete)).text_color(rgb(danger_color(theme))),
                    ),
            );
        } else if self.history {
            if extra_undo_row {
                root = root.children(undo_button());
            }
            root = root.child(
                line()
                    .when(narrow, |s| s.gap(px(2.)))
                    .when(!extra_undo_row, |s| s.children(undo_button()))
                    .child(control("多选", Manage(Bulk::Start)).text_color(rgb(accent)))
                    .children(types.into_iter().map(|(name, kind)| {
                        control(name, Filter(kind))
                            .when(width < 560., |s| s.px_1())
                            .when(kind == self.filter, |s| {
                                s.bg(rgb(card)).text_color(rgb(accent))
                            })
                    }))
                    .child(
                        control(
                            if narrow { "标签库" } else { "浏览标签" },
                            Pick(picker::Action::Open),
                        )
                        .text_color(rgb(accent)),
                    )
                    .when(width >= 640., |s| {
                        s.child(control("快捷面板", SwitchWindow))
                    }),
            );
        }
        if total == 0 {
            let empty = self.searching.is_none()
                && !self.starred
                && self.criteria.restored.is_none()
                && self.filter == Kind::All
                && self.search.read(cx).value().is_empty();
            let tag_conflict = self.searching.is_none()
                && self.filter == Kind::Untagged
                && !self.criteria.tag_prefix().0.is_empty();
            return root
                .child(
                    div()
                        .m_auto()
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_color(rgb(muted))
                        .gap_2()
                        .when(empty, |s| {
                            s.child(div().text_color(rgb(ink)).child(if m.recording.active() {
                                "复制文字或图片后，卡片会出现在这里"
                            } else {
                                "还没有剪贴记录"
                            }))
                        })
                        .child(if self.searching.is_some() {
                            "正在查找…"
                        } else if tag_conflict {
                            "指定标签和「无标签」不能同时生效"
                        } else if self.starred
                            || self.criteria.restored.is_some()
                            || self.filter != Kind::All
                            || !self.search.read(cx).value().is_empty()
                        {
                            "没有匹配的记录"
                        } else {
                            "文本与 PNG 将明文保存在本机"
                        })
                        .when(empty && !m.recording.active(), |s| {
                            s.child(
                                line()
                                    .child(
                                        btn("开启记录", Record(RecordAction::Start))
                                            .bg(rgb(accent))
                                            .text_color(rgb(if theme == 0 {
                                                0xffffff
                                            } else {
                                                0x111827
                                            })),
                                    )
                                    .child(
                                        btn("保存当前剪贴板", SaveClipboard)
                                            .bg(rgb(card))
                                            .text_color(rgb(ink)),
                                    ),
                            )
                        })
                        .when(tag_conflict, |s| {
                            s.child(
                                line()
                                    .text_color(rgb(accent))
                                    .child(control("取消无标签筛选", Filter(Kind::All)))
                                    .child(control("移除标签条件", ClearTagFilter)),
                            )
                        })
                        .when(
                            !tag_conflict && m.recording.active() && self.searching.is_none(),
                            |s| s.child(btn("保存当前剪贴板", SaveClipboard)),
                        ),
                )
                .children(picker)
                .children(list_menu);
        }
        let shift = px((start as f64 * self.step - self.offset) as f32);
        let list = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .when(vertical, |s| s.flex_col())
            .map(|s| {
                let panel = cx.weak_entity();
                let previous = self.list_height;
                s.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, _, cx| {
                            let height = bounds.size.height;
                            if previous != Some(height) {
                                cx.defer(move |cx| {
                                    let _ = panel.update(cx, |p, cx| {
                                        p.list_height = Some(height);
                                        cx.notify();
                                    });
                                });
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
            })
            .on_scroll_wheel(cx.listener(move |p, e: &ScrollWheelEvent, _, cx| {
                if p.seek.dragging() || p.seek.number.is_some() || p.list_menu.is_some() {
                    return;
                }
                let d = e.delta.pixel_delta(px(p.wheel_line));
                let now = std::time::Instant::now();
                let delta = p.gesture.delta(
                    f32::from(d.x).into(),
                    f32::from(d.y).into(),
                    e.delta.precise(),
                    e.touch_phase,
                    now,
                );
                if delta == 0. || !delta.is_finite() {
                    return;
                }
                // A detent or residual touchpad motion is not an explicit
                // selection after a filtered edit, deletion or expired result.
                let target = scroll_target(p.offset, p.target, delta, p.extent, e.delta.precise());
                if target == p.offset && p.target == p.offset {
                    return;
                }
                if target != p.offset {
                    p.images.list_copy = None;
                }
                // Preserve momentum across detents, but never carry it through
                // a reversal, a touchpad takeover or a keyboard animation.
                if !p.following_wheel
                    || p.last_frame.is_none()
                    || (p.target - p.offset) * delta > 0.
                {
                    p.wheel_velocity = 0.;
                    p.last_frame = Some(now);
                }
                p.target = target;
                p.selection.finish_range();
                p.following_wheel = true;
                if e.delta.precise() {
                    p.offset = p.target;
                    p.last_frame = None;
                }
                cx.notify()
            }));
        root.child(
            list.children(
                visible
                    .iter()
                    .enumerate()
                    .filter_map(|(i, id)| self.cards.get(id).map(|row| (i + start, row)))
                    .map(|(i, r)| {
                        let id = r.id;
                        let selected = !self.location_missing && self.selected == i;
                        let picking = self.selection.mode == Mode::Picking;
                        let checked = self.selection.ids.contains(&id);
                        let kind = if r.image {
                            "图片"
                        } else if r.body.starts_with("https://") || r.body.starts_with("http://") {
                            "链接"
                        } else if r.body.contains("fn ") || r.body.contains("function ") {
                            "代码"
                        } else {
                            "文本"
                        };
                        let tools = || {
                            line()
                                .child(control("编辑", Edit(id, false)))
                                .child(control("标签", Edit(id, true)))
                                .child(control(
                                    if r.favorite { "★" } else { "☆" },
                                    Favorite(id, !r.favorite),
                                ))
                                .when(self.history && !r.image, |s| {
                                    let label = if let Some(until) = &r.expires {
                                        format!("撤销 · {until}")
                                    } else if r.shared {
                                        "撤销共享".into()
                                    } else {
                                        "共享给 MCP".into()
                                    };
                                    s.child(
                                        control(&label, Share(id, !r.shared))
                                            .when(r.shared, |s| s.text_color(rgb(accent))),
                                    )
                                })
                        };
                        let info = || {
                            line()
                                .text_size(px(12.))
                                .text_color(rgb(muted))
                                .when(
                                    !filtered
                                        || picking
                                        || single_line
                                        || (!vertical && self.step >= 238.),
                                    |s| s.child(r.time.clone()),
                                )
                                .when(filtered && !picking, |s| {
                                    s.child(control("定位", Locate(id)).text_color(rgb(accent)))
                                })
                                .when(
                                    !picking
                                        && (single_line
                                            || (self.history && !filtered)
                                            || (!vertical && (filtered || self.step > 235.))),
                                    |s| s.child(control("预览", Preview(id))),
                                )
                                .when(
                                    !vertical && shortcuts.contains(&i) && i - shortcuts.start < 9,
                                    |s| {
                                        s.child(
                                            div()
                                                .rounded_md()
                                                .px_1()
                                                .bg(rgba(0x78889822))
                                                .child(format!("Alt {}", i - shortcuts.start + 1)),
                                        )
                                    },
                                )
                        };
                        let hit = HighlightStyle {
                            background_color: Some(rgba((accent << 8) | 0x40).into()),
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        };
                        let tags = || {
                            let (labels, ranges) = self.matcher.card_tags(&r.tags);
                            let highlights = ranges.into_iter().map(|range| (range, hit));
                            let labels = SharedString::from(labels);
                            let text = StyledText::new(labels.clone()).with_highlights(highlights);
                            let layout = text.layout().clone();
                            div()
                                .text_color(rgb(accent))
                                .text_size(px(12.))
                                .truncate()
                                .when(!picking && !labels.is_empty(), |s| {
                                    s.on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                                            if e.modifiers != Modifiers::default() {
                                                return;
                                            }
                                            if let Ok(index) = layout.index_for_position(e.position)
                                                && let Some(tag) = tag_at(&labels, index)
                                            {
                                                cx.stop_propagation();
                                                w.prevent_default();
                                                p.browse_tag(id, tag, w, cx);
                                            }
                                        }),
                                    )
                                })
                                .child(text)
                        };
                        let preview = || {
                            let base = div().min_h_0().overflow_hidden().flex_1();
                            if !vertical && let Some(image) = self.images.get(id) {
                                return base
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(img(image.clone()).size_full());
                            }
                            let color = r
                                .body
                                .strip_prefix('#')
                                .filter(|v| v.len() == 6)
                                .and_then(|v| u32::from_str_radix(v, 16).ok());
                            base.when(!vertical, |s| s.pt_2().text_size(px(16.)))
                                .when_some(color, |s, c| {
                                    s.flex().items_center().gap_2().child(
                                        div()
                                            .size(px(if vertical { 18. } else { 34. }))
                                            .rounded_md()
                                            .bg(rgb(c)),
                                    )
                                })
                                .when(kind == "链接", |s| s.text_color(rgb(accent)))
                                .when(kind == "代码", |s| {
                                    s.font_family("monospace").text_size(px(13.))
                                })
                                .child({
                                    let text = if single_line {
                                        r.body
                                            .chars()
                                            .map(|c| if c.is_whitespace() { ' ' } else { c })
                                            .collect()
                                    } else {
                                        r.body.clone()
                                    };
                                    let ranges = self.matcher.highlights(&text);
                                    StyledText::new(text).with_highlights(
                                        ranges.into_iter().map(|range| (range, hit)),
                                    )
                                })
                        };
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .h(px(card_h))
                            .overflow_hidden()
                            .p_2()
                            .bg(gradient(surface))
                            .when(checked, |s| s.bg(rgba((accent << 8) | 0x29)))
                            .rounded_xl()
                            .border_1()
                            .border_color(rgba(edge))
                            .when(selected, |s| {
                                s.border_2()
                                    .border_color(rgb(accent))
                                    .shadow(vec![BoxShadow {
                                        color: rgba(glow).into(),
                                        offset: point(px(0.), px(1.)),
                                        blur_radius: px(9.),
                                        spread_radius: px(0.),
                                    }])
                            })
                            .hover(|s| s.border_color(rgb(accent)))
                            .cursor_pointer()
                            .when(vertical, |s| {
                                s.flex_row()
                                    .gap_2()
                                    .mb(px(6.))
                                    .when(i == start, |s| s.mt(shift))
                                    .when(picking, |s| {
                                        s.child(
                                            div()
                                                .flex_none()
                                                .size(px(20.))
                                                .my_auto()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded_md()
                                                .text_center()
                                                .border_1()
                                                .border_color(rgb(accent))
                                                .text_color(rgb(accent))
                                                .child(if checked { "✓" } else { " " }),
                                        )
                                    })
                                    .when_some(self.images.get(id), |s, image| {
                                        s.child(
                                            img(image.clone()).size(px(card_h - 22.)).rounded_md(),
                                        )
                                    })
                                    .when(single_line, |s| {
                                        s.items_center()
                                            .child(
                                                div()
                                                    .w(px(50.))
                                                    .flex_none()
                                                    .text_size(px(12.))
                                                    .text_color(rgb(muted))
                                                    .child(kind),
                                            )
                                            .child(preview().truncate().min_w_0())
                                            .child(tags().w(px(155.)).flex_none())
                                            .child(info().flex_none())
                                            .when(!picking, |s| {
                                                s.child(
                                                    tools().w(px(218.)).flex_none().justify_end(),
                                                )
                                            })
                                    })
                                    .when(!single_line, |s| {
                                        s.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .child(preview().truncate())
                                                .child(
                                                    line()
                                                        .justify_between()
                                                        .child(info().flex_none())
                                                        .child(tags().min_w_0())
                                                        .when(!picking, |s| {
                                                            s.child(tools().flex_none())
                                                        }),
                                                ),
                                        )
                                    })
                            })
                            .when(!vertical, |s| {
                                s.w(px((self.step - 10.) as f32))
                                    .mr(px(10.))
                                    .when(i == start, |s| s.ml(shift))
                                    .child(
                                        line()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_color(rgb(muted))
                                                    .text_size(px(12.))
                                                    .child(kind),
                                            )
                                            .child(tools()),
                                    )
                                    .child(preview())
                                    .child(tags())
                                    .child(info())
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                                    p.location_missing = false;
                                    p.selected = i;
                                    if p.history
                                        && (picking
                                            || e.modifiers.control
                                            || e.modifiers.platform
                                            || e.modifiers.shift)
                                    {
                                        p.trigger(
                                            Manage(Bulk::Toggle(id, e.modifiers.shift)),
                                            w,
                                            cx,
                                        );
                                    } else {
                                        p.trigger(Copy(id), w, cx)
                                    }
                                }),
                            )
                    }),
            ),
        )
        .children(picker)
        .children(list_menu)
    }
}

const TAG_KEYS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

// Keep both project prefixes and version suffixes visible. Only shorten
// the caption, never the name used by the page or the search query.
fn tag_caption(name: &str, fits: impl Fn(&str) -> bool) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if fits(name) {
        return name.to_owned();
    }
    let offsets: Vec<_> = name.grapheme_indices(true).map(|(i, _)| i).collect();
    let mut best = "…".to_owned();
    let (mut low, mut high) = (1, offsets.len());
    while low < high {
        let keep = low + (high - low) / 2;
        let head = &name[..offsets[keep / 2]];
        let tail = &name[offsets[offsets.len() - keep.div_ceil(2)]..];
        let candidate = format!("{head}…{tail}");
        if fits(&candidate) {
            best = candidate;
            low = keep + 1;
        } else {
            high = keep;
        }
    }
    best
}

// The menu stays one row high. Pack short labels together and give a
// long label its own page. Rendering and number keys use the same slots.
fn tag_page(names: &[String], selected: usize, width: f32) -> std::ops::Range<usize> {
    let budget = (width - 216.).clamp(92., 840.);
    let mut start = 0;
    let mut used = 0.;
    for (i, name) in names.iter().enumerate() {
        let label = 52.
            + name
                .chars()
                .map(|c| if c.is_ascii() { 9. } else { 15. })
                .sum::<f32>();
        if i > start && (i - start == TAG_KEYS.len() || used + label > budget) {
            if selected < i {
                return start..i;
            }
            start = i;
            used = 0.;
        }
        used += label;
    }
    start..names.len()
}

// Work from the rendered order: highlighted labels may have moved to the front.
fn tag_at(labels: &str, index: usize) -> Option<&str> {
    let before = labels.get(..index)?;
    let after = labels.get(index..)?;
    // The right half of a final glyph can resolve to the next caret
    // position, including the trailing separator.
    if after.is_empty() || after.starts_with(' ') {
        return before
            .rsplit(' ')
            .next()?
            .strip_prefix('#')
            .filter(|tag| !tag.is_empty());
    }
    let start = before.rfind(' ').map_or(0, |i| i + 1);
    let end = index + after.find(' ').unwrap_or(after.len());
    labels[start..end]
        .strip_prefix('#')
        .filter(|tag| !tag.is_empty())
}

fn wheel_line(setting: Option<&str>) -> f32 {
    match setting {
        Some("fine") => 21.,
        Some("fast") => 84.,
        _ => 42.,
    }
}

// Exact critically damped motion in logical pixels. A detent changes the
// destination without a step in velocity. Clamp after layout/extent changes
// so even a fast burst cannot overshoot the last visible row.
fn wheel_frame(current: f64, target: f64, velocity: &mut f64, elapsed: Duration) -> f64 {
    const RATE: f64 = 40.;
    let dt = elapsed.as_secs_f64().min(0.05);
    let distance = target - current;
    let decay = (-RATE * dt).exp();
    let slope = RATE * distance - *velocity;
    let next = target - (distance + slope * dt) * decay;
    *velocity = (*velocity + RATE * slope * dt) * decay;
    let bounded = next.clamp(current.min(target), current.max(target));
    if bounded == target || bounded != next {
        *velocity = 0.;
    }
    bounded
}

// Keyboard moves use a direct exponential approach.
fn ease(current: f64, target: f64, elapsed: Duration) -> f64 {
    let dt = elapsed.as_secs_f64().min(0.05);
    current + (target - current) * (1. - (-dt / 0.043).exp())
}

impl Panel {
    fn aligned_offset(&self, previous_step: f64) -> f64 {
        let left = self.selected as f64 * self.step;
        (self.target / previous_step * self.step)
            .clamp((left + self.step - self.span).max(0.).min(left), left)
            .min((self.ids.len() as f64 * self.step - self.span).max(0.))
    }

    fn shortcut_range(&self) -> std::ops::Range<usize> {
        self.shortcuts_at(self.offset)
    }

    fn shortcuts_at(&self, offset: f64) -> std::ops::Range<usize> {
        visible_centers(
            offset,
            self.span,
            self.step,
            self.card_gap(),
            self.ids.len(),
        )
    }
}

// A trailing margin isn't part of the card. Use the same center for
// selection, Alt labels and Alt dispatch, including on the vertical list.
fn visible_centers(
    offset: f64,
    span: f64,
    step: f64,
    gap: f64,
    count: usize,
) -> std::ops::Range<usize> {
    let center = (step - gap) * 0.5;
    let index = |edge: f64| (((edge - center) / step).ceil() as usize).min(count);
    let first = index(offset);
    let end = index(offset + span);
    if first == end && count > 0 && span > 0. {
        let nearest = (((offset + span * 0.5) / step) as usize).min(count - 1);
        return nearest..nearest + 1;
    }
    first..end
}

#[derive(Default)]
struct ScrollGesture {
    horizontal: Option<(bool, std::time::Instant)>,
}

impl ScrollGesture {
    fn delta(
        &mut self,
        x: f64,
        y: f64,
        precise: bool,
        phase: gpui::TouchPhase,
        now: std::time::Instant,
    ) -> f64 {
        use gpui::TouchPhase;
        if !precise || matches!(phase, TouchPhase::Started) {
            self.horizontal = None;
        }
        let previous = self.horizontal;
        if matches!(phase, TouchPhase::Ended) {
            self.horizontal = None;
        }
        if !x.is_finite() || !y.is_finite() || (x == 0. && y == 0.) {
            return 0.;
        }
        // On a diagonal, tiny changes in axis dominance can invert the
        // mapped delta. Require a clear turn, without filtering its pixels.
        let horizontal = match previous {
            Some((was_x, last)) if now.duration_since(last) < Duration::from_millis(120) => {
                if was_x {
                    y.abs() <= x.abs() * 1.5
                } else {
                    x.abs() > y.abs() * 1.5
                }
            }
            _ => x.abs() > y.abs(),
        };
        if precise && !matches!(phase, TouchPhase::Ended) {
            self.horizontal = Some((horizontal, now));
        }
        if horizontal { x } else { y }
    }
}

fn scroll_target(offset: f64, target: f64, delta: f64, extent: f64, precise: bool) -> f64 {
    // A touchpad gesture takes over from the visible position, not a pending wheel jump.
    let base = if precise || (target - offset) * delta > 0. {
        offset
    } else {
        target
    };
    (base - delta).clamp(0., extent)
}

#[cfg(test)]
mod tests {
    use super::{Duration, ListMove, ease, scroll_target, visible_centers};
    #[test]
    fn tag_caption_preserves_versions_and_graphemes() {
        use super::tag_caption;
        use unicode_segmentation::UnicodeSegmentation;
        let fits = |s: &str| s.graphemes(true).count() <= 5;
        assert_eq!(tag_caption("设计", fits), "设计");
        assert_eq!(tag_caption("知返交互设计评审稿", fits), "知返…审稿");
        assert_eq!(tag_caption("知返交互设计发布稿", fits), "知返…布稿");
        assert_eq!(tag_caption("👩‍💻e\u{301}12345🇨🇳2", fits), "👩‍💻e\u{301}…🇨🇳2");
        assert_eq!(tag_caption("xx", |_| false), "…");
        assert_eq!(tag_caption("abcdef", |s| s.len() <= 4), "…f");
    }

    #[test]
    fn tag_pages_keep_one_slot_per_label_at_all_widths() {
        let mut names = vec!["开发".to_string(); 20];
        names[3] = "很长的标签".repeat(20);
        assert_eq!(super::tag_page(&[], 0, 360.), 0..0);
        for width in [320., 360., 580., 1200., 1920.] {
            for i in 0..names.len() {
                let page = super::tag_page(&names, i, width);
                assert!(page.contains(&i));
                assert!(page.len() <= super::TAG_KEYS.len());
                assert_eq!(super::tag_page(&names, page.start, width), page);
            }
            assert_eq!(super::tag_page(&names, 3, width), 3..4);
        }
        assert_eq!(super::tag_page(&names, 5, 1920.), 4..13);
    }

    #[test]
    fn tag_hit_uses_rendered_label_order_and_utf8_boundaries() {
        let matcher = super::Search {
            text: "#blue".into(),
            ..Default::default()
        }
        .compile()
        .unwrap();
        let (labels, _) = matcher.card_tags("设计 blue");
        assert_eq!(super::tag_at(&labels, 1), Some("blue"));
        assert_eq!(super::tag_at(&labels, 5), Some("blue"));
        assert_eq!(super::tag_at(&labels, 6), Some("设计"));
        assert_eq!(super::tag_at(&labels, 8), None);
        assert_eq!(super::tag_at(&labels, 10), Some("设计"));
        assert_eq!(super::tag_at(&labels, 99), None);
    }

    #[test]
    fn navigation_clamps_each_step_before_reversing() {
        let replay = |keys: &[&str], last| {
            keys.iter().fold(0, |index, key| {
                ListMove::from_key(key, 6).unwrap().apply(index, last)
            })
        };
        assert_eq!(replay(&["up", "down"], 9), 1);
        assert_eq!(replay(&["end", "right", "left"], 9), 8);
        assert_eq!(replay(&["pagedown", "pagedown", "pageup"], 9), 3);
        assert_eq!(replay(&["end", "pageup", "home", "down"], 0), 0);
    }

    #[test]
    fn wheel_starts_gently_and_matches_across_frame_rates() {
        for fps in [30, 60, 90, 120, 144, 240] {
            let mut v = 0.;
            let mut pos = 0.;
            let dt = Duration::from_secs_f64(1. / fps as f64);
            for frame in 0..fps / 6 {
                let next = super::wheel_frame(pos, 300., &mut v, dt);
                assert!(next > pos && next <= 300.);
                if frame == 0 && fps >= 60 {
                    assert!(next < 45.);
                }
                pos = next;
            }
            assert!((pos - 297.073).abs() < 0.02, "{fps} Hz: {pos}");
        }
    }

    #[test]
    fn wheel_step_respects_pixels_and_never_overshoots() {
        use gpui::{ScrollDelta, point, px};
        for (setting, amount) in [
            (None, 126.),
            (Some("fine"), 63.),
            (Some("fast"), 252.),
            (Some("unknown"), 126.),
        ] {
            let line = px(super::wheel_line(setting));
            assert_eq!(
                ScrollDelta::Lines(point(0., 3.)).pixel_delta(line).y,
                px(amount)
            );
            assert_eq!(
                ScrollDelta::Pixels(point(px(0.), px(0.25)))
                    .pixel_delta(line)
                    .y,
                px(0.25)
            );
        }
        let mut v = 30000.;
        assert_eq!(
            super::wheel_frame(50., 51., &mut v, Duration::from_millis(12)),
            51.
        );
        assert_eq!(v, 0.);
        assert_eq!(super::wheel_frame(51., 0., &mut v, Duration::ZERO), 51.);
        assert!(super::wheel_frame(51., 0., &mut v, Duration::from_millis(8)) < 51.);
    }

    #[test]
    fn animation_duration_is_independent_of_refresh_rate() {
        for fps in [30, 60, 90, 120, 144, 240] {
            let elapsed = Duration::from_secs_f32(1. / fps as f32);
            let mut offset = 0.;
            for _ in 0..fps / 6 {
                offset = ease(offset, 300., elapsed);
            }
            assert!((offset - 293.78).abs() < 0.1, "{fps} Hz: {offset}");
        }
    }
    #[test]
    fn small_steps_and_duplicate_frames_do_not_snap_at_large_offsets() {
        let start = 27_500_000.;
        assert_eq!(ease(start, start + 100., Duration::ZERO), start);
        let next = ease(start, start + 2., Duration::from_millis(8));
        assert!(next > start && next < start + 0.5);
        assert_eq!(
            scroll_target(start, start, -0.25, start + 10., true),
            start + 0.25
        );
    }
    #[test]
    fn skip_slivers_on_both_sides_and_ignore_gaps() {
        assert_eq!(visible_centers(252., 1904., 275.65, 10., 100000), 1..8);
        assert_eq!(visible_centers(0., 1904., 275.65, 10., 100000), 0..7);
        assert_eq!(visible_centers(133., 275.65, 275.65, 10., 20), 1..2);
        assert_eq!(visible_centers(54., 180., 60., 6., 20), 1..4);
        assert_eq!(visible_centers(0., 180., 60., 6., 0), 0..0);
        assert_eq!(visible_centers(0., 20., 60., 6., 1), 0..1);
        assert_eq!(visible_centers(0., 2000., 60., 6., 2), 0..2);
    }
    #[test]
    fn diagonal_motion_keeps_its_axis_until_a_clear_turn() {
        use gpui::TouchPhase::*;
        let mut gesture = super::ScrollGesture::default();
        let start = std::time::Instant::now();
        let mut delta = |x, y, phase| gesture.delta(x, y, true, phase, start);
        assert_eq!(delta(-5., 4., Started), -5.);
        assert_eq!(delta(-4., 5., Moved), -4.);
        assert_eq!(delta(4., -5., Moved), 4.);
        assert_eq!(delta(1., -5., Moved), -5.);
        assert_eq!(delta(0., 0., Moved), 0.);
        assert_eq!(delta(5., -4., Ended), -4.);
        assert_eq!(delta(5., -4., Moved), 5.);
        assert_eq!(delta(4., -5., Started), -5.);
    }

    #[test]
    fn wheel_and_new_gestures_choose_their_own_axis() {
        use gpui::TouchPhase::Moved;
        let mut gesture = super::ScrollGesture::default();
        let start = std::time::Instant::now();
        let later = start + Duration::from_millis(150);
        assert_eq!(gesture.delta(0.25, -0.2, true, Moved, start), 0.25);
        assert_eq!(gesture.delta(0.2, -0.25, true, Moved, later), -0.25);
        assert_eq!(gesture.delta(5., -4., false, Moved, later), 5.);
        assert_eq!(gesture.delta(4., -5., true, Moved, later), -5.);
    }

    #[test]
    fn gestures_reverse_and_take_over_without_jumping() {
        assert_eq!(scroll_target(20., 100., -10., 300., false), 110.);
        assert_eq!(scroll_target(20., 100., 10., 300., false), 10.);
        assert_eq!(scroll_target(20., 100., -10., 300., true), 30.);
        assert_eq!(scroll_target(20., 100., 1000., 300., true), 0.);
        assert_eq!(scroll_target(20., 100., -1000., 300., false), 300.);
    }
}
