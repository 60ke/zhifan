use super::{Command, Panel};
use gpui::{AppContext, Context, Window};
use std::collections::HashSet;
use zhifan::{batch::Change, deletion::Review};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Off,
    Picking,
    Tags,
    Confirm,
    Saving,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Start,
    Cancel,
    Toggle(i64, bool),
    All,
    Tags,
    AskDelete,
    Apply(Change),
}

#[derive(Default)]
pub(super) struct Selection {
    pub mode: Mode,
    pub ids: HashSet<i64>,
    anchor: Option<i64>,
    preparing: Option<gpui::Task<()>>,
    pub review: Option<Review>,
}

impl Selection {
    fn cancel_review(&mut self) {
        self.preparing = None;
        self.review = None;
        self.mode = Mode::Picking;
    }
    pub fn reset(&mut self) {
        if self.mode != Mode::Saving {
            *self = Self::default();
        }
    }
    // Do not silently add new clipboard entries to a prior "Select all".
    pub fn reconcile(&mut self, visible: &[i64]) {
        if self.mode == Mode::Off || self.mode == Mode::Saving {
            return;
        }
        let old = self.ids.len();
        self.ids = visible
            .iter()
            .filter(|id| self.ids.contains(id))
            .copied()
            .collect();
        if self.ids.len() != old {
            self.anchor = None;
            self.cancel_review();
        }
    }
    fn toggle(&mut self, visible: &[i64], id: i64, range: bool) {
        if range
            && let Some(anchor) = self.anchor
            && let Some(a) = visible.iter().position(|i| *i == anchor)
            && let Some(b) = visible.iter().position(|i| *i == id)
        {
            self.ids.extend(&visible[a.min(b)..=a.max(b)]);
        } else {
            if !self.ids.insert(id) {
                self.ids.remove(&id);
            }
            self.anchor = Some(id);
        }
        self.mode = Mode::Picking;
    }
}

impl Panel {
    pub(super) fn manage(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use Action::*;
        if !self.history || self.selection.mode == Mode::Saving {
            return;
        }
        self.cancel_submit();
        self.focus.focus(w);
        self.message.clear();
        cx.notify();
        match action {
            Start => self.selection.mode = Mode::Picking,
            Cancel => match self.selection.mode {
                Mode::Tags | Mode::Confirm => self.selection.cancel_review(),
                _ => self.selection.reset(),
            },
            Toggle(id, range) => {
                if self.ids.get(self.selected) != Some(&id) {
                    let Some(index) = self.ids.iter().position(|i| *i == id) else {
                        return;
                    };
                    self.selected = index;
                }
                self.selection.toggle(&self.ids, id, range)
            }
            All => {
                if self.searching.is_some() {
                    self.message = "请等待搜索完成".into();
                    return;
                }
                self.selection.mode = Mode::Picking;
                self.selection.anchor = None;
                if self.selection.ids.len() == self.ids.len() {
                    self.selection.ids.clear();
                } else {
                    self.selection.ids = self.ids.iter().copied().collect();
                }
            }
            _ if self.selection.ids.is_empty() => self.message = "请先选择记录".into(),
            Tags => {
                self.selection.mode = Mode::Tags;
                self.tags.update(cx, |s, cx| {
                    s.set_value("", w, cx);
                    s.focus(w, cx);
                });
            }
            AskDelete => {
                if self.selection.mode != Mode::Picking {
                    return;
                }
                let ids = self.selection.ids.clone();
                let path = self.model.read(cx).db_path.clone();
                self.selection.mode = Mode::Confirm;
                self.selection.preparing = Some(cx.spawn(async move |weak, cx| {
                    let result = cx
                        .background_spawn(async move { Review::prepare(&path, &ids) })
                        .await;
                    let _ = weak.update(cx, |p, cx| {
                        match result {
                            Ok(plan) => p.selection.review = Some(plan),
                            Err(err) => {
                                p.selection.mode = Mode::Picking;
                                p.message = err.to_string();
                            }
                        }
                        cx.notify();
                    });
                }));
            }
            Apply(change) => {
                let mode = self.selection.mode;
                if !matches!(
                    (mode, change),
                    (Mode::Tags, Change::AddTags | Change::RemoveTags)
                        | (Mode::Confirm, Change::Delete)
                        | (Mode::Picking, Change::Favorite(_) | Change::Revoke)
                ) {
                    return;
                }
                let ids = self.selection.ids.clone();
                let path = self.model.read(cx).db_path.clone();
                let review = self.selection.review.take();
                let tags = if mode == Mode::Tags {
                    self.tags.read(cx).value().to_string()
                } else {
                    String::new()
                };
                self.selection.mode = Mode::Saving;
                let model = self.model.clone();
                cx.spawn(async move |weak, cx| {
                    let result = cx
                        .background_spawn(async move {
                            match (change, review) {
                                (Change::Delete, Some(plan)) => plan.confirm(&path, &ids),
                                (Change::Delete, None) => anyhow::bail!("请重新核对删除记录"),
                                _ => zhifan::History::apply_batch(&path, &ids, change, &tags),
                            }
                        })
                        .await;
                    let _ = weak.update(cx, |p, cx| {
                        match result {
                            Ok(n) => {
                                p.selection = Selection::default();
                                p.message = if change == Change::Delete {
                                    format!("已删除 {n} 条")
                                } else {
                                    format!("已更新 {n} 条")
                                };
                            }
                            Err(err) => {
                                p.selection.mode = if mode == Mode::Tags {
                                    Mode::Tags
                                } else {
                                    Mode::Picking
                                };
                                p.message = err.to_string();
                            }
                        }
                        cx.notify();
                    });
                    let _ = cx.update(|cx| model.update(cx, |_, cx| cx.notify()));
                })
                .detach();
            }
        }
    }
    pub(super) fn select_key(&self, key: &str, shift: bool) -> Option<Command> {
        let action = match key {
            "space" | "enter" => Action::Toggle(*self.ids.get(self.selected)?, shift),
            "t" => Action::Tags,
            "delete" | "backspace" => Action::AskDelete,
            "f" => Action::Apply(Change::Favorite(!shift)),
            _ => return None,
        };
        Some(Command::Manage(action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_uses_ids_and_new_rows_stay_unselected() {
        let mut selection = Selection::default();
        selection.toggle(&[4, 3, 2, 1], 2, false);
        selection.toggle(&[5, 4, 3, 2, 1], 4, true);
        assert_eq!(selection.ids, HashSet::from([4, 3, 2]));
        selection.mode = Mode::Confirm;
        selection.reconcile(&[6, 5, 4, 2, 1]);
        assert!(selection.mode == Mode::Picking);
        assert_eq!(selection.ids, HashSet::from([4, 2]));
        selection.reset();
        assert!(selection.ids.is_empty());
    }
}
