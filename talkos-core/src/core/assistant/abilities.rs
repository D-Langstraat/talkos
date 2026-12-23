//! What TalkOS can do, as told to the model.
//!
//! A model asked "can you delete a chat?" answers from what it learned about
//! other assistants, which can't. This is the list it goes by instead. Every
//! example in it is tried by a test, so an ability that is taken out of the
//! code has to leave here too.

pub(super) struct Ability {
    /// Follows "You can".
    pub what: &'static str,
    /// Words of a question it may be about.
    words: &'static str,
    /// What to say for it. Works as it stands.
    pub say: &'static str,
}

const fn can(what: &'static str, words: &'static str, say: &'static str) -> Ability {
    Ability { what, words, say }
}

const ABILITIES: &[Ability] = &[
    can("open apps", "open start launch app apps program programs", "open firefox"),
    can("close and switch between windows", "close quit minimize switch window windows app", "close the calculator"),
    can("open files, folders and web pages", "open file files folder folders website page site web directory", "open my downloads"),
    can("find files by name or by what is in them", "find search file files document documents photo photos lost where", "find my resume"),
    can("make folders and files", "make create new folder folders file document", "make a folder called trips"),
    can("tidy up the Downloads folder", "tidy clean organize sort downloads", "tidy up my downloads"),
    can("get deleted files back", "deleted restore back recover trash", "what is in the trash"),
    can("undo what you changed", "undo revert back mistake", "undo that"),
    can("change the settings of Ubuntu", "setting settings dark light volume brightness wifi bluetooth text size dock wallpaper mouse", "make everything dark"),
    can("put icons on the desktop", "icon icons shortcut desktop home trash", "put a home icon on the desktop"),
    can("install programs", "install program app package software download", "install gimp"),
    can("run commands and explain them", "command commands bash terminal run script sudo", "what does ls -la do"),
    can("explain errors and logs", "error errors wrong failed broken explain log logs crash", "what went wrong?"),
    can("say what fills the disk", "disk space full storage big", "what's taking up space?"),
    can("show a whole chat", "show see chat chats conversation history earlier", "show our full chat"),
    can("list all chats", "list see all chat chats conversation conversations history", "show all chats"),
    can("start a new chat", "start new fresh chat conversation", "start a new chat"),
    can("delete chats for good", "delete erase remove clear forget chat chats conversation history", "delete this chat"),
    can("find what was said in earlier chats", "said talked remember told earlier chat chats last", "what did we say about the trip"),
    can("remember facts about the user", "remember know fact facts about me", "remember that the printer is upstairs"),
    can("forget what you know about them", "forget facts know about me delete memory", "forget everything about me"),
    can("show what you store and where", "store stored data privacy keep kept", "what do you store?"),
    can("set timers and reminders", "timer alarm remind reminder minutes wake", "set a timer for 5 minutes"),
    can("do something at a set time, every day too", "schedule every day daily time automatic automatically", "every day at 8 open firefox"),
    can("keep lists", "list lists shopping todo task tasks", "add bread to my shopping list"),
    can("open everything for work at once", "work apps setup morning start", "for work I need firefox and the calculator"),
    can("move, snap and resize your own window, and keep it on top", "move snap window top bottom left right side bigger smaller resize drag", "snap to the right"),
    can("speak answers out loud, or be quiet", "speak voice talk loud read quiet mute silent hear", "speak out loud"),
    can("get a language model", "model download ollama smarter", "get a model"),
    can("read your own code and logs, and change your code after a yes", "code source yourself own logs change improve fix", "how does your code handle volume"),
    can("restart, shut down and lock the computer", "restart reboot shutdown shut down off lock sleep", "lock the screen"),
];

/// The few that a question may be about, best first.
pub(super) fn about(question: &str) -> Vec<&'static Ability> {
    let low = question.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut found: Vec<(usize, &Ability)> = ABILITIES
        .iter()
        .map(|a| {
            let hits = a
                .words
                .split_whitespace()
                .filter(|w| words.contains(w))
                .count();
            (hits, a)
        })
        .filter(|(hits, _)| *hits > 1)
        .collect();
    found.sort_by_key(|(hits, _)| std::cmp::Reverse(*hits));
    found.into_iter().take(3).map(|(_, a)| a).collect()
}

/// For the model: all of it in short, and how to ask for what fits.
pub(super) fn for_prompt(question: &str) -> String {
    let all: Vec<&str> = ABILITIES.iter().map(|a| a.what).collect();
    let mut told = format!(
        "What you can do on this computer: {}. Never deny one of these, and claim nothing else.\n",
        all.join("; ")
    );
    for ability in about(question) {
        told.push_str(&format!(
            "To have you {}, they say: {}\n",
            ability.what, ability.say
        ));
    }
    told
}

/// An answer that says no to something that is on the list.
pub(super) fn denied(question: &str, answer: &str) -> Option<&'static Ability> {
    let low = answer.to_lowercase().replace('\u{2019}', "'");
    let first: String = low.chars().take(160).collect();
    let no = [
        "i can't",
        "i cannot",
        "i'm not able",
        "i am not able",
        "i'm unable",
        "i am unable",
        "i don't have the ability",
        "i do not have the ability",
        "i don't have access",
        "i do not have access",
        "i have no way",
        "i don't have a way",
    ];
    if !no.iter().any(|n| first.contains(n)) {
        return None;
    }
    about(question).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::engine::is_built_in;

    #[test]
    fn every_ability_is_real() {
        for ability in ABILITIES {
            assert!(
                is_built_in(ability.say),
                "\"{}\" for \"{}\" means nothing",
                ability.say,
                ability.what
            );
        }
    }

    #[test]
    fn a_wrong_no_is_noticed() {
        let no = "I can't delete chats. Clear your browser history instead.";
        assert_eq!(
            denied("is it possible to erase one chat", no).map(|a| a.say),
            Some("delete this chat")
        );
        assert!(denied("send an email to ann", "I can't send mail yet.").is_none());
        assert!(denied("can chats be deleted", "Yes. Say \"delete this chat\".").is_none());
    }
}
