// ============================================================================
// File: talkos-service/src/looked_at.rs
// Module: Looked At (is anybody watching)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows whether anybody has a window open that shows something. What nobody
// sees is not asked for, so an idle computer stays idle.
//
//   - Used by corner.rs and on_air.rs, each with one of its own.
//   - A window asks the service again and again. Each time `now` is called, and
//     the thread that does the looking sleeps in `wait` until then.
// ============================================================================

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A window asks every second or so.
///
/// So this long without a question means that it is closed.
const GONE_AFTER: Duration = Duration::from_secs(20);

/// The last time somebody looked, and a Condvar that wakes up whoever waits
/// for that.
#[derive(Default)]
pub struct LookedAt {
    last: Mutex<Option<Instant>>,
    came: Condvar,
}

/// Whether `last` is so short ago that somebody still looks. None means that
/// nobody ever did.
fn is_there(last: Option<Instant>) -> bool {
    last.is_some_and(|last| last.elapsed() < GONE_AFTER)
}

impl LookedAt {
    /// Notes that somebody looks now, and wakes up who waits for that.
    ///
    /// Returns false when nobody did for a while, so that what is known may be
    /// old.
    pub fn now(&self) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let was = is_there(*last);
        *last = Some(Instant::now());
        self.came.notify_all();
        was
    }

    /// Waits until somebody looks, and returns at once if somebody does
    /// already.
    pub fn wait(&self) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        while !is_there(*last) {
            // `wait` lets go of the lock while it sleeps and has it again
            // afterwards. It can also wake up for no reason, so this is a loop
            // and not an `if`.
            last = self.came.wait(last).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// `wait` sleeps until the first look and then goes on, and it does not
    /// sleep while somebody still looks.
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

// END OF FILE
