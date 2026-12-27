//! Whether anybody has a window open that shows this. What nobody sees isn't
//! asked for, so an idle computer stays idle.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A window asks every second or so.
const GONE_AFTER: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct LookedAt {
    last: Mutex<Option<Instant>>,
    came: Condvar,
}

fn is_there(last: Option<Instant>) -> bool {
    last.is_some_and(|last| last.elapsed() < GONE_AFTER)
}

impl LookedAt {
    /// Somebody looks now. False when nobody did for a while, so that what is
    /// known may be old.
    pub fn now(&self) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let was = is_there(*last);
        *last = Some(Instant::now());
        self.came.notify_all();
        was
    }

    /// Until somebody does.
    pub fn wait(&self) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        while !is_there(*last) {
            last = self.came.wait(last).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn waits_for_someone_and_goes_on_with_them() {
        let looked_at = Arc::new(LookedAt::default());
        let waits = Arc::clone(&looked_at);
        let waiting = std::thread::spawn(move || waits.wait());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());
        assert!(!looked_at.now());
        waiting.join().unwrap();
        // Still there, so nothing waits.
        looked_at.wait();
        assert!(looked_at.now());
    }
}
