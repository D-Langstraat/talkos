// ============================================================================
// File: talkos-service/src/corner.rs
// Module: Pictures Beside the Time
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps the pictures that stand beside the time up to date: how loud it is,
// whether there is a network.
//
//   - Only those that someone put there are looked at.
//   - One thread of the service looks every few seconds and keeps the result.
//     Whoever asks gets that at once, and never waits for a command.
//   - While no window asks, the thread sleeps (see looked_at.rs).
// ============================================================================

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use talkos_core::core::assistant::menu::{beside_the_time, Icon};
use talkos_core::core::exec::runner::{self, BashRunner, Outcome, Runner};
use talkos_core::core::paths;

use crate::looked_at::LookedAt;

/// The pause between two looks.
const EVERY: Duration = Duration::from_secs(5);
/// The longest that one command may take.
const TAKES: Duration = Duration::from_secs(4);

/// The pictures as they were last seen, and whether anybody looks at them.
#[derive(Default)]
pub struct Corner {
    icons: Mutex<Vec<Icon>>,
    looked_at: LookedAt,
}

impl Corner {
    /// Returns the pictures as they were last seen, and notes that somebody
    /// looks. After a long time without anyone, the first answer can be old.
    pub fn now(&self) -> Vec<Icon> {
        self.looked_at.now();
        let now = self.icons.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

    /// Looks again and again and never returns, so it needs a thread of its
    /// own.
    pub fn watch(&self) {
        // Nobody waits for it, so it isn't what "how far is it?" is about.
        runner::on_my_own();
        let home = paths::home_dir();
        let ask = |command: &str| -> Outcome { BashRunner.run(command, &home, TAKES) };
        loop {
            self.looked_at.wait();
            let now = beside_the_time(&ask);
            *self.icons.lock().unwrap_or_else(PoisonError::into_inner) = now;
            std::thread::sleep(EVERY);
        }
    }
}

// END OF FILE
