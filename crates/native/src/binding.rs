// Keep the current key registered until both the OS and settings store accept
// its replacement. Only the committed binding is allowed to wake the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    V,
    B,
    Z,
}

impl Binding {
    pub const ALL: [Self; 3] = [Self::V, Self::B, Self::Z];

    pub fn load(saved: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|key| Some(key.value()) == saved)
            .unwrap_or(Self::V)
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::V => "v",
            Self::B => "b",
            Self::Z => "z",
        }
    }
}

pub(crate) fn switch(
    active: &mut Option<Binding>,
    next: Binding,
    register: impl FnOnce(Binding) -> Result<(), String>,
    save: impl FnOnce() -> Result<(), String>,
    release: impl FnOnce(Binding),
) -> Result<(), String> {
    if *active == Some(next) {
        return Ok(());
    }
    register(next)?;
    if let Err(err) = save() {
        release(next);
        return Err(err);
    }
    if let Some(old) = active.replace(next) {
        release(old);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Binding::*, *};
    use std::cell::RefCell;

    #[test]
    fn load_and_retry_after_startup_conflict() {
        assert_eq!(Binding::load(None), V);
        assert_eq!(Binding::load(Some("unknown")), V);
        for key in Binding::ALL {
            assert_eq!(Binding::load(Some(key.value())), key);
        }
        let mut active = None;
        assert!(
            switch(
                &mut active,
                V,
                |_| Err("taken".into()),
                || unreachable!(),
                |_| unreachable!()
            )
            .is_err()
        );
        assert_eq!(active, None);
        switch(&mut active, B, |_| Ok(()), || Ok(()), |_| unreachable!()).unwrap();
        assert_eq!(active, Some(B));
    }

    #[test]
    fn failed_change_preserves_old_binding() {
        let mut active = Some(V);
        assert!(
            switch(
                &mut active,
                B,
                |_| Err("taken".into()),
                || unreachable!(),
                |_| unreachable!()
            )
            .is_err()
        );
        assert_eq!(active, Some(V));
        let released = RefCell::new(Vec::new());
        assert!(
            switch(
                &mut active,
                Z,
                |_| Ok(()),
                || Err("disk".into()),
                |key| released.borrow_mut().push(key)
            )
            .is_err()
        );
        assert_eq!(active, Some(V));
        assert_eq!(*released.borrow(), [Z]);
    }

    #[test]
    fn release_only_after_commit_and_skip_noop() {
        let mut active = Some(B);
        let log = RefCell::new(Vec::new());
        switch(
            &mut active,
            Z,
            |key| {
                assert_eq!(key, Z);
                log.borrow_mut().push("register");
                Ok(())
            },
            || {
                log.borrow_mut().push("save");
                Ok(())
            },
            |key| {
                assert_eq!(key, B);
                log.borrow_mut().push("release")
            },
        )
        .unwrap();
        assert_eq!(*log.borrow(), ["register", "save", "release"]);
        assert_eq!(active, Some(Z));
        switch(
            &mut active,
            Z,
            |_| unreachable!(),
            || unreachable!(),
            |_| unreachable!(),
        )
        .unwrap();
    }
}
