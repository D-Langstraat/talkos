// ============================================================================
// File: talkos-core/src/core/assistant/setup_screen.rs
// Module: Setup Screen (BIOS or UEFI)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Goes to the setup screen that is in the computer itself, before anything
// starts: the BIOS, or UEFI as the newer kind is called.
//
//   - The newer kind can be told to go there with its next start.
//   - The older kind only listens to a key while it starts, and then the key
//     is what to say. Which key depends on who made the computer.
//   - Asked first: the computer never restarts without a yes.
//   - How it fits: the engine calls understand() and then
//     go_to_the_setup_screen().
// ============================================================================

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::desktop::PowerAction;
use crate::t;

/// Asks the system whether it can restart into that screen, whether this is the
/// newer kind, and who made the computer.
const CAN_IT: &str = "busctl call org.freedesktop.login1 /org/freedesktop/login1 \
     org.freedesktop.login1.Manager CanRebootToFirmwareSetup 2>/dev/null; \
     echo; ls -d /sys/firmware/efi 2>/dev/null; \
     cat /sys/class/dmi/id/sys_vendor /sys/class/dmi/id/board_vendor 2>/dev/null";

/// To get there, and not to know something about it.
///
/// True only when `text` wants to go there. "What is a BIOS" gives false.
pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '.')
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let firmware = has(&["firmware"]) && has(&["setup", "settings", "screen", "menu"]);
    if !(has(&["bios", "uefi"]) || firmware) || words.len() > 16 {
        return false;
    }
    // A question about it, a file with that name, or a wish not to go there.
    const ELSE: &[&str] = &[
        "update",
        "updates",
        "updated",
        "upgrade",
        "newer",
        "newest",
        "latest",
        "date",
        "version",
        "outdated",
        "mean",
        "means",
        "explain",
        "difference",
        "better",
        "file",
        "files",
        "folder",
        "document",
        "notes",
        "find",
        "search",
        "remind",
        "reminder",
        "delete",
        "don't",
        "dont",
        "not",
        "never",
        "without",
        "read",
        "print",
        "copy",
        "write",
        "who",
        "when",
        "or",
        "stands",
    ];
    if has(ELSE) {
        return false;
    }
    const THERE: &[&str] = &[
        "restart", "reboot", "boot", "start", "go", "get", "getting", "open", "enter", "take",
        "bring", "jump", "launch", "show", "see", "into", "to", "in", "way", "access", "reach",
        "load",
    ];
    const BARE: &[&str] = &[
        "bios", "uefi", "firmware", "setup", "settings", "screen", "menu", "the", "my", "please",
        "mode",
    ];
    // "Is it in the BIOS?" asks, "how do I get into the BIOS?" wants to go.
    let asks = [
        "is", "are", "was", "does", "did", "what", "why", "which", "do",
    ];
    let first = words.first().is_some_and(|first| asks.contains(first));
    let past = has(&["was", "were", "yesterday", "changed", "saw"]);
    // Either a word that leads there, or nothing else than its name.
    (has(THERE) && !first && !past) || words.iter().all(|w| BARE.contains(w))
}

/// What to press while it starts, as far as the maker is known for one.
///
/// `maker` is what the system says about the maker and the board. For one that
/// is not known, the usual keys are named.
fn the_key(maker: &str) -> &'static str {
    let maker = maker.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|name| maker.contains(name));
    match () {
        () if is(&["hewlett", "hp"]) => t!("setup_screen.esc_or_f10"),
        () if is(&["lenovo"]) => t!("setup_screen.f1_or_f2"),
        () if is(&["micro-star", "msi", "gigabyte"]) => "Delete",
        () if is(&["asus", "asrock"]) => t!("setup_screen.f2_or_delete"),
        () if is(&["dell", "acer", "vmware", "samsung", "toshiba"]) => "F2",
        () => t!("setup_screen.one_of_these"),
    }
}

impl Assistant {
    /// Ask before it restarts, or say why it can't be sent there.
    ///
    /// The question stays in the session until the answer comes.
    pub(super) fn go_to_the_setup_screen(&mut self, session: &mut Session) -> Reply {
        let read = self.look_up(CAN_IT);
        // "challenge" means yes, after a password.
        let can = ["\"yes\"", "\"challenge\""];
        if can.iter().any(|can| read.stdout.contains(can)) {
            session.pending = Some(Pending::Power(PowerAction::RestartToFirmware));
            return self.ask_about_power(PowerAction::RestartToFirmware);
        }
        let newer = read.stdout.contains("/sys/firmware/efi");
        let key = the_key(&read.stdout);
        let why = match newer {
            true => t!("setup_screen.this_one_doesnt_offer_it", key = key),
            false => t!("setup_screen.this_one_is_the_older_kind", key = key),
        };
        Reply::sorry(why).choice(t!("setup_screen.restart"), "restart the computer")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs understand() on all lines of a test file. Returns how many lines
    /// there are and what was wrong.
    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            if understand(text) != (wanted == "yes") {
                wrong.push(format!("{text}: not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    /// Proves that every sentence in this file is understood.
    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/setup_screen.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    ///
    /// At most one of four may be wrong.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/setup_screen_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    /// Proves which key is named for a maker.
    #[test]
    fn the_key_goes_by_who_made_it() {
        assert_eq!(the_key("VMware, Inc.\nIntel Corporation\n"), "F2");
        assert_eq!(the_key("Dell Inc."), "F2");
        assert!(the_key("Someone Else").contains("Delete"));
    }
}

// END OF FILE
