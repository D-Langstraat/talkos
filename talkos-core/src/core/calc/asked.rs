//! What is wanted, in the few plain words that a model or a person writes it
//! in: "sure 12 14 11 at 99%", "differ 12 14 | 15 17", "above 110 mean 100 sd
//! 15". Nobody has to name a test. Which one fits is found in `stats.rs`.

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

impl Ask {
    /// Every value that somebody measured or counted. A chance isn't one of
    /// them: "one in five" is 20% too.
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

    /// The same, held against what they wrote themselves. A model leaves out
    /// "99 percent", or takes "30 of 200" for two measured values.
    #[must_use]
    pub fn as_they_said(self, theirs: &str) -> Self {
        let line = Line {
            pieces: pieces(theirs),
        };
        let shares = line.shares();
        let share = |row: &Sample| match row {
            Sample::Values(values) => shares.iter().find(|s| *values == [s.hits, s.of]).copied(),
            Sample::Known { .. } => None,
        };
        let sure = |said: Option<f64>| said.or_else(|| line.how_sure());
        // "Is it better?" is no choice of looking one way only: that makes
        // chance look smaller than it is. Who means it, says it.
        let one_way = line.next("one", "sided") || line.next("one", "tailed");
        let side = |said: Side| if one_way { said } else { Side::Either };
        match self {
            Self::TwoGroups(one, other, said) => match (share(&one), share(&other)) {
                (Some(one), Some(other)) => Self::TwoShares(one, other, side(said)),
                _ => match (one, other) {
                    // "22 came early and 8 late, there 14 and 16": counted and
                    // not measured, or it would be a plain list.
                    (Sample::Values(one), Sample::Values(other))
                        if one.len() == other.len()
                            && one.len() > 1
                            && (line.is_counted(&one) && !line.is_a_list(&other)
                                || line.is_counted(&other) && !line.is_a_list(&one)) =>
                    {
                        Self::Table(vec![one, other])
                    }
                    (Sample::Values(one), Sample::Values(other))
                        if one.len() == other.len() && line.has_both("before", "after") =>
                    {
                        // Which of them was before is in the order of the words.
                        let turned = line.starts(&other) < line.starts(&one);
                        let turned = turned != (line.place("after") < line.place("before"));
                        let (before, after) = if turned { (other, one) } else { (one, other) };
                        Self::Changes(before, after, side(said))
                    }
                    (one, other) => Self::TwoGroups(one, other, side(said)),
                },
            },
            Self::TwoShares(one, other, said) => Self::TwoShares(one, other, side(said)),
            Self::Changes(one, other, said) => Self::Changes(one, other, side(said)),
            Self::Against(one, claimed, said) => Self::Against(one, claimed, side(said)),
            Self::ShareAgainst(one, claimed, said) => Self::ShareAgainst(one, claimed, side(said)),
            // "30 of 200 and 52 of 210", put in a table, by rows or by columns.
            Self::Table(rows) => {
                let whole = |rows: &[Vec<f64>]| {
                    let mut all = rows.iter().map(|row| share(&Sample::Values(row.clone())));
                    let (one, other) = (all.next()??, all.next()??);
                    all.next().is_none().then_some((one, other))
                };
                let turned = match rows.as_slice() {
                    [a, b] if a.len() == 2 && b.len() == 2 => {
                        whole(&[vec![a[0], b[0]], vec![a[1], b[1]]])
                    }
                    _ => None,
                };
                match whole(&rows).or(turned) {
                    Some((one, other)) => Self::TwoShares(one, other, Side::Either),
                    None => Self::Table(rows),
                }
            }
            // "What do they weigh, and how sure is that?"
            Self::Describe(values, Of::Average)
                if values.len() > 1 && line.has(&["sure", "certain", "reliable", "true"]) =>
            {
                Self::Sure(Sample::Values(values), sure(None))
            }
            Self::Sure(one, said) => match share(&one) {
                Some(one) => Self::SureOfShare(one, sure(said)),
                None => Self::Sure(one, sure(said)),
            },
            Self::SureOfShare(one, said) => Self::SureOfShare(one, sure(said)),
            Self::NeededForMean {
                off,
                spread,
                sure: said,
            } => Self::NeededForMean {
                off,
                spread,
                sure: sure(said),
            },
            Self::NeededForShare {
                off,
                part,
                sure: said,
            } => Self::NeededForShare {
                off,
                part,
                sure: sure(said),
            },
            // An example that it was given has "at 5" in it.
            Self::Related(x, y, at) => {
                let gave = figures(theirs);
                let at = at.filter(|at| gave.contains(at));
                // "Sold 20 and 35 at 15 and 20 degrees, how many at 28?" The 28
                // goes with what "at" stood before.
                let word = |row: &[f64]| line.word_before(row);
                let of_at = at.and_then(|at| word(&[at]));
                match of_at.is_some() && of_at == word(&y) && of_at != word(&x) {
                    true => Self::Related(y, x, at),
                    false => Self::Related(x, y, at),
                }
            }
            Self::Bell {
                within,
                mean,
                spread,
            } => Self::Bell {
                within: line.lies(within),
                mean,
                spread,
            },
            Self::Odds(times, of, chance) => Self::Odds(line.these(times), of, chance),
            Self::Events(times, rate) => match line.so_many_of(times, rate) {
                Some((of, chance)) => Self::Odds(line.these(times), of, chance),
                None => Self::Events(line.these(times), rate),
            },
            other => other,
        }
    }
}

const IN_WORDS: &[&str] = &[
    "none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve",
];

/// Every number in a text, however it's written there. "None of them" is a 0.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Times {
    Exactly(u64),
    AtLeast(u64),
    AtMost(u64),
}

impl Times {
    fn count(self) -> f64 {
        let (Self::Exactly(k) | Self::AtLeast(k) | Self::AtMost(k)) = self;
        k as f64
    }
}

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

/// "1,200" is one number, and "4,8,12" are three.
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
        let signed = c == '-'
            && (digit(at + 1) || letters.get(at + 1) == Some(&'.'))
            && before.is_none_or(|b| !b.is_alphanumeric());
        if c.is_ascii_digit() || signed || (c == '.' && digit(at + 1)) {
            let mut figure = String::from(c);
            at += 1;
            while let Some(&c) = letters.get(at) {
                let thousands = c == ','
                    && (spaced || commas == 1)
                    && (1..=3).all(|i| digit(at + i))
                    && !digit(at + 4)
                    && figure.trim_start_matches('-').len() <= 3;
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
    fn has(&self, any: &[&str]) -> bool {
        let is = |p: &Piece| matches!(p, Piece::Word(w) if any.contains(&w.as_str()));
        self.pieces.iter().any(is)
    }

    /// The number after one of these words, or right before it, and both go.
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

    /// The same for a part of a whole: "at 99%", "chance 0.5".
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

    /// The rows of numbers between the bars.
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

    fn place(&self, word: &str) -> Option<usize> {
        let is = |p: &Piece| matches!(p, Piece::Word(w) if w == word);
        self.pieces.iter().position(is)
    }

    fn has_both(&self, one: &str, other: &str) -> bool {
        self.place(one).is_some() && self.place(other).is_some()
    }

    /// The two words, one right after the other.
    fn next(&self, one: &str, other: &str) -> bool {
        let is = |p: &Piece, word: &str| matches!(p, Piece::Word(w) if w == word);
        let mut pairs = self.pieces.windows(2);
        pairs.any(|two| is(&two[0], one) && is(&two[1], other))
    }

    /// Where a row of numbers begins in it, counted in numbers.
    fn starts(&self, row: &[f64]) -> Option<usize> {
        let all: Vec<f64> = self.rows().concat();
        all.windows(row.len().max(1)).position(|some| some == row)
    }

    /// The numbers of a row as they stand in it, with what is between them.
    fn between(&self, row: &[f64]) -> Option<Vec<&Piece>> {
        let at = self.starts(row)?;
        let places: Vec<usize> = (0..self.pieces.len())
            .filter(|i| matches!(self.pieces[*i], Piece::Number { .. }))
            .collect();
        let (first, last) = (places[at], places[at + row.len() - 1]);
        let inside = self.pieces[first..=last].iter();
        Some(
            inside
                .filter(|p| !matches!(p, Piece::Number { .. }))
                .collect(),
        )
    }

    /// "5, 6 and 7".
    fn is_a_list(&self, row: &[f64]) -> bool {
        let small = |p: &&Piece| match p {
            Piece::Word(w) => ["and", "or", "then"].contains(&w.as_str()),
            _ => true,
        };
        self.between(row).is_some_and(|all| all.iter().all(small))
    }

    /// "22 on time and 8 late": each number says what it is of.
    fn is_counted(&self, row: &[f64]) -> bool {
        let whole = row.iter().all(|v| v.fract() == 0.0 && *v >= 0.0);
        whole && self.starts(row).is_some() && !self.is_a_list(row)
    }

    /// "Less than 990", "between 450 and 600", as they wrote it.
    fn lies(&self, within: Within) -> Within {
        let (Within::Below(x) | Within::Above(x)) = within else {
            return within;
        };
        let is = |i: usize, value: f64| matches!(self.pieces.get(i), Some(Piece::Number { value: v, .. }) if *v == value);
        let word = |i: Option<usize>| match i.and_then(|i| self.pieces.get(i)) {
            Some(Piece::Word(word)) => word.as_str(),
            _ => "",
        };
        if let Some(at) = self.place("between") {
            let ends: Vec<f64> = self.pieces[at..]
                .iter()
                .filter_map(|p| match p {
                    Piece::Number { value, .. } => Some(*value),
                    _ => None,
                })
                .take(2)
                .collect();
            if let [a, b] = ends.as_slice() {
                if *a == x || *b == x {
                    return Within::Between(a.min(*b), a.max(*b));
                }
            }
        }
        let Some(at) = (0..self.pieces.len()).find(|i| is(*i, x)) else {
            return within;
        };
        let before = match word(at.checked_sub(1)) {
            "than" => word(at.checked_sub(2)),
            word => word,
        };
        match before {
            before if LESS.contains(&before) => Within::Below(x),
            before if MORE.contains(&before) => Within::Above(x),
            _ => within,
        }
    }

    /// The word right before a row of numbers.
    fn word_before(&self, row: &[f64]) -> Option<&str> {
        let is = |p: &Piece| match p {
            Piece::Number { value, .. } => Some(*value),
            _ => None,
        };
        let mut at = self.starts(row)?;
        // The last one of them, where a single number is there more than once.
        if let [one] = row {
            at = self.rows().concat().iter().rposition(|v| v == one)?;
        }
        let all = self.pieces.iter().enumerate();
        let (place, _) = all.filter(|(_, p)| is(p).is_some()).nth(at)?;
        match self.pieces.get(place.checked_sub(1)?)? {
            Piece::Word(word) => Some(word),
            _ => None,
        }
    }

    /// "99 percent sure": the one part in it that is nearly all.
    fn how_sure(&self) -> Option<f64> {
        let mut all = self.pieces.iter().filter_map(|p| match p {
            Piece::Number {
                value,
                percent: true,
            } if (80.0..100.0).contains(value) => Some(value / 100.0),
            _ => None,
        });
        all.next().filter(|_| all.next().is_none())
    }

    /// "Hits 70 percent, how likely are 9 of 10": the 70 is a chance and no
    /// average, and the 10 is of how many.
    fn so_many_of(&self, times: Times, rate: f64) -> Option<(u64, f64)> {
        let mut parts = self.pieces.iter().filter_map(|p| match p {
            Piece::Number {
                value,
                percent: true,
            } => Some(*value),
            _ => None,
        });
        let chance = parts.next().filter(|_| parts.next().is_none())?;
        let mut others = self.pieces.iter().filter_map(|p| match p {
            Piece::Number {
                value,
                percent: false,
            } if value.fract() == 0.0 && *value > times.count() => Some(*value),
            _ => None,
        });
        let of = others.next().filter(|_| others.next().is_none())?;
        (rate == chance || rate == of).then_some((whole(of), chance / 100.0))
    }

    /// So many times, in their own words where those say it.
    fn these(&self, times: Times) -> Times {
        let (Times::Exactly(k) | Times::AtLeast(k) | Times::AtMost(k)) = times;
        let next = |one: &str, other: &str| self.next(one, other);
        let least = next("at", "least") || next("or", "more");
        let most = next("at", "most") || next("or", "fewer") || next("or", "less");
        // "More than 7" begins with 8.
        if next("more", "than") && self.word_before(&[times.count()]) == Some("than") {
            return Times::AtLeast(k + 1);
        }
        if next("fewer", "than") || next("less", "than") {
            if let (Some("than"), Some(k)) = (self.word_before(&[times.count()]), k.checked_sub(1))
            {
                return Times::AtMost(k);
            }
        }
        match (self.has(&["exactly"]), least, most) {
            (true, false, false) => Times::Exactly(k),
            (false, true, false) => Times::AtLeast(k),
            (false, false, true) => Times::AtMost(k),
            _ => times,
        }
    }

    /// "45 of 60" and "45 out of 60", once for each side of a bar.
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

    fn side(&self) -> Side {
        match (self.has(MORE), self.has(LESS)) {
            (true, false) => Side::More,
            (false, true) => Side::Less,
            _ => Side::Either,
        }
    }

    /// "mean 50 sd 8 n 30", which stands for values that nobody wrote down.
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

const MORE: &[&str] = &[
    "more", "higher", "above", "greater", "better", "longer", "over", "taller", "bigger", "heavier",
];
const LESS: &[&str] = &[
    "less", "lower", "below", "fewer", "smaller", "shorter", "under", "lighter",
];
const SPREAD: &[&str] = &["sd", "stdev", "std", "sigma", "deviation", "spread"];
const SURE: &[&str] = &["at", "confidence", "conf", "level", "sure"];

/// "34 of 52" with nothing to say what about it, where they wrote "half of
/// all cats": that is what it's held against.
pub fn held_against(call: &str, theirs: &str) -> Option<Result<Ask, Missing>> {
    let (call_has, line) = (
        pieces(call),
        Line {
            pieces: pieces(theirs),
        },
    );
    let bare = call_has.iter().all(|p| match p {
        Piece::Number { percent, .. } => !percent,
        Piece::Word(w) => ["of", "out"].contains(&w.as_str()),
        Piece::Bar => false,
    });
    let mut parts = line.pieces.iter().filter_map(|p| match p {
        Piece::Number {
            value,
            percent: true,
        } => Some(*value),
        Piece::Word(w) if w == "half" => Some(50.0),
        _ => None,
    });
    let part = parts.next().filter(|_| parts.next().is_none() && bare)?;
    let one = Line { pieces: call_has };
    let share = *one.shares().first()?;
    Some(Ok(Ask::ShareAgainst(share, part / 100.0, Side::Either)))
}

/// Says what is wanted, or what is missing. `None` when it's no statistics at
/// all, only a sum.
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

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(value: f64) -> u64 {
    value.max(0.0).round() as u64
}

fn numbers(line: &Line) -> Result<Vec<f64>, Missing> {
    let all: Vec<f64> = line.rows().concat();
    if all.is_empty() {
        Err(Missing::Numbers)
    } else {
        Ok(all)
    }
}

fn describe(line: &Line, of: Of) -> Result<Ask, Missing> {
    Ok(Ask::Describe(numbers(line)?, of))
}

/// "percentile 90 of 4 8 15 16 23".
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

fn differ(line: &mut Line) -> Result<Ask, Missing> {
    let side = line.side();
    let from = line.pieces.iter().find_map(|p| match p {
        Piece::Word(w) if w == "from" || w == "than" => Some(()),
        _ => None,
    });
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

fn related(line: &mut Line) -> Result<Ask, Missing> {
    let at = line.after(&["at"]);
    match <[Vec<f64>; 2]>::try_from(line.rows()) {
        Ok([x, y]) => Ok(Ask::Related(x, y, at)),
        Err(rows) if rows.is_empty() => Err(Missing::Numbers),
        Err(_) => Err(Missing::Other),
    }
}

/// "at least 3", "3 or more", "exactly 3".
fn times(line: &Line, count: u64) -> Times {
    let low = |any: &[&str]| line.has(any);
    match (low(&["least", "more"]), low(&["most", "fewer", "less"])) {
        (true, false) => Times::AtLeast(count),
        (false, true) => Times::AtMost(count),
        _ => Times::Exactly(count),
    }
}

fn odds(line: &mut Line) -> Result<Ask, Missing> {
    // "At least" is no chance.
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

fn events(line: &mut Line) -> Result<Ask, Missing> {
    let rate = line
        .after(&["rate", "average", "mean", "per"])
        .ok_or(Missing::Average)?;
    let count = numbers(line)?[0];
    Ok(Ask::Events(times(line, whole(count)), rate))
}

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

/// "needed off 3%", "needed off 2 sd 15 sure 99%".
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

#[cfg(test)]
mod tests {
    use super::*;

    fn is(text: &str) -> Ask {
        read(text)
            .unwrap()
            .unwrap_or_else(|m| panic!("{text}: {m:?}"))
    }

    fn lacks(text: &str) -> Missing {
        read(text).unwrap().unwrap_err()
    }

    #[test]
    fn what_to_expect_goes_by_the_right_row() {
        let theirs = "i sold 20, 35 and 50 at 15, 20 and 25 degrees. how many at 28";
        for call in [
            "related 20 35 50 | 15 20 25 at 28",
            "related 15 20 25 | 20 35 50 at 28",
        ] {
            let held = is(call).as_they_said(theirs);
            assert_eq!(held, is("related 15 20 25 | 20 35 50 at 28"), "{call}");
        }
        let without = is("related 1 2 3 | 2 4 7 at 5").as_they_said("1 2 3 and 2 4 7");
        assert_eq!(without, is("related 1 2 3 | 2 4 7"));
    }

    #[test]
    fn a_share_is_held_against_what_they_named() {
        let half = held_against("34 of 52", "half of all cats are, and 34 of my 52 were");
        assert_eq!(half, read("differ 34 of 52 from 50%"));
        assert_eq!(held_against("18% of 240", "what's 18% of 240"), None);
        assert_eq!(held_against("34 of 52", "what part is 34 of 52"), None);
        let average = |theirs| is("average 4 8 15").as_they_said(theirs);
        assert_eq!(
            average("4 8 15 on average, how sure is that"),
            is("sure 4 8 15")
        );
        assert_eq!(average("4 8 15 on average"), is("average 4 8 15"));
    }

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

    #[test]
    fn counted_is_not_measured() {
        let held = |call: &str, theirs: &str| is(call).as_they_said(theirs);
        assert_eq!(
            held(
                "differ 22 8 | 14 16",
                "22 trains came early and 8 late, in the evening 14 early and 16 late"
            ),
            is("table 22 8 | 14 16")
        );
        let measured = is("differ 22 8 | 14 16");
        for theirs in ["here 22 and 8, there 14 and 16", "22, 8 against 14, 16"] {
            assert_eq!(held("differ 22 8 | 14 16", theirs), measured, "{theirs}");
        }
    }

    #[test]
    fn where_it_lies_is_in_their_words() {
        let curve = "mean 1000 sd 5";
        for (theirs, says) in [
            ("less than 990 of 1000 with 5", "below 990"),
            ("more than 990 of 1000 with 5", "above 990"),
            ("how many are under 990", "below 990"),
        ] {
            let held = is(&format!("above 990 {curve}")).as_they_said(theirs);
            assert_eq!(held, is(&format!("{says} {curve}")), "{theirs}");
        }
        let held = is(&format!("above 990 {curve}")).as_they_said("between 990 and 1005");
        assert_eq!(held, is(&format!("between 990 1005 {curve}")));
        for (call, theirs) in [
            (
                "events at least 9 rate 70",
                "hits 70 percent, chance of at least 9 of 10",
            ),
            (
                "events at least 9 rate 10",
                "hits 70 percent, chance of at least 9 of 10",
            ),
        ] {
            let held = is(call).as_they_said(theirs);
            assert_eq!(held, is("odds at least 9 of 10 at 70%"), "{call}");
        }
        let held = is("events exactly 7 rate 4").as_they_said("4 a week, how likely more than 7");
        assert_eq!(held, is("events at least 8 rate 4"));
    }

    #[test]
    fn before_and_after_are_the_same_ones() {
        let held = |call: &str, theirs: &str| is(call).as_they_said(theirs);
        let changed = is("changed 5 6 5 | 7 6 8");
        for (call, theirs) in [
            (
                "differ 5 6 5 | 7 6 8 more",
                "before it 5, 6, 5 and after it 7, 6, 8",
            ),
            (
                "differ 7 6 8 | 5 6 5 more",
                "before it 5, 6, 5 and after it 7, 6, 8",
            ),
            (
                "differ 7 6 8 | 5 6 5",
                "after it 7, 6, 8 and before it 5, 6, 5",
            ),
        ] {
            assert_eq!(held(call, theirs), changed, "{call}, {theirs}");
        }
        assert_eq!(
            held("differ 5 6 | 7 8 less", "5 6 or 7 8, a one-sided test"),
            is("differ 5 6 | 7 8 less")
        );
        assert_eq!(
            held("differ 5 6 | 7 8 less", "5 6 or 7 8"),
            is("differ 5 6 | 7 8")
        );
    }

    /// What the model left out or mixed up is put right from their own words.
    #[test]
    fn their_own_words_count() {
        let held = |call: &str, theirs: &str| is(call).as_they_said(theirs);
        let shares = "we sold 30 of 200 there and 52 out of the 210 here";
        assert_eq!(
            held("differ 30 200 | 52 210", shares),
            is("differ 30 of 200 | 52 of 210")
        );
        for mixed_up in ["table 30 200 | 52 210", "table 30 52 | 200 210"] {
            assert_eq!(held(mixed_up, shares), is("differ 30 of 200 | 52 of 210"));
        }
        assert_eq!(
            held("differ 30 200 | 52 210", "it was 30, 200 and then 52, 210"),
            is("differ 30 200 | 52 210")
        );
        assert_eq!(
            held("sure 4 8 15", "a 99 percent interval for 4 8 15"),
            is("sure 4 8 15 at 99%")
        );
        assert_eq!(
            held("odds at least 7 of 9 at 50%", "exactly 7 heads of 9"),
            is("odds exactly 7 of 9 at 50%")
        );
        assert_eq!(
            is("differ 60 | 55 57 58 more"),
            is("differ 55 57 58 from 60 less")
        );
    }

    fn known(mean: f64, spread: f64, n: f64) -> Sample {
        Sample::Known {
            n,
            mean,
            spread,
            of_all: false,
        }
    }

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
