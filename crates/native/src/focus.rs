// Window identity alone cannot distinguish two fields in the same dialog.
#[derive(PartialEq)]
pub(crate) struct Focus<T> {
    pub window: T,
    pub control: T,
}

impl<T: PartialEq> Focus<T> {
    pub fn unchanged(&self, current: Option<Self>) -> bool {
        current.as_ref() == Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_requires_the_same_window_and_control() {
        let original = Focus {
            window: 1,
            control: 2,
        };
        assert!(!original.unchanged(None));
        assert!(!original.unchanged(Some(Focus {
            window: 1,
            control: 3
        })));
        assert!(!original.unchanged(Some(Focus {
            window: 4,
            control: 2
        })));
        assert!(original.unchanged(Some(Focus {
            window: 1,
            control: 2
        })));
    }
}
