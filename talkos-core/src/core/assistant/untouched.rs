//! What nobody has chosen yet, said once with the hello. A no is a no for
//! good, and so is saying nothing about it. Where anyone chose something, this
//! keeps quiet.

use crate::t;

use super::dns;
use super::engine::{confirmation, Assistant, Confirmation};
use super::windows::call;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Offer {
    /// To take care of the computer while nobody is there.
    Care,
    /// The screen got much bigger, and with it everything on it smaller.
    Screen,
    Dns,
}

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
        self.dns_nobody_chose().map(|says| (Offer::Dns, says))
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
