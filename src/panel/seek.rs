//! Position within the visible search results. Seeking must never run Copy.
use super::{Anchor, Panel};
use gpui::{prelude::FluentBuilder, *};
use std::{cell::Cell, rc::Rc};

// The hit test and both ends of the painted rail share this inset.
const INSET: f32 = 8.;

struct Drag {
    bounds: Bounds<Pixels>,
    original: Option<Anchor>,
    missing: bool,
}

#[derive(Default)]
pub(super) struct Seek {
    drag: Option<Drag>,
    pub number: Option<String>,
    by_id: bool,
    waiting: bool,
    invalid_paste: bool,
}

fn index(x: f32, width: f32, count: usize) -> Option<usize> {
    if count == 0 || width <= 0. {
        return None;
    }
    // Leave room for the thumb at both ends.
    let fraction = ((x - INSET) / (width - 2. * INSET).max(1.)).clamp(0., 1.);
    Some((fraction as f64 * (count - 1) as f64).round() as usize)
}

fn parse(value: &str, count: usize) -> Option<usize> {
    value
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
        .filter(|&i| i < count)
}

fn resolve(value: &str, by_id: bool, ids: &[i64]) -> Option<usize> {
    if !by_id {
        return parse(value, ids.len());
    }
    let id = value.parse::<i64>().ok()?;
    ids.iter().position(|v| *v == id)
}

impl Seek {
    fn replace_number(&mut self, text: Option<&str>) {
        let Some(value) = &mut self.number else {
            return;
        };
        // Never let a failed paste submit the previous number on Enter.
        self.waiting = false;
        value.clear();
        let digits = text.unwrap_or_default().trim();
        self.invalid_paste =
            !(1..=20).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit());
        if !self.invalid_paste {
            value.push_str(digits);
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Panel {
    pub(super) fn center_on(&mut self, index: usize) {
        if index >= self.ids.len() {
            return;
        }
        self.selection.finish_range();
        self.selected = index;
        self.following_wheel = false;
        self.last_frame = None;
        self.location_missing = false;
        // Fresh results may arrive before layout recalculates the scroll extent.
        let extent = (self.ids.len() as f64 * self.step - self.span).max(0.);
        self.target = ((index as f64 + 0.5) * self.step - self.span / 2.).clamp(0., extent);
        self.offset = self.target;
    }

    fn drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = &self.seek.drag else {
            return;
        };
        if let Some(i) = index(
            (x - drag.bounds.left()).into(),
            drag.bounds.size.width.into(),
            self.ids.len(),
        ) {
            self.center_on(i);
            cx.notify();
        }
    }

    pub fn begin_number(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ids.is_empty() && self.searching.is_none() {
            return;
        }
        self.cancel_submit();
        self.stop_wheel();
        self.focus.focus(w);
        self.seek.clear();
        self.seek.number = Some(String::new());
        cx.notify();
    }

    pub(super) fn finish_number(&mut self) {
        if std::mem::take(&mut self.seek.waiting)
            && let Some(value) = &self.seek.number
            && let Some(i) = resolve(value, self.seek.by_id, &self.ids)
        {
            self.seek.clear();
            self.center_on(i);
        }
    }

    pub(super) fn paste_number(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        self.seek.replace_number(text.as_deref());
        cx.notify();
    }

    pub fn seek_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.seek.dragging() {
            if key == "escape"
                && let Some(drag) = self.seek.drag.take()
            {
                if let Some(anchor) = drag.original
                    && anchor.matches(&self.model.read(cx).db)
                    && let Some(i) = self.row_index(anchor.id)
                {
                    self.selected = i;
                    self.location_missing = drag.missing;
                    self.target =
                        (self.card_center(i) - anchor.fraction * self.span).clamp(0., self.extent);
                    self.offset = self.target;
                } else {
                    self.location_missing = true;
                    self.message = "原记录已删除或不再匹配，请重新选择".into();
                }
            }
        } else if let Some(value) = &mut self.seek.number {
            match key {
                "escape" => self.seek.clear(),
                "i" => {
                    self.seek.waiting = false;
                    self.seek.by_id = !self.seek.by_id;
                }
                "delete" => {
                    self.seek.waiting = false;
                    self.seek.invalid_paste = false;
                    value.clear();
                }
                "backspace" => {
                    self.seek.invalid_paste = false;
                    self.seek.waiting = false;
                    value.pop();
                }
                "enter" => {
                    self.seek.waiting = !value.is_empty();
                    if self.searching.is_none() {
                        self.finish_number();
                    }
                }
                _ if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() && value.len() < 20 => {
                    self.seek.waiting = false;
                    self.seek.invalid_paste = false;
                    value.push_str(key)
                }
                _ => return,
            }
        }
        cx.notify();
    }

    pub fn number_bar(
        &self,
        value: &str,
        narrow: bool,
        accent: u32,
        card: u32,
        cx: &Context<Self>,
    ) -> Div {
        let allowed = resolve(value, self.seek.by_id, &self.ids).is_some();
        let button = |label: &'static str, key: &'static str| {
            div()
                .px_2()
                .py_1()
                .cursor_pointer()
                .rounded_md()
                .bg(rgb(card))
                .text_color(rgb(accent))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        cx.stop_propagation();
                        p.seek_key(key, cx);
                    }),
                )
        };
        let prompt = if self.seek.invalid_paste {
            "请粘贴纯数字".into()
        } else if value.is_empty() {
            if self.seek.by_id {
                "输入或粘贴 ID".into()
            } else {
                "输入或粘贴序号".into()
            }
        } else {
            format!("{value}▏")
        };
        let compact = narrow && !value.is_empty();
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .when(compact, |s| s.gap_1())
            .text_size(px(13.))
            .child(button("取消", "escape"))
            .child(button(
                if self.seek.by_id {
                    "按序号"
                } else {
                    "按 ID"
                },
                "i",
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(200.))
                    .when(compact, |s| s.text_size(px(12.)))
                    .rounded_md()
                    .bg(rgb(card))
                    .px_2()
                    .py_1()
                    .text_color(rgb(accent))
                    .child(prompt),
            )
            .when(
                !compact || (self.ids.is_empty() && self.searching.is_none()),
                |s| {
                    s.child(if self.searching.is_some() {
                        "查找中".to_owned()
                    } else if self.ids.is_empty() {
                        "无结果".to_owned()
                    } else if self.seek.by_id {
                        "本地 ID".to_owned()
                    } else {
                        format!("1 – {}", self.ids.len())
                    })
                },
            );
        if self.searching.is_some() && self.seek.waiting {
            row = row.child("等待定位");
        } else if allowed || (self.searching.is_some() && !value.is_empty()) {
            row = row.child(button(if compact { "跳转" } else { "跳转 ↵" }, "enter"));
        } else if !value.is_empty() && !self.ids.is_empty() {
            row = row.child(if compact && self.seek.by_id {
                "无匹配"
            } else if self.seek.by_id {
                "当前无匹配"
            } else {
                "超出范围"
            });
        }
        row
    }

    pub fn seek_events(&self, root: Div, cx: &Context<Self>) -> Div {
        let release = |p: &mut Panel, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Panel>| {
            if p.seek.dragging() {
                p.drag_to(e.position.x, cx);
                p.seek.clear();
                cx.stop_propagation();
                cx.notify();
            }
        };
        root.on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
            if !p.seek.dragging() {
                return;
            }
            if e.dragging() {
                p.drag_to(e.position.x, cx);
            } else {
                p.seek.clear();
                cx.notify();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(release))
        .on_mouse_up_out(MouseButton::Left, cx.listener(release))
    }

    pub fn track(&self, width: f32, theme: usize, cx: &Context<Self>) -> Div {
        let (rail, tick, accent) = match theme {
            1 => (0xb29bf69a, 0xd0bfffaa, 0xcb9bff),
            2 => (0x43edbfb0, 0x46efbfbb, 0x45fac3),
            _ => (0x91acd18c, 0x83a0c683, 0x1386ff),
        };
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let rect = bounds.clone();
        let active = self.seek.dragging();
        let fraction = if self.ids.is_empty() || self.location_missing {
            None
        } else {
            Some(self.selected as f32 / self.ids.len().saturating_sub(1).max(1) as f32)
        };
        div()
            .w(px(width))
            .h(px(24.))
            .flex_none()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                    if p.ids.is_empty() {
                        return;
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                    p.cancel_submit();
                    p.focus.focus(w);

                    p.seek.drag = Some(Drag {
                        bounds: bounds.get(),
                        original: p.ids.get(p.selected).map(|&id| p.navigation_anchor(id, cx)),
                        missing: p.location_missing,
                    });
                    p.drag_to(e.position.x, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, _| {
                        rect.set(b);
                        let left = b.left() + px(INSET);
                        let y = b.top() + b.size.height / 2.;
                        let span = b.size.width - px(2. * INSET);
                        let x = left + span * fraction.unwrap_or(0.);
                        let mut paint = |x, y, width, height, color, r| {
                            w.paint_quad(
                                fill(Bounds::new(point(x, y), size(width, height)), color)
                                    .corner_radii(px(r)),
                            )
                        };
                        let intervals = (f32::from(span) / if theme == 2 { 9. } else { 19. })
                            .round()
                            .max(3.) as usize;
                        for i in 0..=intervals {
                            let at = left + span * (i as f32 / intervals as f32);
                            let h = if i % 5 == 0 { 7. } else { 4. };
                            paint(at, y - px(h / 2.), px(1.), px(h), rgba(tick), 0.);
                        }
                        paint(left, y - px(1.), span, px(2.), rgba(rail), 1.);
                        if fraction.is_none() {
                            return;
                        }
                        if theme == 1 {
                            paint(left, y - px(3.), x - left, px(6.), rgba(0xad74ff42), 3.);
                        }
                        paint(left, y - px(1.), x - left, px(2.), rgb(accent), 1.);
                        if theme == 2 {
                            let r = px(if active { 8. } else { 7. });
                            let mut marker = PathBuilder::fill();
                            marker.move_to(point(x - r, y - px(5.)));
                            marker.line_to(point(x + r, y - px(5.)));
                            marker.line_to(point(x, y + r));
                            marker.line_to(point(x - r, y - px(5.)));
                            if let Ok(path) = marker.build() {
                                w.paint_path(path, rgb(accent));
                            }
                        } else {
                            let r = if active { 7. } else { 6. };
                            let mut dot = |r: f32, color| {
                                paint(x - px(r), y - px(r), px(2. * r), px(2. * r), color, r)
                            };
                            if theme == 1 {
                                for extra in [8., 5., 3.] {
                                    dot(r + extra, rgba(0xad6dff32));
                                }
                                dot(r, rgb(0xffffff));
                                dot(r - 1.5, rgb(accent));
                            } else {
                                dot(r, rgb(accent));
                            }
                        }
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{index, parse, resolve};
    #[test]
    fn pasting_replaces_the_whole_number_and_cancels_pending_jumps() {
        let mut seek = super::Seek {
            number: Some("9".into()),
            by_id: true,
            ..Default::default()
        };
        for text in [
            None,
            Some(" "),
            Some("-1"),
            Some("1\n2"),
            Some("ID: 3"),
            Some("１"),
            Some("123456789012345678901"),
        ] {
            seek.replace_number(Some("  1234567890123456789\r\n"));
            assert_eq!(seek.number.as_deref(), Some("1234567890123456789"));
            assert!(!seek.invalid_paste);
            seek.waiting = true;
            seek.replace_number(text);
            assert!(seek.invalid_paste && seek.by_id && !seek.waiting);
            assert_eq!(seek.number.as_deref(), Some(""));
        }
    }

    #[test]
    fn stable_ids_are_distinct_from_positions() {
        let ids = [42, 8, 1];
        assert_eq!(resolve("1", false, &ids), Some(0));
        assert_eq!(resolve("1", true, &ids), Some(2));
        assert_eq!(resolve("42", true, &ids), Some(0));
        assert_eq!(resolve("8", true, &[42, 1]), None);
        assert_eq!(resolve("99999999999999999999", true, &ids), None);
    }
    #[test]
    fn both_ends_and_intermediate_positions() {
        assert_eq!(index(-20., 164., 100000), Some(0));
        assert_eq!(index(82., 164., 100001), Some(50000));
        assert_eq!(index(200., 164., 100000), Some(99999));
        assert_eq!(index(85., 164., 1), Some(0));
        assert_eq!(index(0., 164., 0), None);
        assert_eq!(index(0., 0., 12), None);
        for width in [64., 164., 352., 400., 480.] {
            assert_eq!(index(8., width, 100001), Some(0));
            assert_eq!(index(width / 2., width, 100001), Some(50000));
            assert_eq!(index(width - 8., width, 100001), Some(100000));
        }
        let positions: Vec<_> = (8..=156)
            .map(|x| index(x as f32, 164., 100000).unwrap())
            .collect();
        assert!(positions.windows(2).all(|w| w[1] > w[0]));
    }
    #[test]
    fn numbers_are_one_based_and_checked() {
        for bad in ["", "0", "23", "-1", "18446744073709551616"] {
            assert_eq!(parse(bad, 22), None);
        }
        assert_eq!(parse("1", 22), Some(0));
        assert_eq!(parse("22", 22), Some(21));
    }
}
