//! What to say about a command that was cut off: by the user, or because
//! this program itself ended while it ran. Either way the chat says what
//! really happened to it.

use crate::t;
use serde::{Deserialize, Serialize};

use super::engine::Assistant;
use crate::core::exec::how_far::how_far;
use crate::core::exec::lock;
use crate::core::exec::plan::{Plan, PlanResult};
use crate::core::exec::safety::Risk;
use crate::core::text::shorten;
use crate::core::{paths, stores};

const FILE: &str = "running.json";

/// A command that runs right now.
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    command: String,
}

impl Assistant {
    /// Run a plan, with a note that lasts for as long as it runs. A private
    /// chat leaves none.
    pub(super) fn run_noted(&mut self, plan: &Plan, cwd: &mut std::path::PathBuf) -> PlanResult {
        let noted = !self.is_private() && plan.assess().risk > Risk::ReadOnly;
        if noted {
            let command = plan.commands.join(" && ");
            let text = serde_json::to_string(&Note { command }).unwrap_or_default();
            let kept = paths::create_private_dir(&paths::data_dir())
                .and_then(|()| std::fs::write(stores::at(FILE), text));
            if let Err(e) = kept {
                self.log("WARN", &format!("no note of what runs: {e}"));
            }
        }
        let whose = match plan.by_a_model {
            true => plan.around.unwrap_or(lock::For::AModel),
            false => lock::For::Them,
        };
        let result = lock::as_one_of(whose, || {
            plan.run(self.parts.runner.as_ref(), cwd, &self.parts.journal)
        });
        if noted {
            let _ = std::fs::remove_file(stores::at(FILE));
        }
        self.cut_off = result
            .steps
            .last()
            .filter(|(_, outcome)| outcome.stopped)
            .map(|(command, outcome)| {
                let far = how_far(command, &outcome.trace);
                let mut says = match outcome.waited_for_password {
                    true => far.when_never_begun(command),
                    false => far.when_stopped(command),
                };
                if result.skipped > 0 {
                    says.push_str(t!("cut_off.i_didnt_run_what_comes_after"));
                }
                says
            });
        result
    }

    /// Called once at the start. A note that is still there belongs to a
    /// command that was running when the last session ended.
    pub fn own_up_to_what_was_cut_off(&mut self) {
        let path = stores::at(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let Ok(note) = serde_json::from_str::<Note>(&text) else {
            return;
        };
        let says = t!(
            "cut_off.i_was_restarted_while_this_ran",
            command = shorten(&note.command, 300)
        );
        self.remember("assistant", &says, true);
    }
}
