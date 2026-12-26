use super::{Action, Picker};
use crate::panel::{Command, Panel};
use gpui::*;
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use zhifan::tags::{self, Rename};

pub(super) struct Form {
    source: String,
    input: Entity<InputState>,
    checking: Option<Task<()>>,
    plan: Option<Rename>,
    saving: bool,
}

impl Picker {
    pub(super) fn rename_source(&self, cx: &App) -> Option<String> {
        if !self.can_manage {
            return None;
        }
        let catalog = self.data.as_ref()?;
        let query = self.input.read(cx).value();
        let query = query.trim().trim_start_matches('#');
        // F2 may arrive before the debounced filter returns. Resolve the
        // typed spelling against the full catalog, never a stale row index.
        if !query.is_empty() && catalog.iter().any(|tag| tag.name == query) {
            return Some(query.to_owned());
        }
        if let [name] = self.selected.as_slice()
            && catalog.iter().any(|t| &t.name == name)
            && (query.is_empty()
                || (self.filter.is_none()
                    && self.matches.iter().any(|&i| catalog[i].name == *name)))
        {
            return Some(name.clone());
        }
        None
    }
}

impl Panel {
    pub(super) fn rename_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.picker else {
            return;
        };
        view.submit = false;
        view.error.clear();
        if action == Action::Rename && view.rename.is_none() {
            let Some(source) = view.rename_source(cx) else {
                view.error = "请选择一个标签或输入准确拼写".into();
                return;
            };
            let input = cx.new(|cx| InputState::new(w, cx).placeholder("新标签名"));
            cx.subscribe_in(&input, w, |p, _, event, w, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    p.pick(Action::Check, w, cx);
                }
            })
            .detach();
            input.update(cx, |s, cx| s.focus(w, cx));
            view.rename = Some(Form {
                source,
                input,
                checking: None,
                plan: None,
                saving: false,
            });
            return;
        }
        let Some(form) = &mut view.rename else {
            return;
        };
        if form.saving {
            return;
        }
        let path = self.model.read(cx).db_path.clone();
        let source = form.source.clone();
        match action {
            Action::Cancel => {
                if form.plan.take().is_some() || form.checking.take().is_some() {
                    form.input.update(cx, |s, cx| s.focus(w, cx));
                } else {
                    view.rename = None;
                    view.input.update(cx, |s, cx| s.focus(w, cx));
                }
            }
            Action::Check if form.checking.is_none() && form.plan.is_none() => {
                let destination = form.input.read(cx).value().to_string();
                self.focus.focus(w);
                form.checking = Some(cx.spawn_in(w, async move |weak, cx| {
                    let result = cx
                        .background_spawn(
                            async move { Rename::prepare(&path, &source, &destination) },
                        )
                        .await;
                    let _ = weak.update_in(cx, |p, w, cx| {
                        let Some(v) = &mut p.picker else {
                            return;
                        };
                        let Some(f) = &mut v.rename else {
                            return;
                        };
                        f.checking = None;
                        match result {
                            Ok(plan) => f.plan = Some(plan),
                            Err(e) => {
                                v.error = e.to_string();
                                f.input.update(cx, |s, cx| s.focus(w, cx));
                            }
                        }
                        cx.notify();
                    });
                }));
            }
            Action::Commit => {
                let Some(plan) = form.plan.take() else {
                    return;
                };
                let destination = plan.destination().to_owned();
                form.saving = true;
                let model = self.model.clone();
                let alive = std::sync::Arc::downgrade(&view._lifetime);
                cx.spawn_in(w, async move |weak, cx| {
                    let result = cx
                        .background_spawn(async move { plan.confirm(&path) })
                        .await;
                    let _ = weak.update_in(cx, |p, w, cx| {
                        if alive.strong_count() == 0 {
                            return;
                        }
                        match result {
                            Ok(count) => {
                                p.picker = None;
                                p.focus.focus(w);
                                let (names, phrase) = p.criteria.tag_prefix();
                                if names.contains(&source.as_str()) {
                                    let mut updated = Vec::new();
                                    for name in names {
                                        let name = if name == source { &destination } else { name };
                                        if !updated.iter().any(|n| n == name) {
                                            updated.push(name.to_owned());
                                        }
                                    }
                                    if let Ok(query) = tags::query(&updated, phrase) {
                                        p.search = Panel::search_field(query, w, cx);
                                        p.search_changed(w, cx);
                                    }
                                }
                                p.message = format!("已更新 {count} 条记录的标签");
                            }
                            Err(e) => {
                                if let Some(v) = &mut p.picker
                                    && let Some(f) = &mut v.rename
                                {
                                    f.saving = false;
                                    f.input.update(cx, |s, cx| s.focus(w, cx));
                                    v.error = e.to_string();
                                }
                            }
                        }
                        cx.notify();
                    });
                    let _ = model.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            _ => {}
        }
    }
}

impl Form {
    pub(super) fn render(
        &self,
        btn: impl Fn(&str, Command) -> Div,
        accent: u32,
        muted: u32,
        error: &str,
    ) -> Div {
        let mut page = div()
            .flex()
            .flex_col()
            .gap_2()
            .h(px(246.))
            .id("rename-tag")
            .overflow_y_scroll();
        if self.saving {
            return div().p_3().child("正在更新标签…");
        }
        let title = match &self.plan {
            Some(p) if p.merging() => "合并到已有标签",
            _ => "重命名标签",
        };
        page = page
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(btn("‹ 返回", Command::Pick(Action::Cancel)))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(muted))
                    .child("范围为全部历史，按原拼写精确匹配，区分大小写。"),
            )
            .child(format!("原标签   #{}", self.source));
        if let Some(plan) = &self.plan {
            page = page
                .child(
                    div()
                        .text_color(rgb(accent))
                        .child(format!("新标签   #{}", plan.destination())),
                )
                .child(plan.summary())
                .child(
                    div().flex().child(
                        btn(
                            if plan.merging() {
                                "确认合并"
                            } else {
                                "确认改名"
                            },
                            Command::Pick(Action::Commit),
                        )
                        .text_color(rgb(accent))
                        .bg(rgba((accent << 8) | 0x20)),
                    ),
                );
        } else if self.checking.is_some() {
            page = page.child("正在核对影响范围…");
        } else {
            page = page
                .child(Input::new(&self.input).small())
                .child(div().flex().child(
                    btn("核对影响范围", Command::Pick(Action::Check)).text_color(rgb(accent)),
                ))
                .child(div().text_color(rgb(accent)).child(error.to_owned()));
        }
        div().child(page)
    }
}
