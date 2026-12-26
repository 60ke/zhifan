use super::{Command, Panel, merge::Merge};
use gpui::{AppContext, Context, Window};
use std::collections::HashSet;
use zhifan::{
    batch::Change,
    deletion::{Review, Undo},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Off,
    Picking,
    Tags,
    Confirm,
    Merging,
    Saving,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Start,
    Cancel,
    Toggle(i64, bool),
    Extend(usize),
    All,
    Tags,
    AskDelete,
    Combine,
    Format(Option<usize>),
    CopyMerged,
    Reversible,
    Restore,
    Apply(Change),
}

// One flag per step away from the anchor records whether this gesture
// added the row. Reversing never clears a previously checked row.
struct KeyboardRange {
    start: usize,
    tip: usize,
    added: Vec<bool>,
}

#[derive(Default)]
pub(super) struct Selection {
    pub mode: Mode,
    pub ids: HashSet<i64>,
    anchor: Option<i64>,
    range: Option<KeyboardRange>,
    preparing: Option<gpui::Task<()>>,
    pub review: Option<Review>,
    pub merge: Option<Merge>,
}

impl Selection {
    fn cancel_review(&mut self) {
        self.preparing = None;
        self.review = None;
        self.merge = None;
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
    pub fn finish_range(&mut self) {
        self.range = None;
    }

    pub(super) fn toggle_all(&mut self, visible: &[i64]) {
        self.finish_range();
        self.mode = Mode::Picking;
        self.anchor = None;
        if self.ids.len() == visible.len() {
            self.ids.clear();
        } else {
            self.ids = visible.iter().copied().collect();
        }
    }

    pub(super) fn extend(&mut self, visible: &[i64], from: usize, to: usize) {
        if from >= visible.len() || to >= visible.len() {
            return;
        }
        if self.range.as_ref().is_none_or(|r| r.tip != from) {
            self.mode = Mode::Picking;
            self.anchor = Some(visible[from]);
            self.ids.insert(visible[from]);
            self.range = Some(KeyboardRange {
                start: from,
                tip: from,
                added: Vec::new(),
            });
        }
        let range = self.range.as_mut().unwrap();
        while range.tip != to {
            let next = if to > range.tip {
                range.tip + 1
            } else {
                range.tip - 1
            };
            if next.abs_diff(range.start) > range.tip.abs_diff(range.start) {
                range.added.push(self.ids.insert(visible[next]));
            } else if range.added.pop() == Some(true) {
                self.ids.remove(&visible[range.tip]);
            }
            range.tip = next;
        }
    }

    pub(super) fn toggle(&mut self, visible: &[i64], id: i64, range: bool) {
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
    fn offer_undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        let timer = cx.spawn(async move |weak, cx| {
            loop {
                gpui::Timer::after(std::time::Duration::from_secs(1)).await;
                let keep = weak.update(cx, |p, cx| {
                    if p.undo
                        .as_ref()
                        .is_some_and(|(u, _)| u.remaining().is_zero())
                    {
                        p.undo = None;
                    }
                    if !p.hidden {
                        cx.notify();
                    }
                    p.undo.is_some()
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.undo = Some((undo, timer));
    }

    fn restore_delete(&mut self, cx: &mut Context<Self>) {
        if self.selection.mode != Mode::Off {
            return;
        }
        let Some((mut undo, _timer)) = self.undo.take() else {
            return;
        };
        let identities = undo.identities();
        self.selection.mode = Mode::Saving;
        let model = self.model.clone();
        cx.spawn(async move |weak, cx| {
            let (result, undo) = cx
                .background_spawn(async move { (undo.restore(), undo) })
                .await;
            let _ = weak.update(cx, |p, cx| {
                p.selection = Selection::default();
                match result {
                    Ok(n) => {
                        if let [(id, origin)] = identities.as_ref() {
                            p.reset_position(Some(super::Anchor {
                                id: *id,
                                origin: Some(origin.as_str().into()),
                                fraction: 0.5,
                            }));
                        }
                        p.recent_restore = Some(identities);
                        p.message = format!("已恢复 {n} 条 · 未共享");
                    }
                    Err(_) if undo.remaining().is_zero() => p.message = "撤销已超时".into(),
                    Err(_) => {
                        p.message = "恢复失败，未覆盖现有记录".into();
                        p.offer_undo(undo, cx);
                    }
                }
                cx.notify();
            });
            let _ = cx.update(|cx| model.update(cx, |_, cx| cx.notify()));
        })
        .detach();
    }

    pub(super) fn manage(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use Action::*;
        let editor_delete = action == Reversible && self.editing.is_some();
        if self.selection.mode == Mode::Saving
            || (!self.history && action != Restore && !editor_delete)
        {
            return;
        }
        if editor_delete {
            let Some(editor) = self.editing.as_mut() else {
                return;
            };
            if self.undo.is_some() || editor.dirty(cx) {
                return;
            }
            let Some(super::Prompt::Delete(plan)) = editor.prompt.take() else {
                return;
            };
            self.selection.ids = HashSet::from([editor.original.id()]);
            self.selection.review = Some(plan);
            self.selection.mode = Mode::Confirm;
        }
        self.cancel_submit();
        self.focus.focus(w);
        self.message.clear();
        cx.notify();
        if !matches!(action, Extend(_)) {
            self.selection.finish_range();
        }
        match action {
            Extend(index) => {
                self.selection.extend(&self.ids, self.selected, index);
                self.jump(index);
            }
            Restore => self.restore_delete(cx),
            Start => self.selection.mode = Mode::Picking,
            Cancel => match self.selection.mode {
                Mode::Tags | Mode::Confirm | Mode::Merging => self.selection.cancel_review(),
                _ => self.selection.reset(),
            },
            Toggle(id, range) => {
                if self.ids.get(self.selected) != Some(&id) {
                    let Some(index) = self.ids.iter().position(|i| *i == id) else {
                        return;
                    };
                    self.selected = index;
                }
                // Keep the range anchor and keyboard cursor together even if
                // the user picks a row in the middle of a wheel animation.
                self.stop_wheel();
                self.selection.toggle(&self.ids, id, range)
            }
            All => {
                // An unchanged filter can refresh in the background. Select
                // the displayed IDs now, never implicitly include later arrivals.
                if self.searching.is_some() && self.ids.is_empty() {
                    self.message = "请等待搜索完成".into();
                    return;
                }
                self.selection.toggle_all(&self.ids);
            }
            _ if self.selection.ids.is_empty() => self.message = "请先选择记录".into(),
            Tags => {
                self.selection.mode = Mode::Tags;
                self.tags.update(cx, |s, cx| {
                    s.set_value("", w, cx);
                    s.focus(w, cx);
                });
            }
            Combine => {
                if self.selection.mode != Mode::Picking {
                    return;
                }
                let ordered: Vec<_> = self
                    .ids
                    .iter()
                    .copied()
                    .filter(|id| self.selection.ids.contains(id))
                    .collect();
                if ordered.len() != self.selection.ids.len() {
                    self.message = "选择已变化，请重新核对".into();
                    return;
                }
                let origins = self.origins.clone();
                let path = self.model.read(cx).db_path.clone();
                self.selection.mode = Mode::Merging;
                self.selection.merge = Some(Merge::default());
                self.selection.preparing = Some(cx.spawn(async move |weak, cx| {
                    let result = cx
                        .background_spawn(async move {
                            zhifan::History::merge_parts(&path, &ordered, &origins)
                        })
                        .await;
                    let _ = weak.update(cx, |p, cx| {
                        match result {
                            Ok(parts) => {
                                if let Some(m) = &mut p.selection.merge {
                                    m.load(parts);
                                }
                            }
                            Err(e) => {
                                p.selection.cancel_review();
                                p.message = e.to_string();
                            }
                        }
                        cx.notify();
                    });
                }));
            }
            Format(separator) => {
                if let Some(merge) = &mut self.selection.merge {
                    merge.configure(separator);
                }
            }
            CopyMerged => {
                let Some(merge) = &self.selection.merge else {
                    return;
                };
                if !merge.ready() || merge.output.len() > zhifan::batch::MERGE_BYTES {
                    return;
                }
                let text = merge.output.to_string();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                self.model
                    .update(cx, |m, _| m.remember_copy(&super::Content::Text(text)));
                self.message = format!("已合并复制 {} 条", self.selection.ids.len());
                self.selection.reset();
            }
            AskDelete => {
                if self.selection.mode != Mode::Picking {
                    return;
                }
                let ids = self.selection.ids.clone();
                let origins = self.origins.clone();
                let path = self.model.read(cx).db_path.clone();
                self.selection.mode = Mode::Confirm;
                self.selection.preparing = Some(cx.spawn(async move |weak, cx| {
                    let result = cx
                        .background_spawn(async move {
                            Review::prepare_selection(&path, &ids, &origins)
                        })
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
            Apply(_) | Reversible => {
                let reversible = action == Reversible;
                if reversible && self.undo.is_some() {
                    return;
                }
                let change = if let Apply(change) = action {
                    change
                } else {
                    Change::Delete
                };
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
                let origins = self.origins.clone();
                let path = self.model.read(cx).db_path.clone();
                let review = self.selection.review.take();
                let before_save = origins.clone();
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
                                (Change::Delete, Some(plan)) if reversible => plan
                                    .delete_with_undo(&path, &ids)
                                    .map(|undo| (undo.count(), Some(undo))),
                                (Change::Delete, Some(plan)) => {
                                    plan.confirm(&path, &ids).map(|n| (n, None))
                                }
                                (Change::Delete, None) => anyhow::bail!("请重新核对删除记录"),
                                _ => zhifan::History::apply_batch(
                                    &path, &ids, change, &tags, &origins,
                                )
                                .map(|n| (n, None)),
                            }
                        })
                        .await;
                    let _ = weak.update(cx, |p, cx| {
                        match result {
                            Ok((n, undo)) => {
                                if editor_delete {
                                    p.finish_editor_delete();
                                }
                                if let Some(undo) = undo {
                                    p.offer_undo(undo, cx);
                                }
                                p.selection = Selection::default();
                                p.message = if change == Change::Delete {
                                    format!("已删除 {n} 条")
                                } else {
                                    format!("已更新 {n} 条")
                                };
                            }
                            Err(err) => {
                                // A refresh during Saving may already have replaced the
                                // displayed records. Never retry against those new identities.
                                if editor_delete
                                    || p.selection
                                        .ids
                                        .iter()
                                        .any(|&id| before_save.get(id) != p.origins.get(id))
                                {
                                    p.selection = Selection::default();
                                } else {
                                    p.selection.mode = if mode == Mode::Tags {
                                        Mode::Tags
                                    } else {
                                        Mode::Picking
                                    };
                                }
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
            "space" | "enter" => Action::Toggle(self.active_clip()?, shift),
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
    fn reverse_across_anchor_preserves_independent_picks() {
        let rows = [18, 14, 13, 9, 4, 2];
        let mut s = Selection::default();
        s.toggle(&rows, 4, false);
        s.extend(&rows, 2, 5);
        assert_eq!(s.ids, HashSet::from([13, 9, 4, 2]));
        s.extend(&rows, 5, 0);
        assert_eq!(s.ids, HashSet::from([18, 14, 13, 4]));
        s.extend(&rows, 0, 2);
        assert_eq!(s.ids, HashSet::from([13, 4]));
        s.finish_range();
        s.extend(&rows, 2, 3);
        s.extend(&rows, 3, 1);
        assert_eq!(s.ids, HashSet::from([14, 13, 4]));
    }

    #[test]
    fn every_range_endpoint_matches_original_picks_plus_interval() {
        let rows = [6, 12, 1, 5, 9];
        for mask in 0..(1 << rows.len()) {
            for start in 0..rows.len() {
                let mut s = Selection::default();
                for (i, &id) in rows.iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        s.toggle(&rows, id, false);
                    }
                }
                let original = s.ids.clone();
                let mut tip = start;
                for end in [start, 0, 4, 2, 2, 1, 3, start] {
                    s.extend(&rows, tip, end);
                    let mut expected = original.clone();
                    expected.extend(&rows[start.min(end)..=start.max(end)]);
                    assert_eq!(s.ids, expected);
                    tip = end;
                }
            }
        }
    }

    #[test]
    fn select_all_ends_range_and_clearing_does_not_reuse_its_anchor() {
        let rows = [8, 2, 9, 5];
        let mut s = Selection::default();
        s.extend(&rows, 1, 2);
        s.toggle_all(&rows);
        assert_eq!(s.ids, HashSet::from(rows));
        s.extend(&rows, 2, 1);
        assert_eq!(s.ids, HashSet::from(rows));
        s.toggle_all(&rows);
        assert!(s.ids.is_empty());
        s.toggle(&rows, 5, true);
        assert_eq!(s.ids, HashSet::from([5]));
    }

    #[test]
    fn refresh_keeps_only_original_visible_picks_after_select_all() {
        let mut s = Selection::default();
        s.toggle_all(&[6, 3, 1]);
        s.reconcile(&[7, 6, 3, 1]);
        assert_eq!(s.ids, HashSet::from([6, 3, 1]));
        s.reconcile(&[8, 7, 3, 1]);
        assert_eq!(s.ids, HashSet::from([3, 1]));
    }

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
