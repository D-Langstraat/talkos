// ============================================================================
// File: talkos-core/src/core/calc/stats.rs
// Module: Statistics (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works out what a pile of numbers says: what is in the middle, how far apart
// they are, how sure one can be, and whether two of them differ or go together.
//
//   - Only the numbers are here, each step with what came out of it. The words
//     are in steps.rs.
//   - Which curve fits is picked here, so nobody has to know its name.
//   - Nothing panics on odd input. What can't be worked out comes back as a
//     `Cant` that says why.
// ============================================================================

use super::curves;

/// What was measured: every single value, or only what is known of them.
#[derive(Debug, Clone, PartialEq)]
pub enum Sample {
    Values(Vec<f64>),
    Known {
        n: f64,
        mean: f64,
        spread: f64,
        /// The spread of everybody and not of a sample of them.
        of_all: bool,
    },
}

/// What a sample comes to: how many, their average and their spread. `of_all`
/// is true if it is the known spread of everybody.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summed {
    pub n: f64,
    pub mean: f64,
    pub spread: f64,
    pub of_all: bool,
}

/// What can't be worked out, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cant {
    /// At least so many values are needed.
    TooFew(usize),
    /// All the values are the same.
    NoSpread,
    /// Two rows that belong together have different lengths.
    NotPaired,
    /// A chance or a share is outside of 0 to 1, or a count is negative.
    OutOfRange,
}

/// What every function here returns: the result, or why there is none.
type Is<T> = Result<T, Cant>;

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns how many values there are, as a number to divide by.
#[allow(clippy::cast_precision_loss)]
fn count(values: &[f64]) -> f64 {
    values.len() as f64
}

/// Adds values up so that a small number beside a big one isn't lost, and
/// returns the sum.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut sum, mut lost) = (0.0_f64, 0.0_f64);
    for value in values {
        // A number holds only about 16 digits, so a small value added to a big
        // sum loses its last ones. What gets lost in each step is collected in
        // `lost` and added at the end.
        let next = sum + value;
        lost += match sum.abs() >= value.abs() {
            true => (sum - next) + value,
            false => (value - next) + sum,
        };
        sum = next;
    }
    sum + lost
}

/// Returns the average of the values.
fn mean(values: &[f64]) -> f64 {
    sum(values.iter().copied()) / count(values)
}

/// Returns the sum of squares around the mean: how far each value is off,
/// squared and added up.
fn squares(values: &[f64]) -> f64 {
    let mean = mean(values);
    sum(values.iter().map(|v| (v - mean).powi(2)))
}

// ============================================================================
// Public API: Describing Numbers
// ============================================================================

impl Sample {
    /// Returns the number, average and spread of the sample, worked out or as
    /// they were given. It needs two values, because one alone has no spread.
    pub fn summed(&self) -> Is<Summed> {
        match self {
            Self::Values(values) if values.len() < 2 => Err(Cant::TooFew(2)),
            Self::Values(values) => Ok(Summed {
                n: count(values),
                mean: mean(values),
                spread: (squares(values) / (count(values) - 1.0)).sqrt(),
                of_all: false,
            }),
            Self::Known { n, spread, .. } if *n < 2.0 || *spread < 0.0 => Err(Cant::TooFew(2)),
            Self::Known {
                n,
                mean,
                spread,
                of_all,
            } => Ok(Summed {
                n: *n,
                mean: *mean,
                spread: *spread,
                of_all: *of_all,
            }),
        }
    }
}

/// Where programs and books count in more than one way, this is which: a place
/// between two values, and the shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Like {
    /// PERCENTILE.INC and QUARTILE.INC, over the n - 1 gaps, with SKEW and
    /// KURT.
    #[default]
    Excel,
    /// Many a textbook: position p times (n + 1), and the plain average of the
    /// cubes and fourth powers of z.
    Book,
}

/// Returns the value below which this part of the sorted values lies, with its
/// position, counted from 1.
///
/// `part` goes from 0 to 1. A position between two values gives a value between
/// the two.
pub fn percentile(sorted: &[f64], part: f64, how: Like) -> Is<(f64, f64)> {
    if sorted.is_empty() {
        return Err(Cant::TooFew(1));
    }
    if !(0.0..=1.0).contains(&part) {
        return Err(Cant::OutOfRange);
    }
    let n = count(sorted);
    let position = match how {
        Like::Excel => part * (n - 1.0) + 1.0,
        Like::Book => (part * (n + 1.0)).clamp(1.0, n),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = position.floor() as usize;
    let low = sorted[at - 1];
    let high = sorted.get(at).copied().unwrap_or(low);
    Ok((low + (position - position.floor()) * (high - low), position))
}

/// Everything that is said about a pile of numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Described {
    pub sorted: Vec<f64>,
    pub n: f64,
    pub sum: f64,
    pub mean: f64,
    pub squares: f64,
    /// Of a sample: divided by n - 1. `None` for a single value.
    pub variance: Option<f64>,
    pub spread: Option<f64>,
    pub median: f64,
    pub quarters: (f64, f64),
    /// Everything outside of these is far out.
    pub fences: (f64, f64),
    pub far_out: Vec<f64>,
    /// What is there most often, and how many times. Empty when nothing is
    /// there twice.
    pub most_often: (Vec<f64>, usize),
    /// The shape, where there are enough values for it.
    pub lean: Option<f64>,
    pub tails: Option<f64>,
}

/// Works out everything about the values that can be said without a test. `how`
/// is the way to count quarters and shape. One value is enough, but then there
/// is no spread.
pub fn describe(values: &[f64], how: Like) -> Is<Described> {
    if values.is_empty() {
        return Err(Cant::TooFew(1));
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = count(values);
    let squares = squares(values);
    let variance = (values.len() > 1).then_some(squares / (n - 1.0));
    let spread = variance.map(f64::sqrt);
    let at = |part: f64| percentile(&sorted, part, how).map(|(value, _)| value);
    let quarters = (at(0.25)?, at(0.75)?);
    let reach = 1.5 * (quarters.1 - quarters.0);
    let fences = (quarters.0 - reach, quarters.1 + reach);
    let far_out = sorted.iter().copied();
    let far_out = far_out.filter(|v| *v < fences.0 || *v > fences.1).collect();
    let median = at(0.5)?;
    let average = mean(values);
    // The shape, from the third and fourth powers of how far each value is off.
    // The factors in front make up for a small sample, and are the ones that
    // Excel uses.
    let shape = spread.filter(|s| *s > 0.0).map(|s| {
        let power = |p: i32| sum(values.iter().map(|v| ((v - average) / s).powi(p)));
        let lean = (n >= 3.0).then(|| n / ((n - 1.0) * (n - 2.0)) * power(3));
        let tails = (n >= 4.0).then(|| {
            let front = n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0));
            front * power(4) - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0))
        });
        (lean, tails)
    });
    let (lean, tails) = shape.unwrap_or_default();
    let (lean, tails) = match (how, spread) {
        (Like::Book, Some(s)) if s > 0.0 => {
            let power = |p: i32| sum(values.iter().map(|v| ((v - average) / s).powi(p))) / n;
            (Some(power(3)), Some(power(4) - 3.0))
        }
        _ => (lean, tails),
    };
    Ok(Described {
        n,
        sum: sum(values.iter().copied()),
        mean: average,
        squares,
        variance,
        spread,
        median,
        quarters,
        fences,
        far_out,
        most_often: most_often(&sorted),
        lean,
        tails,
        sorted,
    })
}

/// Returns the values that are there most often, and how many times. The values
/// have to be sorted, so that equal ones stand together.
fn most_often(sorted: &[f64]) -> (Vec<f64>, usize) {
    let runs: Vec<(f64, usize)> = sorted
        .chunk_by(|a, b| a == b)
        .map(|run| (run[0], run.len()))
        .collect();
    let most = runs.iter().map(|(_, times)| *times).max().unwrap_or(0);
    if most < 2 {
        return (Vec::new(), most);
    }
    let which = runs.iter().filter(|(_, times)| *times == most);
    (which.map(|(value, _)| *value).collect(), most)
}

// ============================================================================
// Public API: How Sure and Whether It Differs
// ============================================================================

/// Which curve something is held against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// The spread of everybody is known, or it's about shares.
    Normal,
    /// The spread comes from the sample. With its degrees of freedom.
    T(f64),
}

impl Curve {
    /// Returns how far from the middle one has to go so that this part lies
    /// between the two ends.
    fn reach(self, sure: f64) -> f64 {
        let below = f64::midpoint(1.0, sure);
        match self {
            Self::Normal => curves::normal_at(below),
            Self::T(df) => curves::t_at(below, df),
        }
    }

    /// Returns the chance to come out at `at` or further off, on the side that
    /// counts.
    fn chance(self, at: f64, side: Side) -> f64 {
        let below = |x: f64| match self {
            Self::Normal => curves::normal_below(x),
            Self::T(df) => curves::t_below(x, df),
        };
        match side {
            // From the small end, so that a tiny chance isn't lost.
            Side::Either => (2.0 * below(-at.abs())).min(1.0),
            Side::Less => below(at),
            Side::More => below(-at),
        }
    }
}

/// What would count as a difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Either,
    Less,
    More,
}

/// An estimate with its reach to both sides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub middle: f64,
    pub error: f64,
    pub curve: Curve,
    /// How many errors it goes to each side.
    pub reach: f64,
    pub margin: f64,
    pub low: f64,
    pub high: f64,
}

/// Returns the interval around `middle` that holds the true value with the
/// certainty `sure`, which has to lie between 0 and 1.
fn interval(middle: f64, error: f64, curve: Curve, sure: f64) -> Is<Interval> {
    if !(sure > 0.0 && sure < 1.0) {
        return Err(Cant::OutOfRange);
    }
    let reach = curve.reach(sure);
    let margin = reach * error;
    Ok(Interval {
        middle,
        error,
        curve,
        reach,
        margin,
        low: middle - margin,
        high: middle + margin,
    })
}

/// What a test came to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tested {
    /// What was found, less what was claimed.
    pub difference: f64,
    pub error: f64,
    pub curve: Curve,
    /// How many errors that is.
    pub at: f64,
    /// So often it would come out like this, or further off, by chance alone.
    pub chance: f64,
}

/// Holds a difference against its error on a curve. Without any error there is
/// nothing to compare with, and that gives `NoSpread`.
fn tested(difference: f64, error: f64, curve: Curve, side: Side) -> Is<Tested> {
    if error <= 0.0 {
        return Err(Cant::NoSpread);
    }
    let at = difference / error;
    Ok(Tested {
        difference,
        error,
        curve,
        at,
        chance: curve.chance(at, side),
    })
}

impl Summed {
    /// Returns the standard error: how far the average of so many values is
    /// off, typically.
    fn error(&self) -> f64 {
        self.spread / self.n.sqrt()
    }

    /// Returns the curve for this sample. With a spread that is only estimated
    /// the t curve is right, because it has wider ends.
    fn curve(&self) -> Curve {
        match self.of_all {
            true => Curve::Normal,
            false => Curve::T(self.n - 1.0),
        }
    }
}

/// Returns the interval where the true average lies, with the certainty `sure`.
pub fn how_sure(sample: &Sample, sure: f64) -> Is<Interval> {
    let is = sample.summed()?;
    interval(is.mean, is.error(), is.curve(), sure)
}

/// Tests whether the average is really another one than was claimed.
pub fn against(sample: &Sample, claimed: f64, side: Side) -> Is<Tested> {
    let is = sample.summed()?;
    tested(is.mean - claimed, is.error(), is.curve(), side)
}

/// Returns the standard error of the difference between two groups, and its
/// curve. The groups needn't be equally wide or equally large (Welch).
fn between(one: &Summed, other: &Summed) -> (f64, Curve) {
    let (a, b) = (one.error().powi(2), other.error().powi(2));
    let curve = match one.of_all && other.of_all {
        true => Curve::Normal,
        false => {
            let parts = a.powi(2) / (one.n - 1.0) + b.powi(2) / (other.n - 1.0);
            Curve::T((a + b).powi(2) / parts)
        }
    };
    ((a + b).sqrt(), curve)
}

/// Tests whether the averages of two groups differ, without taking them to be
/// equally wide.
pub fn two_groups(one: &Sample, other: &Sample, side: Side) -> Is<Tested> {
    let (one, other) = (one.summed()?, other.summed()?);
    let (error, curve) = between(&one, &other);
    tested(one.mean - other.mean, error, curve, side)
}

/// The same with both groups taken to be equally wide, as T.TEST of type 2 in
/// Excel has it.
pub fn two_groups_alike(one: &Sample, other: &Sample, side: Side) -> Is<Tested> {
    let (one, other) = (one.summed()?, other.summed()?);
    let df = one.n + other.n - 2.0;
    let all = one.spread.powi(2) * (one.n - 1.0) + other.spread.powi(2) * (other.n - 1.0);
    let error = (all / df * (1.0 / one.n + 1.0 / other.n)).sqrt();
    tested(one.mean - other.mean, error, Curve::T(df), side)
}

/// Returns the interval for the difference between the averages of two groups.
pub fn gap_between(one: &Sample, other: &Sample, sure: f64) -> Is<Interval> {
    let (one, other) = (one.summed()?, other.summed()?);
    let (error, curve) = between(&one, &other);
    interval(one.mean - other.mean, error, curve, sure)
}

/// Returns what changed from `before` to `after`, one value for each pair. For
/// the same ones measured twice only that counts.
pub fn changes(before: &[f64], after: &[f64]) -> Is<Sample> {
    if before.len() != after.len() {
        return Err(Cant::NotPaired);
    }
    let each = before.iter().zip(after).map(|(b, a)| a - b);
    Ok(Sample::Values(each.collect()))
}

/// So many out of so many.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Share {
    pub hits: f64,
    pub of: f64,
}

impl Share {
    /// Returns the share as a part from 0 to 1. It is out of range if there are
    /// more hits than tries.
    pub fn part(self) -> Is<f64> {
        match self.of >= 1.0 && self.hits >= 0.0 && self.hits <= self.of {
            true => Ok(self.hits / self.of),
            false => Err(Cant::OutOfRange),
        }
    }

    /// Returns whether there are enough for the normal curve: ten that did and
    /// ten that didn't.
    pub fn is_enough(self) -> bool {
        self.hits >= 10.0 && self.of - self.hits >= 10.0
    }
}

/// Returns the interval where the true share lies. The ends are kept between 0
/// and 1.
pub fn how_sure_of_share(share: Share, sure: f64) -> Is<Interval> {
    let p = share.part()?;
    let all = interval(p, (p * (1.0 - p) / share.of).sqrt(), Curve::Normal, sure)?;
    Ok(Interval {
        low: all.low.max(0.0),
        high: all.high.min(1.0),
        ..all
    })
}

/// Tests whether a share is really another one than was claimed.
pub fn share_against(share: Share, claimed: f64, side: Side) -> Is<Tested> {
    if !(claimed > 0.0 && claimed < 1.0) {
        return Err(Cant::OutOfRange);
    }
    let error = (claimed * (1.0 - claimed) / share.of).sqrt();
    tested(share.part()? - claimed, error, Curve::Normal, side)
}

/// Tests whether two shares differ. Returns the test, and the share of both
/// together, which is what they would have if nothing differed.
pub fn two_shares(one: Share, other: Share, side: Side) -> Is<(Tested, f64)> {
    let difference = one.part()? - other.part()?;
    let both = (one.hits + other.hits) / (one.of + other.of);
    let error = (both * (1.0 - both) * (1.0 / one.of + 1.0 / other.of)).sqrt();
    Ok((tested(difference, error, Curve::Normal, side)?, both))
}

/// Returns the interval for the difference between two shares.
pub fn gap_between_shares(one: Share, other: Share, sure: f64) -> Is<Interval> {
    let (p, q) = (one.part()?, other.part()?);
    let error = (p * (1.0 - p) / one.of + q * (1.0 - q) / other.of).sqrt();
    interval(p - q, error, Curve::Normal, sure)
}

/// Nobody can ask half a person, so what is needed goes up to the next whole
/// one. What is over by the last digits of the machine is over by nothing.
pub fn up_to_a_whole(needed: f64) -> f64 {
    (needed - 1e-9).ceil()
}

/// How many are needed to be off by no more than this, before going up to a
/// whole one.
pub fn needed_for_mean(off: f64, spread: f64, sure: f64) -> Is<f64> {
    if off <= 0.0 || spread <= 0.0 || !(sure > 0.0 && sure < 1.0) {
        return Err(Cant::OutOfRange);
    }
    Ok((Curve::Normal.reach(sure) * spread / off).powi(2))
}

/// Returns how many are needed for a share to be off by no more than `off`,
/// rounded up. `part` is the share that is expected. A half needs the most, so
/// it is the safe choice when nobody knows.
pub fn needed_for_share(off: f64, part: f64, sure: f64) -> Is<f64> {
    if off <= 0.0 || !(0.0..=1.0).contains(&part) || !(sure > 0.0 && sure < 1.0) {
        return Err(Cant::OutOfRange);
    }
    let z = Curve::Normal.reach(sure);
    Ok(z * z * part * (1.0 - part) / (off * off))
}

// ============================================================================
// Public API: Two Things Together
// ============================================================================

/// Two things that were measured together, and the straight line through them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub n: f64,
    pub mean_x: f64,
    pub mean_y: f64,
    pub xx: f64,
    pub yy: f64,
    pub xy: f64,
    pub slope: f64,
    pub start: f64,
    /// How close together they go, from -1 to 1.
    pub together: f64,
    /// The part of the ups and downs that the line explains.
    pub explained: f64,
    /// How far the points are off the line, typically.
    pub off: f64,
    /// Whether the slope could just as well be none.
    pub slope_is: Option<Tested>,
}

/// Works out the straight line that fits best through the points, and how well
/// it does. `x` and `y` belong together one by one, and three pairs are the
/// least.
pub fn line(x: &[f64], y: &[f64]) -> Is<Line> {
    if x.len() != y.len() {
        return Err(Cant::NotPaired);
    }
    if x.len() < 3 {
        return Err(Cant::TooFew(3));
    }
    let n = count(x);
    let (mean_x, mean_y) = (mean(x), mean(y));
    let (xx, yy) = (squares(x), squares(y));
    let xy = sum(x.iter().zip(y).map(|(x, y)| (x - mean_x) * (y - mean_y)));
    if xx <= 0.0 || yy <= 0.0 {
        return Err(Cant::NoSpread);
    }
    let slope = xy / xx;
    let start = mean_y - slope * mean_x;
    let left = sum(x
        .iter()
        .zip(y)
        .map(|(x, y)| (y - start - slope * x).powi(2)));
    let off = (left / (n - 2.0)).sqrt();
    let together = (xy / (xx * yy).sqrt()).clamp(-1.0, 1.0);
    Ok(Line {
        n,
        mean_x,
        mean_y,
        xx,
        yy,
        xy,
        slope,
        start,
        together,
        explained: together * together,
        off,
        slope_is: tested(slope, off / xx.sqrt(), Curve::T(n - 2.0), Side::Either).ok(),
    })
}

impl Line {
    /// Returns the height of the line at `x`.
    pub fn at(&self, x: f64) -> f64 {
        self.start + self.slope * x
    }

    /// Returns two intervals for a given `x`: where the average of all with this
    /// `x` lies, and where a single one does, which is wider.
    pub fn foresees(&self, x: f64, sure: f64) -> Is<(Interval, Interval)> {
        let away = 1.0 / self.n + (x - self.mean_x).powi(2) / self.xx;
        let curve = Curve::T(self.n - 2.0);
        let of = |part: f64| interval(self.at(x), self.off * part.sqrt(), curve, sure);
        Ok((of(away)?, of(1.0 + away)?))
    }
}

// ============================================================================
// Public API: Counts and Many Groups
// ============================================================================

/// Counts in a table: whether its rows and its columns have to do with each
/// other.
#[derive(Debug, Clone, PartialEq)]
pub struct Counts {
    pub expected: Vec<Vec<f64>>,
    pub square: f64,
    pub df: f64,
    pub chance: f64,
    /// From 0, nothing, to 1, one says all about the other (Cramer's V).
    /// None where counts are held against what was expected.
    pub strength: Option<f64>,
}

/// Tests whether the rows and columns of a table of counts have to do with each
/// other (chi-square). Every row has to be equally long.
pub fn table(seen: &[Vec<f64>]) -> Is<Counts> {
    let wide = seen.first().map_or(0, Vec::len);
    if seen.len() < 2 || wide < 2 {
        return Err(Cant::TooFew(2));
    }
    if seen.iter().any(|row| row.len() != wide) {
        return Err(Cant::NotPaired);
    }
    let rows: Vec<f64> = seen.iter().map(|row| sum(row.iter().copied())).collect();
    let columns: Vec<f64> = (0..wide)
        .map(|at| sum(seen.iter().map(|row| row[at])))
        .collect();
    let all = sum(rows.iter().copied());
    if rows.iter().chain(&columns).any(|total| *total <= 0.0) {
        return Err(Cant::OutOfRange);
    }
    let of_row = |row: &f64| columns.iter().map(|column| row * column / all).collect();
    let expected: Vec<Vec<f64>> = rows.iter().map(of_row).collect();
    let square = squares_off(seen, &expected);
    let (high, across) = (count(&rows) - 1.0, count(&columns) - 1.0);
    let df = high * across;
    Ok(Counts {
        expected,
        square,
        df,
        chance: curves::chi_square_above(square, df),
        strength: Some((square / (all * high.min(across))).sqrt()),
    })
}

/// Returns the chi-square: how far each count is off what was expected, squared
/// and divided by the expected count, all added up.
fn squares_off(seen: &[Vec<f64>], expected: &[Vec<f64>]) -> f64 {
    let pairs = seen.iter().flatten().zip(expected.iter().flatten());
    sum(pairs.map(|(o, e)| (o - e).powi(2) / e))
}

/// Tests counts against what they should be. The shares needn't add up to 1.
pub fn fits(seen: &[f64], shares: &[f64]) -> Is<Counts> {
    if seen.len() != shares.len() {
        return Err(Cant::NotPaired);
    }
    if seen.len() < 2 {
        return Err(Cant::TooFew(2));
    }
    if shares.iter().any(|share| *share <= 0.0) {
        return Err(Cant::OutOfRange);
    }
    let all = sum(seen.iter().copied());
    let whole = sum(shares.iter().copied());
    let expected = vec![shares.iter().map(|share| share / whole * all).collect()];
    let square = squares_off(&[seen.to_vec()], &expected);
    let df = count(seen) - 1.0;
    Ok(Counts {
        expected,
        square,
        df,
        chance: curves::chi_square_above(square, df),
        strength: None,
    })
}

/// Three groups or more, all at once.
///
/// `between` and `within` are the sums of squares between the groups and inside
/// them, `df` the degrees of freedom of the two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Groups {
    pub mean: f64,
    pub between: f64,
    pub within: f64,
    pub df: (f64, f64),
    pub f: f64,
    pub chance: f64,
}

/// Tests whether the averages of several groups differ (analysis of variance).
/// Each group needs two values or more.
pub fn groups(all: &[Vec<f64>]) -> Is<Groups> {
    if all.len() < 2 || all.iter().any(|group| group.len() < 2) {
        return Err(Cant::TooFew(2));
    }
    let values: Vec<f64> = all.iter().flatten().copied().collect();
    let middle = mean(&values);
    let between = sum(all.iter().map(|g| count(g) * (mean(g) - middle).powi(2)));
    let within = sum(all.iter().map(|group| squares(group)));
    if within <= 0.0 {
        return Err(Cant::NoSpread);
    }
    #[allow(clippy::cast_precision_loss)]
    let many = all.len() as f64;
    let df = (many - 1.0, count(&values) - many);
    let f = (between / df.0) / (within / df.1);
    Ok(Groups {
        mean: middle,
        between,
        within,
        df,
        f,
        chance: curves::f_above(f, df.0, df.1),
    })
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails if a value is off a known one by more than half a millionth.
    fn close(is: f64, known: f64) {
        let off = (is - known).abs() / known.abs().max(1.0);
        assert!(off < 5e-7, "{is} is not {known}");
    }

    /// The hours that ten people slept longer with one of two medicines. They
    /// were printed in 1908 and stand in R as `sleep`, with these results.
    const ONE: [f64; 10] = [0.7, -1.6, -0.2, -1.2, -0.1, 3.4, 3.7, 0.8, 0.0, 2.0];
    /// The same ten people with the other medicine.
    const TWO: [f64; 10] = [1.9, 0.8, 1.1, 0.1, -0.1, 4.4, 5.5, 1.6, 4.6, 3.4];

    /// Makes a sample from a list of values.
    fn values(of: &[f64]) -> Sample {
        Sample::Values(of.to_vec())
    }

    /// Welch, its interval and the paired test give what R gives.
    #[test]
    fn two_groups_as_in_r() {
        let is = two_groups(&values(&ONE), &values(&TWO), Side::Either).unwrap();
        close(is.at, -1.860_813_5);
        close(is.chance, 0.079_394_14);
        let Curve::T(df) = is.curve else { panic!() };
        close(df, 17.776_474);
        let gap = gap_between(&values(&ONE), &values(&TWO), 0.95).unwrap();
        close(gap.low, -3.365_483_2);
        close(gap.high, 0.205_483_2);
        // The same people twice, and then it's clear.
        let changed = changes(&TWO, &ONE).unwrap();
        let is = against(&changed, 0.0, Side::Either).unwrap();
        close(is.at, -4.062_127_7);
        close(is.chance, 0.002_832_89);
    }

    /// The chances of the two sides add up to 1, and both ways is twice the one
    /// way.
    #[test]
    fn each_side_has_its_chance() {
        let of = |side| against(&values(&ONE), 0.0, side).unwrap().chance;
        close(of(Side::Less) + of(Side::More), 1.0);
        close(of(Side::Either), 2.0 * of(Side::More));
    }

    /// 1 to 10 and a far one, as Excel has it.
    #[test]
    fn described_as_in_excel() {
        let all: Vec<f64> = (1..=10).map(f64::from).chain([40.0]).collect();
        let is = describe(&all, Like::Excel).unwrap();
        close(is.mean, 95.0 / 11.0);
        close(is.median, 6.0);
        assert_eq!(is.quarters, (3.5, 8.5));
        assert_eq!(is.far_out, [40.0]);
        assert_eq!(describe(&all, Like::Book).unwrap().quarters, (3.0, 9.0));
        let small = describe(
            &[3.0, 4.0, 5.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.0, 7.0],
            Like::Excel,
        );
        let small = small.unwrap();
        // The examples on Microsoft's own pages for SKEW and KURT.
        close(small.lean.unwrap(), 0.359_543_07);
        close(small.tails.unwrap(), -0.151_799_64);
        assert_eq!(small.most_often, (vec![4.0], 3));
        assert_eq!(
            describe(&[1.0, 2.0], Like::Excel).unwrap().most_often.0,
            [0.0; 0]
        );
    }

    /// Lines, from the first of Anscombe's four.
    #[test]
    fn a_line_as_in_r() {
        let x = [10.0, 8.0, 13.0, 9.0, 11.0, 14.0, 6.0, 4.0, 12.0, 7.0, 5.0];
        let y = [
            8.04, 6.95, 7.58, 8.81, 8.33, 9.96, 7.24, 4.26, 10.84, 4.82, 5.68,
        ];
        let is = line(&x, &y).unwrap();
        close(is.slope, 0.500_090_9);
        close(is.start, 3.000_090_9);
        close(is.together, 0.816_420_5);
        close(is.off, 1.236_603_3);
        close(is.slope_is.unwrap().at, 4.241_455_3);
        close(is.slope_is.unwrap().chance, 0.002_169_63);
        let (all, one) = is.foresees(10.0, 0.95).unwrap();
        assert!(one.margin > all.margin && all.low < 8.0 && all.high > 8.0);
    }

    /// Shares, sample sizes, tables and fits give known results.
    #[test]
    fn shares_and_counts() {
        let sure = how_sure_of_share(
            Share {
                hits: 45.0,
                of: 60.0,
            },
            0.95,
        )
        .unwrap();
        close(sure.low, 0.640_434_7);
        close(sure.high, 0.859_565_3);
        let one = share_against(
            Share {
                hits: 58.0,
                of: 100.0,
            },
            0.5,
            Side::Either,
        )
        .unwrap();
        close(one.at, 1.6);
        close(one.chance, 0.109_598_58);
        let share = needed_for_share(0.03, 0.5, 0.95).unwrap();
        assert!(share.fract() != 0.0 && up_to_a_whole(share) == 1068.0);
        let mean = needed_for_mean(2.0, 15.0, 0.95).unwrap();
        assert!(mean.fract() != 0.0 && up_to_a_whole(mean) == 217.0);
        // Two by two: the same as two shares, squared.
        let square = table(&[vec![30.0, 20.0], vec![15.0, 35.0]]).unwrap();
        let (one, other) = (
            Share {
                hits: 30.0,
                of: 50.0,
            },
            Share {
                hits: 15.0,
                of: 50.0,
            },
        );
        let (shares, both) = two_shares(one, other, Side::Either).unwrap();
        close(both, 0.45);
        close(square.square, shares.at.powi(2));
        close(square.chance, shares.chance);
        // A die that was thrown 60 times.
        let die = fits(&[5.0, 8.0, 9.0, 8.0, 10.0, 20.0], &[1.0; 6]).unwrap();
        close(die.square, 13.4);
        close(die.chance, 0.019_905_22);
    }

    /// Two groups at once are the same as two against each other, squared.
    #[test]
    fn many_groups() {
        let is = groups(&[ONE.to_vec(), TWO.to_vec()]).unwrap();
        close(is.f, 3.462_626_7);
        close(is.chance, 0.079_186_71);
    }

    /// Too few values, no spread and unequal lengths are each named.
    #[test]
    fn says_what_is_missing() {
        assert_eq!(how_sure(&values(&[1.0]), 0.95), Err(Cant::TooFew(2)));
        let same = against(&values(&[2.0, 2.0, 2.0]), 1.0, Side::Either);
        assert_eq!(same, Err(Cant::NoSpread));
        assert_eq!(changes(&[1.0], &[1.0, 2.0]), Err(Cant::NotPaired));
        assert_eq!(
            line(&[1.0, 1.0, 1.0], &[1.0, 2.0, 3.0]),
            Err(Cant::NoSpread)
        );
    }

    /// A 1 between two huge numbers that cancel out is still there at the end.
    #[test]
    fn a_small_number_beside_a_big_one_counts() {
        assert_eq!(sum([1e16, 1.0, -1e16]), 1.0);
    }
}

// END OF FILE
