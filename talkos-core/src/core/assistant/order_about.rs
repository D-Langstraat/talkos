// ============================================================================
// File: talkos-core/src/core/assistant/order_about.rs
// Module: What an Order Is About
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What an order is about, by what it is and what it's called.
//
//   - Why: it is kept beside a phrase that someone taught Paco, so that it
//     means the same on their next computer: an app by its name, a folder as
//     it is seen from home.
//   - What only this computer has is marked with `only_here`.
//   - Limit: the kind is a guess from the words. The disk is not looked at.
// ============================================================================

use super::meant::target;
use crate::core::ways::Thing;

/// Words for things that belong to the computer and not to the person.
const HERE: &[&str] = &[
    "monitor",
    "monitors",
    "display",
    "displays",
    "window",
    "windows",
    "printer",
    "headphones",
    "headset",
    "speaker",
    "speakers",
    "webcam",
    "touchpad",
    "battery",
    "drive",
    "stick",
];

/// Places that are only mounted here.
const MOUNTS: &[&str] = &["/media/", "/mnt/", "/run/", "/dev/"];

/// Returns what kind of thing an order is about: "site", "folder", "app",
/// "file", or "name" when the words don't tell. `name` is the thing itself, as
/// it stands in the order.
fn kind(order: &str, name: &str) -> &'static str {
    let low = order.to_lowercase();
    let last = name.rsplit('/').next().unwrap_or(name);
    let end = last.rsplit_once('.').map(|(_, end)| end);
    let known = |ends: &[&str]| end.is_some_and(|end| ends.contains(&end));
    if low.contains("://") || known(&["com", "org", "net", "io", "dev"]) {
        "site"
    } else if low.ends_with(" folder") || last.is_empty() {
        "folder"
    } else if low.ends_with(" app") {
        "app"
    } else if end.is_some_and(|end| (2..=5).contains(&end.len())) {
        "file"
    } else {
        "name"
    }
}

/// Returns the things that an order is about, each with its kind. Several
/// orders can stand together with "&&" between them.
pub(super) fn things(order: &str) -> Vec<Thing> {
    let named = order.split("&&").filter_map(|one| {
        let one = one.trim();
        let name = target(one)?;
        Some(Thing {
            kind: kind(one, &name).into(),
            name,
        })
    });
    named.collect()
}

/// Whether an order is about something that only this computer has, like its
/// screen or a drive.
pub(super) fn only_here(order: &str) -> bool {
    let low = order.to_lowercase();
    MOUNTS.iter().any(|place| low.contains(place))
        || low.split_whitespace().any(|word| HERE.contains(&word))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder, a file and a site are told apart, and an order without a thing
    /// gives none.
    #[test]
    fn an_order_says_what_kind_of_thing_it_is_about() {
        for (order, kind, name) in [
            ("open the pottery folder", "folder", "pottery"),
            ("open glazes.pdf", "file", "glazes.pdf"),
            ("open example.com", "site", "example.com"),
        ] {
            let things = things(order);
            assert_eq!(things.len(), 1, "{order}");
            assert_eq!(
                (&*things[0].kind, &*things[0].name),
                (kind, name),
                "{order}"
            );
        }
        assert!(things("volume up").is_empty());
    }

    /// A monitor and a drive belong to this computer, and a folder at home
    /// doesn't.
    #[test]
    fn a_screen_stays_with_its_computer() {
        assert!(only_here("move firefox to the left monitor"));
        assert!(only_here("open /media/plum/stick/letters"));
        assert!(!only_here("open the pottery folder"));
    }
}

// END OF FILE
