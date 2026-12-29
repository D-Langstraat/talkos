//! What is asked: made-up people with everyday questions.
//!
//! Each line of the file is one item, and a tab stands between the turns of a
//! chat. Nothing in it is about a real person.

use super::kept::Which;
use std::sync::OnceLock;

const FILE: &str = include_str!("../../../../lang/self_test.tsv");
/// So many go to the model in the cloud, which costs something.
const IN_THE_CLOUD: usize = 60;

/// One question, or the turns of a chat.
pub(super) type Item = Vec<&'static str>;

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
pub(super) fn mark() -> String {
    blake3::hash(FILE.as_bytes()).to_hex()[..12].to_string()
}

/// Which ones, and in which order. The file goes from subject to subject, and
/// a test that is stopped early should have had a bit of each.
pub(super) fn order(which: Which) -> Vec<usize> {
    let count = all().len();
    let most = match which {
        Which::Here => count,
        Which::Cloud => count.min(IN_THE_CLOUD),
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
