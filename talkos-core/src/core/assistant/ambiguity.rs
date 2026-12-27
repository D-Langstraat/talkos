//! When he does it, when he says what he picked, and when he asks.
//!
//! People leave things out. A system that fills every gap by itself does what
//! nobody wanted, and one that asks about every gap is no help. So there is
//! one place that decides, for every order, with these questions in this
//! order. The first that fits settles it:
//!
//! 1. It can't be undone: he always asks, and says plainly what will happen.
//! 2. These very words were taught: he does it.
//! 3. They named what to do and what with: he does it.
//! 4. A wrong guess wouldn't matter: he picks, and says what he picked.
//! 5. Else he asks one question, with his best guess in it.
//!
//! A model says what an order may be. It never says whether to ask, because
//! it sounds as sure when it is wrong. What was left open is found by
//! comparing its order with their words, and what a wrong guess would cost
//! goes by the deed.
//!
//! How many questions are too many is different for everyone, and nobody has
//! to set it: whoever says yes to the same kind of question three times in a
//! row gets no more of that kind, only a word on what was picked. The first
//! correction brings the questions back. Nothing loosens the first rule.

use crate::t;

/// Yeses in a row to one kind of question, after which he stops asking it.
pub const ENOUGH: u32 = 3;

/// What was left open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gap {
    /// What to do: "snorfle the lamp".
    Deed,
    /// What to do it with: "open the browser", and there are programs.
    Thing,
    /// Only where, how much or by what name.
    Detail,
}

/// What an order is about, for the kinds of questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    Files,
    Programs,
    Settings,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    /// Nothing brings it back.
    pub for_good: bool,
    /// They taught these words, or said yes to them before.
    pub taught: bool,
    pub gap: Option<Gap>,
    /// It moves their files, or something leaves the computer.
    pub matters: bool,
    /// Yeses in a row to this kind of question, once there was an answer.
    pub yeses: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// The question belongs to the deed, and comes every time.
    AlwaysAsk,
    Do,
    /// Do it, and say what was picked.
    DoAndSay,
    Ask,
}

/// Why, for whoever asks "why did you ask me that?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    ForGood,
    Taught,
    Named,
    /// Where or how much: a wrong guess is put right with a word.
    SmallThing,
    /// They kept saying yes to this kind of question.
    SaidYesBefore,
    NewDeed,
    NewThing,
    /// The last guess of this kind was wrong.
    Corrected,
}

impl Reason {
    pub fn in_words(self) -> &'static str {
        match self {
            Self::ForGood => t!("ambiguity.for_good"),
            Self::Taught => t!("ambiguity.taught"),
            Self::Named => t!("ambiguity.named"),
            Self::SmallThing => t!("ambiguity.small_thing"),
            Self::SaidYesBefore => t!("ambiguity.said_yes_before"),
            Self::NewDeed => t!("ambiguity.new_deed"),
            Self::NewThing => t!("ambiguity.new_thing"),
            Self::Corrected => t!("ambiguity.corrected"),
        }
    }
}

impl Case {
    /// The one place where this is decided.
    pub fn decide(self) -> (Decision, Reason) {
        if self.for_good {
            return (Decision::AlwaysAsk, Reason::ForGood);
        }
        if self.taught {
            return (Decision::Do, Reason::Taught);
        }
        let Some(gap) = self.gap else {
            return (Decision::Do, Reason::Named);
        };
        match (gap, self.yeses) {
            (_, Some(yeses)) if yeses >= ENOUGH => (Decision::DoAndSay, Reason::SaidYesBefore),
            (_, Some(0)) => (Decision::Ask, Reason::Corrected),
            (Gap::Detail, None) if !self.matters => (Decision::DoAndSay, Reason::SmallThing),
            (Gap::Deed, _) => (Decision::Ask, Reason::NewDeed),
            (Gap::Thing | Gap::Detail, _) => (Decision::Ask, Reason::NewThing),
        }
    }
}

/// The name of a kind of question, as its answers are counted.
pub fn kind(gap: Gap, area: Area) -> String {
    let gap = match gap {
        Gap::Deed => "deed",
        Gap::Thing => "thing",
        Gap::Detail => "detail",
    };
    let area = match area {
        Area::Files => "files",
        Area::Programs => "programs",
        Area::Settings => "settings",
        Area::Other => "other",
    };
    [gap, area].join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_question_that_fits_settles_it() {
        let named = Case {
            for_good: false,
            taught: false,
            gap: None,
            matters: false,
            yeses: None,
        };
        let deed = Case {
            gap: Some(Gap::Deed),
            ..named
        };
        let thing = Case {
            gap: Some(Gap::Thing),
            ..named
        };
        let detail = Case {
            gap: Some(Gap::Detail),
            ..named
        };
        let after = |case: Case, yeses| Case {
            yeses: Some(yeses),
            ..case
        };
        for (case, decision, reason) in [
            (named, Decision::Do, Reason::Named),
            (deed, Decision::Ask, Reason::NewDeed),
            (thing, Decision::Ask, Reason::NewThing),
            (detail, Decision::DoAndSay, Reason::SmallThing),
            (
                Case {
                    matters: true,
                    ..detail
                },
                Decision::Ask,
                Reason::NewThing,
            ),
            (
                Case {
                    taught: true,
                    ..after(deed, 0)
                },
                Decision::Do,
                Reason::Taught,
            ),
            (after(thing, ENOUGH - 1), Decision::Ask, Reason::NewThing),
            (
                after(thing, ENOUGH),
                Decision::DoAndSay,
                Reason::SaidYesBefore,
            ),
            // A correction brings the questions back, also for small things.
            (after(deed, 0), Decision::Ask, Reason::Corrected),
            (after(detail, 0), Decision::Ask, Reason::Corrected),
            // However often they said yes, and whoever taught it.
            (
                Case {
                    for_good: true,
                    taught: true,
                    ..after(deed, 99)
                },
                Decision::AlwaysAsk,
                Reason::ForGood,
            ),
        ] {
            assert_eq!(case.decide(), (decision, reason), "{case:?}");
        }
    }
}
