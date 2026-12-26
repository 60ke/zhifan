//! Read-only text preview. Offsets refer to bytes in the original string,
//! including its line endings. Never copy the visually wrapped representation.
use super::{Panel, PreviewMode};
use gpui::*;
use std::ops::Range;
use zhifan::search::Matcher;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Next,
    Previous,
    Copy,
    All,
    Scroll(i32),
    Page(i32),
    Top,
    Bottom,
}

pub(super) struct Reader {
    text: SharedString,
    hits: Vec<Range<usize>>,
    current: usize,
    selection: Range<usize>,
    anchor: Option<usize>,
    scroll: ScrollHandle,
    reveal: bool,
}

impl Reader {
    pub fn new(body: String, matcher: &Matcher) -> Self {
        let hits = matcher.highlights(&body);
        let selection = hits.first().cloned().unwrap_or_default();
        Self {
            text: body.into(),
            reveal: !hits.is_empty(),
            hits,
            current: 0,
            selection,
            anchor: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn counter(&self) -> Option<String> {
        (!self.hits.is_empty()).then(|| format!("{} / {}", self.current + 1, self.hits.len()))
    }

    pub fn full_text(&self) -> &str {
        &self.text
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    pub fn key(key: &str, mods: &Modifiers) -> Option<Action> {
        use self::Action::*;
        if mods.alt {
            return None;
        }
        if mods.control || mods.platform {
            return match key {
                "a" => Some(All),
                "c" => Some(Copy),
                _ => None,
            };
        }
        Some(match key {
            "f3" if mods.shift => Previous,
            "f3" => Next,
            "up" => Scroll(-1),
            "down" => Scroll(1),
            "pageup" => Page(-1),
            "pagedown" => Page(1),
            "home" => Top,
            "end" => Bottom,
            _ => return None,
        })
    }

    pub fn act(&mut self, action: Action) {
        use self::Action::*;
        self.anchor = None;
        let y = self.scroll.offset().y;
        let bottom = -self.scroll.max_offset().height;
        let next = match action {
            Next | Previous => {
                let count = self.hits.len();
                if count == 0 {
                    return;
                }
                self.current = if action == Next {
                    (self.current + 1) % count
                } else {
                    (self.current + count - 1) % count
                };
                self.selection = self.hits[self.current].clone();
                self.reveal = true;
                return;
            }
            All => {
                self.selection = 0..self.text.len();
                return;
            }
            Copy => return,
            Top => px(0.),
            Bottom => bottom,
            Scroll(n) => y - px(44. * n as f32),
            Page(n) => y - self.scroll.bounds().size.height * (0.9 * n as f32),
        };
        self.scroll
            .set_offset(point(px(0.), next.clamp(bottom, px(0.))));
    }

    // GPUI counts CR as part of a Windows line. A drag to the right
    // margin must not copy half of a CRLF pair.
    fn boundary(&self, index: usize) -> usize {
        let index = self.text.floor_char_boundary(index);
        if self.text[..index].ends_with('\r') && self.text[index..].starts_with('\n') {
            index - 1
        } else {
            index
        }
    }

    fn drag(&mut self, layout: &TextLayout, pos: Point<Pixels>, start: bool) {
        let index = layout.index_for_position(pos).unwrap_or_else(|i| i);
        let index = self.boundary(index);
        if start {
            self.anchor = Some(index);
        }
        if let Some(anchor) = self.anchor {
            self.selection = anchor.min(index)..anchor.max(index);
        }
    }

    pub fn render(
        &mut self,
        content: Div,
        accent: u32,
        w: &Window,
        cx: &Context<Panel>,
    ) -> impl IntoElement + use<> {
        let text = StyledText::new(self.text.clone()).with_highlights(
            (!self.selection.is_empty()).then(|| {
                (
                    self.selection.clone(),
                    HighlightStyle {
                        background_color: Some(rgba((accent << 8) | 0x64).into()),
                        ..Default::default()
                    },
                )
            }),
        );
        let layout = text.layout().clone();
        let drag_layout = layout.clone();
        if std::mem::take(&mut self.reveal) {
            let scroll = self.scroll.clone();
            let index = self.selection.start;
            let target = layout.clone();
            let weak = cx.weak_entity();
            // Resolve after wrapping at this window's actual width.
            w.on_next_frame(move |_, cx| {
                if let Some(p) = target.position_for_index(index) {
                    let line = target.line_height();
                    let context =
                        (f32::from(scroll.bounds().size.height) * 0.32 / f32::from(line)).floor();
                    let y = scroll.offset().y + scroll.bounds().top() - p.y + line * context;
                    scroll.set_offset(point(px(0.), y.clamp(-scroll.max_offset().height, px(0.))));
                    let _ = weak.update(cx, |_, cx| cx.notify());
                }
            });
        }
        content
            .id("full-text")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                    if let Some((_, r, PreviewMode::Text | PreviewMode::Caption)) = &mut p.preview {
                        r.drag(&layout, e.position, true);
                        p.message.clear();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                if let Some((_, r, PreviewMode::Text | PreviewMode::Caption)) = &mut p.preview
                    && r.anchor.is_some()
                    && e.dragging()
                {
                    r.drag(&drag_layout, e.position, false);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|p, _, _, _| {
                    if let Some((_, r, PreviewMode::Text | PreviewMode::Caption)) = &mut p.preview {
                        r.anchor = None;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|p, _, _, _| {
                    if let Some((_, r, PreviewMode::Text | PreviewMode::Caption)) = &mut p.preview {
                        r.anchor = None;
                    }
                }),
            )
            .child(text)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Reader};
    use zhifan::search::Search;

    #[test]
    fn match_cycle_preserves_original_case_and_utf8() {
        let matcher = Search {
            text: "#work über".into(),
            ..Default::default()
        }
        .compile()
        .unwrap();
        let source = "🪴 Über\r\n第二行 ÜBER";
        let mut r = Reader::new(source.into(), &matcher);
        assert_eq!(r.selected(), "Über");
        r.act(Action::Previous);
        assert_eq!(r.selected(), "ÜBER");
        assert_eq!(r.counter().as_deref(), Some("2 / 2"));
        r.act(Action::Next);
        assert_eq!(r.selected(), "Über");
        r.act(Action::All);
        assert_eq!(r.selected(), source);
    }

    #[test]
    fn drag_never_splits_crlf_or_unicode_bytes() {
        let mut r = Reader::new("🪴\r\n🍃".into(), &Default::default());
        assert_eq!(r.boundary(2), 0);
        assert_eq!(r.boundary(5), 4);
        assert_eq!(r.boundary(6), 6);
        assert_eq!(r.boundary(usize::MAX), 10);
        r.act(Action::Next);
        assert!(r.counter().is_none());
        assert_eq!(r.selected(), "");
    }
}
