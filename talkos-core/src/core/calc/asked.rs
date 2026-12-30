// ============================================================================
// File: talkos-core/src/core/calc/asked.rs
// Module: Statistics in Words (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what is wanted from the few plain words that a model or a person writes
// it in: "sure 12 14 11 at 99%", "differ 12 14 | 15 17", "above 110 mean 100 sd
// 15".
//
//   - Nobody has to name a test. Which one fits is found in stats.rs.
//   - The result is an `Ask`. typed.rs builds the same one from a tool call,
//     and steps.rs and typed.rs work it out.
//   - What is missing is named, so that it can be asked for.
//   - Status: at the moment only tests call `read`. The model of TalkOS goes
//     through typed.rs.
// ============================================================================

use super::stats::{Sample, Share, Side};

/// What a description was asked for, when it was for one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Of {
    #[default]
    All,
    Average,
    Middle,
    MostOften,
    Spread,
    Variance,
    Quarters,
    FarOut,
    Total,
    Highest,
    Lowest,
}

/// Everything that the calculator can be asked for, with its numbers. An
/// `Option` is None where nobody said it, like how sure one wants to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Describe(Vec<f64>, Of),
    Percentile(Vec<f64>, f64),
    /// Where the true average lies.
    Sure(Sample, Option<f64>),
    SureOfShare(Share, Option<f64>),
    Against(Sample, f64, Side),
    TwoGroups(Sample, Sample, Side),
    /// The same ones twice.
    Changes(Vec<f64>, Vec<f64>, Side),
    Groups(Vec<Vec<f64>>),
    ShareAgainst(Share, f64, Side),
    TwoShares(Share, Share, Side),
    /// Whether two things go together, and what the one says at a value of the
    /// other.
    Related(Vec<f64>, Vec<f64>, Option<f64>),
    Table(Vec<Vec<f64>>),
    Fits(Vec<f64>, Vec<f64>),
    /// So many times out of so many, with this chance each.
    Odds(Times, u64, f64),
    /// So many, when it's this many on average.
    Events(Times, f64),
    /// Which part of a bell curve lies there.
    Bell {
        within: Within,
        mean: f64,
        spread: f64,
    },
    /// The value with this part below it.
    BellAt {
        part: f64,
        mean: f64,
        spread: f64,
    },
    NeededForMean {
        off: f64,
        spread: f64,
        sure: Option<f64>,
    },
    NeededForShare {
        off: f64,
        part: Option<f64>,
        sure: Option<f64>,
    },
    Pick(u64, u64),
}

// ============================================================================
// Public API: What Was Asked For
// ============================================================================

impl Ask {
    /// Returns which way a comparison looks, or None if it isn't one.
    pub fn side(&self) -> Option<Side> {
        match self {
            Self::Against(_, _, side)
            | Self::TwoGroups(_, _, side)
            | Self::Changes(_, _, side)
            | Self::ShareAgainst(_, _, side)
            | Self::TwoShares(_, _, side) => Some(*side),
            _ => None,
        }
    }

    /// Returns every value that somebody measured or counted.
    ///
    /// A chance isn't one of them: "one in five" is 20% too. The same goes for
    /// numbers that only say how exact something should be.
    pub fn rows(&self) -> Vec<f64> {
        let of = |sample: &Sample| match sample {
            Sample::Values(values) => values.clone(),
            Sample::Known {
                n, mean, spread, ..
            } => vec![*n, *mean, *spread],
        };
        let two = |share: &Share| vec![share.hits, share.of];
        match self {
            Self::Describe(all, _) | Self::Percentile(all, _) => all.clone(),
            Self::Sure(one, _) | Self::Against(one, ..) => of(one),
            Self::SureOfShare(one, _) | Self::ShareAgainst(one, ..) => two(one),
            Self::TwoGroups(one, other, _) => [of(one), of(other)].concat(),
            Self::TwoShares(one, other, _) => [two(one), two(other)].concat(),
            Self::Changes(one, other, _) | Self::Related(one, other, _) => {
                [one.as_slice(), other].concat()
            }
            Self::Groups(all) | Self::Table(all) => all.concat(),
            Self::Fits(seen, _) => seen.clone(),
            Self::Bell { mean, spread, .. } | Self::BellAt { mean, spread, .. } => {
                match (*mean, *spread) {
                    // The plain curve, that nobody has to name.
                    (0.0, 1.0) => Vec::new(),
                    (mean, spread) => vec![mean, spread],
                }
            }
            // None at all is a number that nobody types.
            Self::Odds(times, of, _) => vec![times.count(), *of as f64],
            Self::Events(times, rate) => vec![times.count(), *rate],
            Self::NeededForMean { .. } | Self::NeededForShare { .. } | Self::Pick(..) => Vec::new(),
        }
    }
}

/// The numbers as words. The position in the list is the value.
const IN_WORDS: &[&str] = &[
    "none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve",
];

/// Returns every number in a text, however it's written there. "None of them"
/// is a 0.
///
/// The text is read twice, the second time without its commas. So "1,200" gives
/// 1200 and also 1 and 200, and the list can hold a number more than once.
pub fn figures(text: &str) -> Vec<f64> {
    let both = [pieces(text), pieces(&text.replace(',', " "))].concat();
    both.iter()
        .filter_map(|p| match p {
            Piece::Number { value, .. } => Some(*value),
            Piece::Word(w) => match w.as_str() {
                "no" | "nobody" | "nothing" | "zero" => Some(0.0),
                "once" => Some(1.0),
                "twice" => Some(2.0),
                word => IN_WORDS.iter().position(|w| *w == word).map(|k| k as f64),
            },
            Piece::Bar => None,
        })
        .collect()
}

/// How many times something happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Times {
    Exactly(u64),
    AtLeast(u64),
    AtMost(u64),
}

impl Times {
    /// Returns the number without the "at least" or "at most".
    fn count(self) -> f64 {
        let (Self::Exactly(k) | Self::AtLeast(k) | Self::AtMost(k)) = self;
        k as f64
    }
}

/// Which part of a bell curve is meant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Within {
    Below(f64),
    Above(f64),
    Between(f64, f64),
}

/// The one thing that is missing. He asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Numbers,
    /// A second row, or what to hold it against.
    Other,
    Spread,
    HowMany,
    Average,
    Chance,
    HowFarOff,
}

/// One part of a line, after it was cut up.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Number {
        value: f64,
        percent: bool,
    },
    Word(String),
    /// Between two rows.
    Bar,
}

// ============================================================================
// Internal Helpers: Cutting Up a Line
// ============================================================================

/// Cuts a text into numbers, words and bars.
///
/// "1,200" is one number, and "4,8,12" are three. Bars stand between two rows:
/// "|", ";", "/", a new line or "vs". The signs ">" and "<" become "above" and
/// "below".
fn pieces(text: &str) -> Vec<Piece> {
    let text = text.to_lowercase().replace('\u{2212}', "-");
    let spaced = text.contains(", ");
    let commas = text.matches(',').count();
    let letters: Vec<char> = text.chars().collect();
    let digit = |at: usize| letters.get(at).is_some_and(char::is_ascii_digit);
    let mut all = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let c = letters[at];
        let before = at.checked_sub(1).and_then(|at| letters.get(at));
        // A minus is a sign only at the start of a number, not in "5-3".
        let signed = c == '-'
            && (digit(at + 1) || letters.get(at + 1) == Some(&'.'))
            && before.is_none_or(|b| !b.is_alphanumeric());
        if c.is_ascii_digit() || signed || (c == '.' && digit(at + 1)) {
            let mut figure = String::from(c);
            at += 1;
            while let Some(&c) = letters.get(at) {
                // A comma belongs to the number when it is the only one in the
                // text, or when the text also has ", " to part the numbers.
                // Then exactly three digits have to follow it, and at most
                // three stand before it.
                let thousands = c == ','
                    && (spaced || commas == 1)
                    && (1..=3).all(|i| digit(at + i))
                    && !digit(at + 4)
                    && figure.trim_start_matches('-').len() <= 3;
                // "1e5" or "1e-5". The letter and what follows it are taken
                // together.
                let exponent = c == 'e' && (digit(at + 1) || digit(at + 2));
                match c {
                    _ if thousands => {}
                    '0'..='9' => figure.push(c),
                    '.' if digit(at + 1) => figure.push(c),
                    _ if exponent => {
                        figure.push(c);
                        at += 1;
                        figure.push(letters[at]);
                    }
                    _ => break,
                }
                at += 1;
            }
            let percent = letters.get(at) == Some(&'%');
            at += usize::from(percent);
            if let Ok(value) = figure.parse() {
                all.push(Piece::Number { value, percent });
            }
        } else if c.is_alphabetic() {
            let end = (at..letters.len()).find(|i| !letters[*i].is_alphanumeric());
            let word: String = letters[at..end.unwrap_or(letters.len())].iter().collect();
            at += word.chars().count();
            match (word.as_str(), all.last_mut()) {
                ("percent", Some(Piece::Number { percent, .. })) => *percent = true,
                ("vs" | "versus", _) => all.push(Piece::Bar),
                _ => all.push(Piece::Word(word)),
            }
        } else {
            match c {
                '|' | ';' | '/' | '\n' => all.push(Piece::Bar),
                '%' => {
                    if let Some(Piece::Number { percent, .. }) = all.last_mut() {
                        *percent = true;
                    }
                }
                '>' => all.push(Piece::Word("above".into())),
                '<' => all.push(Piece::Word("below".into())),
                _ => {}
            }
            at += 1;
        }
    }
    all
}

/// The pieces, from which what has a name is taken out first.
struct Line {
    pieces: Vec<Piece>,
}

impl Line {
    /// Returns whether one of these words is in the line.
    fn has(&self, any: &[&str]) -> bool {
        let is = |p: &Piece| matches!(p, Piece::Word(w) if any.contains(&w.as_str()));
        self.pieces.iter().any(is)
    }

    /// Takes the number after one of these words out of the line, together with
    /// the word, and returns it. One other word may stand between the two. None
    /// if there is no such word or number.
    fn after(&mut self, any: &[&str]) -> Option<f64> {
        let is = |p: &Piece| matches!(p, Piece::Word(w) if any.contains(&w.as_str()));
        let at = self.pieces.iter().position(is)?;
        let next = (at + 1..self.pieces.len().min(at + 3))
            .find(|i| matches!(self.pieces[*i], Piece::Number { .. }))
            .filter(|i| (at + 1..*i).all(|k| matches!(self.pieces[k], Piece::Word(_))))?;
        let Piece::Number { value, .. } = self.pieces[next] else {
            return None;
        };
        self.pieces.drain(at..=next);
        Some(value)
    }

    /// The same for a part of a whole: "at 99%", "chance 0.5". The number has to
    /// follow at once. Returns it as a part of 1, so both 99% and 99 are 0.99.
    fn part_after(&mut self, any: &[&str]) -> Option<f64> {
        let is = |p: &Piece| matches!(p, Piece::Word(w) if any.contains(&w.as_str()));
        let at = self.pieces.iter().position(is)?;
        let next = self.pieces.get(at + 1)?.clone();
        let Piece::Number { value, percent } = next else {
            return None;
        };
        self.pieces.drain(at..=at + 1);
        Some(if percent || value > 1.0 {
            value / 100.0
        } else {
            value
        })
    }

    /// Returns the rows of numbers between the bars. Empty rows are left out.
    fn rows(&self) -> Vec<Vec<f64>> {
        let rows = self.pieces.split(|p| *p == Piece::Bar);
        let numbers = rows.map(|row| {
            let values = row.iter().filter_map(|p| match p {
                Piece::Number { value, .. } => Some(*value),
                _ => None,
            });
            values.collect::<Vec<f64>>()
        });
        numbers.filter(|row| !row.is_empty()).collect()
    }

    /// Returns every "45 of 60" and "45 out of 60" in the line. "75% of 60"
    /// becomes 45 of 60.
    fn shares(&self) -> Vec<Share> {
        let mut all = Vec::new();
        for (at, piece) in self.pieces.iter().enumerate() {
            if *piece != Piece::Word("of".into()) || at == 0 {
                continue;
            }
            let mut before = self.pieces[..at].iter().rev();
            let first = before.find(|p| **p != Piece::Word("out".into()));
            // "45 of the 60 people".
            let small = |p: &&Piece| matches!(p, Piece::Word(w) if ["the", "all", "my", "our", "these"].contains(&w.as_str()));
            let mut after = self.pieces[at + 1..].iter().skip_while(small);
            if let (
                Some(Piece::Number {
                    value: hits,
                    percent,
                }),
                Some(Piece::Number { value: of, .. }),
            ) = (first, after.next())
            {
                let hits = if *percent { hits / 100.0 * of } else { *hits };
                all.push(Share { hits, of: *of });
            }
        }
        all
    }

    /// Returns which way the comparison looks: `More` or `Less` when only words
    /// for the one are there, otherwise `Either`.
    fn side(&self) -> Side {
        match (self.has(MORE), self.has(LESS)) {
            (true, false) => Side::More,
            (false, true) => Side::Less,
            _ => Side::Either,
        }
    }

    /// Reads "mean 50 sd 8 n 30", which stands for values that nobody wrote down,
    /// and takes it out of the line.
    ///
    /// None if no mean is named. If it is, the spread and the number of values
    /// have to be there too, and what is missing is the error.
    fn known(&mut self) -> Result<Option<Sample>, Missing> {
        const MEAN: &[&str] = &["mean", "average", "avg"];
        if !self.has(MEAN) {
            return Ok(None);
        }
        let of_all = self.has(&["sigma"]);
        let mean = self.after(MEAN).ok_or(Missing::Average)?;
        let spread = self.after(SPREAD).ok_or(Missing::Spread)?;
        let n = self
            .after(&["n", "size", "count"])
            .ok_or(Missing::HowMany)?;
        Ok(Some(Sample::Known {
            n,
            mean,
            spread,
            of_all,
        }))
    }
}

/// Words that ask whether something is more.
const MORE: &[&str] = &[
    "more", "higher", "above", "greater", "better", "longer", "over", "taller", "bigger", "heavier",
];
/// Words that ask whether something is less.
const LESS: &[&str] = &[
    "less", "lower", "below", "fewer", "smaller", "shorter", "under", "lighter",
];
/// Words for the standard deviation.
const SPREAD: &[&str] = &["sd", "stdev", "std", "sigma", "deviation", "spread"];
/// Words that stand before how sure somebody wants to be.
const SURE: &[&str] = &["at", "confidence", "conf", "level", "sure"];

// ============================================================================
// Public API: Reading a Line
// ============================================================================

/// Reads a line and says what is wanted, or what is missing. None when it's
/// no statistics at all, only a sum.
///
/// The first word decides what it is. What stands behind it is read by a small
/// function for each kind.
pub fn read(text: &str) -> Option<Result<Ask, Missing>> {
    let mut line = Line {
        pieces: pieces(text),
    };
    let Some(Piece::Word(verb)) = line.pieces.first().cloned() else {
        // "34 of 52 from 50%" can only be one thing.
        let has_from = line.has(&["from", "than"]);
        return (has_from && !line.shares().is_empty()).then(|| differ(&mut line));
    };
    line.pieces.remove(0);
    Some(match verb.as_str() {
        "describe" | "summary" | "summarize" | "about" | "stats" => describe(&line, Of::All),
        "average" | "mean" | "avg" => describe(&line, Of::Average),
        "median" | "middle" => describe(&line, Of::Middle),
        "mode" => describe(&line, Of::MostOften),
        "sd" | "stdev" | "spread" | "deviation" => describe(&line, Of::Spread),
        "variance" => describe(&line, Of::Variance),
        "quartiles" | "quarters" | "iqr" => describe(&line, Of::Quarters),
        "outliers" | "outlier" | "odd" | "unusual" | "strange" => describe(&line, Of::FarOut),
        // Without an average it's no curve, and the question is what is usual.
        "normal" | "usual" | "typical" if !line.has(&["mean", "average", "z"]) => {
            describe(&line, Of::All)
        }
        "total" | "sum" => describe(&line, Of::Total),
        "highest" | "max" | "biggest" | "maximum" => describe(&line, Of::Highest),
        "lowest" | "min" | "smallest" | "minimum" => describe(&line, Of::Lowest),
        "percentile" => percentile(&mut line),
        "sure" | "interval" | "confidence" => sure(&mut line),
        "differ" | "different" | "compare" | "test" | "groups" => differ(&mut line),
        "changed" | "paired" | "before" => {
            line.pieces.insert(0, Piece::Word("paired".into()));
            differ(&mut line)
        }
        "related" | "correlation" | "line" | "regression" | "trend" => related(&mut line),
        "table" => match line.rows() {
            rows if rows.len() < 2 => Err(Missing::Other),
            rows => Ok(Ask::Table(rows)),
        },
        "fits" => match <[Vec<f64>; 2]>::try_from(line.rows()) {
            Ok([seen, expected]) => Ok(Ask::Fits(seen, expected)),
            Err(rows) => match rows.into_iter().next() {
                // With nothing to hold it against, each is as likely.
                Some(seen) => Ok(Ask::Fits(seen.clone(), vec![1.0; seen.len()])),
                None => Err(Missing::Numbers),
            },
        },
        "odds" | "chance" | "chances" | "probability" => odds(&mut line),
        // "At most 2 of 50 at 3%", without a word for what it is.
        "at" | "exactly" if !line.shares().is_empty() => {
            line.pieces.insert(0, Piece::Word(verb));
            odds(&mut line)
        }
        "events" => events(&mut line),
        "above" | "below" | "between" | "normal" | "bell" | "top" | "bottom" => {
            line.pieces.insert(0, Piece::Word(verb));
            bell(&mut line)
        }
        "needed" | "size" => needed(&mut line),
        "pick" | "choose" => match line.shares().first() {
            Some(share) => Ok(Ask::Pick(whole(share.of), whole(share.hits))),
            None => Err(Missing::HowMany),
        },
        _ => return None,
    })
}

// ============================================================================
// Internal Helpers: One Function for Each Kind
// ============================================================================

/// Rounds to the nearest whole number. What is below zero becomes 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(value: f64) -> u64 {
    value.max(0.0).round() as u64
}

/// Returns all the numbers of the line in one row, or that they are missing.
fn numbers(line: &Line) -> Result<Vec<f64>, Missing> {
    let all: Vec<f64> = line.rows().concat();
    if all.is_empty() {
        Err(Missing::Numbers)
    } else {
        Ok(all)
    }
}

/// Reads a description of all numbers in the line. `of` is what was asked about
/// them.
fn describe(line: &Line, of: Of) -> Result<Ask, Missing> {
    Ok(Ask::Describe(numbers(line)?, of))
}

/// Reads "percentile 90 of 4 8 15 16 23": the first number is the part, the
/// others are the values.
fn percentile(line: &mut Line) -> Result<Ask, Missing> {
    let mut all = numbers(line)?;
    if all.len() < 2 {
        return Err(Missing::Numbers);
    }
    let part = all.remove(0);
    Ok(Ask::Percentile(
        all,
        if part > 1.0 { part / 100.0 } else { part },
    ))
}

/// Reads "sure 12 14 11 at 99%": how exact an average or a share is known.
fn sure(line: &mut Line) -> Result<Ask, Missing> {
    let sure = line.part_after(SURE);
    if let Some(share) = line.shares().first() {
        return Ok(Ask::SureOfShare(*share, sure));
    }
    Ok(match line.known()? {
        Some(known) => Ask::Sure(known, sure),
        None => Ask::Sure(Sample::Values(numbers(line)?), sure),
    })
}

/// Reads a comparison: two groups, one group against a number, several groups,
/// or shares.
///
/// Which one it is follows from what is there: "45 of 60" makes it shares,
/// "from 5" a claimed value, and the number of rows does the rest.
fn differ(line: &mut Line) -> Result<Ask, Missing> {
    let side = line.side();
    let from = line.pieces.iter().find_map(|p| match p {
        Piece::Word(w) if w == "from" || w == "than" => Some(()),
        _ => None,
    });
    // Whether the line ends in a percent has to be seen before the number is
    // taken out by `after`.
    let from = from.and_then(|()| {
        let percent = |p: &Piece| matches!(p, Piece::Number { percent: true, .. });
        let last = line.pieces.last().is_some_and(percent);
        let value = line.after(&["from", "than"])?;
        Some((value, last))
    });
    let shares = line.shares();
    if let Some(first) = shares.first() {
        return match (shares.get(1), from) {
            (Some(other), _) => Ok(Ask::TwoShares(*first, *other, side)),
            (None, Some((claimed, percent))) => {
                let claimed = if percent || claimed > 1.0 {
                    claimed / 100.0
                } else {
                    claimed
                };
                Ok(Ask::ShareAgainst(*first, claimed, side))
            }
            (None, None) => Err(Missing::Other),
        };
    }
    let paired = line.has(&["paired", "after"]);
    // Two that are only known by their average and spread.
    if let Some(first) = line.known()? {
        return match (line.known()?, from) {
            (Some(other), _) => Ok(Ask::TwoGroups(first, other, side)),
            (None, Some((claimed, _))) => Ok(Ask::Against(first, claimed, side)),
            (None, None) => Err(Missing::Other),
        };
    }
    let mut rows = line.rows();
    match (rows.len(), from) {
        (0, _) => Err(Missing::Numbers),
        (1, Some((claimed, _))) => Ok(Ask::Against(Sample::Values(rows.remove(0)), claimed, side)),
        (1, None) => Err(Missing::Other),
        (2, _) => {
            let other = rows.remove(1);
            let one = rows.remove(0);
            // One value on a side is what the others are held against.
            match (one.as_slice(), other.as_slice()) {
                ([_], [_]) => {}
                (_, [claimed]) => return Ok(Ask::Against(Sample::Values(one), *claimed, side)),
                ([claimed], _) => {
                    // The claim was written first, so the question is turned
                    // around: "5 is more than these" means that these are less
                    // than 5.
                    let turned = match side {
                        Side::More => Side::Less,
                        Side::Less => Side::More,
                        Side::Either => Side::Either,
                    };
                    return Ok(Ask::Against(Sample::Values(other), *claimed, turned));
                }
                _ => {}
            }
            Ok(match paired {
                true => Ask::Changes(one, other, side),
                false => Ask::TwoGroups(Sample::Values(one), Sample::Values(other), side),
            })
        }
        _ => Ok(Ask::Groups(rows)),
    }
}

/// Reads "related 1 2 3 | 2 4 7 at 5": two rows that were measured together,
/// and maybe a value to foresee the other one for.
fn related(line: &mut Line) -> Result<Ask, Missing> {
    let at = line.after(&["at"]);
    match <[Vec<f64>; 2]>::try_from(line.rows()) {
        Ok([x, y]) => Ok(Ask::Related(x, y, at)),
        Err(rows) if rows.is_empty() => Err(Missing::Numbers),
        Err(_) => Err(Missing::Other),
    }
}

/// Returns `count` with the way it is meant: "at least 3", "3 or more",
/// "exactly 3".
fn times(line: &Line, count: u64) -> Times {
    let low = |any: &[&str]| line.has(any);
    match (low(&["least", "more"]), low(&["most", "fewer", "less"])) {
        (true, false) => Times::AtLeast(count),
        (false, true) => Times::AtMost(count),
        _ => Times::Exactly(count),
    }
}

/// Reads "odds at least 3 of 10 at 50%": the chance for so many hits in so many
/// tries.
fn odds(line: &mut Line) -> Result<Ask, Missing> {
    // "At least" is no chance, so the last "at" of the line is the one to read.
    // The line is cut there, the chance taken out of the end, and the rest put
    // back.
    let at = line
        .pieces
        .iter()
        .rposition(|p| *p == Piece::Word("at".into()));
    let chance = line.part_after(&["chance", "p", "each"]).or_else(|| {
        let at = at?;
        let mut rest = Line {
            pieces: line.pieces.split_off(at),
        };
        let part = rest.part_after(&["at"]);
        line.pieces.append(&mut rest.pieces);
        part
    });
    let Some(share) = line.shares().first().copied() else {
        return Err(Missing::HowMany);
    };
    let chance = chance.ok_or(Missing::Chance)?;
    Ok(Ask::Odds(
        times(line, whole(share.hits)),
        whole(share.of),
        chance,
    ))
}

/// Reads "events 2 or more rate 3": the chance for so many when it is `rate` on
/// average.
fn events(line: &mut Line) -> Result<Ask, Missing> {
    let rate = line
        .after(&["rate", "average", "mean", "per"])
        .ok_or(Missing::Average)?;
    let count = numbers(line)?[0];
    Ok(Ask::Events(times(line, whole(count)), rate))
}

/// Reads a question about the bell curve: "above 110 mean 100 sd 15", or "top
/// 5%" for the value where that part begins.
fn bell(line: &mut Line) -> Result<Ask, Missing> {
    let mean = line.after(&["mean", "average", "avg"]);
    let spread = line.after(SPREAD);
    // A z on its own is about the curve that everybody knows.
    let (mean, spread) = match (mean, spread) {
        (None, None) => (0.0, 1.0),
        (Some(_), None) => return Err(Missing::Spread),
        (None, Some(_)) => return Err(Missing::Average),
        (Some(mean), Some(spread)) => (mean, spread),
    };
    for (word, top) in [("top", true), ("bottom", false)] {
        if let Some(part) = line.part_after(&[word]) {
            let part = if top { 1.0 - part } else { part };
            return Ok(Ask::BellAt { part, mean, spread });
        }
    }
    let within = match numbers(line)?.as_slice() {
        [a, b, ..] => Within::Between(a.min(*b), a.max(*b)),
        [x] if line.has(&["above", "over", "more"]) => Within::Above(*x),
        [x] => Within::Below(*x),
        [] => return Err(Missing::Numbers),
    };
    Ok(Ask::Bell {
        within,
        mean,
        spread,
    })
}

/// Reads how many have to be asked or measured: "needed off 3%" for a share,
/// "needed off 2 sd 15 sure 99%" for an average.
fn needed(line: &mut Line) -> Result<Ask, Missing> {
    let sure = line.part_after(SURE);
    let spread = line.after(SPREAD);
    let part = line.part_after(&["share", "expected"]);
    let first = line.pieces.iter().find_map(|p| match p {
        Piece::Number { value, percent } => Some((*value, *percent)),
        _ => None,
    });
    let (off, percent) = first.ok_or(Missing::HowFarOff)?;
    match spread {
        Some(spread) => Ok(Ask::NeededForMean { off, spread, sure }),
        None if percent || off < 1.0 => {
            let off = if percent { off / 100.0 } else { off };
            Ok(Ask::NeededForShare { off, part, sure })
        }
        None => Err(Missing::Spread),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a line that has to be right, and panics with what is missing if it
    /// isn't.
    fn is(text: &str) -> Ask {
        read(text)
            .unwrap()
            .unwrap_or_else(|m| panic!("{text}: {m:?}"))
    }

    /// Reads a line that something is missing in, and returns what.
    fn lacks(text: &str) -> Missing {
        read(text).unwrap().unwrap_err()
    }

    /// "At most 2 of 50 at 3%" is read like the same line with "odds" before
    /// it.
    #[test]
    fn odds_without_the_word() {
        assert_eq!(
            is("at most 2 of 50 at 3%"),
            is("odds at most 2 of 50 at 3%")
        );
        assert_eq!(
            is("exactly 2 of 50 at 3%"),
            is("odds exactly 2 of 50 at 3%")
        );
    }

    /// Returns a sample of which only the average, the spread and the number
    /// are known.
    fn known(mean: f64, spread: f64, n: f64) -> Sample {
        Sample::Known {
            n,
            mean,
            spread,
            of_all: false,
        }
    }

    /// Numbers are read with commas and without, and what is no statistics
    /// gives None.
    #[test]
    fn rows_of_numbers() {
        let four = vec![4.0, 8.0, 12.0];
        assert_eq!(
            is("describe 4, 8, 12"),
            Ask::Describe(four.clone(), Of::All)
        );
        assert_eq!(
            is("average of 4,8,12"),
            Ask::Describe(four.clone(), Of::Average)
        );
        assert_eq!(is("median 4 8 and 12"), Ask::Describe(four, Of::Middle));
        let large = vec![1200.0, 950.0, -3.5];
        assert_eq!(
            is("describe 1,200, 950, -3.5"),
            Ask::Describe(large, Of::All)
        );
        assert_eq!(
            is("percentile 90 of 1 2 3"),
            Ask::Percentile(vec![1.0, 2.0, 3.0], 0.9)
        );
        assert_eq!(read("12 * 4"), None);
        assert_eq!(read("today + 3 weeks"), None);
        assert_eq!(lacks("describe"), Missing::Numbers);
    }

    /// Intervals are read for values, for a known average and for a share.
    #[test]
    fn how_sure_somebody_can_be() {
        let some = Sample::Values(vec![4.0, 8.0, 12.0]);
        assert_eq!(is("sure 4 8 12"), Ask::Sure(some.clone(), None));
        assert_eq!(is("sure 4 8 12 at 99%"), Ask::Sure(some, Some(0.99)));
        let known_one = is("sure mean 50 sd 8 n 30 at 90%");
        assert_eq!(known_one, Ask::Sure(known(50.0, 8.0, 30.0), Some(0.9)));
        let share = Share {
            hits: 45.0,
            of: 60.0,
        };
        assert_eq!(is("sure 45 of 60"), Ask::SureOfShare(share, None));
        assert_eq!(
            is("sure 45 out of 60 at 95%"),
            Ask::SureOfShare(share, Some(0.95))
        );
        assert_eq!(lacks("sure mean 50 n 30"), Missing::Spread);
    }

    /// The right comparison is found from the shape of the line.
    #[test]
    fn whether_it_differs() {
        let (one, other) = (vec![1.0, 2.0], vec![3.0, 4.0]);
        let (a, b) = (Sample::Values(one.clone()), Sample::Values(other.clone()));
        assert_eq!(
            is("differ 1 2 | 3 4"),
            Ask::TwoGroups(a.clone(), b, Side::Either)
        );
        assert_eq!(is("differ 1 2 from 5"), Ask::Against(a, 5.0, Side::Either));
        assert_eq!(
            is("changed 1 2 | 3 4"),
            Ask::Changes(one, other, Side::Either)
        );
        let share = Share {
            hits: 45.0,
            of: 60.0,
        };
        assert_eq!(
            is("differ 45 of 60 from 50%"),
            Ask::ShareAgainst(share, 0.5, Side::Either)
        );
        let two = Share {
            hits: 30.0,
            of: 55.0,
        };
        let more = is("differ 45 of 60 | 30 of 55 more");
        assert_eq!(more, Ask::TwoShares(share, two, Side::More));
        let groups = is("differ mean 5 sd 1 n 20 | mean 6 sd 2 n 25");
        let (a, b) = (known(5.0, 1.0, 20.0), known(6.0, 2.0, 25.0));
        assert_eq!(groups, Ask::TwoGroups(a, b, Side::Either));
        assert!(matches!(is("differ 1 2 | 3 4 | 5 6"), Ask::Groups(all) if all.len() == 3));
        assert_eq!(lacks("differ 1 2 3"), Missing::Other);
    }

    /// Chances of hits, of events and on the bell curve are read.
    #[test]
    fn chances() {
        assert_eq!(
            is("odds 3 of 10 at 50%"),
            Ask::Odds(Times::Exactly(3), 10, 0.5)
        );
        let least = is("odds at least 3 of 10 chance 0.2");
        assert_eq!(least, Ask::Odds(Times::AtLeast(3), 10, 0.2));
        let most = is("odds at most 3 of 10 at 20%");
        assert_eq!(most, Ask::Odds(Times::AtMost(3), 10, 0.2));
        assert_eq!(
            is("events 2 or more rate 3"),
            Ask::Events(Times::AtLeast(2), 3.0)
        );
        let bell = is("above 110 mean 100 sd 15");
        let within = Within::Above(110.0);
        assert_eq!(
            bell,
            Ask::Bell {
                within,
                mean: 100.0,
                spread: 15.0
            }
        );
        let bell = is("between 90 and 110 mean 100 sd 15");
        let within = Within::Between(90.0, 110.0);
        assert_eq!(
            bell,
            Ask::Bell {
                within,
                mean: 100.0,
                spread: 15.0
            }
        );
        let top = is("top 5% mean 100 sd 15");
        assert_eq!(
            top,
            Ask::BellAt {
                part: 0.95,
                mean: 100.0,
                spread: 15.0
            }
        );
        assert_eq!(is("pick 5 of 52"), Ask::Pick(52, 5));
        assert_eq!(lacks("odds 3 of 10"), Missing::Chance);
        assert_eq!(lacks("above 110 mean 100"), Missing::Spread);
    }

    /// Lines, sample sizes, tables and fits are read.
    #[test]
    fn together_and_needed() {
        let (x, y) = (vec![1.0, 2.0, 3.0], vec![2.0, 4.0, 7.0]);
        assert_eq!(
            is("related 1 2 3 | 2 4 7 at 5"),
            Ask::Related(x, y, Some(5.0))
        );
        let share = Ask::NeededForShare {
            off: 0.03,
            part: None,
            sure: None,
        };
        assert_eq!(is("needed off 3%"), share);
        let mean = Ask::NeededForMean {
            off: 2.0,
            spread: 15.0,
            sure: Some(0.99),
        };
        assert_eq!(is("needed off 2 sd 15 sure 99%"), mean);
        assert!(matches!(is("table 30 20 | 15 35"), Ask::Table(rows) if rows.len() == 2));
        assert!(matches!(is("fits 5 8 9 8 10 20"), Ask::Fits(_, even) if even == [1.0; 6]));
    }
}

// END OF FILE
