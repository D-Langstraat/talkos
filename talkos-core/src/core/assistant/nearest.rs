//! What someone most likely means, picked from what I can do.
//!
//! A small model is slow and unsure when it has to say in its own words what
//! was asked. It is quick and good at picking one of a few. So the requests
//! that lie closest in meaning are found first, which takes a moment, and the
//! model only says which of them it is, or none. How this person said things
//! before is on the list too, so it gets better with them.

/// Looking something up changes nothing, so a likely guess will do.
pub(super) fn only_looks(request: &str) -> bool {
    let looks = [
        "what",
        "how ",
        "why ",
        "where ",
        "when ",
        "who ",
        "show my ",
        "show all ",
        "check ",
        "list ",
        "find ",
    ];
    looks.iter().any(|start| request.starts_with(start))
}
