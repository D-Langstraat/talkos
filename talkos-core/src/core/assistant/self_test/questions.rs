//! What is asked: made-up people with everyday questions.
//!
//! Each line of the file is one item, and a tab stands between the turns of a
//! chat. Nothing in it is about a real person.

use super::kept::Which;
use chrono::NaiveDate;
use std::sync::OnceLock;

const FILE: &str = include_str!("../../../../lang/self_test.tsv");
const OF_THE_WEB: &str = include_str!("../../../../lang/web_test.tsv");
/// So many go to the model in the cloud, which costs something.
const IN_THE_CLOUD: usize = 60;

/// One question, or the turns of a chat.
pub(super) type Item = Vec<&'static str>;

/// How the answer to one about the world is known to be right.
pub(super) struct Checked {
    /// The last day on which it is. `None` when it is another one every day.
    until: Option<NaiveDate>,
    /// One of these is in a right answer.
    says: Vec<&'static str>,
    /// Where somebody looked it up for this test.
    pub source: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    Right,
    Wrong,
    /// Only somebody who looks now can tell.
    LookYourself,
}

impl Checked {
    pub fn judge(&self, answer: &str, today: NaiveDate) -> Verdict {
        let low = answer.to_lowercase();
        let has = self.says.iter().any(|says| low.contains(says));
        match self.until {
            Some(until) if today <= until => match has {
                true => Verdict::Right,
                false => Verdict::Wrong,
            },
            // A price without a figure is none on any day.
            None if !has => Verdict::Wrong,
            _ => Verdict::LookYourself,
        }
    }

    /// What it should say.
    pub fn in_words(&self) -> String {
        self.says.first().copied().unwrap_or_default().to_string()
    }
}

/// Those about the world, by the way they are asked: first each of them in one
/// way, and then all of them in another.
pub(super) fn of_the_web() -> &'static [(Item, Checked)] {
    static ALL: OnceLock<Vec<(Item, Checked)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let lines = OF_THE_WEB.lines().filter(|l| !l.starts_with('#'));
        let lines: Vec<Vec<&str>> = lines.map(|l| l.split('\t').collect()).collect();
        let ways = lines.iter().map(|l| l.len()).max().unwrap_or(0);
        let mut all = Vec::new();
        for way in 3..ways {
            for line in &lines {
                let [until, says, source, ..] = line[..] else {
                    continue;
                };
                let Some(asked) = line.get(way) else {
                    continue;
                };
                let until = match until {
                    "?" => None,
                    "-" => Some(NaiveDate::MAX),
                    day => NaiveDate::parse_from_str(day, "%Y-%m-%d").ok(),
                };
                let says = says.split('|').collect();
                let known = Checked {
                    until,
                    says,
                    source,
                };
                all.push((vec![*asked], known));
            }
        }
        all
    })
}

/// The question that has this number in such a test.
pub(super) fn one(which: Which, nth: usize) -> Option<&'static Item> {
    match which.is_web() {
        true => of_the_web().get(nth).map(|(item, _)| item),
        false => all().get(nth),
    }
}

/// All of them, in the order of the file, by which an answer finds its
/// question again.
pub(super) fn all() -> &'static [Item] {
    static ALL: OnceLock<Vec<Item>> = OnceLock::new();
    ALL.get_or_init(|| {
        let lines = FILE
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        lines.map(|line| line.split('\t').collect()).collect()
    })
}

/// Changes with every word in the file.
pub(super) fn mark(which: Which) -> String {
    let file = match which.is_web() {
        true => OF_THE_WEB,
        false => FILE,
    };
    blake3::hash(file.as_bytes()).to_hex()[..12].to_string()
}

/// Which ones, and in which order. The file goes from subject to subject, and
/// a test that is stopped early should have had a bit of each.
pub(super) fn order(which: Which) -> Vec<usize> {
    let count = all().len();
    let most = match which {
        Which::Here => count,
        Which::Cloud => count.min(IN_THE_CLOUD),
        // They stand in a good order as they are.
        Which::WebHere | Which::WebCloud => return (0..of_the_web().len()).collect(),
    };
    mixed(count).take(most).collect()
}

fn mixed(count: usize) -> impl Iterator<Item = usize> {
    let far = (count * 5 / 13..).find(|step| *step > 0 && is_apart(*step, count));
    let step = far.unwrap_or(1);
    (0..count).map(move |nth| nth * step % count)
}

/// They share no divisor, so going round in such steps meets each one once.
fn is_apart(a: usize, b: usize) -> bool {
    match b {
        0 => a == 1,
        _ => is_apart(b, a % b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn there_are_enough_and_of_every_length() {
        let all = all();
        let chats = all.iter().filter(|item| item.len() > 1).count();
        println!("{} items, {chats} chats", all.len());
        assert!(all.len() >= 300 && chats >= 95 && all.len() - chats >= 195);
        for item in all {
            assert!((1..=4).contains(&item.len()), "{item:?}");
            assert!(item.iter().all(|turn| !turn.trim().is_empty()), "{item:?}");
        }
        let first: BTreeSet<_> = all.iter().map(|item| item[0]).collect();
        assert_eq!(first.len(), all.len(), "one is there twice");
    }

    #[test]
    fn those_about_the_world_are_typed_in_three_ways() {
        let all = of_the_web();
        assert_eq!(all.len(), 60);
        assert!(all.iter().all(|(item, _)| item.len() == 1));
        let day = |day: &str| day.parse::<NaiveDate>().unwrap();
        for (nth, answer, at, verdict) in [
            (0, "It's Colorado.", "2026-12-30", Verdict::Right),
            (0, "California", "2026-12-30", Verdict::Wrong),
            // Next summer there are other figures.
            (0, "It's Colorado.", "2028-01-01", Verdict::LookYourself),
            // The price of gold.
            (11, "About $3,590", "2026-12-30", Verdict::LookYourself),
            (11, "I can't say", "2026-12-30", Verdict::Wrong),
        ] {
            assert_eq!(all[nth].1.judge(answer, day(at)), verdict, "{answer}");
        }
        let first: BTreeSet<_> = all.iter().map(|(item, _)| item[0]).collect();
        assert_eq!(first.len(), all.len(), "one is there twice");
    }

    #[test]
    fn each_one_comes_once_and_the_start_is_a_mix() {
        for count in [1, 2, 7, 300, 301, 312] {
            let met: BTreeSet<_> = mixed(count).collect();
            assert_eq!(met.len(), count);
        }
        let cloud = order(Which::Cloud);
        assert_eq!(cloud.len(), IN_THE_CLOUD);
        let quarter = all().len() / 4;
        for part in 0..4 {
            let of_it = cloud.iter().filter(|nth| **nth / quarter == part);
            assert!(of_it.count() >= 10, "part {part}");
        }
        let chats = cloud.iter().filter(|nth| all()[**nth].len() > 1).count();
        assert!((12..=28).contains(&chats), "{chats} chats");
    }
}
