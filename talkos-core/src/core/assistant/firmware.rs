// ============================================================================
// File: talkos-core/src/core/assistant/firmware.rs
// Module: Firmware (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The programs inside the hardware itself, like the one a computer starts
// with. Answers whether there are newer ones, with fwupd (`fwupdmgr`).
//
//   - Only looked at when asked, and by the care of the computer
//     (housekeeping.rs), which then names the hardware.
//   - Never installed along with the rest: a wrong moment to install one can
//     leave a computer that doesn't start. Here it is a button of its own.
// ============================================================================

use super::engine::Assistant;
use super::everyday::together;
use super::reply::Reply;
use crate::t;
use serde_json::Value;

/// Asks for updates as JSON. The last option stops fwupd from asking whether to
/// send a report.
const LOOK: &str = "fwupdmgr get-updates --json --no-unreported-check 2>/dev/null";

/// Returns whether a sentence asks for newer firmware.
pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let inside = has(&["firmware", "bios", "uefi"]);
    let newer = has(&[
        "update", "updates", "updated", "newer", "newest", "latest", "date", "upgrade", "upgrades",
        "outdated", "old", "current",
    ]);
    // "Restart into the BIOS" and "what is a BIOS" are something else.
    let its_row = super::housekeeping::understand(text).is_some();
    !its_row
        && inside
        && newer
        && words.len() <= 12
        && !has(&["restart", "reboot", "into", "mean", "means", "remind"])
}

/// Reads the hardware that has an update: its name, the version now, and the
/// newest one. fwupd lists the newest first. Text that is not JSON gives an
/// empty list.
fn waiting(json: &str) -> Vec<(String, String, String)> {
    let all: Value = serde_json::from_str(json).unwrap_or_default();
    let mut found = Vec::new();
    for device in all["Devices"].as_array().into_iter().flatten() {
        let word = |of: &Value, key: &str| of[key].as_str().unwrap_or_default().to_string();
        let newest = word(&device["Releases"][0], "Version");
        if !newest.is_empty() {
            found.push((word(device, "Name"), word(device, "Version"), newest));
        }
    }
    found
}

impl Assistant {
    /// Returns the names of the hardware that has newer firmware.
    pub(super) fn hardware_with_updates(&self) -> Vec<String> {
        let found = waiting(&self.look_up(LOOK).stdout);
        found.into_iter().map(|(name, ..)| name).collect()
    }

    /// Answers which newer firmware there is, with a button to install it.
    pub(super) fn newer_firmware(&self) -> Reply {
        if !self.look_up("command -v fwupdmgr").success() {
            return Reply::sorry(t!("firmware.cant_look"));
        }
        let found = waiting(&self.look_up(LOOK).stdout);
        if found.is_empty() {
            return Reply::say(t!("firmware.nothing"));
        }
        let names: Vec<String> = found.iter().map(|(name, ..)| name.clone()).collect();
        let lines: Vec<String> = found
            .iter()
            .map(|(name, now, new)| t!("firmware.line", name = name, now = now, new = new))
            .collect();
        Reply::say(t!(
            "firmware.waits",
            count = found.len(),
            names = together(&names)
        ))
        .details(lines.join("\n"))
        .choice(t!("firmware.install"), "$ fwupdmgr update")
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that questions about newer firmware are known, and that others
    /// about the BIOS are not taken for one.
    #[test]
    fn asking_for_newer_firmware() {
        for text in [
            "is my bios up to date?",
            "are there any firmware updates",
            "update the firmware",
        ] {
            assert!(understand(text), "{text}");
        }
        for text in [
            "restart into the bios",
            "what does bios mean",
            "are there any updates",
        ] {
            assert!(!understand(text), "{text}");
        }
    }

    /// Proves that the newest version is read, and that hardware without an
    /// update is left out.
    #[test]
    fn the_newest_one_is_named() {
        let json = r#"{"Devices": [
            {"Name": "System Firmware", "Version": "1.2", "Releases": [{"Version": "1.4"}, {"Version": "1.3"}]},
            {"Name": "Dock", "Version": "9"}
        ]}"#;
        let found = waiting(json);
        assert_eq!(
            found,
            [("System Firmware".into(), "1.2".into(), "1.4".into())]
        );
        assert!(waiting("No updatable devices").is_empty());
    }
}

// END OF FILE
