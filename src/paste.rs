// A delayed paste belongs to one dismissal only. Visibility alone is not
// sufficient: a second open/close can complete while the first timer waits.
use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Pending(Option<Arc<()>>);

#[derive(Clone)]
pub struct Ticket {
    owner: Weak<()>,
    deadline: Instant,
}

impl Pending {
    pub fn begin(&mut self, started: Instant) -> Ticket {
        let owner = self.0.insert(Arc::new(()));
        Ticket {
            owner: Arc::downgrade(owner),
            deadline: started + Duration::from_millis(750),
        }
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }
}

impl Ticket {
    pub fn current(&self) -> bool {
        self.owner.strong_count() != 0
    }

    pub fn valid(&self) -> bool {
        self.current() && Instant::now() < self.deadline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_or_replacing_a_session_revokes_worker_copies() {
        let mut pending = Pending::default();
        let first = pending.begin(Instant::now());
        let worker = first.clone();
        assert!(worker.valid());
        pending.cancel();
        let second = pending.begin(Instant::now());
        assert!(!worker.current() && !first.valid());
        assert!(second.valid());
        let third = pending.begin(Instant::now());
        assert!(!second.valid() && third.valid());
        drop(pending);
        assert!(!third.valid());
    }

    #[test]
    fn expired_paste_cannot_send_even_if_panel_stays_hidden() {
        let mut pending = Pending::default();
        let ticket = pending.begin(Instant::now() - Duration::from_secs(1));
        assert!(ticket.current() && !ticket.valid());
    }
}
