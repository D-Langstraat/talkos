// ============================================================================
// File: talkos-core/src/core/calc/called.rs
// Module: Names of Groups (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds what the person calls their two groups: "corn" and "wheat", and not
// "Group 1" and "Group 2".
//
//   - How: it goes by where the numbers stand in what they wrote and by what is
//     different around the two. It knows no names of its own.
//   - Limit: when the words don't say it clearly, there are no names.
//   - Status: nothing outside of its tests calls this at the moment.
// ============================================================================

/// Words that are in most sentences and name nothing.
const SMALL: &[&str] = &[
    "a", "an", "and", "are", "at", "but", "by", "days", "each", "for", "got", "had", "has", "have",
    "i", "in", "is", "it", "my", "of", "on", "one", "or", "other", "the", "their", "then", "they",
    "to", "vs", "versus", "was", "we", "were", "while", "with", "without",
];

/// One part of a text: a word, a number or the end of a sentence.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Word(String),
    Number(f64),
    /// The end of a sentence or a line.
    Stop,
}

/// Cuts a text into words, numbers and stops. Signs around a word are dropped,
/// and "5,6,4,5" becomes four numbers.
fn pieces(text: &str) -> Vec<Piece> {
    let mut all = Vec::new();
    for line in text.lines() {
        for one in line.split_whitespace() {
            let ends = one.ends_with(['.', ';', '?', '!', '|']);
            let bare = one.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
            // "5,6,4,5" without a space.
            // Collecting into an Option gives None as soon as one part is no
            // number.
            let numbers: Option<Vec<f64>> = bare.split(',').map(|n| n.parse().ok()).collect();
            match numbers {
                Some(numbers) => all.extend(numbers.into_iter().map(Piece::Number)),
                None if bare.is_empty() => {}
                None => all.push(Piece::Word(bare.to_lowercase())),
            }
            if ends {
                all.push(Piece::Stop);
            }
        }
        all.push(Piece::Stop);
    }
    all
}

/// Finds where the numbers of `row` stand one after the other, the last time
/// they do. Returns the first position and the one after the last.
fn stand(all: &[Piece], row: &[f64]) -> Option<(usize, usize)> {
    let fits = |at: usize| {
        all[at..].len() >= row.len()
            && row
                .iter()
                .zip(&all[at..])
                .all(|(n, piece)| *piece == Piece::Number(*n))
    };
    let at = (0..all.len()).rev().find(|at| fits(*at))?;
    Some((at, at + row.len()))
}

/// Returns the words right before position `end`, back to the last number or
/// stop, in the order they were written.
fn words_before(all: &[Piece], end: usize) -> Vec<&str> {
    let mut words: Vec<&str> = all[..end]
        .iter()
        .rev()
        .map_while(|piece| match piece {
            Piece::Word(word) => Some(word.as_str()),
            _ => None,
        })
        .collect();
    words.reverse();
    words
}

/// Returns the words from position `start` on, up to the next number or stop.
fn words_after(all: &[Piece], start: usize) -> Vec<&str> {
    all[start..]
        .iter()
        .map_while(|piece| match piece {
            Piece::Word(word) => Some(word.as_str()),
            _ => None,
        })
        .collect()
}

/// Finds the two words that tell two groups apart.
///
/// "on corn" and "on wheat": the word that is different behind the same one,
/// or the only one that is different at all. None if neither is clear.
fn differ(one: &[&str], other: &[&str]) -> Option<[String; 2]> {
    let own = |words: &[&str], others: &[&str]| -> Vec<usize> {
        (0..words.len())
            .filter(|at| !SMALL.contains(&words[*at]) && !others.contains(&words[*at]))
            .collect()
    };
    let (mine, theirs) = (own(one, other), own(other, one));
    for a in &mine {
        for b in &theirs {
            let same = *a > 0 && *b > 0 && one[a - 1] == other[b - 1];
            if same {
                return Some([one[*a].to_string(), other[*b].to_string()]);
            }
        }
    }
    match (&mine[..], &theirs[..]) {
        ([a], [b]) => Some([one[*a].to_string(), other[*b].to_string()]),
        _ => None,
    }
}

/// Returns the names of two rows of numbers, when what they wrote says them.
///
/// `text` is what the person wrote, `one` and `other` are the numbers of the
/// two groups. The names come in the same order. Words before the numbers
/// are tried first, then the words behind them.
#[must_use]
pub fn called(text: &str, one: &[f64], other: &[f64]) -> Option<[String; 2]> {
    if one.len() < 2 || other.len() < 2 || one == other {
        return None;
    }
    let all = pieces(text);
    let (a, b) = (stand(&all, one)?, stand(&all, other)?);
    differ(&words_before(&all, a.0), &words_before(&all, b.0))
        .or_else(|| differ(&words_after(&all, a.1), &words_after(&all, b.1)))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Names before and behind the numbers are found, and without a clear one
    /// there is none.
    #[test]
    fn two_groups_keep_the_names_they_were_given() {
        let (one, other) = ([12.0, 14.0, 11.0], [17.0, 15.0, 18.0]);
        for (text, names) in [
            (
                "3 mornings by bus: 12 14 11 minutes. 3 mornings by bike: 17 15 18 minutes. is \
                 the bus faster?",
                Some(["bus", "bike"]),
            ),
            (
                "tomatoes with ash weighed 12, 14, 11 and with compost 17, 15, 18",
                Some(["ash", "compost"]),
            ),
            (
                "i got 12 14 11 with candles and 17 15 18 with lamps",
                Some(["candles", "lamps"]),
            ),
            ("old: 12 14 11\nnew: 17 15 18", Some(["old", "new"])),
            ("shade 12,14,11 sun 17,15,18", Some(["shade", "sun"])),
            ("compare 12 14 11 and 17 15 18", None),
            ("12 14 11 | 17 15 18", None),
        ] {
            let found = called(text, &one, &other);
            let found = found.as_ref().map(|two| [two[0].as_str(), two[1].as_str()]);
            assert_eq!(found, names, "{text}");
        }
        // The calculator may have them the other way round.
        let turned = called("old: 12 14 11\nnew: 17 15 18", &other, &one);
        assert_eq!(turned.unwrap(), ["new", "old"]);
    }
}

// END OF FILE
