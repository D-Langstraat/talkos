// ============================================================================
// File: talkos-core/src/core/calc/steps.rs
// Module: Steps in Words (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says what came out in one sentence, and how, step by step: a formula in words,
// the same with the numbers in it, and what that makes.
//
//   - The sentences are in the language files.
//   - Every number in them was worked out in stats.rs or curves.rs, so what is
//     shown and what was done can't drift apart.
//   - Numbers are rounded for reading here. The exact figures are in typed.rs.
//   - What was taken for granted is said: 95% where nobody said how sure, or
//     that there are too few values for the curve.
// ============================================================================

use super::asked::{Ask, Of, Times, Within};
use super::curves;
use super::stats::{
    self, Cant, Counts, Curve, Described, Interval, Like, Sample, Share, Side, Summed, Tested,
};
use crate::t;

/// How sure an interval is when nobody said it. Then Paco says that he took it.
const SURE: f64 = 0.95;
/// Below this chance a difference is taken as real.
const UNLIKELY: f64 = 0.05;
/// So many values are written out. After that it goes on with "...".
const WRITTEN_OUT: usize = 8;

/// A finished calculation, ready to be shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Worked {
    /// The answer, for anybody.
    pub says: String,
    /// Each step by itself.
    pub steps: Vec<String>,
    /// The numbers that matter, in one line. A model that is asked about it
    /// later gets this.
    pub short: String,
}

// ============================================================================
// Internal Helpers: Writing Numbers
// ============================================================================

/// Writes a number the way people do: 12, 3.5, 1,204.75, 0.00031. Zeros at the
/// end are left out, and small numbers get more places.
pub fn figure(value: f64) -> String {
    if !value.is_finite() {
        return if value > 0.0 { "∞" } else { "-∞" }.to_string();
    }
    let size = value.abs();
    let places = match size {
        _ if (value - value.round()).abs() < 1e-9 && size < 1e15 => 0,
        _ if size >= 100.0 => 2,
        _ if size >= 0.01 => 4,
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        _ => (2.0 - size.log10().floor()).clamp(4.0, 14.0) as usize,
    };
    let text = format!("{size:.places$}");
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let rest = rest.trim_end_matches('0');
    let mut grouped = String::new();
    for (at, digit) in whole.chars().enumerate() {
        // A comma goes where the digits that are left make groups of three.
        if at > 0 && (whole.len() - at) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if value < 0.0 && (whole != "0" || !rest.is_empty()) {
        "-"
    } else {
        ""
    };
    let dot = if rest.is_empty() { "" } else { "." };
    [sign, &grouped, dot, rest].concat()
}

/// Writes a number that is only read and not worked with: two places are
/// enough, unless it is very small.
fn two(value: f64) -> String {
    match value.abs() {
        size if size >= 0.1 || size == 0.0 => figure((value * 100.0).round() / 100.0),
        _ => figure(value),
    }
}

/// Writes a part of 1 as a percentage, 0.0514 is "5.1%". What is tiny or nearly
/// all doesn't become 0% or 100%.
pub fn percent(part: f64) -> String {
    let hundred = part * 100.0;
    match hundred {
        h if h > 0.0 && h < 0.1 => [figure(two_digits(h)).as_str(), "%"].concat(),
        h if h < 100.0 && h > 99.9 => {
            [figure(100.0 - two_digits(100.0 - h)).as_str(), "%"].concat()
        }
        h => [figure((h * 10.0).round() / 10.0).as_str(), "%"].concat(),
    }
}

/// Rounds to the first two digits that count, so 0.01234 is 0.012. Zero or less
/// gives 0.
fn two_digits(value: f64) -> f64 {
    if value <= 0.0 {
        return 0.0;
    }
    let step = 10_f64.powf(value.log10().floor() - 1.0);
    (value / step).round() * step
}

/// Writes values with commas between them. After WRITTEN_OUT of them it ends
/// with "...".
fn listed(values: &[f64]) -> String {
    let all: Vec<String> = values
        .iter()
        .take(WRITTEN_OUT)
        .map(|v| figure(*v))
        .collect();
    let more = if values.len() > WRITTEN_OUT {
        ", ..."
    } else {
        ""
    };
    all.join(", ") + more
}

/// Writes a sum with a part for each value, like "(4 - 8) squared + (8 - 8)
/// squared + ...". `one` writes the part for a value.
fn written_out(values: &[f64], one: impl Fn(&str) -> String) -> String {
    let all: Vec<String> = values
        .iter()
        .take(WRITTEN_OUT)
        .map(|v| one(&figure(*v)))
        .collect();
    let more = if values.len() > WRITTEN_OUT {
        " + ..."
    } else {
        ""
    };
    all.join(" + ") + more
}

// ============================================================================
// Public API
// ============================================================================

/// Works out what was asked and returns it in words. `like` is the way to count
/// where Excel and textbooks differ. The error says why it can't be worked out.
pub fn work(ask: &Ask, like: Like) -> Result<Worked, Cant> {
    work_with(ask, like, None)
}

/// The same as `work`, with the names that somebody gave their two groups.
/// Without `names` they are called group 1 and group 2.
pub fn work_with(ask: &Ask, like: Like, names: Option<&[String; 2]>) -> Result<Worked, Cant> {
    match ask {
        Ask::Describe(values, of) => described(values, *of, like),
        Ask::Percentile(values, part) => percentile(values, *part, like),
        Ask::Sure(sample, sure) => sure_of_mean(sample, *sure),
        Ask::SureOfShare(share, sure) => sure_of_share(*share, *sure),
        Ask::Against(sample, claimed, side) => against(sample, *claimed, *side),
        Ask::TwoGroups(one, other, side) => two_groups(one, other, *side, names),
        Ask::Changes(before, after, side) => changes(before, after, *side),
        Ask::Groups(all) => groups(all),
        Ask::ShareAgainst(share, claimed, side) => share_against(*share, *claimed, *side),
        Ask::TwoShares(one, other, side) => two_shares(*one, *other, *side),
        Ask::Related(x, y, at) => related(x, y, *at),
        Ask::Table(rows) => Ok(table(&stats::table(rows)?, rows)),
        Ask::Fits(seen, shares) => fits(seen, shares),
        Ask::Odds(times, of, chance) => odds(*times, *of, *chance),
        Ask::Events(times, rate) => events(*times, *rate),
        Ask::Bell {
            within,
            mean,
            spread,
        } => bell(*within, *mean, *spread),
        Ask::BellAt { part, mean, spread } => bell_at(*part, *mean, *spread),
        Ask::NeededForMean { off, spread, sure } => needed_for_mean(*off, *spread, *sure),
        Ask::NeededForShare { off, part, sure } => needed_for_share(*off, *part, *sure),
        Ask::Pick(of, pick) => Ok(ways(*of, *pick)),
    }
}

// ============================================================================
// Internal Helpers: Describing Numbers
// ============================================================================

/// Returns the steps from the values to their average. Everything else starts
/// with it.
fn mean_step(values: &[f64], sum: f64, mean: f64) -> Vec<String> {
    let n = values.len();
    vec![
        t!("calc.given", values = listed(values), n = n),
        t!("calc.mean", sum = figure(sum), n = n, mean = figure(mean)),
    ]
}

/// Returns the steps to the variance and the standard deviation, or none if
/// there is only one value.
fn spread_steps(values: &[f64], is: &Described) -> Vec<String> {
    let (Some(variance), Some(spread)) = (is.variance, is.spread) else {
        return Vec::new();
    };
    let mean = two(is.mean);
    vec![
        t!(
            "calc.squares",
            each = written_out(values, |v| ["(", v, " - ", &mean, ")²"].concat()),
            squares = figure(is.squares)
        ),
        t!(
            "calc.variance",
            squares = figure(is.squares),
            less = figure(is.n - 1.0),
            variance = figure(variance)
        ),
        t!(
            "calc.spread",
            variance = figure(variance),
            spread = figure(spread)
        ),
    ]
}

/// Returns the step to the median: the value in the middle, or halfway between
/// the two in the middle.
fn middle_step(is: &Described) -> String {
    let half = is.sorted.len() / 2;
    match is.sorted.len() % 2 {
        1 => t!(
            "calc.middle_one",
            sorted = listed(&is.sorted),
            at = half + 1,
            median = figure(is.median)
        ),
        _ => t!(
            "calc.middle_two",
            sorted = listed(&is.sorted),
            one = figure(is.sorted[half - 1]),
            other = figure(is.sorted[half]),
            median = figure(is.median)
        ),
    }
}

/// Returns the steps to the quarters and to what lies far out.
fn quarter_steps(is: &Described, like: Like) -> Vec<String> {
    let (low, high) = is.quarters;
    let far = match is.far_out.is_empty() {
        true => t!("calc.none_far_out").to_string(),
        false => t!("calc.far_out", which = listed(&is.far_out)),
    };
    vec![
        t!(
            "calc.quarters",
            low = figure(low),
            high = figure(high),
            way = quarters_like(like)
        ),
        t!(
            "calc.reach",
            low = figure(low),
            high = figure(high),
            reach = figure(high - low)
        ),
        t!(
            "calc.fences",
            low = figure(low),
            high = figure(high),
            reach = figure(high - low),
            below = figure(is.fences.0),
            above = figure(is.fences.1),
            far = far
        ),
    ]
}

/// Returns the step about the shape, whether the values lean to one side and
/// how heavy the ends are. None if there are too few values for it.
fn shape_step(is: &Described, like: Like) -> Option<String> {
    let lean = is.lean?;
    let leans = match lean {
        l if l > 0.5 => t!("calc.leans_right"),
        l if l < -0.5 => t!("calc.leans_left"),
        _ => t!("calc.leans_nowhere"),
    };
    let tails = is.tails.map(|tails| {
        let means = match tails {
            t if t > 0.5 => t!("calc.fat_tails"),
            t if t < -0.5 => t!("calc.thin_tails"),
            _ => t!("calc.usual_tails"),
        };
        [
            "\n",
            &t!(
                "calc.tails",
                tails = two(tails),
                way = tails_like(like),
                means = means
            ),
        ]
        .concat()
    });
    let lean = t!(
        "calc.lean",
        lean = two(lean),
        way = lean_like(like),
        means = leans
    );
    Some(lean + &tails.unwrap_or_default())
}

/// Returns the sentence about what is there most often, for no value, one or
/// several.
fn often_says(is: &Described) -> String {
    match is.most_often.0.as_slice() {
        [] => t!("calc.nothing_twice").to_string(),
        [one] => t!(
            "calc.most_often",
            value = figure(*one),
            times = is.most_often.1
        ),
        some => t!(
            "calc.several_most_often",
            values = listed(some),
            times = is.most_often.1
        ),
    }
}

/// Works out the description. `of` is the one thing that was asked about, and
/// only the steps that lead to it are shown.
fn described(values: &[f64], of: Of, like: Like) -> Result<Worked, Cant> {
    let is = stats::describe(values, like)?;
    let needs_two = matches!(of, Of::Spread | Of::Variance);
    if needs_two && values.len() < 2 {
        return Err(Cant::TooFew(2));
    }
    let mut steps = mean_step(values, is.sum, is.mean);
    let short = t!(
        "calc.short",
        n = values.len(),
        mean = figure(is.mean),
        median = figure(is.median),
        spread = is.spread.map_or("-".to_string(), figure),
        low = figure(is.sorted[0]),
        high = figure(is.sorted[is.sorted.len() - 1])
    );
    let says = match of {
        Of::Average => t!("calc.says_average", mean = two(is.mean)),
        Of::Total => {
            steps.truncate(1);
            t!("calc.says_total", total = figure(is.sum), n = values.len())
        }
        Of::Highest => {
            steps = vec![t!(
                "calc.sorted",
                sorted = listed(&is.sorted),
                n = values.len()
            )];
            let high = is.sorted[is.sorted.len() - 1];
            t!("calc.says_highest", high = figure(high))
        }
        Of::Lowest => {
            steps = vec![t!(
                "calc.sorted",
                sorted = listed(&is.sorted),
                n = values.len()
            )];
            t!("calc.says_lowest", low = figure(is.sorted[0]))
        }
        Of::Middle => {
            steps.truncate(1);
            steps.push(middle_step(&is));
            t!("calc.says_middle", median = two(is.median))
        }
        Of::MostOften => {
            steps.truncate(1);
            often_says(&is)
        }
        Of::Spread | Of::Variance => {
            steps.extend(spread_steps(values, &is));
            let spread = is.spread.map(two).unwrap_or_default();
            match of {
                Of::Spread => t!("calc.says_spread", spread = spread, mean = two(is.mean)),
                _ => t!(
                    "calc.says_variance",
                    variance = is.variance.map(two).unwrap_or_default(),
                    spread = spread
                ),
            }
        }
        Of::Quarters => {
            steps.truncate(1);
            steps.push(middle_step(&is));
            steps.extend(quarter_steps(&is, like));
            t!(
                "calc.says_quarters",
                low = two(is.quarters.0),
                median = two(is.median),
                high = two(is.quarters.1)
            )
        }
        Of::FarOut => {
            steps.truncate(1);
            steps.extend(quarter_steps(&is, like));
            match is.far_out.is_empty() {
                true => t!(
                    "calc.says_none_far_out",
                    below = two(is.fences.0),
                    above = two(is.fences.1)
                ),
                false => t!("calc.says_far_out", which = listed(&is.far_out)),
            }
        }
        Of::All => {
            steps.push(middle_step(&is));
            steps.extend(spread_steps(values, &is));
            steps.extend(quarter_steps(&is, like));
            steps.extend(shape_step(&is, like));
            let far = match is.far_out.is_empty() {
                true => String::new(),
                false => [" ", &t!("calc.says_far_out", which = listed(&is.far_out))].concat(),
            };
            let spread = is.spread.map_or("0".to_string(), two);
            t!(
                "calc.says_all",
                n = values.len(),
                mean = two(is.mean),
                median = two(is.median),
                spread = spread,
                low = two(is.sorted[0]),
                high = two(is.sorted[is.sorted.len() - 1])
            ) + &far
        }
    };
    Ok(Worked { says, steps, short })
}

/// Works out the value below which this part of the values lies.
fn percentile(values: &[f64], part: f64, like: Like) -> Result<Worked, Cant> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (value, position) = stats::percentile(&sorted, part, like)?;
    let which = figure(part * 100.0);
    let (part, position) = (figure(part), figure(position));
    let position = match like {
        Like::Excel => {
            let less = sorted.len() - 1;
            t!(
                "calc.position",
                part = part,
                less = less,
                position = position
            )
        }
        Like::Book => {
            let more = sorted.len() + 1;
            t!(
                "calc.position_book",
                part = part,
                more = more,
                position = position
            )
        }
    };
    let steps = vec![
        t!("calc.sorted", sorted = listed(&sorted), n = sorted.len()),
        position,
        t!(
            "calc.at_position",
            which = which,
            value = figure(value),
            way = percentile_like(like)
        ),
    ];
    Ok(Worked {
        says: t!("calc.says_percentile", which = which, value = two(value)),
        short: t!("calc.says_percentile", which = which, value = two(value)),
        steps,
    })
}

/// Returns the name of this way to count a percentile.
fn percentile_like(like: Like) -> &'static str {
    match like {
        Like::Excel => t!("calc.percentile_inc"),
        Like::Book => t!("calc.percentile_exc"),
    }
}

/// Returns the name of this way to count quarters.
fn quarters_like(like: Like) -> &'static str {
    match like {
        Like::Excel => t!("calc.quartile_inc"),
        Like::Book => t!("calc.quartile_exc"),
    }
}

/// Returns the name of this way to measure how values lean to one side.
fn lean_like(like: Like) -> &'static str {
    match like {
        Like::Excel => t!("calc.like_skew"),
        Like::Book => t!("calc.plain_cubes"),
    }
}

/// Returns the name of this way to measure the ends.
fn tails_like(like: Like) -> &'static str {
    match like {
        Like::Excel => t!("calc.like_kurt"),
        Like::Book => t!("calc.plain_fourths"),
    }
}

// ============================================================================
// Public API: Other Ways to Count
// ============================================================================

/// Returns what other programs and books get for the same numbers, and why, one
/// sentence for each. Empty when there is no other way.
///
/// "Excel says something else" is no mistake then, and it can be told. At the
/// moment nothing calls this.
pub fn other_ways(ask: &Ask, like: Like) -> Vec<String> {
    let other = match like {
        Like::Excel => Like::Book,
        Like::Book => Like::Excel,
    };
    let differ = |one: f64, other: f64| (one - other).abs() > 1e-9;
    let all = match ask {
        Ask::Describe(values, of) => {
            let both = (
                stats::describe(values, like),
                stats::describe(values, other),
            );
            let (Ok(is), Ok(also)) = both else {
                return Vec::new();
            };
            let wide = matches!(of, Of::All | Of::Spread | Of::Variance);
            let wide = is.spread.filter(|spread| wide && *spread > 0.0).map(|_| {
                let of_all = is.squares / is.n;
                t!(
                    "calc.other_spread",
                    spread = figure(of_all.sqrt()),
                    variance = figure(of_all)
                )
            });
            let parts = matches!(of, Of::All | Of::Quarters | Of::FarOut);
            let parts = parts
                && (differ(is.quarters.0, also.quarters.0)
                    || differ(is.quarters.1, also.quarters.1));
            let parts = parts.then(|| {
                let (low, high) = also.quarters;
                t!(
                    "calc.other_quarters",
                    way = quarters_like(other),
                    low = figure(low),
                    high = figure(high)
                )
            });
            let shape =
                also.lean
                    .zip(also.tails)
                    .filter(|_| *of == Of::All)
                    .map(|(lean, tails)| {
                        t!(
                            "calc.other_shape",
                            way = lean_like(other),
                            lean = two(lean),
                            tails = two(tails)
                        )
                    });
            [wide, parts, shape]
        }
        Ask::Percentile(values, part) => {
            let mut sorted = values.clone();
            sorted.sort_by(f64::total_cmp);
            let at = |how| stats::percentile(&sorted, *part, how).map(|(value, _)| value);
            let also = at(other)
                .ok()
                .filter(|also| at(like).is_ok_and(|is| differ(is, *also)));
            let also = also.map(|also| {
                t!(
                    "calc.other_percentile",
                    way = percentile_like(other),
                    value = figure(also)
                )
            });
            [also, None, None]
        }
        Ask::Sure(Sample::Values(values), sure) => {
            let sample = Sample::Values(values.clone());
            let bell = sample.summed().ok().and_then(|is| {
                let known = Sample::Known {
                    n: is.n,
                    mean: is.mean,
                    spread: is.spread,
                    of_all: true,
                };
                stats::how_sure(&known, sure.unwrap_or(SURE)).ok()
            });
            let bell = bell.map(|is| {
                t!(
                    "calc.other_bell",
                    low = figure(is.low),
                    high = figure(is.high)
                )
            });
            [bell, None, None]
        }
        Ask::TwoGroups(one, also, side) => {
            let alike = stats::two_groups_alike(one, also, *side).ok();
            let alike = alike.map(|is| t!("calc.other_alike", p = figure(is.chance)));
            let turned = stats::two_groups(one, also, counted_from(*side)).ok();
            [alike, turned.map(|is| other_side(*side, is.chance)), None]
        }
        Ask::Against(one, claimed, side) => {
            let turned = stats::against(one, *claimed, counted_from(*side)).ok();
            [turned.map(|is| other_side(*side, is.chance)), None, None]
        }
        Ask::Changes(before, after, side) => {
            let changes = stats::changes(before, after);
            let turned = changes.and_then(|all| stats::against(&all, 0.0, counted_from(*side)));
            [
                turned.ok().map(|is| other_side(*side, is.chance)),
                None,
                None,
            ]
        }
        _ => [None, None, None],
    };
    all.into_iter().flatten().collect()
}

/// Turns a test from both ways into one way, and the other way about. One way
/// is always `More` here. Which way it really is shows in the numbers.
fn counted_from(side: Side) -> Side {
    match side {
        Side::Either => Side::More,
        Side::Less | Side::More => Side::Either,
    }
}

/// Returns the sentence with the chance for the other kind of test. `was` is
/// the side that was asked for, `chance` the one of the turned test.
fn other_side(was: Side, chance: f64) -> String {
    match was {
        // One way only is the half of both.
        // The test looked for `More`. If the numbers point to less, the chance
        // on that side is what is left to 1.
        Side::Either => t!("calc.other_one_way", p = figure(chance.min(1.0 - chance))),
        Side::Less | Side::More => t!("calc.other_both_ways", p = figure(chance)),
    }
}

// ============================================================================
// Internal Helpers: Tests and Intervals
// ============================================================================

/// Returns how sure to be, and what to say about it: nothing if somebody chose
/// it, otherwise "I took 95%, you didn't say how sure."
fn took(sure: Option<f64>) -> (f64, String) {
    match sure {
        Some(sure) => (sure, String::new()),
        None => (SURE, [" ", t!("calc.took_95")].concat()),
    }
}

/// Returns the steps that name the average and the spread, and the standard
/// error from them.
fn known_steps(is: &Summed) -> Vec<String> {
    let spread = figure(is.spread);
    vec![
        match is.of_all {
            true => t!(
                "calc.known_all",
                mean = figure(is.mean),
                spread = spread,
                n = figure(is.n)
            ),
            false => t!(
                "calc.known",
                mean = figure(is.mean),
                spread = spread,
                n = figure(is.n)
            ),
        },
        t!(
            "calc.error",
            spread = figure(is.spread),
            n = figure(is.n),
            error = figure(is.spread / is.n.sqrt())
        ),
    ]
}

/// Returns the step that says how many errors the interval goes to each side.
fn curve_step(is: &Interval, sure: f64) -> String {
    match is.curve {
        Curve::Normal => t!(
            "calc.reach_z",
            sure = percent(sure),
            reach = figure(is.reach)
        ),
        Curve::T(df) => t!(
            "calc.reach_t",
            sure = percent(sure),
            df = two(df),
            reach = figure(is.reach)
        ),
    }
}

/// Returns the steps to the margin and both ends. `show` writes the numbers, in
/// percent when it's about shares.
fn interval_steps(is: &Interval, sure: f64, show: impl Fn(f64) -> String) -> Vec<String> {
    vec![
        curve_step(is, sure),
        t!(
            "calc.margin",
            reach = figure(is.reach),
            error = figure(is.error),
            margin = figure(is.margin)
        ),
        t!(
            "calc.interval",
            middle = show(is.middle),
            margin = show(is.margin),
            low = show(is.low),
            high = show(is.high)
        ),
    ]
}

/// Works out where the true average lies.
fn sure_of_mean(sample: &Sample, sure: Option<f64>) -> Result<Worked, Cant> {
    let (sure, took) = took(sure);
    let summed = sample.summed()?;
    let is = stats::how_sure(sample, sure)?;
    let mut steps = known_steps(&summed);
    steps.extend(interval_steps(&is, sure, figure));
    let says = t!(
        "calc.says_sure",
        mean = two(is.middle),
        low = two(is.low),
        high = two(is.high),
        sure = percent(sure)
    );
    let short = t!(
        "calc.short_interval",
        sure = percent(sure),
        middle = figure(is.middle),
        error = figure(is.error),
        reach = figure(is.reach),
        margin = figure(is.margin),
        n = figure(summed.n)
    );
    Ok(Worked {
        says: says + &took,
        steps,
        short,
    })
}

/// Returns the step from a count to a share. The error is for a count that is
/// more than the whole.
fn share_step(share: Share) -> Result<String, Cant> {
    let part = share.part()?;
    Ok(t!(
        "calc.share",
        hits = figure(share.hits),
        of = figure(share.of),
        part = figure(part)
    ))
}

/// Returns a warning if a share has too few for the normal curve, or an empty
/// text. The result is still given, and only the doubt is said with it.
fn few(shares: &[Share]) -> String {
    match shares.iter().all(|share| share.is_enough()) {
        true => String::new(),
        false => [" ", t!("calc.few_for_a_share")].concat(),
    }
}

/// Works out where a true share lies.
fn sure_of_share(share: Share, sure: Option<f64>) -> Result<Worked, Cant> {
    let (sure, took) = took(sure);
    let is = stats::how_sure_of_share(share, sure)?;
    let mut steps = vec![
        share_step(share)?,
        t!(
            "calc.share_error",
            part = figure(is.middle),
            rest = figure(1.0 - is.middle),
            n = figure(share.of),
            error = figure(is.error)
        ),
    ];
    steps.extend(interval_steps(&is, sure, percent));
    let says = t!(
        "calc.says_sure",
        mean = percent(is.middle),
        low = percent(is.low),
        high = percent(is.high),
        sure = percent(sure)
    );
    let short = t!(
        "calc.short_interval",
        sure = percent(sure),
        middle = figure(is.middle),
        error = figure(is.error),
        reach = figure(is.reach),
        margin = figure(is.margin),
        n = figure(share.of)
    );
    Ok(Worked {
        says: says + &took + &few(&[share]),
        steps,
        short,
    })
}

/// Returns the sign for what is being tested, for the short line.
fn sign(side: Side) -> &'static str {
    match side {
        Side::Either => "≠",
        Side::Less => "<",
        Side::More => ">",
    }
}

/// Returns the text with its first letter in capitals.
fn upper_first(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// Returns the same sign for people. "Is not equal to" is written in words,
/// because some fonts have no sign for it and draw a line beside the "=".
fn sign_in_words(side: Side) -> &'static str {
    match side {
        Side::Either => t!("calc.is_not_equal_to"),
        Side::Less => "<",
        Side::More => ">",
    }
}

/// Returns the steps from how far off it is to what that means. They are the
/// same for every test.
fn test_steps(is: &Tested, side: Side) -> Vec<String> {
    let name = match is.curve {
        Curve::Normal => "z",
        Curve::T(_) => "t",
    };
    let curve = match is.curve {
        Curve::Normal => String::new(),
        Curve::T(df) => t!("calc.with_df", df = two(df)),
    };
    let chance = match side {
        Side::Either => t!(
            "calc.chance_either",
            name = name,
            curve = curve,
            p = figure(is.chance)
        ),
        Side::Less => t!(
            "calc.chance_less",
            name = name,
            curve = curve,
            p = figure(is.chance)
        ),
        Side::More => t!(
            "calc.chance_more",
            name = name,
            curve = curve,
            p = figure(is.chance)
        ),
    };
    vec![
        t!(
            "calc.statistic",
            name = name,
            difference = figure(is.difference),
            error = figure(is.error),
            at = figure(is.at)
        ),
        chance,
        decision(is.chance),
    ]
}

/// Returns the step that holds the chance against UNLIKELY, in the words of a
/// textbook.
fn decision(chance: f64) -> String {
    let (p, alpha) = (figure(chance), figure(UNLIKELY));
    match chance < UNLIKELY {
        true => t!("calc.reject", p = p, alpha = alpha),
        false => t!("calc.fail_to_reject", p = p, alpha = alpha),
    }
}

/// Returns what a chance means, for somebody who never heard of one.
fn means(chance: f64) -> String {
    match chance < UNLIKELY {
        true => t!("calc.means_yes", chance = percent(chance)),
        false => t!("calc.means_not_sure", chance = percent(chance)),
    }
}

/// Returns the test in one line of numbers, for `Worked::short`.
fn short_test(is: &Tested, side: Side) -> String {
    let df = match is.curve {
        Curve::Normal => "z".to_string(),
        Curve::T(df) => ["t, df ", &two(df)].concat(),
    };
    t!(
        "calc.short_test",
        curve = df,
        difference = figure(is.difference),
        error = figure(is.error),
        at = figure(is.at),
        side = sign(side),
        p = figure(is.chance)
    )
}

/// Works out whether an average is another one than was claimed.
fn against(sample: &Sample, claimed: f64, side: Side) -> Result<Worked, Cant> {
    let summed = sample.summed()?;
    let is = stats::against(sample, claimed, side)?;
    let mut steps = known_steps(&summed);
    steps.insert(
        1,
        t!(
            "calc.claims_mean",
            claimed = figure(claimed),
            sign = sign_in_words(side)
        ),
    );
    if let Curve::T(df) = is.curve {
        steps.insert(2, t!("calc.df", n = figure(summed.n), df = figure(df)));
    }
    steps.extend(test_steps(&is, side));
    let says = t!(
        "calc.says_against",
        mean = two(summed.mean),
        claimed = two(claimed),
        means = means(is.chance)
    );
    Ok(Worked {
        says,
        steps,
        short: short_test(&is, side),
    })
}

/// Works out whether two groups differ, and by how much. `names` are what
/// somebody calls the two.
fn two_groups(
    one: &Sample,
    other: &Sample,
    side: Side,
    names: Option<&[String; 2]>,
) -> Result<Worked, Cant> {
    let (a, b) = (one.summed()?, other.summed()?);
    let is = stats::two_groups(one, other, side)?;
    let gap = stats::gap_between(one, other, SURE)?;
    let name = |which: usize| match names {
        Some(names) => names[which].clone(),
        None => t!("calc.group_number", which = which + 1),
    };
    let group = |which: usize, is: &Summed| {
        t!(
            "calc.group",
            name = upper_first(&name(which)),
            mean = figure(is.mean),
            spread = figure(is.spread),
            n = figure(is.n)
        )
    };
    let part = |is: &Summed| is.spread.powi(2) / is.n;
    let mut steps = vec![
        [group(0, &a), group(1, &b)].join("\n"),
        t!(
            "calc.claims_groups",
            one = name(0),
            other = name(1),
            sign = sign_in_words(side)
        ),
        t!(
            "calc.error_of_two",
            one = figure(part(&a)),
            other = figure(part(&b)),
            error = figure(is.error)
        ),
    ];
    if let Curve::T(df) = is.curve {
        steps.push(t!("calc.df_of_two", df = two(df)));
    }
    steps.extend(test_steps(&is, side));
    let (high, low) = match a.mean >= b.mean {
        true => ((name(0), a.mean), (name(1), b.mean)),
        false => ((name(1), b.mean), (name(0), a.mean)),
    };
    steps.push(match is.chance < UNLIKELY {
        true => t!(
            "calc.so_it_is",
            high = high.0,
            low = low.0,
            more = two(high.1),
            less = two(low.1)
        ),
        false => t!("calc.so_who_knows", high = high.0, low = low.0),
    });
    let says = t!(
        "calc.says_groups",
        one = two(a.mean),
        other = two(b.mean),
        means = means(is.chance),
        low = two(gap.low),
        high = two(gap.high)
    );
    Ok(Worked {
        says,
        steps,
        short: short_test(&is, side),
    })
}

/// Works out whether something changed for the same ones measured twice.
fn changes(before: &[f64], after: &[f64], side: Side) -> Result<Worked, Cant> {
    let changed = stats::changes(before, after)?;
    let summed = changed.summed()?;
    let is = stats::against(&changed, 0.0, side)?;
    let Sample::Values(each) = &changed else {
        return Err(Cant::NotPaired);
    };
    let mut steps = vec![
        t!("calc.each_change", each = listed(each)),
        t!("calc.claims_change", sign = sign_in_words(side)),
    ];
    steps.extend(known_steps(&summed));
    if let Curve::T(df) = is.curve {
        steps.push(t!("calc.df", n = figure(summed.n), df = figure(df)));
    }
    steps.extend(test_steps(&is, side));
    let says = t!(
        "calc.says_changes",
        change = two(summed.mean),
        means = means(is.chance)
    );
    Ok(Worked {
        says,
        steps,
        short: short_test(&is, side),
    })
}

/// Works out whether the averages of several groups differ.
fn groups(all: &[Vec<f64>]) -> Result<Worked, Cant> {
    let is = stats::groups(all)?;
    let means_of: Vec<String> = all
        .iter()
        .map(|group| two(stats::sum(group.iter().copied()) / group.len() as f64))
        .collect();
    let steps = vec![
        t!(
            "calc.group_means",
            means = means_of.join(", "),
            mean = figure(is.mean)
        ),
        t!("calc.claims_all_groups").to_string(),
        t!(
            "calc.between",
            between = figure(is.between),
            df = figure(is.df.0)
        ),
        t!(
            "calc.within",
            within = figure(is.within),
            df = figure(is.df.1)
        ),
        t!(
            "calc.f",
            between = figure(is.between / is.df.0),
            within = figure(is.within / is.df.1),
            f = figure(is.f)
        ),
        t!(
            "calc.chance_f",
            one = figure(is.df.0),
            other = figure(is.df.1),
            p = figure(is.chance)
        ),
        decision(is.chance),
    ];
    Ok(Worked {
        says: t!(
            "calc.says_all_groups",
            averages = means_of.join(", "),
            means = means(is.chance)
        ),
        short: t!("calc.short_f", f = figure(is.f), p = figure(is.chance)),
        steps,
    })
}

/// Works out whether a share is another one than was claimed.
fn share_against(share: Share, claimed: f64, side: Side) -> Result<Worked, Cant> {
    let is = stats::share_against(share, claimed, side)?;
    let mut steps = vec![
        share_step(share)?,
        t!(
            "calc.claims_share",
            claimed = figure(claimed),
            sign = sign_in_words(side)
        ),
        t!(
            "calc.claimed_error",
            claimed = figure(claimed),
            rest = figure(1.0 - claimed),
            n = figure(share.of),
            error = figure(is.error)
        ),
    ];
    steps.extend(test_steps(&is, side));
    let says = t!(
        "calc.says_share_against",
        part = percent(share.part()?),
        claimed = percent(claimed),
        means = means(is.chance)
    );
    Ok(Worked {
        says: says + &few(&[share]),
        steps,
        short: short_test(&is, side),
    })
}

/// Works out whether two shares differ, and by how much.
fn two_shares(one: Share, other: Share, side: Side) -> Result<Worked, Cant> {
    let (is, both) = stats::two_shares(one, other, side)?;
    let gap = stats::gap_between_shares(one, other, SURE)?;
    let mut steps = vec![
        [share_step(one)?, share_step(other)?].join("\n"),
        t!("calc.claims_shares", sign = sign_in_words(side)),
        t!(
            "calc.pooled",
            hits = figure(one.hits + other.hits),
            of = figure(one.of + other.of),
            both = figure(both)
        ),
        t!(
            "calc.pooled_error",
            both = figure(both),
            rest = figure(1.0 - both),
            one = figure(one.of),
            other = figure(other.of),
            error = figure(is.error)
        ),
    ];
    steps.extend(test_steps(&is, side));
    let says = t!(
        "calc.says_groups",
        one = percent(one.part()?),
        other = percent(other.part()?),
        means = means(is.chance),
        low = percent(gap.low),
        high = percent(gap.high)
    );
    Ok(Worked {
        says: says + &few(&[one, other]),
        steps,
        short: short_test(&is, side),
    })
}

// ============================================================================
// Internal Helpers: Lines and Tables
// ============================================================================

/// Writes a correlation. 0.996 is not rounded up to 1, because only a perfect
/// line gets that.
fn nearly(together: f64) -> String {
    match together.abs() {
        r if (0.995..1.0 - 1e-12).contains(&r) => {
            let shown = (r * 1e4).floor() / 1e4;
            figure(shown * together.signum())
        }
        _ => two(together),
    }
}

/// Returns a word for how strong a correlation is: weak below 0.3, strong from
/// 0.7 on.
fn strength(together: f64) -> &'static str {
    match together.abs() {
        r if r < 0.3 => t!("calc.weak"),
        r if r < 0.7 => t!("calc.moderate"),
        _ => t!("calc.strong"),
    }
}

/// Works out how two things go together and the line through them. With `at` it
/// also says what the line foresees there.
fn related(x: &[f64], y: &[f64], at: Option<f64>) -> Result<Worked, Cant> {
    let is = stats::line(x, y)?;
    let mut steps = vec![
        t!(
            "calc.means_of_both",
            x = figure(is.mean_x),
            y = figure(is.mean_y),
            n = figure(is.n)
        ),
        t!(
            "calc.sums_of_both",
            xx = figure(is.xx),
            yy = figure(is.yy),
            xy = figure(is.xy)
        ),
        t!(
            "calc.correlation",
            xy = figure(is.xy),
            both = figure((is.xx * is.yy).sqrt()),
            r = figure(is.together),
            strength = strength(is.together)
        ),
        t!(
            "calc.slope",
            xy = figure(is.xy),
            xx = figure(is.xx),
            slope = figure(is.slope)
        ),
        t!(
            "calc.start",
            y = figure(is.mean_y),
            slope = figure(is.slope),
            x = figure(is.mean_x),
            start = figure(is.start)
        ),
        t!(
            "calc.explained",
            r = figure(is.together),
            explained = figure(is.explained),
            percent = percent(is.explained),
            rest = percent(1.0 - is.explained)
        ),
        t!(
            "calc.off_the_line",
            off = figure(is.off),
            less = figure(is.n - 2.0)
        ),
    ];
    let way = match is.slope > 0.0 {
        true => t!("calc.up_together"),
        false => t!("calc.one_up_one_down"),
    };
    let mut says = t!(
        "calc.says_related",
        strength = strength(is.together),
        way = way,
        r = nearly(is.together),
        explained = percent(is.explained)
    );
    if let Some(slope) = &is.slope_is {
        steps.push(t!(
            "calc.slope_test",
            slope = figure(slope.difference),
            error = figure(slope.error),
            at = figure(slope.at),
            df = figure(is.n - 2.0),
            p = figure(slope.chance)
        ));
        if slope.chance >= UNLIKELY {
            says += &[" ", &means(slope.chance)].concat();
        }
    }
    if let Some(at) = at {
        let (_, single) = is.foresees(at, SURE)?;
        steps.push(t!(
            "calc.foreseen",
            start = figure(is.start),
            slope = figure(is.slope),
            at = figure(at),
            y = figure(single.middle),
            low = figure(single.low),
            high = figure(single.high)
        ));
        let mut first = t!(
            "calc.says_foreseen",
            at = two(at),
            y = two(single.middle),
            low = two(single.low),
            high = two(single.high)
        );
        // A line says little about values beyond the ones that were measured,
        // so that is said too.
        let within =
            |values: &[f64]| values.iter().any(|x| *x <= at) && values.iter().any(|x| *x >= at);
        if !within(x) {
            first += &[" ", t!("calc.outside")].concat();
        }
        // What they asked for comes first, and what it rests on after it.
        says = [&first, "\n\n", &says].concat();
    }
    let short = t!(
        "calc.short_line",
        start = figure(is.start),
        slope = figure(is.slope),
        r = figure(is.together),
        off = figure(is.off),
        n = figure(is.n)
    );
    Ok(Worked { says, steps, short })
}

/// Returns the steps of a chi-square test: the sum, its chance and what it
/// means.
fn square_steps(is: &Counts, seen: &[Vec<f64>]) -> Vec<String> {
    let each: Vec<String> = seen
        .iter()
        .flatten()
        .zip(is.expected.iter().flatten())
        .take(WRITTEN_OUT)
        .map(|(o, e)| ["(", &figure(*o), " - ", &two(*e), ")² / ", &two(*e)].concat())
        .collect();
    let more = if seen.iter().flatten().count() > WRITTEN_OUT {
        " + ..."
    } else {
        ""
    };
    vec![
        t!(
            "calc.square",
            each = each.join(" + ") + more,
            square = figure(is.square)
        ),
        t!(
            "calc.chance_square",
            df = figure(is.df),
            p = figure(is.chance)
        ),
        decision(is.chance),
    ]
}

/// Returns a warning if too little is expected somewhere, or an empty text. The
/// usual rule for when the curve holds is 5 or more in each.
fn few_expected(is: &Counts) -> String {
    match is.expected.iter().flatten().all(|e| *e >= 5.0) {
        true => String::new(),
        false => [" ", t!("calc.few_expected")].concat(),
    }
}

/// Says whether the rows and columns of a table have to do with each other.
/// `is` is the finished test, `seen` the counts.
fn table(is: &Counts, seen: &[Vec<f64>]) -> Worked {
    let rows: Vec<String> = is
        .expected
        .iter()
        .map(|row| row.iter().map(|e| two(*e)).collect::<Vec<_>>().join(", "))
        .collect();
    let mut steps = vec![
        t!("calc.claims_table").to_string(),
        t!("calc.expected", rows = rows.join("\n")),
    ];
    steps.extend(square_steps(is, seen));
    let mut says = t!("calc.says_table", means = means(is.chance));
    if let Some(v) = is.strength {
        steps.push(t!("calc.cramer", v = figure(v), strength = strength(v)));
        says += &[
            " ",
            &t!("calc.says_strength", v = two(v), strength = strength(v)),
        ]
        .concat();
    }
    Worked {
        says: says + &few_expected(is),
        steps,
        short: t!(
            "calc.short_square",
            square = figure(is.square),
            df = figure(is.df),
            p = figure(is.chance)
        ),
    }
}

/// Works out whether counts are what they should be.
fn fits(seen: &[f64], shares: &[f64]) -> Result<Worked, Cant> {
    let is = stats::fits(seen, shares)?;
    let expected = is.expected.concat();
    let mut steps = vec![
        t!("calc.claims_fit").to_string(),
        t!("calc.expected", rows = listed(&expected)),
    ];
    steps.extend(square_steps(&is, &[seen.to_vec()]));
    Ok(Worked {
        says: t!("calc.says_fits", means = means(is.chance)) + &few_expected(&is),
        steps,
        short: t!(
            "calc.short_square",
            square = figure(is.square),
            df = figure(is.df),
            p = figure(is.chance)
        ),
    })
}

// ============================================================================
// Internal Helpers: Chances
// ============================================================================

/// Returns "exactly 3", "at least 3" or "at most 3" in the language of the
/// person.
fn times_say(times: Times) -> String {
    match times {
        Times::Exactly(k) => t!("calc.exactly", k = k),
        Times::AtLeast(k) => t!("calc.at_least", k = k),
        Times::AtMost(k) => t!("calc.at_most", k = k),
    }
}

/// Works out the chance for so many hits in `of` tries.
fn odds(times: Times, of: u64, chance: f64) -> Result<Worked, Cant> {
    let (Times::Exactly(k) | Times::AtLeast(k) | Times::AtMost(k)) = times;
    if !(0.0..=1.0).contains(&chance) || k > of {
        return Err(Cant::OutOfRange);
    }
    let up_to = |k: Option<u64>| k.map_or(0.0, |k| curves::binomial_up_to(of, chance, k));
    let is = match times {
        Times::Exactly(k) => curves::binomial(of, chance, k),
        Times::AtMost(k) => up_to(Some(k)),
        // The other side by itself, so that a tiny one isn't lost: at least 3 hits
        // in 10 tries are at most 7 misses.
        Times::AtLeast(0) => 1.0,
        Times::AtLeast(k) => curves::binomial_up_to(of, 1.0 - chance, of - k),
    };
    #[allow(clippy::cast_precision_loss)]
    let expected = of as f64 * chance;
    let steps = vec![
        t!("calc.tries", n = of, p = figure(chance)),
        t!(
            "calc.binomial",
            ways = figure(curves::ways_to_pick(of, k)),
            n = of,
            k = k,
            p = figure(chance),
            rest = figure(1.0 - chance),
            left = of - k,
            one = figure(curves::binomial(of, chance, k))
        ),
        match times {
            Times::Exactly(_) => t!("calc.only_that").to_string(),
            Times::AtLeast(k) => t!("calc.add_up", from = k, to = of, is = figure(is)),
            Times::AtMost(k) => t!("calc.add_up", from = 0, to = k, is = figure(is)),
        },
        t!(
            "calc.expected_hits",
            n = of,
            p = figure(chance),
            expected = figure(expected),
            spread = figure((expected * (1.0 - chance)).sqrt())
        ),
    ];
    let says = t!(
        "calc.says_odds",
        times = times_say(times),
        of = of,
        chance = percent(is),
        each = percent(chance)
    );
    Ok(Worked {
        short: says.clone(),
        says,
        steps,
    })
}

/// Works out the chance for so many events when there are `rate` on average.
fn events(times: Times, rate: f64) -> Result<Worked, Cant> {
    if rate < 0.0 {
        return Err(Cant::OutOfRange);
    }
    let (Times::Exactly(k) | Times::AtLeast(k) | Times::AtMost(k)) = times;
    let is = match times {
        Times::Exactly(k) => curves::poisson(rate, k),
        Times::AtMost(k) => curves::poisson_up_to(rate, k),
        Times::AtLeast(0) => 1.0,
        Times::AtLeast(k) => 1.0 - curves::poisson_up_to(rate, k - 1),
    };
    let steps = vec![
        t!(
            "calc.rate",
            rate = figure(rate),
            spread = figure(rate.sqrt())
        ),
        t!(
            "calc.poisson",
            rate = figure(rate),
            k = k,
            one = figure(curves::poisson(rate, k))
        ),
        match times {
            Times::Exactly(_) => t!("calc.only_that").to_string(),
            Times::AtLeast(k) => t!("calc.the_rest", k = k, is = figure(is)),
            Times::AtMost(k) => t!("calc.add_up", from = 0, to = k, is = figure(is)),
        },
    ];
    let says = t!(
        "calc.says_events",
        times = times_say(times),
        rate = two(rate),
        chance = percent(is)
    );
    Ok(Worked {
        short: says.clone(),
        says,
        steps,
    })
}

/// Returns the step that turns a value into its distance from the average,
/// counted in spreads.
fn z_step(value: f64, mean: f64, spread: f64) -> String {
    t!(
        "calc.z",
        value = figure(value),
        mean = figure(mean),
        spread = figure(spread),
        z = figure((value - mean) / spread)
    )
}

/// Works out which part of a bell curve lies below, above or between values.
fn bell(within: Within, mean: f64, spread: f64) -> Result<Worked, Cant> {
    if spread <= 0.0 {
        return Err(Cant::NoSpread);
    }
    let below = |x: f64| curves::normal_below((x - mean) / spread);
    let (is, steps, where_) = match within {
        Within::Below(x) => (
            below(x),
            vec![
                z_step(x, mean, spread),
                t!("calc.area_below", is = figure(below(x))),
            ],
            t!("calc.below", x = figure(x)),
        ),
        Within::Above(x) => {
            let above = curves::normal_below((mean - x) / spread);
            let steps = vec![
                z_step(x, mean, spread),
                t!(
                    "calc.area_above",
                    below = figure(below(x)),
                    is = figure(above)
                ),
            ];
            (above, steps, t!("calc.above", x = figure(x)))
        }
        Within::Between(a, b) => {
            let is = below(b) - below(a);
            let steps = vec![
                z_step(a, mean, spread),
                z_step(b, mean, spread),
                t!(
                    "calc.area_between",
                    high = figure(below(b)),
                    low = figure(below(a)),
                    is = figure(is)
                ),
            ];
            (
                is,
                steps,
                t!("calc.between_two", a = figure(a), b = figure(b)),
            )
        }
    };
    let says = t!("calc.says_bell", part = percent(is), place = where_);
    Ok(Worked {
        short: says.clone(),
        says,
        steps,
    })
}

/// Works out the value on a bell curve that has this part below it.
fn bell_at(part: f64, mean: f64, spread: f64) -> Result<Worked, Cant> {
    if spread <= 0.0 {
        return Err(Cant::NoSpread);
    }
    if !(part > 0.0 && part < 1.0) {
        return Err(Cant::OutOfRange);
    }
    let z = curves::normal_at(part);
    let value = mean + z * spread;
    let steps = vec![
        t!("calc.z_for", part = percent(part), z = figure(z)),
        t!(
            "calc.back_from_z",
            mean = figure(mean),
            z = figure(z),
            spread = figure(spread),
            value = figure(value)
        ),
    ];
    let says = t!(
        "calc.says_bell_at",
        value = two(value),
        below = percent(part),
        above = percent(1.0 - part)
    );
    Ok(Worked {
        short: says.clone(),
        says,
        steps,
    })
}

/// Works out how many values are needed so that an average is off by no more
/// than `off`.
fn needed_for_mean(off: f64, spread: f64, sure: Option<f64>) -> Result<Worked, Cant> {
    let (sure, took) = took(sure);
    let n = stats::up_to_a_whole(stats::needed_for_mean(off, spread, sure)?);
    let z = curves::normal_at(f64::midpoint(1.0, sure));
    let steps = vec![
        t!("calc.reach_z", sure = percent(sure), reach = figure(z)),
        t!(
            "calc.needed_mean",
            z = figure(z),
            spread = figure(spread),
            off = figure(off),
            raw = two((z * spread / off).powi(2)),
            n = figure(n)
        ),
    ];
    let says = t!(
        "calc.says_needed",
        n = figure(n),
        off = figure(off),
        sure = percent(sure)
    );
    Ok(Worked {
        short: says.clone(),
        says: says + &took,
        steps,
    })
}

/// The same for a share. If nobody said which share to expect, a half is taken,
/// because that needs the most.
fn needed_for_share(off: f64, part: Option<f64>, sure: Option<f64>) -> Result<Worked, Cant> {
    let (sure, took) = took(sure);
    let expected = part.unwrap_or(0.5);
    let n = stats::up_to_a_whole(stats::needed_for_share(off, expected, sure)?);
    let z = curves::normal_at(f64::midpoint(1.0, sure));
    let mut steps = vec![t!("calc.reach_z", sure = percent(sure), reach = figure(z))];
    if part.is_none() {
        steps.push(t!("calc.half_is_most").to_string());
    }
    steps.push(t!(
        "calc.needed_share",
        z = figure(z),
        part = figure(expected),
        rest = figure(1.0 - expected),
        off = figure(off),
        raw = two(z * z * expected * (1.0 - expected) / (off * off)),
        n = figure(n)
    ));
    let says = t!(
        "calc.says_needed",
        n = figure(n),
        off = percent(off),
        sure = percent(sure)
    );
    Ok(Worked {
        short: says.clone(),
        says: says + &took,
        steps,
    })
}

/// Says how many ways there are to pick `pick` of `of`.
fn ways(of: u64, pick: u64) -> Worked {
    let ways = figure(curves::ways_to_pick(of, pick));
    let says = t!("calc.says_ways", ways = ways, pick = pick, of = of);
    Worked {
        steps: vec![t!(
            "calc.ways",
            ways = ways,
            pick = pick,
            of = of,
            left = of.saturating_sub(pick)
        )],
        short: says.clone(),
        says,
    }
}

// END OF FILE
