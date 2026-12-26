//! The history picker can also launch a separate reviewed rename.
mod rename;
use super::*;
use zhifan::tags::{self, Tag};

const PAGE: usize = 36;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Open,
    Rename,
    Check,
    Commit,
    Cancel,
    Toggle(usize),
    Unpick(usize),
    Clear,
    Page(usize),
    Apply,
}

pub(super) struct Picker {
    input: Entity<InputState>,
    selected: Vec<String>,
    phrase: Option<String>,
    data: Option<Arc<Vec<Tag>>>,
    matches: Vec<usize>,
    page: usize,
    error: String,
    _lifetime: Arc<()>,
    filter: Option<Task<()>>,
    submit: bool,
    can_manage: bool,
    rename: Option<rename::Form>,
}

impl Panel {
    fn open_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self
            .editing
            .as_ref()
            .map(|e| &e.tags)
            .or_else(|| (self.selection.mode == Mode::Tags).then_some(&self.tags))
            && field.read(cx).value().len() > 4096
        {
            self.message = "标签过长，请先缩短输入".into();
            return;
        }
        let (selected, phrase) = if let Some(editor) = &self.editing {
            (tags::edit_tags(&editor.tags.read(cx).value()), None)
        } else if self.selection.mode == Mode::Tags {
            (tags::edit_tags(&self.tags.read(cx).value()), None)
        } else {
            let (names, phrase) = self.criteria.tag_prefix();
            (
                names.into_iter().map(str::to_string).collect(),
                Some(phrase.to_owned()),
            )
        };
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("查找标签"));
        cx.subscribe_in(&input, w, |p, _, event, w, cx| match event {
            InputEvent::Change => {
                if let Some(view) = &mut p.picker {
                    view.submit = false;
                }
                p.filter_picker(w, cx)
            }
            InputEvent::PressEnter { .. } => p.submit_picker(w, cx),
            _ => (),
        })
        .detach();
        input.update(cx, |s, cx| s.focus(w, cx));
        self.cancel_submit();
        let path = self.model.read(cx).db_path.clone();
        let lifetime = Arc::new(());
        let alive = Arc::downgrade(&lifetime);
        self.picker = Some(Picker {
            input,
            selected,
            phrase,
            data: None,
            matches: vec![],
            page: 0,
            error: String::new(),
            _lifetime: lifetime,
            filter: None,
            submit: false,
            can_manage: self.history && self.editing.is_none() && self.selection.mode == Mode::Off,
            rename: None,
        });
        cx.spawn_in(w, async move |weak, cx| {
            let cancel = alive.clone();
            let result = cx
                .background_spawn(async move { tags::catalog(&path, cancel) })
                .await;
            let _ = weak.update_in(cx, |p, w, cx| {
                if alive.strong_count() == 0 {
                    return;
                }
                if let Some(view) = &mut p.picker {
                    match result {
                        Ok(data) => {
                            view.data = Some(Arc::new(data));
                            p.filter_picker(w, cx)
                        }
                        Err(e) => view.error = e.to_string(),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn submit_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.picker else { return };
        if view.filter.is_some() || view.data.is_none() {
            view.submit = true;
            return;
        }
        if !view.input.read(cx).value().trim().is_empty() {
            let Some(&index) = view.matches.get(view.page * PAGE) else {
                return;
            };
            let Some(label) = view.data.as_ref().and_then(|tags| tags.get(index)) else {
                return;
            };
            if !view.selected.contains(&label.name) {
                view.selected.push(label.name.clone());
            }
        }
        self.pick(Action::Apply, w, cx);
    }

    fn filter_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.picker else { return };
        let Some(data) = view.data.clone() else {
            return;
        };
        let query = view.input.read(cx).value();
        view.error.clear();
        view.page = 0;
        view.matches.clear();
        view.filter = Some(cx.spawn_in(w, async move |weak, cx| {
            if !query.is_empty() {
                Timer::after(Duration::from_millis(45)).await;
            }
            let result = cx
                .background_spawn(async move { tags::matching(&data, &query) })
                .await;
            let _ = weak.update_in(cx, |p, w, cx| {
                if let Some(view) = &mut p.picker {
                    match result {
                        Ok(ids) => view.matches = ids,
                        Err(e) => view.error = e.to_string(),
                    }
                    view.filter = None;
                    if std::mem::take(&mut view.submit)
                        && w.is_window_active()
                        && view.input.read(cx).focus_handle(cx).is_focused(w)
                    {
                        p.submit_picker(w, cx);
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn pick(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use self::Action::*;
        cx.notify();
        if matches!(action, Open) {
            self.open_picker(w, cx);
            return;
        }
        let Some(view) = &mut self.picker else { return };
        if view.rename.is_some() || matches!(action, Rename | Check | Commit) {
            self.rename_action(action, w, cx);
            return;
        }
        view.submit = false;
        match action {
            Open | Rename | Check | Commit => unreachable!(),
            Toggle(i) => {
                let Some(tag) = view.data.as_ref().and_then(|data| data.get(i)) else {
                    return;
                };
                if let Some(pos) = view.selected.iter().position(|name| name == &tag.name) {
                    view.selected.remove(pos);
                } else {
                    view.selected.push(tag.name.clone());
                }
                view.error.clear();
            }
            Unpick(i) => {
                if i < view.selected.len() {
                    view.selected.remove(i);
                }
                view.error.clear();
            }
            Clear => {
                view.selected.clear();
                view.error.clear();
            }
            Page(i) => view.page = i,
            Cancel | Apply => {
                let apply = matches!(action, Apply);
                if let Some(phrase) = &view.phrase {
                    self.focus.focus(w);
                    if apply {
                        match tags::query(&view.selected, phrase) {
                            Ok(query) => {
                                if !view.selected.is_empty() && self.filter == Kind::Untagged {
                                    self.filter = Kind::All;
                                }
                                self.search = Self::search_field(query, w, cx);
                                self.search_changed(w, cx);
                            }
                            Err(e) => {
                                view.error = e.to_string();
                                return;
                            }
                        }
                    }
                } else {
                    let field = if let Some(e) = &self.editing {
                        &e.tags
                    } else {
                        &self.tags
                    };
                    let value = view.selected.join(" ");
                    if apply && value.len() > 512 {
                        view.error = "标签超过 512 字节，请减少选择".into();
                        return;
                    }
                    field.update(cx, |s, cx| {
                        s.focus(w, cx);
                        let old = s.value();
                        if apply && tags::edit_tags(&old) != view.selected {
                            s.replace_text_in_range(
                                Some(0..old.encode_utf16().count()),
                                &value,
                                w,
                                cx,
                            );
                        }
                    });
                }
                self.picker = None;
            }
        }
    }
}

impl Picker {
    pub(super) fn render(
        &self,
        btn: impl Fn(&str, Command) -> Div,
        card: u32,
        accent: u32,
        muted: u32,
        narrow: bool,
    ) -> Div {
        use self::Action::*;
        if let Some(form) = &self.rename {
            return form.render(btn, accent, muted, &self.error);
        }
        let line = || div().flex().items_center().gap_2().flex_wrap();
        let chip = |label: &str, a| {
            btn(label, Command::Pick(a))
                .max_w_full()
                .truncate()
                .bg(rgb(card))
                .text_color(rgb(accent))
        };
        let start = (self.page * PAGE).min(self.matches.len());
        let end = (start + PAGE).min(self.matches.len());
        let pages = self.matches.len().div_ceil(PAGE);
        let title = if self.phrase.is_some() {
            "筛选标签"
        } else {
            "选择已有标签"
        };
        let apply = if self.phrase.is_some() {
            "应用筛选"
        } else {
            "填入标签"
        };
        // Keep the list in place while filtering or changing a selection.
        let rows = self
            .data
            .as_ref()
            .map_or(2, |data| data.len().min(PAGE).div_ceil(6).max(1));
        let mut page = div()
            .h(px(146. + rows as f32 * 40. + if narrow { 80. } else { 0. }))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                line()
                    .child(btn("‹ 取消", Command::Pick(Cancel)))
                    .child(title)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(105.))
                            .max_w(px(340.))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(card))
                            .border_1()
                            .border_color(rgba(0x8899aa60))
                            .child(
                                Input::new(&self.input)
                                    .small()
                                    .appearance(false)
                                    .cleanable(true),
                            ),
                    )
                    .child(chip(apply, Apply).border_1().border_color(rgb(accent)))
                    .when(!self.selected.is_empty(), |s| {
                        s.child(btn("清空选择", Command::Pick(Clear)))
                    }),
            )
            .child(
                line()
                    .text_size(px(12.))
                    .text_color(rgb(muted))
                    .child(if self.phrase.is_some() {
                        "全部历史 · 按原拼写计数，筛选忽略大小写"
                    } else {
                        "全部历史 · 按原拼写计数，填入后可继续编辑"
                    })
                    .when(self.can_manage, |s| {
                        s.child(btn("重命名 · F2", Command::Pick(Rename)).text_color(rgb(accent)))
                    })
                    .when(pages > 1, |s| {
                        s.when(self.page > 0, |s| {
                            s.child(btn(
                                "上一页",
                                Command::Pick(Page(self.page.saturating_sub(1))),
                            ))
                        })
                        .child(format!("{} / {}", self.page + 1, pages))
                        .when(self.page + 1 < pages, |s| {
                            s.child(btn("下一页", Command::Pick(Page(self.page + 1))))
                        })
                    }),
            );
        let mut list = div()
            .id(("picker-list", self.page))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if self.selected.is_empty() {
            list = list.child(
                div()
                    .h(px(28.))
                    .mb_2()
                    .text_size(px(13.))
                    .text_color(rgb(muted))
                    .child("点击标签可多选，Esc 取消"),
            );
        } else {
            list = list.child(
                line().mb_2().child("已选").children(
                    self.selected
                        .iter()
                        .enumerate()
                        .map(|(i, name)| chip(&format!("#{name}  ×"), Unpick(i))),
                ),
            );
        }
        if !self.error.is_empty() {
            page = page.child(div().text_color(rgb(accent)).child(self.error.clone()));
        }
        if self.data.is_none() || self.filter.is_some() {
            if self.error.is_empty() {
                list = list.child("正在查找标签…")
            }
        } else if let Some(data) = &self.data {
            if data.is_empty() {
                list = list.child("还没有标签。编辑记录时可直接输入新标签。")
            } else if self.matches.is_empty() {
                list = list.child("没有匹配的标签")
            } else {
                list = list.child(line().children(self.matches[start..end].iter().map(|&i| {
                    let tag = &data[i];
                    let checked = self.selected.contains(&tag.name);
                    btn(
                        &format!("#{}   {}", tag.name, tag.count),
                        Command::Pick(Toggle(i)),
                    )
                    .max_w_full()
                    .truncate()
                    .bg(rgb(card))
                    .border_1()
                    .border_color(rgba(0x77889932))
                    .when(checked, |s| {
                        s.text_color(rgb(accent))
                            .border_color(rgb(accent))
                            .bg(rgba((accent << 8) | 0x22))
                    })
                })));
            }
        }
        page.child(list)
    }
}
