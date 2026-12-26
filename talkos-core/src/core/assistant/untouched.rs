//! What nobody has chosen yet, said once with the hello. A no is a no for
//! good, and so is saying nothing about it. Where anyone chose something, this
//! keeps quiet.

use crate::t;

use super::dns;
use super::engine::{confirmation, Assistant, Confirmation, OnProgress, Session};
use super::reply::Reply;
use super::windows::call;
use crate::core::exec::plan::{Plan, Undo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Offer {
    /// To take care of the computer while nobody is there.
    Care,
    /// To go on tidying up by himself, which was one thing with updates once.
    Tidy,
    /// To let the program behind the model keep fewer old questions in memory.
    LessMemory,
    /// The screen got much bigger, and with it everything on it smaller.
    Screen,
    Dns,
}

const MEMORY: &str = "fewer old questions in memory";
const SCREEN: &str = "a bigger screen size";
/// Percent. Less than this isn't worth a word.
const A_LOT: u32 = 20;

impl Offer {
    /// The buttons: what each says, and works as it stands.
    pub(super) fn answers(self) -> [&'static str; 3] {
        match self {
            Self::Care => [
                t!("housekeeping.yes_every_day"),
                t!("housekeeping.yes_ask_me"),
                t!("housekeeping.no_thanks"),
            ],
            Self::Tidy => [
                t!("menu.when_im_away"),
                t!("menu.ask_me_each_time"),
                t!("menu.never"),
            ],
            Self::LessMemory => [
                t!("untouched.limit_it"),
                t!("untouched.leave_it"),
                t!("engine.what_can_you_do"),
            ],
            Self::Screen => [
                t!("untouched.make_it_bigger"),
                t!("untouched.leave_the_size"),
                t!("engine.what_can_you_do"),
            ],
            Self::Dns => [dns::YES, dns::NO, dns::MORE],
        }
    }

    /// Leaving the size alone is nothing to do. Leaving DNS alone is also a
    /// thing to say on any other day.
    pub(super) fn is_left_alone(self, whole: &str) -> bool {
        match self {
            Self::Screen => whole == self.answers()[1],
            Self::Care => whole == self.answers()[2],
            // It asks first already.
            Self::Tidy | Self::LessMemory => whole == self.answers()[1],
            Self::Dns => false,
        }
    }

    /// The first thing said after the hello, in full words.
    pub(super) fn answered(self, text: &str) -> Option<&'static str> {
        if let Some(button) = self.answers().into_iter().find(|a| *a == text) {
            return Some(button);
        }
        let more = text.to_lowercase().contains("more");
        match confirmation(text) {
            Some(Confirmation::No) if self == Self::Care => Some(self.answers()[2]),
            Some(Confirmation::No) => Some(self.answers()[1]),
            Some(_) => Some(self.answers()[0]),
            None if more && self == Self::Dns && text.split_whitespace().count() <= 4 => {
                Some(dns::MORE)
            }
            None => None,
        }
    }
}

impl Assistant {
    pub(super) fn something_untouched(&self) -> Option<(Offer, &'static str)> {
        if self.the_screen_grew() {
            return Some((Offer::Screen, t!("untouched.the_screen_grew")));
        }
        if self.may_i_take_care() {
            return Some((Offer::Care, t!("housekeeping.shall_i")));
        }
        if self.may_i_go_on_tidying() {
            return Some((Offer::Tidy, t!("updates.may_i_go_on_tidying")));
        }
        if self.model_keeps_too_much() {
            return Some((Offer::LessMemory, t!("untouched.keeps_too_much")));
        }
        self.dns_nobody_chose().map(|says| (Offer::Dns, says))
    }

    /// An Ollama of the whole computer lets its model server keep up to 8 GB
    /// of old questions. One that TalkOS brought has the limit already.
    fn model_keeps_too_much(&self) -> bool {
        if self.was_offered(MEMORY) {
            return false;
        }
        let said = self.look_up(
            "pgrep -x llama-server >/dev/null && systemctl is-active --quiet ollama \
             && systemctl show ollama -p Environment",
        );
        let theirs = said.success() && said.stdout.starts_with("Environment=");
        theirs && !said.stdout.contains("LLAMA_ARG_CACHE_RAM") && self.offers_once(MEMORY)
    }

    pub(super) fn keep_less_in_memory(
        &mut self,
        session: &mut Session,
        progress: OnProgress,
    ) -> Reply {
        const FILE: &str = "/etc/systemd/system/ollama.service.d/talkos.conf";
        const AGAIN: &str = "sudo systemctl daemon-reload && sudo systemctl restart ollama";
        let mut plan = Plan::new(
            t!("untouched.limit_what_it_keeps"),
            vec![
                format!("sudo install -D -m 644 /usr/share/talkos/ollama.conf {FILE}"),
                AGAIN.to_string(),
            ],
        );
        plan.undo = Some(Undo {
            done: t!("untouched.limited").to_string(),
            commands: vec![format!("sudo rm -f {FILE}"), AGAIN.to_string()],
        });
        self.propose(session, plan, progress)
    }

    /// Since the last hello, on a computer where nobody set how big things are.
    fn the_screen_grew(&self) -> bool {
        if self.was_offered(SCREEN) {
            return false;
        }
        // "(uint32 125, uint32 100)": how big things usually are on a screen
        // like this one, and how big they are.
        let said = self.look_up(&call("Size", " look '' '' ''")).stdout;
        let numbers: Vec<u32> = said
            .replace("uint32", "")
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let [usual, now] = numbers.as_slice() else {
            return false;
        };
        let before = self.parts.shelf.usual_scale(*usual);
        let grew = before.is_some_and(|before| *usual >= before + A_LOT);
        if !grew || *now != 100 || *usual < now + A_LOT {
            return false;
        }
        let text = self.look_up("gsettings get org.gnome.desktop.interface text-scaling-factor");
        text.stdout.trim() == "1.0" && self.offers_once(SCREEN)
    }
}
