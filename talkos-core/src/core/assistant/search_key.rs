//! The whole web, with a key of the person's own.
//!
//! They get the key themselves and paste it into the hidden box, once. It is
//! tried, kept like the one for the cloud, and from then on he can look up what
//! changes from day to day. A search is counted, and he stops by himself before
//! the ones that are given away each month are used up: nobody gets a bill that
//! they didn't say yes to.

use super::cloud_voice::KeyFor;
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::menu::{pick, row, section, Kind, Row, Section};
use super::reply::{Progress, Reply};
use crate::core::desktop::apps;
use crate::core::keys::{self, Secret};
use crate::core::memory::MemoryCache;
use crate::core::settings::{LookUp, WebSettings};
use crate::core::web_search::{Hit, Site, Trouble};
use crate::t;
use chrono::Local;

/// "2026-12 34": the month, and how many searches went out in it.
const COUNT: &str = "searches of the web";
/// So many more, each time they say so.
const SOME_MORE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SearchWish {
    Give,
    Replace,
    Remove,
    WhereFrom,
    /// Is there a key, and how much of it is used?
    HowItStands,
    /// At most so many in a month.
    Most(u32),
}

/// "Add a web search key", "how many web searches are left?" Searching for
/// something is another matter.
pub fn search_wish(text: &str) -> Option<SearchWish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let key = has(&["key", "keys"]);
    let a_search = has(&["search", "searches", "searching"])
        && (key || has(&["web", "internet", "online"]))
        || has(&["tavily", "brave"]) && key;
    if !a_search || words.len() > 12 {
        return None;
    }
    let number = words.iter().find_map(|w| w.parse::<u32>().ok());
    if let Some(most) = number.filter(|_| has(&["month", "monthly", "most"])) {
        return Some(SearchWish::Most(most));
    }
    let other = [
        "change",
        "replace",
        "new",
        "another",
        "different",
        "other",
        "swap",
    ];
    if key && has(&other) {
        return Some(SearchWish::Replace);
    }
    if has(&["many", "left", "used"]) || has(&["have", "there"]) && key {
        return Some(SearchWish::HowItStands);
    }
    if !key && has(&["for", "about"]) {
        return None;
    }
    if has(&["where", "how"]) && has(&["get", "find", "make", "buy", "create"]) {
        return Some(SearchWish::WhereFrom);
    }
    if has(&["remove", "delete", "forget", "clear", "erase"]) {
        return Some(SearchWish::Remove);
    }
    let on =
        has(&["on", "up", "enable", "activate"]) && has(&["turn", "set", "enable", "activate"]);
    (on || key && has(&["enter", "add", "paste", "update", "set", "give", "put"]))
        .then_some(SearchWish::Give)
}

pub(super) fn so_far(memory: &MemoryCache) -> u32 {
    let kept = memory.get_value(COUNT).ok().flatten().unwrap_or_default();
    let (month, count) = kept.split_once(' ').unwrap_or_default();
    match month == this_month() {
        true => count.parse().unwrap_or(0),
        false => 0,
    }
}

/// So many more went out.
pub(super) fn count(memory: &MemoryCache, more: u32) -> bool {
    let count = format!("{} {}", this_month(), so_far(memory) + more);
    memory.set(COUNT, &count).is_ok()
}

impl Assistant {
    /// Whether he can search the whole web.
    pub(super) fn searches_the_web(&self) -> bool {
        self.settings.web.look_up != LookUp::Never && keys::search_key().is_some()
    }

    /// How that place is called when he asks before he looks.
    pub(super) fn web_in_words(&self) -> String {
        let site = keys::search_key().map_or(Site::Tavily, |(site, _)| site);
        t!("web_search.the_web", site = site.name())
    }

    fn search_address(&self, site: Site) -> String {
        let other = self.parts.searches_at.clone();
        other.unwrap_or_else(|| site.address().to_string())
    }

    /// For tests: a site on this computer.
    pub fn searches_at(&mut self, site: &str) {
        self.parts.searches_at = Some(site.to_string());
        self.parts.reads_pages = false;
    }

    pub(super) fn searches_so_far(&self) -> u32 {
        so_far(&self.parts.memory)
    }

    /// `false` when it can't be counted: then nothing is searched, because the
    /// limit would hold nobody back.
    fn count_one(&self) -> bool {
        count(&self.parts.memory, 1)
    }

    pub(super) fn about_search_key(&mut self, session: &mut Session, wish: SearchWish) -> Reply {
        match wish {
            SearchWish::Give if keys::search_key().is_some() => self.how_it_stands(),
            SearchWish::Give => ask_for_it(session, t!("web_search.ask_for_it")),
            SearchWish::Replace => ask_for_it(session, t!("web_search.paste_the_other")),
            SearchWish::WhereFrom => {
                // The box is open while they are on that page.
                let page = Site::Tavily.keys_page();
                let opened = self.run_quietly(&apps::open_command(page)).success();
                ask_for_it(
                    session,
                    match opened {
                        true => t!("web_search.thats_the_page"),
                        false => t!("web_search.its_there"),
                    },
                )
            }
            SearchWish::HowItStands => self.how_it_stands(),
            SearchWish::Most(most) => self.at_most(most),
            SearchWish::Remove => {
                let Some((site, _)) = keys::search_key() else {
                    // One that can't be read, or only half of one, goes too.
                    return match keys::remove_for_searches() {
                        Ok(()) => Reply::say(t!("web_search.none_yet")),
                        Err(e) => Reply::sorry(e),
                    };
                };
                match keys::remove_for_searches() {
                    Ok(()) => Reply::say(t!("web_search.removed", site = site.name())),
                    Err(e) => Reply::sorry(e),
                }
            }
        }
    }

    fn how_it_stands(&self) -> Reply {
        if let Some(why) = keys::cant_read_the_one_for_searches() {
            return Reply::sorry(why);
        }
        let Some((site, _)) = keys::search_key() else {
            return Reply::say(t!("web_search.none_yet"))
                .choice(t!("web_search.add_it"), "add a web search key");
        };
        Reply::say(t!(
            "web_search.have_one",
            site = site.name(),
            count = self.searches_so_far(),
            most = self.settings.web.most_searches
        ))
        .choice(t!("web_search.replace_it"), "change my web search key")
        .choice(t!("web_search.remove_it"), "remove my web search key")
    }

    fn at_most(&mut self, most: u32) -> Reply {
        let before = std::mem::replace(&mut self.settings.web.most_searches, most);
        if let Err(e) = self.settings.save() {
            self.settings.web.most_searches = before;
            return Reply::sorry(t!("looked_up.not_kept", e = e));
        }
        let mut says = t!("web_search.most_is", most = most);
        if most > WebSettings::USUAL_MOST {
            says.push_str(t!("web_search.may_cost"));
        }
        Reply::say(says).choice(
            t!("engine.undo"),
            format!("at most {before} web searches a month"),
        )
    }

    /// The key from the hidden box, or one that was pasted into the chat.
    pub(super) fn start_searching(
        &mut self,
        session: &mut Session,
        key: &Secret,
        progress: OnProgress,
    ) -> Reply {
        let Some(site) = Site::of_key(key.reveal()) else {
            return ask_for_it(session, t!("web_search.not_a_key"));
        };
        progress(Progress::Doing(t!("cloud_voice.trying_the_key").into()));
        let key = Secret::new(key.reveal().trim());
        let tried = site.used(&self.search_address(site), key.reveal());
        let more = match &tried {
            Err(Trouble::WrongKey) => {
                return ask_for_it(session, &t!("web_search.wrong_key", site = site.name()));
            }
            // It is theirs and good, or nobody could tell.
            Err(Trouble::UsedUp) => t!("web_search.used_up", site = site.name()),
            Err(_) | Ok(None) => t!("web_search.tried_later").to_string(),
            Ok(Some(used)) => match used.of {
                Some(of) => t!("web_search.used_so_far", used = used.used, of = of),
                None => String::new(),
            },
        };
        if let Err(e) = keys::keep_for_searches(&key) {
            return Reply::sorry(e);
        }
        // Whoever goes and gets a key wants him to look, and he says so, with
        // the way back beside it.
        let before = std::mem::replace(&mut self.settings.web.look_up, LookUp::Always);
        let changed = before != LookUp::Always;
        if changed {
            if let Err(e) = self.settings.save() {
                self.log("WARN", &e);
            }
        }
        let works = match tried {
            Ok(Some(_)) => t!("web_search.works", site = site.name()),
            _ => t!("web_search.kept", site = site.name()),
        };
        let most = t!(
            "web_search.stops_at",
            most = self.settings.web.most_searches
        );
        let now = match changed {
            true => t!("web_search.looks_now").to_string(),
            false => String::new(),
        };
        let says = [works, now, more, most];
        let says: Vec<&str> = says.iter().map(String::as_str).collect();
        let says: Vec<&str> = says.into_iter().filter(|part| !part.is_empty()).collect();
        let reply = Reply::say(says.join(" "));
        reply.choice_if(
            changed,
            t!("menu.ask_me_each_time"),
            "ask me before you look things up",
        )
    }

    /// `None` when there is no key. An answer that isn't `ok` tells why nothing
    /// was found out.
    pub(super) fn hits_on_the_web(&mut self, question: &str) -> Option<Result<Vec<Hit>, Reply>> {
        if self.settings.web.look_up == LookUp::Never {
            return None;
        }
        let (site, key) = keys::search_key()?;
        let most = self.settings.web.most_searches;
        if self.searches_so_far() >= most {
            let more = most.saturating_add(SOME_MORE);
            return Some(Err(Reply::sorry(t!(
                "web_search.at_the_limit",
                most = most
            ))
            .choice(
                t!("web_search.some_more", count = SOME_MORE),
                format!("at most {more} web searches a month"),
            )));
        }
        if !self.count_one() {
            return Some(Err(Reply::sorry(t!("web_search.cant_count"))));
        }
        let hits = site.search(&self.search_address(site), key.reveal(), question);
        Some(hits.map_err(|trouble| self.search_trouble(site, &trouble)))
    }

    fn search_trouble(&self, site: Site, trouble: &Trouble) -> Reply {
        self.log("WARN", &format!("the web wasn't searched: {trouble}"));
        let name = site.name();
        match trouble {
            Trouble::WrongKey => Reply::sorry(t!("web_search.turned_down", site = name))
                .choice(t!("web_search.replace_it"), "change my web search key"),
            Trouble::UsedUp => Reply::sorry(t!("web_search.used_up", site = name)),
            Trouble::Busy => Reply::sorry(t!("get_picture.too_busy", source = name)),
            Trouble::Unreachable(_) => Reply::sorry(t!("looked_up.cant_reach", source = name)),
            Trouble::Other(_) => Reply::sorry(t!("looked_up.no_answer", source = name)),
        }
    }

    /// When he looks things up, and the one place for the key.
    pub(super) fn section_for_the_web(&self) -> Section {
        let now = match self.settings.web.look_up {
            LookUp::Always => 0,
            LookUp::Ask => 1,
            LookUp::Never => 2,
        };
        let when = pick(
            t!("web_search.looks_things_up"),
            &[
                (t!("menu.always"), "always look things up without asking me"),
                (
                    t!("menu.ask_me_each_time"),
                    "ask me before you look things up",
                ),
                (t!("menu.never"), "never look things up"),
            ],
            Some(now),
        )
        .more(t!("web_search.more_when"));
        section(t!("web_search.title"), vec![when, self.row_for_the_key()])
    }

    fn row_for_the_key(&self) -> Row {
        let row = match keys::search_key() {
            None => row(
                t!("web_search.no_key"),
                Kind::Shows,
                &[(t!("web_search.add_it"), "add a web search key")],
                None,
            ),
            Some((site, _)) => {
                let label = t!(
                    "web_search.key_of",
                    site = site.name(),
                    count = self.searches_so_far(),
                    most = self.settings.web.most_searches
                );
                let ways = [
                    (t!("web_search.replace_it"), "change my web search key"),
                    (t!("web_search.remove_it"), "remove my web search key"),
                ];
                row(&label, Kind::Shows, &ways, None)
            }
        };
        row.more(t!("web_search.more_key"))
    }
}

fn this_month() -> String {
    Local::now().format("%Y-%m").to_string()
}

fn ask_for_it(session: &mut Session, says: &str) -> Reply {
    session.pending = Some(Pending::Key(KeyFor::Search));
    Reply {
        secret: Some(t!("web_search.paste_your_key").to_string()),
        ..Reply::ask_back(says)
    }
    .choice(
        t!("cloud_voice.where_do_i_get_one"),
        "where do i get a web search key",
    )
    .choice(t!("cloud_voice.not_now"), "no")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_asked_about_in_many_ways() {
        use SearchWish::*;
        for (text, wish) in [
            ("add a web search key", Some(Give)),
            ("I want to paste my tavily key", Some(Give)),
            ("turn on web search", Some(Give)),
            ("set up searching the web", Some(Give)),
            ("change my web search key", Some(Replace)),
            ("i have a new brave api key", Some(Replace)),
            ("forget my search key", Some(Remove)),
            ("where do i get a web search key", Some(WhereFrom)),
            ("how many web searches are left?", Some(HowItStands)),
            ("do you have a web search key", Some(HowItStands)),
            ("at most 200 web searches a month", Some(Most(200))),
            ("search the web for cheap piano keys in town", None),
            ("search the web for pancakes", None),
            ("open brave", None),
            ("search my files for the key", None),
            ("change my openai key", None),
        ] {
            assert_eq!(search_wish(text), wish, "{text}");
        }
    }
}
