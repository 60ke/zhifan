use super::*;
use gpui::prelude::FluentBuilder;
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use zhifan::Clip;

#[derive(Clone, Copy)]
enum Command {
    Home,
    Starred,
    ShowHistory,
    Settings,
    Record,
    Close,
    Back,
    Copy(i64),
    Favorite(i64),
    Edit(i64, bool),
    Save(bool),
    Remove(i64),
    Share(i64, bool),
    Mcp(bool),
    Set(&'static str, &'static str),
    Jump(usize),
}

pub struct Panel {
    model: Entity<Model>,
    history: bool,
    side: bool,
    starred: bool,
    settings: bool,
    search: Entity<InputState>,
    body: Entity<InputState>,
    tags: Entity<InputState>,
    editing: Option<i64>,
    confirm_delete: bool,
    images: std::collections::HashMap<i64, Arc<Image>>,
    rows: Vec<Clip>,
    selected: usize,
    offset: f32,
    target: f32,
    step: f32,
    extent: f32,
    focus: FocusHandle,
    message: String,
}
impl Panel {
    pub fn new(
        model: Entity<Model>,
        history: bool,
        side: bool,
        query: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("搜索剪贴板 · #标签"));
        search.update(cx, |s, cx| s.set_value(query, w, cx));
        let body = cx.new(|cx| InputState::new(w, cx).multi_line(true).rows(4));
        let tags = cx.new(|cx| InputState::new(w, cx).placeholder("添加标签，用空格分隔"));
        cx.subscribe_in(&search, w, |p, _, event, _, cx| match event {
            InputEvent::Change => {
                p.selected = 0;
                p.target = 0.;
                p.offset = 0.;
                p.refresh(cx)
            }
            InputEvent::PressEnter { .. } => {
                if let Some(row) = p.rows.first() {
                    p.act(Command::Copy(row.id), cx)
                }
            }
            _ => (),
        })
        .detach();
        cx.observe(&model, |p, _, cx| p.refresh(cx)).detach();
        let focus = cx.focus_handle();
        focus.focus(w);
        let mut p = Self {
            model,
            history,
            side,
            starred: false,
            settings: false,
            search,
            body,
            tags,
            editing: None,
            confirm_delete: false,
            images: Default::default(),
            rows: vec![],
            selected: 0,
            offset: 0.,
            target: 0.,
            step: 1.,
            extent: 0.,
            focus,
            message: String::new(),
        };
        p.refresh(cx);
        p
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let old = self.rows.get(self.selected).map(|r| r.id);
        match self
            .model
            .read(cx)
            .db
            .list(&self.search.read(cx).value(), self.starred)
        {
            Ok(rows) => {
                self.rows = rows;
                if self.selected > 0 {
                    self.selected = self
                        .rows
                        .iter()
                        .position(|r| Some(r.id) == old)
                        .unwrap_or(0);
                }
            }
            Err(e) => self.message = e.to_string(),
        }
        cx.notify();
    }
    fn act(&mut self, a: Command, cx: &mut Context<Self>) {
        self.message.clear();
        if let Err(e) = self.execute(a, cx) {
            self.message = e.to_string()
        }
        cx.notify()
    }
    fn execute(&mut self, a: Command, cx: &mut Context<Self>) -> anyhow::Result<()> {
        use Command::*;
        let model = self.model.clone();
        let db = &model.read(cx).db;
        match a {
            Copy(id) => {
                let content = if self.rows.iter().any(|r| r.id == id && r.image) {
                    let image = Image::from_bytes(ImageFormat::Png, db.png(id)?);
                    model.update(cx, |m, cx| m.output.write(&image, cx))?;
                    Content::Png(image)
                } else {
                    let body = db.body(id)?;
                    cx.write_to_clipboard(ClipboardItem::new_string(body.clone()));
                    Content::Text(body)
                };
                model.update(cx, |m, _| m.last = Some(content));
                self.message = "已复制".into();
                return Ok(());
            }
            Favorite(id) => db.favorite(id)?,
            Share(id, on) => {
                db.share(id, on)?;
            }
            Remove(id) => {
                if !self.confirm_delete {
                    self.confirm_delete = true;
                    return Ok(());
                }
                db.delete(id)?;
                self.editing = None
            }
            Save(new) => {
                let Some(id) = self.editing else {
                    return Ok(());
                };
                let body = self.body.read(cx).value();
                let tags = self.tags.read(cx).value();
                if new {
                    db.duplicate(id, &body, &tags)?;
                } else {
                    db.save(Some(id), &body, &tags)?;
                }
                self.editing = None;
                self.message = "已保存".into()
            }
            Mcp(on) => db.set("mcp", if on { "on" } else { "off" })?,
            Set(key, value) => {
                db.set(key, value)?;
                Theme::change(model.read(cx).mode(), None, cx);
                cx.refresh_windows()
            }
            Record => model.update(cx, |m, cx| {
                m.recording = !m.recording;
                m.status.clear();
                m.last = if m.recording { read(cx) } else { None };
            }),
            ShowHistory => {
                open(model, true, self.search.read(cx).value().to_string(), cx)?;
                return Ok(());
            }
            Settings => self.settings = true,
            Back => {
                self.settings = false;
                self.editing = None
            }
            Starred | Home => {
                self.starred = matches!(a, Starred);
                self.selected = 0;
                self.offset = 0.;
                self.target = 0.;
            }
            Jump(index) => {
                self.selected = index.min(self.rows.len().saturating_sub(1));
                self.target = (self.selected as f32 * self.step).min(self.extent);
                return Ok(());
            }
            Edit(..) | Close => unreachable!(),
        }
        model.update(cx, |_, cx| cx.notify());
        Ok(())
    }
    fn trigger(&mut self, a: Command, w: &mut Window, cx: &mut Context<Self>) {
        if let Command::Edit(id, tag) = a {
            let Some(row) = self.rows.iter().find(|r| r.id == id) else {
                return;
            };
            let Ok(text) = self.model.read(cx).db.body(id) else {
                self.message = "读取失败".into();
                cx.notify();
                return;
            };
            self.body.update(cx, |s, cx| s.set_value(text, w, cx));
            self.tags
                .update(cx, |s, cx| s.set_value(row.tags.clone(), w, cx));
            self.confirm_delete = false;
            self.editing = Some(id);
            self.message.clear();
            if tag { &self.tags } else { &self.body }.update(cx, |s, cx| s.focus(w, cx));
            cx.notify()
        } else if matches!(a, Command::Close) {
            w.remove_window()
        } else {
            self.focus.focus(w);
            self.act(a, cx)
        }
    }
}

use Command::*;
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let (bg, card, ink, muted, accent) = [
            (0xeaf3fd, 0xffffff, 0x18263a, 0x526783, 0x116cdd),
            (0x241e51, 0x383164, 0xffffff, 0xc9c6f0, 0xe3aeff),
            (0x0c1014, 0x191f24, 0xf4f8fc, 0xacc0ce, 0x4bf7be),
        ][m.theme()];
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
                .child(label.to_owned())
        };
        let line = || div().flex().items_center().gap_1();
        let root = div()
            .size_full()
            .bg(rgb(bg))
            .text_color(rgb(ink))
            .text_size(px(14.))
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                let key = e.keystroke.key.as_str();
                if key == "escape" {
                    if p.settings || p.editing.is_some() {
                        p.trigger(Back, w, cx)
                    } else if !p.focus.is_focused(w) {
                        p.focus.focus(w)
                    } else {
                        w.minimize_window()
                    }
                    return;
                }
                if !p.focus.is_focused(w) || p.settings || p.editing.is_some() {
                    return;
                }
                if let Some(r) = p.rows.get(p.selected) {
                    let action = match key {
                        "left" | "up" => Jump(p.selected.saturating_sub(1)),
                        "right" | "down" => Jump(p.selected + 1),
                        "home" => Jump(0),
                        "enter" => Copy(r.id),
                        "e" => Edit(r.id, false),
                        "t" => Edit(r.id, true),
                        _ => return,
                    };
                    p.trigger(action, w, cx)
                }
            }));
        let msg = if self.message.is_empty() {
            &m.status
        } else {
            &self.message
        };
        let root = root.when(!msg.is_empty() && self.editing.is_some(), |s| {
            s.child(msg.clone())
        });
        if self.settings {
            let mcp = m.db.setting("mcp").as_deref() == Some("on");
            let mut page = div()
                .id("settings")
                .overflow_y_scroll()
                .flex_1()
                .p_2()
                .child(
                    line()
                        .child(btn("‹ 返回", Back))
                        .child("知返设置")
                        .child(msg.clone()),
                );
            for (title, key, items) in [
                ("主题", "theme", &["雾白", "浮岛", "夜航"][..]),
                ("停靠 · 重开生效", "edge", &["底部", "顶部", "左侧", "右侧"]),
                ("面板占比", "ratio", &["0.29", "0.22", "0.35"]),
            ] {
                let current = m.db.setting(key).unwrap_or_else(|| items[0].into());
                page = page.child(line().flex_wrap().child(title).children(items.iter().map(
                    |&v| {
                        btn(v, Set(key, v))
                            .when(current == v, |s| s.bg(rgb(card)).text_color(rgb(accent)))
                    },
                )));
            }
            return root.child(
                page.child(
                    line()
                        .flex_wrap()
                        .child(btn(if mcp { "关闭 MCP" } else { "启用 MCP" }, Mcp(!mcp)))
                        .child("本机 stdio · 只读手动共享的文本，所有本机客户端可查。"),
                )
                .child("开启记录后，本次运行中新复制的文本与 PNG 将明文保存到本地，包括可能的敏感信息。"),
            );
        }
        if let Some(id) = self.editing {
            return root.child(
                div()
                    .id("editor")
                    .overflow_y_scroll()
                    .flex_1()
                    .child(
                        line()
                            .flex_wrap()
                            .child(btn("取消", Back))
                            .child(btn("保存", Save(false)).text_color(rgb(accent)))
                            .child(btn("另存为新记录", Save(true)))
                            .child(
                                btn(
                                    if self.confirm_delete {
                                        "确认永久删除"
                                    } else {
                                        "删除"
                                    },
                                    Remove(id),
                                )
                                .text_color(rgb(0xe04248)),
                            ),
                    )
                    .child(Input::new(&self.body).h(px(100.)))
                    .child(Input::new(&self.tags).small())
                    .child("保存修改会撤销本条 MCP 共享"),
            );
        }
        let vertical = self.side || self.history;
        let size = w.viewport_size();
        let height = f32::from(size.height);
        let width = f32::from(size.width);
        let span = if vertical {
            height - if self.side { 92. } else { 56. }
        } else {
            width - 16.
        };
        let card_h = if vertical {
            if self.history { 90. } else { 80. }
        } else {
            (height - 60.).max(135.)
        };
        self.step = if vertical {
            card_h + 6.
        } else {
            card_h * 1.05 + 10.
        };
        self.extent = (self.rows.len() as f32 * self.step - span).max(0.);
        self.target = self.target.clamp(0., self.extent);
        if (self.target - self.offset).abs() > 0.6 {
            self.offset += (self.target - self.offset) * 0.32;
            w.request_animation_frame()
        } else {
            self.offset = self.target
        }
        self.offset = self.offset.min(self.extent);
        let start = (self.offset / self.step) as usize;
        let total = self.rows.len();
        let n = (span / self.step).ceil() as usize + 1;
        let visible = &self.rows[start.min(total)..(start + n).min(total)];
        self.images
            .retain(|id, _| visible.iter().any(|r| r.id == *id));
        for row in visible.iter().filter(|r| r.image) {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.images.entry(row.id)
                && let Ok(data) = m.db.png(row.id)
            {
                entry.insert(Arc::new(Image::from_bytes(ImageFormat::Png, data)));
            }
        }
        let position = format!("{}/{}", (start + 1).min(total), total);
        let ruler = line()
            .child(btn("↤", Jump(0)))
            .children((0..12).map(|i| {
                let index = i * total.saturating_sub(1) / 11;
                div()
                    .w(px(10.))
                    .h(px(18.))
                    .pt(px(7.))
                    .cursor_pointer()
                    .child(div().h(px(4.)).rounded_sm().bg(rgb(
                        if total > 0 && i * total <= start * 12 {
                            accent
                        } else {
                            muted
                        },
                    )))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, w, cx| p.trigger(Jump(index), w, cx)),
                    )
            }))
            .child(position);
        let compact = self.side || width < 880.;
        let search = line()
            .flex_1()
            .when(!compact, |s| s.max_w(px(410.)))
            .child(Input::new(&self.search).small());
        let tabs = || {
            line()
                .child(
                    btn("全部", Home)
                        .when(!self.starred, |s| s.bg(rgb(card)).text_color(rgb(accent))),
                )
                .child(
                    btn("收藏", Starred)
                        .when(self.starred, |s| s.bg(rgb(card)).text_color(rgb(accent))),
                )
                .when(!self.history, |s| s.child(btn("全部历史", ShowHistory)))
        };
        let actions = line()
            .child(btn(
                if m.recording {
                    "暂停"
                } else {
                    "开启记录"
                },
                Record,
            ))
            .child(btn("设置", Settings))
            .child(btn("×", Close));
        let top = line()
            .justify_between()
            .child(img(m.icon.clone()).size(px(28.)))
            .when(!compact, |s| {
                s.child(ruler)
                    .child(div().text_color(rgb(accent)).child(msg.clone()))
            })
            .child(search)
            .when(!compact, |s| s.child(tabs()))
            .child(actions);
        let mut root = root.child(top);
        if compact {
            root = root.child(line().child(tabs()).child(msg.clone()))
        }
        if total == 0 {
            return root.child(div().m_auto().text_color(rgb(muted)).child(
                if self.starred || !self.search.read(cx).value().is_empty() {
                    "没有匹配的记录"
                } else {
                    "开启记录后，复制文本或 PNG 即可在这里查看 · 内容以明文保存在本机"
                },
            ));
        }
        let shift = px(start as f32 * self.step - self.offset);
        let list = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .when(vertical, |s| s.flex_col())
            .on_scroll_wheel(cx.listener(move |p, e: &ScrollWheelEvent, _, cx| {
                let d = e.delta.pixel_delta(px(42.));
                let delta = f32::from(if d.x.abs() > d.y.abs() { d.x } else { d.y });
                if (p.target - p.offset) * delta > 0. {
                    p.target = p.offset
                }
                p.target = (p.target - delta).clamp(0., p.extent);
                let first = (p.target / p.step).floor() as usize;
                let last = ((p.target + span) / p.step).ceil() as usize;
                p.selected = p
                    .selected
                    .clamp(first, last.saturating_sub(1).max(first))
                    .min(p.rows.len().saturating_sub(1));
                if e.delta.precise() {
                    p.offset = p.target
                }
                cx.notify()
            }));
        root.child(
            list.children(
                self.rows
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(n)
                    .map(|(i, r)| {
                        let id = r.id;
                        let selected = self.selected == i;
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
                                .child(btn("编辑", Edit(id, false)))
                                .child(btn("标签", Edit(id, true)))
                                .child(btn(if r.favorite { "★" } else { "☆" }, Favorite(id)))
                                .when(self.history && !r.image, |s| {
                                    s.child(btn(
                                        if r.shared {
                                            "撤销共享"
                                        } else {
                                            "共享给 MCP"
                                        },
                                        Share(id, !r.shared),
                                    ))
                                })
                        };
                        let info = || {
                            line()
                                .text_size(px(12.))
                                .text_color(rgb(muted))
                                .child(kind)
                                .child(r.time.clone())
                        };
                        let tags = || {
                            div()
                                .text_color(rgb(accent))
                                .text_size(px(12.))
                                .truncate()
                                .child(
                                    r.tags
                                        .split_whitespace()
                                        .map(|t| format!("#{t} "))
                                        .collect::<String>(),
                                )
                        };
                        let preview = || {
                            let base = div().min_h_0().overflow_hidden().flex_1();
                            if let Some(image) = self.images.get(&id) {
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
                                    s.child(div().size(px(42.)).rounded_md().bg(rgb(c)))
                                })
                                .when(kind == "链接", |s| s.text_color(rgb(accent)))
                                .when(kind == "代码", |s| {
                                    s.font_family("monospace").text_size(px(13.))
                                })
                                .child(r.body.clone())
                        };
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .h(px(card_h))
                            .p_2()
                            .bg(rgb(card))
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(if selected { accent } else { bg }))
                            .hover(|s| s.border_color(rgb(accent)))
                            .cursor_pointer()
                            .when(vertical, |s| {
                                s.mb(px(6.))
                                    .when(i == start, |s| s.mt(shift))
                                    .child(preview().truncate())
                                    .child(
                                        line()
                                            .justify_between()
                                            .child(info())
                                            .child(tags())
                                            .child(tools()),
                                    )
                            })
                            .when(!vertical, |s| {
                                s.w(px(self.step - 10.))
                                    .mr(px(10.))
                                    .when(i == start, |s| s.ml(shift))
                                    .child(line().justify_between().child(kind).child(tools()))
                                    .child(preview())
                                    .child(tags())
                                    .child(info())
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, w, cx| {
                                    p.selected = i;
                                    p.trigger(Copy(id), w, cx)
                                }),
                            )
                    }),
            ),
        )
    }
}
