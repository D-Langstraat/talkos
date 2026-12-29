//! "Send a.txt to the home folder", "stick the one on the desktop in papers".
//!
//! People have many words for moving a thing, and hardly any of them says it
//! alone. What says it is the rest: something that really is on this computer,
//! and a place that really is there. Both are looked up before anything is
//! taken for a move. "Send it to Maya" names no place, and stays with sending.

pub(super) fn has_an_ending(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, end)| {
        !stem.is_empty() && (1..=5).contains(&end.len()) && end.chars().all(char::is_alphanumeric)
    })
}
