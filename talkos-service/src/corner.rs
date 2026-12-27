//! The pictures that stand beside the time: how loud it is, whether there is
//! a network. Only those that someone put there are looked at.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use talkos_core::core::assistant::menu::{beside_the_time, Icon};
use talkos_core::core::exec::runner::{self, BashRunner, Outcome, Runner};
use talkos_core::core::paths;

use crate::looked_at::LookedAt;

const EVERY: Duration = Duration::from_secs(5);
const TAKES: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Corner {
    icons: Mutex<Vec<Icon>>,
    looked_at: LookedAt,
}

impl Corner {
    pub fn now(&self) -> Vec<Icon> {
        self.looked_at.now();
        let now = self.icons.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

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
