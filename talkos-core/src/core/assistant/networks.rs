// ============================================================================
// File: talkos-core/src/core/assistant/networks.rs
// Module: Networks (kept ones, VPN and hotspot)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Forget the network at the cafe", "connect my VPN", "turn on the hotspot":
// what this computer has kept about networks, and what it can be for others.
//
//   - How it works: `understand` reads the sentence, `networks` asks
//     NetworkManager (the program nmcli) what is kept, and proposes a plan
//     with the command. The plan goes through the same checks as any other.
//   - Limit: a hotspot is not started here. The page in the settings is
//     offered, because the name and the password are there.
// ============================================================================

use super::again::CHATTER;
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::exec::plan::{quote, Plan, Undo};
use crate::core::text::is_typo_of;
use crate::t;

/// Prints one line for each kept network: its kind, whether it is on, and its
/// name.
const LIST: &str = "nmcli -t -f TYPE,ACTIVE,NAME connection show 2>/dev/null";

/// What someone wants done with a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// Forget the one with this name, and its password with it.
    Forget(String),
    /// Which ones are kept.
    Kept,
    /// Connect a VPN, or disconnect it when `on` is false.
    Vpn {
        on: bool,
        /// Empty when they didn't say which one.
        name: String,
    },
    /// Turn the hotspot on or off.
    Hotspot(bool),
}

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a sentence about networks and returns what is wanted, or None if it is
/// about something else, like a question or the wifi itself.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let plain = text.trim().replace('\u{2019}', "'");
    let words: Vec<&str> = plain
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ".,!?\"".contains(c)))
        .filter(|w| !w.is_empty() && !CHATTER.contains(&w.to_lowercase().as_str()))
        .collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| w.to_lowercase().replace("wi-fi", "wifi"))
        .collect();
    if low.is_empty() || low.len() > 12 {
        return None;
    }
    let has = |any: &[&str]| low.iter().any(|w| any.contains(&w.as_str()));
    let begins = |any: &[&str]| any.contains(&low[0].as_str());
    let network = has(&["network", "networks", "wifi", "wifis", "ssid"]);
    let others = [
        "why", "how", "what's", "whats", "is", "does", "did", "should", "when", "if", "don't",
        "dont", "not", "never", "password", "about", "drive", "drives", "folder", "file", "files",
        "share",
    ];
    // Returns what names the network, in their spelling and without the words
    // that only say that it is one. `skip` are the verbs to leave out as well.
    let named = |skip: &[&str]| -> String {
        let small = [
            "the", "my", "a", "an", "to", "on", "of", "at", "in", "from", "called", "named",
            "please", "network", "networks", "wifi", "ssid", "saved", "this", "that",
        ];
        let kept = words.iter().zip(&low);
        let kept =
            kept.filter(|(_, l)| !small.contains(&l.as_str()) && !skip.contains(&l.as_str()));
        kept.map(|(w, _)| *w).collect::<Vec<_>>().join(" ")
    };
    if begins(&["which", "what", "show", "list"])
        && network
        && has(&["saved", "known", "remembered", "kept", "remember"])
    {
        return Some(Wish::Kept);
    }
    if has(&others) {
        return None;
    }
    if begins(&["forget", "remove", "delete"]) && network {
        let name = named(&["forget", "remove", "delete"]);
        return (!name.is_empty()).then_some(Wish::Forget(name));
    }
    let off = has(&["off", "disconnect", "stop", "disable", "leave"]);
    let on = has(&[
        "on", "connect", "start", "enable", "use", "join", "open", "make", "turn",
    ]);
    if has(&["vpn"]) && (on || off) && !has(&["install", "set", "add", "new", "settings"]) {
        let verbs = [
            "vpn",
            "off",
            "disconnect",
            "stop",
            "disable",
            "leave",
            "connect",
            "start",
            "enable",
            "use",
            "join",
            "turn",
            "switch",
            "open",
            "make",
        ];
        let name = named(&verbs);
        return Some(Wish::Vpn { on: !off, name });
    }
    let hotspot = has(&["hotspot"]) || has(&["hot"]) && has(&["spot"]);
    if hotspot && (on || off) && !has(&["phone", "phone's", "settings"]) {
        return Some(Wish::Hotspot(!off));
    }
    None
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// One network that is kept, as nmcli lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    /// "802-11-wireless", "vpn", "wireguard" and so on.
    kind: String,
    active: bool,
    name: String,
}

/// Reads the list that nmcli prints, like "802-11-wireless:yes:Harbor Cafe".
/// It has a backslash before a colon that is part of the name.
fn kept(list: &str) -> Vec<Kept> {
    list.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ':');
            Some(Kept {
                kind: parts.next()?.to_string(),
                active: parts.next()? == "yes",
                name: parts.next()?.replace("\\:", ":"),
            })
        })
        .collect()
}

/// Returns the networks that this name fits. If one has exactly this name,
/// only that. Otherwise all that have every word of it, also with a slip of
/// the finger.
fn fitting<'a>(all: &'a [Kept], name: &str) -> Vec<&'a Kept> {
    let same = |one: &&Kept| one.name.eq_ignore_ascii_case(name);
    let exact: Vec<&Kept> = all.iter().filter(same).collect();
    if !exact.is_empty() {
        return exact;
    }
    let words = |text: &str| -> Vec<String> {
        let low = text.to_lowercase();
        let all = low.split(|c: char| !c.is_alphanumeric());
        all.filter(|w| !w.is_empty()).map(str::to_string).collect()
    };
    let asked = words(name);
    let fits = |one: &&Kept| {
        let there = words(&one.name);
        !asked.is_empty()
            && asked
                .iter()
                .all(|w| there.iter().any(|t| t == w || is_typo_of(w, t)))
    };
    all.iter().filter(fits).collect()
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Does what was wanted and returns the answer. A name that fits several is
    /// asked back with a button for each, six at most.
    pub(super) fn networks(
        &mut self,
        session: &mut Session,
        wish: &Wish,
        progress: OnProgress,
    ) -> Reply {
        let all = kept(&self.look_up(LIST).stdout);
        let wireless: Vec<Kept> = all
            .iter()
            .filter(|one| one.kind == "802-11-wireless")
            .cloned()
            .collect();
        match wish {
            Wish::Kept => {
                if wireless.is_empty() {
                    return Reply::say(t!("networks.none_kept"));
                }
                let names: Vec<&str> = wireless.iter().map(|one| one.name.as_str()).collect();
                Reply::say(t!("networks.these_are_kept", count = names.len()))
                    .details(names.join("\n"))
            }
            Wish::Forget(name) => {
                let fits = fitting(&wireless, name);
                // This pattern only fits when exactly one is left. Everything
                // else goes into the `else` part.
                let [one] = fits[..] else {
                    let ask = match fits.is_empty() {
                        true => Reply::sorry(t!("networks.not_kept", name = name)),
                        false => Reply::ask_back(t!("networks.which_one", name = name)),
                    };
                    let shown = if fits.is_empty() { Vec::new() } else { fits };
                    return shown.into_iter().take(6).fold(ask, |ask, one| {
                        let say = format!("forget the network {}", one.name);
                        ask.choice(one.name.as_str(), say)
                    });
                };
                let mut plan = Plan::new(
                    t!("networks.forget", name = one.name),
                    vec![format!("nmcli connection delete id {}", quote(&one.name))],
                );
                // Its password goes with it, so the plan is shown first.
                plan.show_first = true;
                self.propose(session, plan, progress)
            }
            Wish::Vpn { on, name } => {
                let vpns: Vec<Kept> = all
                    .into_iter()
                    .filter(|one| ["vpn", "wireguard"].contains(&one.kind.as_str()))
                    .filter(|one| *on || one.active)
                    .collect();
                let fits = match name.is_empty() {
                    true => vpns.iter().collect(),
                    false => fitting(&vpns, name),
                };
                let one = match (&fits[..], on) {
                    ([one], _) => *one,
                    ([], false) => return Reply::say(t!("networks.no_vpn_on")),
                    ([], true) => {
                        return Reply::sorry(t!("networks.no_vpn"))
                            .choice(t!("networks.add_one"), "open network settings")
                    }
                    (many, _) => {
                        let ask = Reply::ask_back(t!("networks.which_vpn"));
                        return many.iter().take(6).fold(ask, |ask, one| {
                            let order = match on {
                                true => "connect the vpn",
                                false => "disconnect the vpn",
                            };
                            ask.choice(one.name.as_str(), format!("{order} {}", one.name))
                        });
                    }
                };
                if *on && one.active {
                    return Reply::say(t!("networks.is_on", name = one.name));
                }
                let turn = |up: bool| {
                    let way = if up { "up" } else { "down" };
                    format!("nmcli connection {way} id {}", quote(&one.name))
                };
                let done = match on {
                    true => t!("networks.vpn_on", name = one.name),
                    false => t!("networks.vpn_off", name = one.name),
                };
                let mut plan = Plan::new(done.clone(), vec![turn(*on)]);
                plan.undo = Some(Undo {
                    done,
                    commands: vec![turn(!*on)],
                });
                self.propose(session, plan, progress)
            }
            // The name and the password of it are on the page, with a code
            // that a phone can scan.
            Wish::Hotspot(true) => Reply::say(t!("networks.hotspot_page"))
                .choice(t!("wifi_password.open"), "open wifi settings"),
            Wish::Hotspot(false) => {
                let spot = wireless
                    .iter()
                    .find(|one| one.active && one.name.to_lowercase().contains("hotspot"));
                let Some(spot) = spot else {
                    return Reply::say(t!("networks.no_hotspot"));
                };
                let done = t!("networks.hotspot_off");
                let off = format!("nmcli connection down id {}", quote(&spot.name));
                let on = format!("nmcli connection up id {}", quote(&spot.name));
                let mut plan = Plan::new(done.to_string(), vec![off]);
                plan.undo = Some(Undo {
                    done: done.to_string(),
                    commands: vec![on],
                });
                self.propose(session, plan, progress)
            }
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Wishes about networks are read, and what only sounds like them is left
    /// alone.
    #[test]
    fn what_is_wanted_of_a_network() {
        let vpn = |on, name: &str| {
            let name = name.to_string();
            Some(Wish::Vpn { on, name })
        };
        for (text, wish) in [
            (
                "forget the network Blue Door",
                Some(Wish::Forget("Blue Door".into())),
            ),
            (
                "remove the wifi of Blue Door please",
                Some(Wish::Forget("Blue Door".into())),
            ),
            ("which wifi networks are saved", Some(Wish::Kept)),
            ("connect the vpn", vpn(true, "")),
            ("connect to the Oslo vpn", vpn(true, "Oslo")),
            ("turn the vpn off", vpn(false, "")),
            ("turn on the hotspot", Some(Wish::Hotspot(true))),
            ("stop the wifi hotspot", Some(Wish::Hotspot(false))),
            ("forget what i said about the network", None),
            ("what is a vpn", None),
            ("install a vpn", None),
            ("connect to my phone's hotspot", None),
            ("turn off the wifi", None),
            ("delete the network drive notes", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
    }

    /// A colon in a name, a part of a name and slips are all understood.
    #[test]
    fn a_name_is_found_among_what_is_kept() {
        let all = kept(
            "802-11-wireless:yes:blue door\n802-11-wireless:no:blue door guest\n\
             vpn:no:Oslo\\: work\n",
        );
        assert_eq!(all[2].name, "Oslo: work");
        assert_eq!(fitting(&all, "blue door").len(), 1);
        assert_eq!(fitting(&all, "blue").len(), 2);
        assert_eq!(fitting(&all, "blue dor gest")[0].name, "blue door guest");
        assert!(fitting(&all, "harbor").is_empty());
    }
}

// END OF FILE
