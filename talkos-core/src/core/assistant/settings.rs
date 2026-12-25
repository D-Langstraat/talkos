//! Is this about a setting of the computer? Whatever TalkOS can't set by
//! itself ends at the page that does, so nobody is left with "I don't know
//! how".

/// Beginnings that only ask for a change of something.
const PAGE: &[&str] = &[
    "change ",
    "set ",
    "set up ",
    "setup ",
    "add a ",
    "add an ",
    "connect ",
    "configure ",
    "choose ",
    "manage ",
    "pick ",
    "i want to change ",
    "i need to change ",
    "i want to set ",
    "where do i change ",
    "where can i change ",
    "how do i change ",
    "how can i change ",
];

/// Other beginnings of an order about the computer.
const ORDER: &[&str] = &[
    "make",
    "turn",
    "switch",
    "enable",
    "disable",
    "adjust",
    "increase",
    "decrease",
    "lower",
    "raise",
    "reset",
    "use",
    "stop",
    "start",
    "keep",
    "allow",
    "block",
    "let",
    "hide",
    "show",
    "move",
    "put",
    "swap",
    "rotate",
    "flip",
    "calibrate",
    "disconnect",
    "pair",
    "mute",
    "unmute",
    "share",
    "log",
    "sign",
    "remove",
    "rename",
    "give",
    "don't",
    "dont",
    "never",
    "always",
    "add",
    "empty",
    "dim",
    "center",
    "centre",
    "align",
    "resize",
    "activate",
    "deactivate",
    "get rid of",
    "double",
    "customize",
    "customise",
    "personalize",
    "update",
    "slow",
    "speed",
    "limit",
    "i want",
    "i need",
    "i'd like",
];

const POLITE: &[&str] = &[
    "please ",
    "hey ",
    "paco ",
    "can you ",
    "could you ",
    "can you please ",
    "would you ",
    "just ",
    "now ",
    "ok ",
    "i want you to ",
    "i want to ",
    "i need you to ",
    "i need to ",
    "i'd like you to ",
    "i'd like to ",
    "i would like to ",
    "help me ",
];

fn bare(text: &str) -> String {
    let mut low = text.trim().to_lowercase().replace('\u{2019}', "'");
    while let Some(rest) = POLITE.iter().find_map(|p| low.strip_prefix(p)) {
        low = rest.trim_start_matches([',', ' ']).to_string();
    }
    low
}

fn has(low: &str, any: &[&str]) -> bool {
    low.split(|c: char| !c.is_alphanumeric())
        .any(|w| any.contains(&w))
}

pub(super) fn names_settings(text: &str) -> bool {
    has(&text.to_lowercase(), &["settings"])
}

/// "Where are the settings for my printer", "how do I get to the sound
/// settings": the page itself is the answer.
pub(super) fn asks_where(text: &str) -> bool {
    let low = text.to_lowercase();
    names_settings(&low)
        && (has(&low, &["where"])
            || has(&low, &["how"]) && has(&low, &["get", "find", "open", "reach", "see"]))
        && !has(&low, &["saved", "stored", "kept", "keep", "store", "save"])
}

/// "Change …", "set up …", or anything with the word settings.
pub(super) fn asks_for_a_page(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let low = low.strip_prefix("please ").unwrap_or(&low);
    names_settings(low) || PAGE.iter().any(|start| low.starts_with(start))
}

/// An order that can be about a setting, by how it is put.
pub(super) fn may_be_one(text: &str) -> bool {
    let low = bare(text);
    // Files, and things to write or make, are other work.
    let other = [
        "file", "files", "folder", "folders", "document", "word", "line", "poem", "story", "essay",
        "email", "letter", "list", "script", "code", "website", "recipe", "song",
    ];
    let history = low.contains("file history") || low.contains("temporary files");
    if has(&low, &other) && !history && !low.contains("recent files") {
        return false;
    }
    if asks_for_a_page(text) {
        return true;
    }
    let creates = [
        "make a ",
        "make an ",
        "make me ",
        "make some ",
        "give me a ",
    ];
    if creates.iter().any(|c| low.starts_with(c)) || low.split_whitespace().count() > 14 {
        return false;
    }
    ORDER.iter().any(|start| {
        low.strip_prefix(start)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_settings_are() {
        assert!(asks_where("where are the settings for my printer"));
        assert!(asks_where("How do I get to the sound settings?"));
        assert!(!asks_where("where are my settings saved"));
        assert!(!asks_where("how do settings work"));
    }

    #[test]
    fn orders_about_the_computer_and_not_others() {
        for text in [
            "make icons in taskbar centered",
            "can you turn off the camera",
            "don't sleep when i close the lid",
            "log me in automatically",
            "please set up my printer",
            "empty the trash automatically",
            "i want to start spotify when i log in",
        ] {
            assert!(may_be_one(text), "{text}");
        }
        for text in [
            "make me a video about cats",
            "make a picture of a printer",
            "write a letter to my landlord",
            "what is a vpn",
            "is my camera on",
            "add printer ink to my shopping list",
            "make a folder called camera",
            "why is the wifi slow",
        ] {
            assert!(!may_be_one(text), "{text}");
        }
    }
}
