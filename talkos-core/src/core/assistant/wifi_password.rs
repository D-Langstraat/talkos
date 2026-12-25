//! "What's the Wi-Fi password?" It never goes through the chat: that is kept,
//! searched and read by a model. The desktop's own page shows it, and has a
//! code that a phone can scan.

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase().replace("wi-fi", "wifi");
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
    pub(super) fn wifi_password(&self) -> Reply {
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
