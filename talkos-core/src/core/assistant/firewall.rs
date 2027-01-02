// ============================================================================
// File: talkos-core/src/core/assistant/firewall.rs
// Module: Firewall (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Turn on my firewall", and off again, and whether it is on. Everything else
// that is asked about it is answered elsewhere.
//
//   - Tool: ufw, the firewall that Ubuntu comes with. When it is missing, it
//     is installed first. Where firewalld runs, Paco leaves things alone.
//   - On is the safe way, so it happens at once. Only where other computers
//     reach something here today is that said first, because it would stop.
//   - Off is asked about first, and both have a way back.
// ============================================================================

use super::again::CHATTER;
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::exec::plan::{Plan, Undo};
use crate::t;

/// What the buttons say for the person. `understand` reads each of them.
const ON: &str = "turn the firewall on";
const KEEP_OPEN: &str = "turn the firewall on and keep that open";
const CLOSE_ALL: &str = "turn the firewall on and close everything";
const OFF: &str = "turn the firewall off";

/// What someone wants from the firewall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    On,
    /// On, with what others can reach today still open. They were told what
    /// that is.
    KeepOpen,
    /// On, and nothing can be reached from outside any more.
    CloseAll,
    Off,
    /// They only want to know.
    IsIt,
}

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a request about the firewall. Returns None for everything that is not
/// plainly on, off or "is it on".
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    match low.as_str() {
        KEEP_OPEN => return Some(Wish::KeepOpen),
        CLOSE_ALL => return Some(Wish::CloseAll),
        _ => {}
    }
    let low = low.replace("fire wall", "firewall");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if !has(&["firewall", "ufw"]) || words.len() > 10 {
        return None;
    }
    // When each word of it is one of these, this is all they ask.
    let asks = [
        "is",
        "my",
        "the",
        "our",
        "this",
        "firewall",
        "ufw",
        "on",
        "off",
        "active",
        "enabled",
        "running",
        "working",
        "currently",
        "already",
        "right",
        "even",
        "actually",
    ];
    if words[0] == "is" && words.len() > 2 && words.iter().all(|w| asks.contains(w)) {
        return Some(Wish::IsIt);
    }
    // A question, a no, a condition, or somebody else's.
    let more = [
        "what", "what's", "how", "why", "when", "which", "who", "where", "is", "are", "was", "did",
        "does", "do", "should", "if", "whether", "after", "before", "until", "unless", "because",
        "not", "don't", "dont", "never", "without", "windows", "router", "phone", "laptop",
        "happens", "rule", "rules", "port", "ports", "for", "remind", "every",
    ];
    if has(&more) {
        return None;
    }
    let turns = has(&["turn", "switch", "put"]);
    let on = turns && has(&["on"]) || has(&["enable", "activate", "start"]);
    let off = turns && has(&["off"]) || has(&["disable", "deactivate", "stop"]);
    match (on, off) {
        (true, false) => Some(Wish::On),
        (false, true) => Some(Wish::Off),
        _ => None,
    }
}

// ============================================================================
// Internal Helpers: How It Is Now
// ============================================================================

/// The commands that look at the firewall. Each line is "name=value", and then
/// come the ports that programs listen on.
const LOOK: &str = r#"echo "there=$(ls /usr/sbin/ufw 2>/dev/null)"
grep -hs '^ENABLED' /etc/ufw/ufw.conf
echo "other=$(systemctl is-active firewalld 2>/dev/null)"
ss -H -lnt 2>/dev/null"#;

const TURN_ON: &str = "sudo ufw --force enable";
const TURN_OFF: &str = "sudo ufw disable";

/// What `LOOK` found.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    /// The program ufw is installed.
    there: bool,
    /// It is set to be on.
    on: bool,
    /// Another firewall (firewalld) looks after this computer.
    other: bool,
    /// The ports that other computers can knock at, sorted, each one once.
    open: Vec<u16>,
}

impl Found {
    /// Reads what `LOOK` printed.
    fn read(said: &str) -> Self {
        let is = |line: &str| said.lines().any(|l| l.trim().eq_ignore_ascii_case(line));
        let mut open: Vec<u16> = said.lines().filter_map(open_to_others).collect();
        open.sort_unstable();
        open.dedup();
        Self {
            there: said.lines().any(|l| l.starts_with("there=/")),
            on: is("ENABLED=yes"),
            other: is("other=active"),
            open,
        }
    }

    /// Returns the open ports in words: "remote login (SSH) and a website".
    fn in_words(&self) -> String {
        let names: Vec<String> = self.open.iter().map(|port| name_of(*port)).collect();
        match names.split_last() {
            Some((last, others)) if !others.is_empty() => {
                t!("firewall.and", others = others.join(", "), last = last)
            }
            Some((only, _)) => only.clone(),
            None => String::new(),
        }
    }
}

/// Returns the port when other computers can reach it, or None.
///
/// `line` comes from `ss`: "LISTEN 0 128 0.0.0.0:22 0.0.0.0:*". An address
/// that only this computer itself can use doesn't count.
fn open_to_others(line: &str) -> Option<u16> {
    let local = line.strip_prefix("LISTEN")?.split_whitespace().nth(2)?;
    let (address, port) = local.rsplit_once(':')?;
    let at_home = address.starts_with("127.") || address == "[::1]" || address.contains('%');
    port.parse().ok().filter(|_| !at_home)
}

/// Returns what a port is usually for, in words, or its number.
fn name_of(port: u16) -> String {
    let name = match port {
        22 => t!("firewall.ssh"),
        80 | 443 | 8080 => t!("firewall.website"),
        139 | 445 => t!("firewall.shared_folders"),
        631 => t!("firewall.printers"),
        3389 | 5900 => t!("firewall.screen"),
        _ => return t!("firewall.port", number = port),
    };
    name.to_string()
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Carries out `wish`: answers how it is, or proposes the commands. What
    /// runs goes through the same checks as any other plan.
    pub(super) fn firewall(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        let found = Found::read(&self.look_up(LOOK).stdout);
        if found.other {
            return Reply::sorry(t!("firewall.another_one"));
        }
        if wish == Wish::IsIt {
            return match (found.on, found.there) {
                (true, _) => {
                    Reply::say(t!("firewall.it_is_on")).choice(t!("firewall.off_label"), OFF)
                }
                (_, true) => {
                    Reply::say(t!("firewall.it_is_off")).choice(t!("firewall.on_label"), ON)
                }
                _ => Reply::say(t!("firewall.not_there")).choice(t!("firewall.get_label"), ON),
            };
        }
        if wish == Wish::Off {
            if !found.on {
                return Reply::say(t!("firewall.off_already"));
            }
            let mut plan = Plan::new(t!("firewall.let_me_off"), vec![TURN_OFF.into()]);
            // Whoever is asked can say no, and the way back is a button.
            plan.show_first = true;
            plan.undo = Some(Undo {
                done: t!("firewall.off").into(),
                commands: vec![TURN_ON.into()],
            });
            return self.propose(session, plan, progress);
        }
        if found.on {
            return Reply::say(t!("firewall.on_already"));
        }
        if wish == Wish::On && !found.open.is_empty() {
            let what = found.in_words();
            return Reply::ask_back(t!("firewall.can_be_reached", what = what))
                .choice(t!("firewall.keep_open"), KEEP_OPEN)
                .choice(t!("firewall.close_all"), CLOSE_ALL);
        }
        let mut commands = Vec::new();
        let mut done = t!("firewall.on").to_string();
        if !found.there {
            commands.push("sudo apt-get install -y ufw".to_string());
        }
        if wish == Wish::KeepOpen && !found.open.is_empty() {
            let allow = |port: &u16| format!("sudo ufw allow {port}/tcp");
            commands.extend(found.open.iter().map(allow));
            // Other computers find shared folders by asking around, and that
            // goes another way than the folders themselves.
            if found.open.iter().any(|port| [139, 445].contains(port)) {
                commands.push("sudo ufw allow 137,138/udp".to_string());
            }
            done = t!("firewall.on_but", what = found.in_words());
        }
        commands.push(TURN_ON.into());
        let mut plan = Plan::new(
            match found.there {
                true => t!("firewall.let_me_on"),
                false => t!("firewall.let_me_get_it"),
            },
            commands,
        );
        plan.show_first = !found.there;
        plan.undo = Some(Undo {
            done,
            commands: vec![TURN_OFF.into()],
        });
        self.propose(session, plan, progress)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that orders, buttons and questions are told apart, and that other
    /// sentences are left alone.
    #[test]
    fn an_order_is_told_from_a_question() {
        for (said, wish) in [
            (ON, Some(Wish::On)),
            (OFF, Some(Wish::Off)),
            ("Can you turn on my firewall?", Some(Wish::On)),
            ("enable the fire wall please", Some(Wish::On)),
            ("switch ufw off", Some(Wish::Off)),
            ("disable my firewall", Some(Wish::Off)),
            (KEEP_OPEN, Some(Wish::KeepOpen)),
            (CLOSE_ALL, Some(Wish::CloseAll)),
            ("is my firewall on?", Some(Wish::IsIt)),
            ("is the ufw even active", Some(Wish::IsIt)),
            ("is my firewall good enough?", None),
            ("is there a firewall on this", None),
            ("is a firewall", None),
            ("should I turn on the firewall?", None),
            ("what happens if I turn off the firewall", None),
            ("don't turn off my firewall", None),
            ("how do I turn on the firewall", None),
            ("what are recommended firewall settings", None),
            ("turn off the windows firewall", None),
            ("open a port in the firewall", None),
            ("turn on the lights", None),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }

    /// Proves that a port only counts as open when others can reach it, and
    /// that ufw and firewalld are told apart.
    #[test]
    fn what_others_reach_is_told_apart_from_the_rest() {
        let found = Found::read(
            "there=/usr/sbin/ufw\nENABLED=no\nother=inactive\n\
             LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n\
             LISTEN 0 128 [::]:22 [::]:*\n\
             LISTEN 0 128 127.0.0.1:631 0.0.0.0:*\n\
             LISTEN 0 4096 *:9000 *:*\n",
        );
        assert_eq!(found.open, [22, 9000]);
        assert!(found.there && !found.on && !found.other);
        assert_eq!(found.in_words(), "remote login (SSH) and port 9000");
        let found = Found::read("there=\nother=active\n");
        assert!(!found.there && found.other);
    }
}

// END OF FILE
