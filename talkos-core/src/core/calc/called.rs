//! What the person calls their two groups: "corn" and "wheat", and not "Group
//! 1" and "Group 2". It goes by where the numbers stand in what they wrote and
//! by what is different around the two, and knows no names of its own.

/// Words that are in most sentences and name nothing.
const SMALL: &[&str] = &[
    "a", "an", "and", "are", "at", "but", "by", "days", "each", "for", "got", "had", "has", "have",
    "i", "in", "is", "it", "my", "of", "on", "one", "or", "other", "the", "their", "then", "they",
    "to", "vs", "versus", "was", "we", "were", "while", "with", "without",
];

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Word(String),
    Number(f64),
    /// The end of a sentence or a line.
    Stop,
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut all = Vec::new();
    for line in text.lines() {
        for one in line.split_whitespace() {
            let ends = one.ends_with(['.', ';', '?', '!', '|']);
            let bare = one.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
            // "5,6,4,5" without a space.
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

/// Where these numbers stand one after the other, the last time they do.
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

fn words_after(all: &[Piece], start: usize) -> Vec<&str> {
    all[start..]
        .iter()
        .map_while(|piece| match piece {
            Piece::Word(word) => Some(word.as_str()),
            _ => None,
        })
        .collect()
}

/// "on corn" and "on wheat": the word that is different behind the same one,
/// or the only one that is different at all.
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

/// The names of two rows of numbers, when what they wrote says them.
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

#[cfg(test)]
mod tests {
    use super::*;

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
