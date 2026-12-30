// ============================================================================
// File: talkos-core/src/core/assistant/time_zone.rs
// Module: Time Zone and Setting the Clock
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Changes the time zone ("change the time zone to Lisbon"), and whether the
// clock is set from the internet.
//
//   - How: `timedatectl`, the tool of the system for this. It needs
//     administrator rights, so each change is a plan that is shown first or
//     asked about like any other.
//   - Places: everyday.rs knows which zone a city or a country is in. When a
//     country has several, the reply asks for the city.
//   - Undo: the plan sets back the zone or the switch from before.
// ============================================================================

use super::engine::{Assistant, OnProgress, Session};
use super::everyday::{zone_there, Zone};
use super::reply::Reply;
use crate::core::exec::plan::{quote, Plan, Undo};
use crate::t;

/// What someone wants to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// The zone of this place from now on.
    Place(String),
    /// Set by itself, or by hand.
    FromTheInternet(bool),
}

/// Reads a wish about the time zone or the clock, or returns None. Questions
/// and sentences with a "not" in them never change anything.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low
        .replace("time-zone", "time zone")
        .replace("timezone", "time zone");
    let low = low.trim_end_matches(['.', '!', '?']);
    let words: Vec<&str> = low.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = [
        "what", "what's", "which", "why", "how", "when", "is", "does", "did", "should", "if",
    ];
    if asks.contains(&words[0]) || has(&["don't", "dont", "not", "never"]) {
        return None;
    }
    let sets = has(&[
        "set", "change", "switch", "move", "put", "make", "update", "adjust",
    ]);
    if low.contains("time zone") {
        let after = low.split_once("time zone")?.1;
        let place = [" to ", " for "]
            .iter()
            .find_map(|to| after.split_once(to))?
            .1;
        let place = place
            .trim()
            .trim_start_matches("the ")
            .trim_end_matches(" please");
        // "By itself" is a switch of Ubuntu's own.
        let by_itself = place.contains("automatic") || place.contains("itself");
        return (sets && !by_itself && !place.is_empty()).then(|| Wish::Place(place.to_string()));
    }
    let clock = has(&["clock", "time", "date"]);
    let net = has(&["internet", "network", "ntp", "online"]);
    // "Stop setting the time from the internet".
    let sets = sets
        || has(&[
            "get",
            "sync",
            "synchronize",
            "setting",
            "getting",
            "syncing",
            "take",
        ]);
    if clock && net && sets {
        return Some(Wish::FromTheInternet(!has(&[
            "stop", "off", "without", "no",
        ])));
    }
    None
}

/// Prints the time zone that is set.
const NOW: &str = "timedatectl show -p Timezone --value";
/// Prints "yes" when the clock is set from the internet.
const SYNCS: &str = "timedatectl show -p NTP --value";

/// Returns the command that sets this time zone.
fn to(zone: &str) -> String {
    format!("sudo timedatectl set-timezone {}", quote(zone))
}

impl Assistant {
    /// Changes what `wish` says, or tells that it is that way already. A place
    /// that isn't known, or is in several zones, gets a reply without a change.
    pub(super) fn time_zone(
        &mut self,
        session: &mut Session,
        wish: &Wish,
        progress: OnProgress,
    ) -> Reply {
        let (title, command, back, done) = match wish {
            Wish::Place(place) => {
                let zone = match zone_there(place) {
                    Some(Zone::One(zone)) => zone,
                    Some(Zone::Several(cities)) => {
                        let which = t!("time_zone.which_one", place = place);
                        return cities.iter().fold(Reply::ask_back(which), |reply, city| {
                            reply.choice(city.as_str(), format!("change the time zone to {city}"))
                        });
                    }
                    None => return Reply::sorry(t!("time_zone.not_there", place = place)),
                };
                let now = self.look_up(NOW).stdout.trim().to_string();
                let city = |zone: &str| zone.rsplit('/').next().unwrap_or(zone).replace('_', " ");
                if now == zone {
                    return Reply::say(t!("time_zone.that_already", city = city(&zone)));
                }
                let done = t!("time_zone.done", city = city(&zone));
                let title = t!("time_zone.let_me", city = city(&zone));
                (title, to(&zone), (!now.is_empty()).then(|| to(&now)), done)
            }
            Wish::FromTheInternet(on) => {
                let set = |on: bool| format!("sudo timedatectl set-ntp {on}");
                let now = self.look_up(SYNCS).stdout.trim() == "yes";
                let done = match on {
                    true => t!("time_zone.by_itself"),
                    false => t!("time_zone.by_hand"),
                };
                if now == *on {
                    return Reply::say(done);
                }
                let title = match on {
                    true => t!("time_zone.let_it"),
                    false => t!("time_zone.stop_it"),
                };
                (
                    title.to_string(),
                    set(*on),
                    Some(set(now)),
                    done.to_string(),
                )
            }
        };
        let mut plan = Plan::new(title, vec![command]);
        plan.undo = Some(Undo {
            done,
            commands: back.into_iter().collect(),
        });
        self.propose(session, plan, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place is read out of the sentence, and the switch for the internet
    /// is understood on and off. Questions and a clock that is moved on the
    /// screen are not.
    #[test]
    fn the_place_is_heard() {
        for (text, wish) in [
            ("change the time zone to lisbon", Some("lisbon")),
            ("set my timezone to New York please", Some("new york")),
            ("switch the time zone over to Japan", Some("japan")),
            ("what time zone is lisbon in", None),
            ("set the time zone to automatic", None),
            ("change the time", None),
        ] {
            let wish = wish.map(|place| Wish::Place(place.to_string()));
            assert_eq!(understand(text), wish, "{text}");
        }
        let net = |text| understand(text);
        assert_eq!(
            net("set the clock by itself from the internet"),
            Some(Wish::FromTheInternet(true))
        );
        assert_eq!(
            net("stop setting the time from the internet"),
            Some(Wish::FromTheInternet(false))
        );
        assert_eq!(net("put the clock on the left"), None);
    }
}

// END OF FILE
