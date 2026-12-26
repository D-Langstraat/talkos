//! The pictures that stand beside the time: how loud it is, whether there is
//! a network. Only those that someone put there are looked at.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use talkos_core::core::assistant::menu::{beside_the_time, Icon};
use talkos_core::core::exec::runner::{self, BashRunner, Outcome, Runner};
use talkos_core::core::paths;

const EVERY: Duration = Duration::from_secs(5);
const TAKES: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Corner(Mutex<Vec<Icon>>);

impl Corner {
    pub fn now(&self) -> Vec<Icon> {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

    pub fn watch(&self) {
        // Nobody waits for it, so it isn't what "how far is it?" is about.
        runner::on_my_own();
        let home = paths::home_dir();
        let ask = |command: &str| -> Outcome { BashRunner.run(command, &home, TAKES) };
        loop {
            let now = beside_the_time(&ask);
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
            std::thread::sleep(EVERY);
        }
    }
}
