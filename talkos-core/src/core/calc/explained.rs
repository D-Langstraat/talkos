// ============================================================================
// File: talkos-core/src/core/calc/explained.rs
// Module: Terms Explained (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says what the words of statistics mean, in the way the calculator shows its
// own work: one line on what it is for, the formula in words, a small example
// and the usual trap.
//
//   - Why it is written down: a small model tells the idea well and gets the
//     example wrong. So these are written once, and a test works every line of
//     them out again.
//   - The texts and the names of the terms are in the language files.
//   - Status: at the moment only tests call `answers`.
// ============================================================================

use crate::core::lang;
use crate::t;

/// The words between which one is spoken of, and that ask about it.
const ASKS: &[&str] = &[
    "a",
    "an",
    "the",
    "and",
    "or",
    "vs",
    "versus",
    "from",
    "of",
    "in",
    "for",
    "to",
    "between",
    "what",
    "whats",
    "what's",
    "is",
    "are",
    "does",
    "do",
    "did",
    "mean",
    "means",
    "meant",
    "how",
    "why",
    "when",
    "i",
    "you",
    "we",
    "me",
    "it",
    "its",
    "one",
    "that",
    "this",
    "explain",
    "explained",
    "difference",
    "different",
    "differ",
    "work",
    "works",
    "out",
    "calculate",
    "compute",
    "find",
    "get",
    "figure",
    "formula",
    "equation",
    "definition",
    "define",
    "tell",
    "teach",
    "show",
    "about",
    "again",
    "please",
    "paco",
    "hey",
    "can",
    "could",
    "would",
    "should",
    "use",
    "used",
    "exactly",
    "actually",
    "simple",
    "simply",
    "terms",
    "words",
    "plain",
    "quick",
    "stats",
    "statistics",
    "math",
    "maths",
    "need",
    "know",
    "want",
    "understand",
    "help",
    "with",
    "example",
    "idea",
    "concept",
    "calculated",
    "computed",
    "even",
    "just",
];

/// Returns every term: the names it goes by, and what there is to say.
fn all() -> Vec<(&'static [String], &'static str)> {
    let all = [
        ("explained.mean_names", t!("explained.mean")),
        ("explained.median_names", t!("explained.median")),
        ("explained.variance_names", t!("explained.variance")),
        ("explained.spread_names", t!("explained.spread")),
        ("explained.error_names", t!("explained.error")),
        ("explained.interval_names", t!("explained.interval")),
        ("explained.percentile_names", t!("explained.percentile")),
        ("explained.score_names", t!("explained.score")),
        ("explained.bell_names", t!("explained.bell")),
        ("explained.test_names", t!("explained.test")),
        ("explained.chance_names", t!("explained.chance")),
        ("explained.null_names", t!("explained.null")),
        ("explained.table_names", t!("explained.table")),
        ("explained.together_names", t!("explained.together")),
        ("explained.line_names", t!("explained.line")),
        ("explained.groups_names", t!("explained.groups")),
        ("explained.odds_names", t!("explained.odds")),
        ("explained.interest_names", t!("explained.interest")),
        ("explained.change_names", t!("explained.change")),
    ];
    all.map(|(names, says)| (lang::list(names), says)).to_vec()
}

/// Finds the terms that a text speaks of. Returns their explanations, in the
/// order of the text, and the words that are left.
fn spoken_of(text: &str) -> (Vec<&'static str>, Vec<String>) {
    let words: Vec<String> = text
        .to_lowercase()
        .replace('²', "2")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    let mut names: Vec<(Vec<&str>, &'static str)> = Vec::new();
    for (each, says) in all() {
        // Each name is cut into its words, so that it can be held against the
        // words of the text one by one.
        names.extend(
            each.iter()
                .map(|name| (name.split([' ', '-']).collect(), says)),
        );
    }
    // Longest first: "standard error of the mean" before "mean".
    names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let (mut found, mut left) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < words.len() {
        let here = &words[at..];
        let is_it = |name: &&(Vec<&str>, &'static str)| {
            name.0.len() <= here.len() && name.0.iter().zip(here).all(|(a, b)| same(a, b))
        };
        match names.iter().find(is_it) {
            // "What does variance mean" is about one thing.
            Some((name, says)) if !(name[..] == ["mean"] && is_the_verb(&words, at)) => {
                if !found.contains(says) {
                    found.push(*says);
                }
                at += name.len();
            }
            _ => {
                left.push(words[at].clone());
                at += 1;
            }
        }
    }
    (found, left)
}

/// Returns whether `word` is this name, or its plural with an s.
fn same(name: &str, word: &str) -> bool {
    word == name || word.strip_suffix('s') == Some(name)
}

/// Returns whether "mean" at position `at` is the verb: "what does it mean",
/// and not "the mean".
fn is_the_verb(words: &[String], at: usize) -> bool {
    let before = &words[..at];
    before
        .iter()
        .any(|w| w == "does" || w == "do" || w == "did")
        && at + 1 == words.len()
}

// ============================================================================
// Public API
// ============================================================================

/// Returns the answer to a question that asks for the meaning of one or two of
/// the terms and for nothing else. None for any other text.
#[must_use]
pub fn answers(text: &str) -> Option<String> {
    let (found, left) = spoken_of(text);
    let only_asks = left.iter().all(|word| ASKS.contains(&word.as_str()));
    (only_asks && matches!(found.len(), 1 | 2)).then(|| found.join("\n\n\n"))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Different ways to ask lead to the right term, and two terms give two
    /// explanations.
    #[test]
    fn a_question_about_one_is_answered() {
        for (text, first) in [
            ("what is a p-value", "A p-value"),
            ("explain the standard error of the mean", "Standard error"),
            ("what does variance mean?", "Variance"),
            ("how do i work out compound interest", "Compound interest"),
            (
                "how do you calculate standard deviation",
                "Standard deviation",
            ),
            ("what's the mean", "The mean"),
            ("t test formula please", "A t-test"),
        ] {
            let says = answers(text);
            assert!(
                says.as_ref().is_some_and(|says| says.starts_with(first)),
                "{text}: {says:?}"
            );
        }
        let both = answers("whats the difference between variance and standard deviation");
        let both = both.unwrap();
        assert!(both.contains("Variance") && both.contains("Standard deviation"));
    }

    /// Questions that only have a term in them are not answered from here.
    #[test]
    fn a_question_about_more_is_not() {
        for text in [
            "why do bakers care about the variance of an oven",
            "is my standard deviation too high",
            "what do you mean",
            "what does that mean",
            "write a poem about the median",
            "which bank has the best compound interest",
            "how are you",
        ] {
            assert_eq!(answers(text), None, "{text}");
        }
    }

    /// Every "this = that" with nothing but numbers on both sides.
    ///
    /// The sides are turned into a sum that a parser can read, and may differ
    /// by no more than the rounding of the last digit.
    #[test]
    fn each_example_is_right() {
        let mut worked = 0;
        for (_, says) in all() {
            for line in says.lines() {
                let sides: Vec<&str> = line.split('=').map(str::trim).collect();
                let of = |side: &str| -> Option<(f64, usize)> {
                    let side = side.trim_end_matches(['.', ',']);
                    let side = side.rsplit(": ").next()?;
                    // "From 50 - 4.12 = 45.88".
                    let at = side.find(|c: char| c.is_ascii_digit() || matches!(c, '(' | '√'))?;
                    let plain = side[at..].replace(',', "");
                    let mut sum = String::new();
                    let mut root = false;
                    for c in plain.chars() {
                        match c {
                            '²' => sum.push_str("^2"),
                            '³' => sum.push_str("^3"),
                            '·' => sum.push('*'),
                            '√' => {
                                sum.push_str("sqrt(");
                                root = true;
                                continue;
                            }
                            ' ' | ')' if root => {
                                sum.push(')');
                                sum.push(c);
                                root = false;
                            }
                            '%' => sum.push_str("/100"),
                            _ => sum.push(c),
                        }
                    }
                    if root {
                        sum.push(')');
                    }
                    let places = plain.trim_end_matches('%').rsplit_once('.');
                    let places = places.map_or(0, |(_, after)| after.len());
                    let places = places + if plain.ends_with('%') { 2 } else { 0 };
                    Some((meval::eval_str(&sum).ok()?, places))
                };
                for pair in sides.windows(2) {
                    let (Some((one, _)), Some((other, places))) = (of(pair[0]), of(pair[1])) else {
                        continue;
                    };
                    let off = 0.500_1 * 10f64.powi(-i32::try_from(places).unwrap());
                    assert!((one - other).abs() <= off, "{line}: {one} is not {other}");
                    worked += 1;
                }
            }
        }
        assert!(worked > 22, "{worked}");
    }
}

// END OF FILE
