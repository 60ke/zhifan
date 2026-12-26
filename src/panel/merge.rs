//! The preview owns the exact text that will be copied. Never re-query on Enter.
use gpui::{ScrollHandle, SharedString, point, px};

pub(super) const SEPARATORS: [(&str, &str); 6] = [
    ("换行", "\n"),
    ("空行", "\n\n"),
    ("空格", " "),
    ("逗号", ", "),
    ("制表符", "\t"),
    ("无", ""),
];

#[derive(Default)]
pub(super) struct Merge {
    parts: Vec<String>,
    pub separator: usize,
    pub reversed: bool,
    pub output: SharedString,
    pub scroll: ScrollHandle,
}

impl Merge {
    pub fn load(&mut self, mut parts: Vec<String>) {
        if self.reversed {
            parts.reverse();
        }
        self.parts = parts;
        self.configure(Some(self.separator));
    }

    pub fn ready(&self) -> bool {
        !self.parts.is_empty()
    }

    pub fn configure(&mut self, separator: Option<usize>) {
        if let Some(index) = separator {
            if index >= SEPARATORS.len() {
                return;
            }
            self.separator = index;
        } else {
            self.reversed = !self.reversed;
            self.parts.reverse();
        }
        self.output = self.parts.join(SEPARATORS[self.separator].1).into();
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    pub fn scroll_key(&self, key: &str) {
        let y = self.scroll.offset().y;
        let bottom = -self.scroll.max_offset().height;
        let page = self.scroll.bounds().size.height * 0.9;
        let next = match key {
            "home" => px(0.),
            "end" => bottom,
            "up" => y + px(44.),
            "down" => y - px(44.),
            "pageup" => y + page,
            "pagedown" => y - page,
            _ => return,
        };
        self.scroll
            .set_offset(point(px(0.), next.clamp(bottom, px(0.))));
    }
}

#[cfg(test)]
mod tests {
    use super::{Merge, SEPARATORS};
    #[test]
    fn formatting_during_read_is_applied_when_ready() {
        let mut m = Merge::default();
        m.configure(None);
        m.configure(Some(1));
        assert!(!m.ready());
        m.load(vec!["甲".into(), "乙".into()]);
        assert_eq!(m.output.as_ref(), "乙\n\n甲");
    }

    #[test]
    fn joining_preserves_spaces_newlines_repetition_and_unicode() {
        let mut m = Merge::default();
        m.load(vec![
            "知返 ".into(),
            "\r\n📝".into(),
            "知返 ".into(),
            "A".into(),
        ]);
        assert_eq!(m.output.as_ref(), "知返 \n\r\n📝\n知返 \nA");
        m.configure(None);
        for (i, (_, sep)) in SEPARATORS.iter().enumerate() {
            m.configure(Some(i));
            assert_eq!(
                m.output.as_ref(),
                ["A", "知返 ", "\r\n📝", "知返 "].join(sep)
            );
        }
        m.configure(None);
        assert_eq!(m.output.as_ref(), "知返 \r\n📝知返 A");
    }
}
