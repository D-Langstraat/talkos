// ============================================================================
// File: talkos-core/src/core/assistant/health.rs
// Module: Health (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What stands under "how is my computer doing": one line for each part, and at
// the end when Paco looked. What was never done, like a backup, says so.
// ============================================================================

use super::engine::{Assistant, Checked};
use super::said_at;
use crate::core::day_by_day::reads;
use crate::core::files::find::human_size;
use crate::t;

impl Assistant {
    /// Returns the lines about drives, room, heat, memory, services, updates and
    /// the backup, one a line. `checked` holds what was found out before.
    pub(super) fn each_part(&mut self, checked: &Checked) -> String {
        let mut lines = vec![match checked.drives {
            0 => t!("health.drives_fine").to_string(),
            n => t!("health.drives_warn", count = n),
        }];
        let numbers = reads::numbers(self.parts.system.places().0);
        let home = self.parts.home.to_string_lossy().into_owned();
        // The place with the longest path is the closest one to their files: the
        // home drive if there is one, and otherwise the one with everything.
        let room = numbers
            .iter()
            .filter_map(|(name, value)| Some((name.strip_prefix("full ")?, *value)))
            .filter(|(place, _)| home.starts_with(place))
            .max_by_key(|(place, _)| place.len());
        if let Some((_, full)) = room {
            lines.push(t!("health.room", full = full.round()));
        }
        let warmest = numbers
            .iter()
            .filter(|(name, _)| super::back_then::where_it_is_warm(name).is_some())
            .map(|(_, value)| *value)
            .max_by(f64::total_cmp);
        lines.push(match warmest {
            Some(warm) => t!("health.heat", warm = warm.round()),
            None => t!("health.no_heat").to_string(),
        });
        let memory = self.look_up("cat /proc/meminfo").stdout;
        let bytes = |name: &str| {
            let line = memory.lines().find_map(|l| l.strip_prefix(name))?;
            let kb: u64 = line.split_whitespace().next()?.parse().ok()?;
            Some(human_size(kb * 1024))
        };
        if let (Some(free), Some(all)) = (bytes("MemAvailable:"), bytes("MemTotal:")) {
            lines.push(t!("health.memory", free = free, all = all));
        }
        lines.push(match checked.services.len() {
            0 => t!("health.services_fine").to_string(),
            n => t!("health.services_failed", count = n),
        });
        lines.push(match self.last_time_updated() {
            Some(when) => t!("health.updated", when = when),
            None => t!("health.never_updated").to_string(),
        });
        lines.push(match self.last_time_backed_up() {
            Some(when) => t!("health.backed_up", when = self.at_in_a_sentence(when)),
            None => t!("health.never_backed_up").to_string(),
        });
        lines.push(t!(
            "health.looked",
            when = self.at_in_a_sentence(said_at::now())
        ));
        lines.join("\n")
    }
}

// END OF FILE
