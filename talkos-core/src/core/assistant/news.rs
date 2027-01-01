//! What came with this version, told by TalkOS itself, and mentioned once
//! after an update.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::this_version;
use crate::t;

const KEY: &str = "version that said hello";
/// The one that was here before it.
const FROM: &str = "version before that";

pub(super) fn understand(text: &str) -> bool {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 12 {
        return false;
    }
    if ["whats new", "what is new", "release notes", "changelog"]
        .contains(&words.join(" ").as_str())
    {
        return true;
    }
    let him = has(&["you", "your", "talkos", "paco", "version"]);
    let new = has(&[
        "new",
        "changed",
        "different",
        "added",
        "changelog",
        "notes",
        "newest",
    ]);
    let asks = has(&["what", "whats", "anything", "show", "tell", "which"]);
    // What changed on the computer, and what someone wants changed, is not it.
    him && new
        && asks
        && !has(&[
            "computer", "chat", "chats", "since", "file", "files", "settings", "do", "have",
            "about", "know", "name",
        ])
        && (has(&["version", "update", "updated", "talkos", "release"]) || words.len() <= 5)
}

/// What each version brought, the newest first and the most useful on top.
fn all() -> [(&'static str, Vec<&'static str>); 23] {
    let long = vec![
        t!("news.long_pages"),
        t!("news.where_from"),
        t!("news.fewer_words"),
        t!("news.how_far"),
        t!("news.lines_above"),
        t!("news.reads_more"),
        t!("news.their_order"),
        t!("news.no_wasted_password"),
    ];
    let whole = vec![
        t!("news.all_your_words"),
        t!("news.make_a_desktop"),
        t!("news.open_it_there"),
        t!("news.that_change"),
    ];
    let heard = vec![
        t!("news.enter_is_a_yes"),
        t!("news.any_ending"),
        t!("news.only_an_answer"),
        t!("news.the_whole_height"),
        t!("news.read_out"),
        t!("news.large_and_strong"),
    ];
    let web = vec![
        t!("news.whole_pages"),
        t!("news.get_pictures"),
        t!("news.your_link"),
        t!("news.not_old"),
    ];
    let newest = vec![
        t!("news.updates"),
        t!("news.tidying"),
        t!("news.only_these"),
    ];
    let this = vec![
        t!("news.put_right"),
        t!("news.big"),
        t!("news.paste"),
        t!("news.desktops"),
        t!("news.ends"),
        t!("news.own_keys"),
        t!("news.power"),
    ];
    let before = vec![
        t!("news.hot_keys"),
        t!("news.player"),
        t!("news.card"),
        t!("news.icons"),
        t!("news.lists_told"),
        t!("news.web"),
        t!("news.menu"),
        t!("news.typed"),
        t!("news.names"),
        t!("news.on_time"),
        t!("news.in_words"),
    ];
    let just_now = vec![
        t!("news.just_printed"),
        t!("news.one_yes"),
        t!("news.in_the_answer"),
        t!("news.not_whole"),
        t!("news.again_bigger"),
    ];
    let three = vec![
        t!("news.three_desktops"),
        t!("news.save_it"),
        t!("news.the_x"),
        t!("news.after_a_drop"),
    ];
    let small = vec![t!("news.a_number"), t!("news.your_window")];
    let updates = vec![
        t!("news.yes_always"),
        t!("news.only_when_new"),
        t!("news.one_bar"),
    ];
    let understood = vec![
        t!("news.learns"),
        t!("news.goes_on"),
        t!("news.same_buttons"),
        t!("news.only_shown"),
        t!("news.permissions"),
        t!("news.folder_levels"),
        t!("news.one_password"),
        t!("news.drawn_here"),
        t!("news.turned"),
        t!("news.short_names"),
        t!("news.search_back"),
        t!("news.firewall"),
        t!("news.help"),
        t!("news.found_by_kind"),
        t!("news.dock_follows"),
        t!("news.parts_of_the_time"),
    ];
    let both_sides = vec![
        t!("news.bubbles"),
        t!("news.teaching"),
        t!("news.cloud_thinks"),
        t!("news.follows"),
        t!("news.frustrated"),
        t!("news.real_desktops"),
        t!("news.loose_menu"),
        t!("news.with_what"),
    ];
    let yours = vec![
        t!("news.delete"),
        t!("news.export"),
        t!("news.sleek"),
        t!("news.on_a_day"),
        t!("news.here_then"),
        t!("news.quieter"),
    ];
    let numbers = vec![
        t!("news.statistics"),
        t!("news.from_a_file"),
        t!("news.math_in_words"),
        t!("news.back_then"),
        t!("news.health"),
        t!("news.time_opens"),
    ];
    let bothers = vec![
        t!("news.bothers"),
        t!("news.more_settings"),
        t!("news.in_reach"),
        t!("news.rest"),
        t!("news.own_help"),
        t!("news.older"),
        t!("news.no_time"),
    ];
    let pictures = vec![
        t!("news.looks_at_pictures"),
        t!("news.paste_pictures"),
        t!("news.eyes_or_none"),
        t!("news.tab_goes"),
        t!("news.errors_are_said"),
    ];
    let the_web = vec![
        t!("news.straight"),
        t!("news.any_file"),
        t!("news.asks_less"),
        t!("news.older_talk"),
        t!("news.character_off"),
        t!("news.full_answers"),
        t!("news.pictures_stay"),
        t!("news.whole_web"),
        t!("news.its_key"),
        t!("news.log_out"),
    ];
    let looks_up = vec![
        t!("news.looks_it_up"),
        t!("news.where_its_from"),
        t!("news.no_guess"),
        t!("news.tests_the_web"),
        t!("news.known_from_the_start"),
        t!("news.over_your_screen"),
        t!("news.comes_back"),
        t!("news.is_really_done"),
        t!("news.play_plays"),
        t!("news.the_player_line"),
        t!("news.louder"),
        t!("news.left_and_right"),
        t!("news.settings_meanwhile"),
        t!("news.low_or_high"),
    ];
    let holds = vec![
        t!("news.no_orders_from_a_page"),
        t!("news.keys_anywhere"),
        t!("news.stays_by_hand"),
        t!("news.only_looks"),
    ];
    let goes_on = vec![
        t!("news.local_goes_on"),
        t!("news.off_in_two_hours"),
        t!("news.a_look_for_a_question"),
        t!("news.slow_gets_time"),
    ];
    let a_test = vec![
        t!("news.a_test_version"),
        t!("news.what_i_read"),
        t!("news.rules_first"),
        t!("news.fresh_character"),
        t!("news.older_chats_wait"),
        t!("news.longer_chats"),
        t!("news.nothing_whispered"),
    ];
    let tools = vec![
        t!("news.fills_in_blanks"),
        t!("news.line_with_undo"),
        t!("news.your_own_words"),
        t!("news.skills_tab"),
        t!("news.tools_tab"),
        t!("news.the_eye"),
        t!("news.a_bad_day"),
        t!("news.first_answer"),
    ];
    [
        ("0.5.30", tools),
        ("0.5.29", a_test),
        ("0.5.28", goes_on),
        ("0.5.27", holds),
        ("0.5.26", looks_up),
        ("0.5.25", the_web),
        ("0.5.24", pictures),
        ("0.5.23", bothers),
        ("0.5.22", numbers),
        ("0.5.21", yours),
        ("0.5.20", both_sides),
        ("0.5.19", understood),
        ("0.5.18", updates),
        ("0.5.17", three),
        ("0.5.16", small),
        ("0.5.15", just_now),
        ("0.5.14", long),
        ("0.5.13", whole),
        ("0.5.12", heard),
        ("0.5.11", web),
        ("0.5.10", newest),
        ("0.5.9", this),
        ("0.5.8", before),
    ]
}

/// The buttons under it: things that the newest version brought.
fn to_try() -> [&'static str; 0] {
    []
}

/// "0.5.10" is newer than "0.5.9", and than "0.5.10~web1", which came before
/// all of it was there. What stands after a "+" is the same version once more.
fn parts(version: &str) -> (Vec<u32>, bool) {
    let version = version.split('+').next().unwrap_or_default();
    let whole = version.split(['~', '-']).next().unwrap_or_default();
    let numbers = whole.split('.').filter_map(|n| n.parse().ok()).collect();
    (numbers, whole == version)
}

/// What came after this version, by version. This one alone when nobody knows
/// what was here before.
fn since(from: Option<&str>) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut new: Vec<_> = all()
        .into_iter()
        .filter(|(version, _)| from.is_some_and(|from| parts(version) > parts(from)))
        .collect();
    if new.is_empty() {
        new = all().into_iter().take(1).collect();
    }
    new
}

impl Assistant {
    pub(super) fn whats_new(&self) -> Reply {
        let kept = |key: &str| self.parts.memory.get_value(key).ok().flatten();
        let from = match kept(KEY) {
            Some(version) if version != this_version() => Some(version),
            _ => kept(FROM),
        };
        let new = since(from.as_deref());
        let several = new.len() > 1;
        let lines: Vec<String> = new
            .into_iter()
            .flat_map(|(version, lines)| {
                let head = several.then(|| format!("{version}:"));
                head.into_iter()
                    .chain(lines.into_iter().map(|line| format!("- {line}")))
            })
            .collect();
        let reply = Reply::say(t!("news.in_this_version", version = this_version()));
        to_try()
            .into_iter()
            .fold(reply.details(lines.join("\n")), |reply, button| {
                reply.choice(button, button)
            })
    }

    /// After an update: a line in the chat, where it stays. Seen it is only
    /// when they do or say something after it, and until then it comes again
    /// with the next window.
    pub(super) fn tell_of_the_update(&mut self) {
        let Some(news) = self.the_news() else {
            return;
        };
        // A window that starts twice says it once, as long as nobody went on.
        if self.turns.last().is_none_or(|turn| turn.text != news) {
            self.remember("assistant", &news, false);
        }
        self.said_its_new.set(true);
        self.in_the_hello.set(None);
    }

    /// What there is to tell after an update, until someone went on after it.
    pub(super) fn the_news(&self) -> Option<String> {
        let kept = self.parts.memory.get_value(KEY).ok().flatten();
        if kept.as_deref() == Some(this_version()) || self.is_private() {
            return None;
        }
        let best = since(kept.as_deref()).into_iter().next();
        let best = best.and_then(|(_, lines)| lines.first().copied());
        Some(t!(
            "news.i_am_new",
            version = this_version(),
            best = best.unwrap_or_default()
        ))
    }

    /// They went on after it.
    pub(super) fn has_seen_the_news(&self) {
        if self.said_its_new.take() {
            self.said_hello_with_this_version();
        }
    }

    pub(super) fn said_hello_with_this_version(&self) -> bool {
        let memory = &self.parts.memory;
        if let Some(before) = memory.get_value(KEY).ok().flatten() {
            if before != this_version() {
                let _ = memory.set(FROM, &before);
            }
        }
        memory.set(KEY, this_version()).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_new_is_what_they_did_not_have() {
        let newest = all()[0].1.join(" ").to_lowercase();
        for button in to_try() {
            assert!(newest.contains(&button.to_lowercase()), "old: {button}");
        }
        let versions = |from| since(from).into_iter().map(|(v, _)| v).collect::<Vec<_>>();
        let now = all()[0].0;
        let mine = this_version().split(['~', '+']).next().unwrap();
        assert_eq!(now, mine, "what does this version bring?");
        let (one_back, two_back) = (all()[1].0, all()[2].0);
        assert_eq!(versions(Some(one_back)), [now]);
        assert_eq!(versions(Some(two_back)), [now, one_back]);
        assert_eq!(versions(None), [now]);
        assert!(parts("0.5.10") > parts("0.5.9"));
        assert_eq!(parts("0.5.10+test2"), parts("0.5.10"));
        // The rest of a version is news to whoever had a part of it.
        assert_eq!(versions(Some(&[now, "~web1"].concat())), [now]);
    }

    #[test]
    fn asking_what_came_with_it() {
        for text in [
            "what's new?",
            "what's new in this version of talkos?",
            "what changed in the new version",
            "show me your release notes",
        ] {
            assert!(understand(text), "{text}");
        }
        for text in [
            "what's new on this computer since monday",
            "what do you know about me",
            "do you have a new name",
            "what changed since tuesday",
            "make a new version of this file",
        ] {
            assert!(!understand(text), "{text}");
        }
    }
}
