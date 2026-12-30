// ============================================================================
// File: talkos-core/src/core/assistant/wifi_password.rs
// Module: Wi-Fi Password (where to see it)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "What's the Wi-Fi password?" It never goes through the chat: that is kept,
// searched and read by a model. The desktop's own page shows it, and has a
// code that a phone can scan.
//
//   - So the answer here only names the network and has a button that opens
//     the page. The password itself is never read.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

/// Whether the sentence asks to see the password of the network. `text` is what
/// the person typed.
///
/// It needs a word for the network, one for the password and one for asking.
/// More than twelve words do not count.
pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase().replace("wi-fi", "wifi");
    // "s" is in the list below because "what's" falls apart into "what" and
    // "s".
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    has(&["wifi", "wlan", "wireless", "network", "internet"])
        && has(&["password", "passwort", "passcode", "key"])
        && has(&[
            "what", "whats", "s", "show", "tell", "see", "find", "is", "share", "give", "forgot", "get",
        ])
        // To join one, or to change it on the router.
        && !has(&["change", "connect", "join", "new", "set", "wrong", "safe", "strong", "api"])
        && words.len() <= 12
}

impl Assistant {
    /// Returns a reply that says which network the computer is on, with a
    /// button to the settings page. Without Wi-Fi it says that instead.
    pub(super) fn wifi_password(&self) -> Reply {
        // With `-t` nmcli writes one "type:name" per line, and puts a backslash
        // before a colon inside a name.
        let on = self.look_up("nmcli -t -f TYPE,NAME connection show --active 2>/dev/null");
        let name = on
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("802-11-wireless:"))
            .map(|name| name.replace("\\:", ":"));
        let Some(name) = name else {
            return Reply::say(t!("wifi_password.not_on_wifi"))
                .choice(t!("wifi_password.open"), "open wifi settings");
        };
        Reply::say(t!("wifi_password.on_the_page", name = name))
            .choice(t!("wifi_password.open"), "open wifi settings")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asking for it is found. Joining a network or other passwords are not.
    #[test]
    fn asking_for_the_password_of_the_network() {
        for text in [
            "what is the wifi password here?",
            "show me the wi-fi password",
            "i forgot the wireless password",
        ] {
            assert!(understand(text), "{text}");
        }
        for text in [
            "connect to the wifi with password hello",
            "change my password",
            "is the wifi on",
            "what is a good password",
        ] {
            assert!(!understand(text), "{text}");
        }
    }
}

// END OF FILE
