//! The calculator as a tool: what a model calls it with, and every figure that
//! comes out, not rounded for reading.
//!
//! `asked.rs` reads what is wanted from a line of plain words. A model that
//! can call tools fills in names and numbers in place of that. What is worked
//! out is the same `Ask` in both, so there is one calculator and no second.

use super::asked::{Ask, Of, Times, Within};
use super::stats::{self, Cant, Curve, Interval, Like, Sample, Share, Side, Tested};
use serde_json::{json, Value};

/// What it can work out, and what each needs.
const KINDS: &[(&str, &str)] = &[
    (
        "describe",
        "values: mean, median, mode, spread, quartiles, outliers, skew",
    ),
    ("percentile", "values, part (0 to 1)"),
    ("mean_interval", "sample one, confidence"),
    ("share_interval", "hits, of, confidence"),
    ("one_mean", "sample one, claimed, side"),
    (
        "two_means",
        "sample one, sample two, side (Welch, and pooled beside it)",
    ),
    ("paired", "values, values2 (same length), side"),
    ("several_means", "groups (one-way ANOVA)"),
    ("one_share", "hits, of, claimed, side"),
    ("two_shares", "hits, of, hits2, of2, side"),
    (
        "line",
        "values (x), values2 (y), at (optional x): correlation and regression",
    ),
    (
        "counts_table",
        "groups (rows of counts): chi-square, independence",
    ),
    (
        "counts_fit",
        "values (counts), values2 (expected shares): goodness of fit",
    ),
    (
        "binomial",
        "count, how (exactly, at_least, at_most), of, chance",
    ),
    ("poisson", "count, how, rate"),
    ("normal", "mean, sd, and below or above or both"),
    ("normal_value", "part (0 to 1, area below), mean, sd"),
    ("t_curve", "at, df: areas; or part, df: the t value"),
    ("chi_square_curve", "at, df: area above"),
    ("f_curve", "at, df, df2: area above"),
    ("sample_size_mean", "margin, sd, confidence"),
    ("sample_size_share", "margin, part, confidence"),
    ("choose", "of, count"),
];

pub fn kinds() -> Vec<&'static str> {
    KINDS.iter().map(|(name, _)| *name).collect()
}

/// The figures that a kind wants, by name.
pub fn needs(kind: &str) -> Option<String> {
    let one = KINDS.iter().find(|(name, _)| *name == kind);
    let by_name = |needs: &str| {
        needs
            .replace("sample one", "values (or n, mean, sd)")
            .replace("sample two", "values2 (or n2, mean2, sd2)")
    };
    one.map(|(_, needs)| by_name(needs))
}

/// The schema of what goes in.
pub fn inputs() -> Value {
    let kinds = kinds();
    let needs: Vec<String> = KINDS
        .iter()
        .map(|(name, needs)| [name, ": ", needs].concat())
        .collect();
    let number = json!({ "type": "number" });
    let numbers = json!({ "type": "array", "items": number });
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": kinds, "description": needs.join("\n") },
            "values": numbers, "values2": numbers,
            "groups": { "type": "array", "items": numbers },
            "n": number, "mean": number, "sd": number,
            "n2": number, "mean2": number, "sd2": number,
            "sd_of_everybody": {
                "type": "boolean",
                "description": "the sd is the known one of the whole population (z in place of t)",
            },
            "confidence": { "type": "number", "description": "0.95 for 95%" },
            "claimed": number,
            "side": { "type": "string", "enum": ["both", "less", "more"] },
            "hits": number, "of": number, "hits2": number, "of2": number,
            "at": number, "part": number, "chance": number, "rate": number, "count": number,
            "how": { "type": "string", "enum": ["exactly", "at_least", "at_most"] },
            "below": number, "above": number, "df": number, "df2": number, "margin": number,
        },
        "required": ["kind"],
    })
}

/// What was asked for: something the steps know, or a look at a curve.
#[derive(Debug, Clone, PartialEq)]
pub enum Wanted {
    Ask(Ask),
    TArea { at: f64, df: f64 },
    TValue { part: f64, df: f64 },
    ChiSquare { at: f64, df: f64 },
    F { at: f64, df: f64, df2: f64 },
}

struct Input<'a>(&'a Value);

impl Input<'_> {
    fn number(&self, name: &str) -> Option<f64> {
        let value = &self.0[name];
        let written = || value.as_str()?.trim().replace(',', "").parse().ok();
        value.as_f64().or_else(written)
    }

    fn needs(&self, name: &str) -> Result<f64, String> {
        let missing = || ["\"", name, "\" is missing"].concat();
        self.number(name).ok_or_else(missing)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn whole(&self, name: &str) -> Result<u64, String> {
        let number = self.needs(name)?;
        match number >= 0.0 && number.fract() == 0.0 && number < 1e15 {
            true => Ok(number as u64),
            false => Err(["\"", name, "\" has to be a whole number"].concat()),
        }
    }

    fn some(&self, name: &str) -> Option<Vec<f64>> {
        let all = self.0[name].as_array()?.iter().map(Value::as_f64);
        let all: Option<Vec<f64>> = all.collect();
        all.filter(|all| !all.is_empty())
    }

    fn values(&self, name: &str) -> Result<Vec<f64>, String> {
        let missing = || ["\"", name, "\" is missing"].concat();
        self.some(name).ok_or_else(missing)
    }

    fn groups(&self) -> Result<Vec<Vec<f64>>, String> {
        let rows = self.0["groups"].as_array().into_iter().flatten();
        let rows = rows.map(|row| {
            let row = row.as_array()?.iter().map(Value::as_f64);
            row.collect::<Option<Vec<f64>>>()
        });
        let rows: Option<Vec<Vec<f64>>> = rows.collect();
        let rows = rows.filter(|rows| rows.len() > 1);
        rows.ok_or_else(|| "\"groups\" needs two or more rows of numbers".to_string())
    }

    /// Every value, or what is known of them.
    fn sample(&self, second: bool) -> Result<Sample, String> {
        let [values, n, mean, sd] = match second {
            false => ["values", "n", "mean", "sd"],
            true => ["values2", "n2", "mean2", "sd2"],
        };
        if let Some(values) = self.some(values) {
            return Ok(Sample::Values(values));
        }
        Ok(Sample::Known {
            n: self.needs(n)?,
            mean: self.needs(mean)?,
            spread: self.needs(sd)?,
            of_all: self.0["sd_of_everybody"].as_bool() == Some(true),
        })
    }

    /// Another word for it is no reason to answer something else quietly.
    fn side(&self) -> Result<Side, String> {
        match self.0["side"].as_str() {
            Some("less") => Ok(Side::Less),
            Some("more") => Ok(Side::More),
            Some("both") | None => Ok(Side::Either),
            Some(_) => Err("\"side\" can be both, less or more".to_string()),
        }
    }

    fn times(&self) -> Result<Times, String> {
        let count = self.whole("count")?;
        Ok(match self.0["how"].as_str() {
            Some("at_least") => Times::AtLeast(count),
            Some("at_most") => Times::AtMost(count),
            Some("exactly") | None => Times::Exactly(count),
            Some(_) => return Err("\"how\" can be exactly, at_least or at_most".to_string()),
        })
    }

    fn share(&self, hits: &str, of: &str) -> Result<Share, String> {
        Ok(Share {
            hits: self.needs(hits)?,
            of: self.needs(of)?,
        })
    }
}

/// What the model wants worked out, or what is missing in it.
pub fn read(input: &Value) -> Result<Wanted, String> {
    let from = Input(input);
    // "95" is meant as 0.95.
    let part = |name: &str| {
        let one = from.number(name);
        one.map(|one| if one > 1.0 { one / 100.0 } else { one })
    };
    let sure = part("confidence");
    let kind = input["kind"].as_str().unwrap_or_default();
    let ask = match kind {
        "describe" => Ask::Describe(from.values("values")?, Of::All),
        "percentile" => {
            let part = part("part").ok_or("\"part\" is missing")?;
            Ask::Percentile(from.values("values")?, part)
        }
        "mean_interval" => Ask::Sure(from.sample(false)?, sure),
        "share_interval" => Ask::SureOfShare(from.share("hits", "of")?, sure),
        "one_mean" => Ask::Against(from.sample(false)?, from.needs("claimed")?, from.side()?),
        "two_means" => Ask::TwoGroups(from.sample(false)?, from.sample(true)?, from.side()?),
        // The first less the second is what they ask about.
        "paired" => Ask::Changes(
            from.values("values2")?,
            from.values("values")?,
            from.side()?,
        ),
        "several_means" => Ask::Groups(from.groups()?),
        "one_share" => {
            let claimed = part("claimed").ok_or("\"claimed\" is missing")?;
            Ask::ShareAgainst(from.share("hits", "of")?, claimed, from.side()?)
        }
        "two_shares" => {
            let (one, other) = (from.share("hits", "of")?, from.share("hits2", "of2")?);
            Ask::TwoShares(one, other, from.side()?)
        }
        "line" => {
            let (x, y) = (from.values("values")?, from.values("values2")?);
            Ask::Related(x, y, from.number("at"))
        }
        "counts_table" => Ask::Table(from.groups()?),
        "counts_fit" => {
            let shares = from.values("values2")?;
            // Counts are as good as shares here.
            let all: f64 = stats::sum(shares.iter().copied());
            let shares = shares.iter().map(|one| one / all).collect();
            Ask::Fits(from.values("values")?, shares)
        }
        "binomial" => {
            let chance = part("chance").ok_or("\"chance\" is missing")?;
            Ask::Odds(from.times()?, from.whole("of")?, chance)
        }
        "poisson" => Ask::Events(from.times()?, from.needs("rate")?),
        "normal" => {
            let within = match (from.number("above"), from.number("below")) {
                (Some(low), Some(high)) => Within::Between(low, high),
                (Some(low), None) => Within::Above(low),
                (None, Some(high)) => Within::Below(high),
                (None, None) => return Err("\"below\" or \"above\" is missing".into()),
            };
            Ask::Bell {
                within,
                mean: from.number("mean").unwrap_or(0.0),
                spread: from.number("sd").unwrap_or(1.0),
            }
        }
        "normal_value" => Ask::BellAt {
            part: part("part").ok_or("\"part\" is missing")?,
            mean: from.number("mean").unwrap_or(0.0),
            spread: from.number("sd").unwrap_or(1.0),
        },
        "t_curve" => {
            let df = from.needs("df")?;
            return Ok(match (from.number("at"), part("part")) {
                (Some(at), _) => Wanted::TArea { at, df },
                (None, Some(part)) => Wanted::TValue { part, df },
                (None, None) => return Err("\"at\" or \"part\" is missing".into()),
            });
        }
        "chi_square_curve" => {
            return Ok(Wanted::ChiSquare {
                at: from.needs("at")?,
                df: from.needs("df")?,
            })
        }
        "f_curve" => {
            return Ok(Wanted::F {
                at: from.needs("at")?,
                df: from.needs("df")?,
                df2: from.needs("df2")?,
            })
        }
        "sample_size_mean" => Ask::NeededForMean {
            off: from.needs("margin")?,
            spread: from.needs("sd")?,
            sure,
        },
        "sample_size_share" => Ask::NeededForShare {
            off: part("margin").ok_or("\"margin\" is missing")?,
            part: part("part"),
            sure,
        },
        "choose" => Ask::Pick(from.whole("of")?, from.whole("count")?),
        other => return Err(["there is no kind \"", other, "\""].concat()),
    };
    Ok(Wanted::Ask(ask))
}

/// Ten digits that count, and no zeros behind them.
pub fn precise(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return value.to_string();
    }
    let size = value.abs().log10().floor();
    if !(-7.0..15.0).contains(&size) {
        return format!("{value:.9e}");
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let places = (9.0 - size).clamp(0.0, 16.0) as usize;
    let text = format!("{value:.places$}");
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    }
}

/// A name and its figure, one after the other.
#[derive(Default)]
struct Figures(Vec<String>);

impl Figures {
    fn put(&mut self, name: &str, value: f64) -> &mut Self {
        self.0.push([name, " = ", &precise(value)].concat());
        self
    }

    fn all(&mut self, name: &str, values: &[f64]) -> &mut Self {
        let values: Vec<String> = values.iter().map(|one| precise(*one)).collect();
        self.0.push([name, " = ", &values.join(", ")].concat());
        self
    }

    fn curve(&mut self, curve: Curve) -> &mut Self {
        match curve {
            Curve::Normal => {
                self.0.push("curve = normal (z)".into());
                self
            }
            Curve::T(df) => self.put("df", df),
        }
    }

    fn tested(&mut self, name: &str, is: &Tested) -> &mut Self {
        self.put(&["difference", name].concat(), is.difference)
            .put(&["standard error", name].concat(), is.error)
            .put(&["test statistic", name].concat(), is.at)
            .curve(is.curve)
            .put(&["p value", name].concat(), is.chance)
    }

    fn interval(&mut self, name: &str, is: &Interval) -> &mut Self {
        self.put(&["estimate", name].concat(), is.middle)
            .put(&["standard error", name].concat(), is.error)
            .put(&["critical value", name].concat(), is.reach)
            .put(&["margin of error", name].concat(), is.margin)
            .put(&["low", name].concat(), is.low)
            .put(&["high", name].concat(), is.high)
    }

    fn sample(&mut self, name: &str, one: &Sample) -> &mut Self {
        let Ok(is) = one.summed() else { return self };
        self.put(&["n", name].concat(), is.n)
            .put(&["mean", name].concat(), is.mean)
            .put(&["sd", name].concat(), is.spread)
    }
}

const SURE: f64 = 0.95;

/// Every figure on the way, exactly.
pub fn figures(wanted: &Wanted, like: Like) -> Result<String, Cant> {
    let mut out = Figures::default();
    match wanted {
        Wanted::Ask(ask) => of_an_ask(&mut out, ask, like)?,
        Wanted::TArea { at, df } => {
            let below = super::curves::t_below(*at, *df);
            out.put("area below", below)
                .put("area above", 1.0 - below)
                .put("both tails", super::curves::both_tails_of_t(*at, *df));
        }
        Wanted::TValue { part, df } => {
            out.put("t with this part below it", super::curves::t_at(*part, *df));
        }
        Wanted::ChiSquare { at, df } => {
            out.put("area above", super::curves::chi_square_above(*at, *df));
        }
        Wanted::F { at, df, df2 } => {
            out.put("area above", super::curves::f_above(*at, *df, *df2));
        }
    }
    Ok(out.0.join("\n"))
}

fn of_an_ask(out: &mut Figures, ask: &Ask, like: Like) -> Result<(), Cant> {
    match ask {
        Ask::Describe(values, _) => {
            let is = stats::describe(values, like)?;
            out.put("n", is.n).put("sum", is.sum).put("mean", is.mean);
            out.put("sum of squared deviations", is.squares);
            out.put("population variance", is.squares / is.n);
            out.put("population sd", (is.squares / is.n).sqrt());
            if let (Some(variance), Some(spread)) = (is.variance, is.spread) {
                out.put("sample variance", variance)
                    .put("sample sd", spread);
                out.put("standard error of the mean", spread / is.n.sqrt());
            }
            out.put("median", is.median);
            out.put("lowest", is.sorted[0]);
            out.put("highest", is.sorted[is.sorted.len() - 1]);
            for (name, like) in [("spreadsheet", Like::Excel), ("textbook", Like::Book)] {
                let is = stats::describe(values, like)?;
                out.put(&["first quartile, ", name, " way"].concat(), is.quarters.0);
                out.put(&["third quartile, ", name, " way"].concat(), is.quarters.1);
                if let (Some(lean), Some(tails)) = (is.lean, is.tails) {
                    out.put(&["skew, ", name, " way"].concat(), lean);
                    out.put(&["excess kurtosis, ", name, " way"].concat(), tails);
                }
            }
            out.all("outliers beyond 1.5 IQR", &is.far_out);
            out.all("mode", &is.most_often.0);
        }
        Ask::Percentile(values, part) => {
            let mut sorted = values.clone();
            sorted.sort_by(f64::total_cmp);
            for (name, like) in [("spreadsheet", Like::Excel), ("textbook", Like::Book)] {
                let (value, _) = stats::percentile(&sorted, *part, like)?;
                out.put(&["value, ", name, " way"].concat(), value);
            }
        }
        Ask::Sure(one, sure) => {
            out.sample("", one);
            out.interval("", &stats::how_sure(one, sure.unwrap_or(SURE))?);
        }
        Ask::SureOfShare(one, sure) => {
            out.interval("", &stats::how_sure_of_share(*one, sure.unwrap_or(SURE))?);
        }
        Ask::Against(one, claimed, side) => {
            out.sample("", one);
            out.tested("", &stats::against(one, *claimed, *side)?);
            out.interval(" of the 95% interval", &stats::how_sure(one, SURE)?);
        }
        Ask::TwoGroups(one, other, side) => {
            out.sample(" 1", one).sample(" 2", other);
            let welch = stats::two_groups(one, other, *side)?;
            out.tested(", unequal variances (Welch)", &welch);
            if let Ok(pooled) = stats::two_groups_alike(one, other, *side) {
                out.tested(", equal variances (pooled)", &pooled);
            }
            let gap = stats::gap_between(one, other, SURE)?;
            out.interval(" of the 95% interval, Welch", &gap);
        }
        Ask::Changes(before, after, side) => {
            let less = stats::changes(before, after)?;
            out.sample(" of the differences", &less);
            out.tested("", &stats::against(&less, 0.0, *side)?);
            out.interval(" of the 95% interval", &stats::how_sure(&less, SURE)?);
        }
        Ask::Groups(all) => {
            let is = stats::groups(all)?;
            out.put("grand mean", is.mean);
            out.put("sum of squares between", is.between);
            out.put("sum of squares within", is.within);
            out.put("df between", is.df.0).put("df within", is.df.1);
            out.put("mean square between", is.between / is.df.0);
            out.put("mean square within", is.within / is.df.1);
            out.put("F", is.f).put("p value", is.chance);
        }
        Ask::ShareAgainst(one, claimed, side) => {
            out.put("share", one.part()?);
            out.tested("", &stats::share_against(*one, *claimed, *side)?);
        }
        Ask::TwoShares(one, other, side) => {
            out.put("share 1", one.part()?)
                .put("share 2", other.part()?);
            let (is, pooled) = stats::two_shares(*one, *other, *side)?;
            out.put("pooled share", pooled).tested("", &is);
            let gap = stats::gap_between_shares(*one, *other, SURE)?;
            out.interval(" of the 95% interval", &gap);
        }
        Ask::Related(x, y, at) => {
            let is = stats::line(x, y)?;
            out.put("n", is.n)
                .put("mean x", is.mean_x)
                .put("mean y", is.mean_y);
            out.put("Sxx", is.xx).put("Syy", is.yy).put("Sxy", is.xy);
            out.put("sd x", (is.xx / (is.n - 1.0)).sqrt());
            out.put("sd y", (is.yy / (is.n - 1.0)).sqrt());
            out.put("covariance (sample)", is.xy / (is.n - 1.0));
            out.put("slope", is.slope).put("intercept", is.start);
            out.put("r", is.together).put("r squared", is.explained);
            out.put("standard error of the regression", is.off);
            if let Some(slope) = &is.slope_is {
                out.tested(" of the slope", slope);
            }
            if let Some(at) = at {
                out.put("predicted y", is.at(*at));
                if let Ok((mean, one)) = is.foresees(*at, SURE) {
                    out.interval(" of the 95% interval for the mean there", &mean);
                    out.interval(" of the 95% prediction interval", &one);
                }
            }
        }
        Ask::Table(rows) => {
            let is = stats::table(rows)?;
            for (nth, row) in is.expected.iter().enumerate() {
                out.all(&format!("expected counts, row {}", nth + 1), row);
            }
            out.put("chi-square", is.square).put("df", is.df);
            out.put("p value", is.chance);
            if let Some(strength) = is.strength {
                out.put("Cramer's V", strength);
            }
        }
        Ask::Fits(seen, shares) => {
            let is = stats::fits(seen, shares)?;
            for row in &is.expected {
                out.all("expected counts", row);
            }
            out.put("chi-square", is.square).put("df", is.df);
            out.put("p value", is.chance);
        }
        Ask::Odds(times, of, chance) => {
            if !(0.0..=1.0).contains(chance) {
                return Err(Cant::OutOfRange);
            }
            #[allow(clippy::cast_precision_loss)]
            let n = *of as f64;
            let up_to = |k: u64| super::curves::binomial_up_to(*of, *chance, k);
            let is = match times {
                Times::Exactly(k) => super::curves::binomial(*of, *chance, *k),
                Times::AtMost(k) => up_to(*k),
                Times::AtLeast(0) => 1.0,
                Times::AtLeast(k) => 1.0 - up_to(k - 1),
            };
            out.put("probability", is)
                .put("expected number", n * chance);
            out.put("sd", (n * chance * (1.0 - chance)).sqrt());
        }
        Ask::Events(times, rate) => {
            if *rate < 0.0 {
                return Err(Cant::OutOfRange);
            }
            let up_to = |k: u64| super::curves::poisson_up_to(*rate, k);
            let is = match times {
                Times::Exactly(k) => super::curves::poisson(*rate, *k),
                Times::AtMost(k) => up_to(*k),
                Times::AtLeast(0) => 1.0,
                Times::AtLeast(k) => 1.0 - up_to(k - 1),
            };
            out.put("probability", is);
        }
        Ask::Bell {
            within,
            mean,
            spread,
        } => {
            if *spread <= 0.0 {
                return Err(Cant::NoSpread);
            }
            let z = |x: f64| (x - mean) / spread;
            let below = super::curves::normal_below;
            match within {
                Within::Below(x) => out.put("z", z(*x)).put("probability", below(z(*x))),
                Within::Above(x) => out.put("z", z(*x)).put("probability", below(-z(*x))),
                Within::Between(low, high) => {
                    let (low, high) = (z(*low), z(*high));
                    out.put("z low", low).put("z high", high);
                    out.put("probability", below(high) - below(low))
                }
            };
        }
        Ask::BellAt { part, mean, spread } => {
            if !(0.0..1.0).contains(part) || *part == 0.0 {
                return Err(Cant::OutOfRange);
            }
            let z = super::curves::normal_at(*part);
            out.put("z", z).put("value", mean + z * spread);
        }
        Ask::NeededForMean { off, spread, sure } => {
            let needed = stats::needed_for_mean(*off, *spread, sure.unwrap_or(SURE))?;
            out.put("needed, before rounding up", needed);
            out.put("needed", needed.ceil());
        }
        Ask::NeededForShare { off, part, sure } => {
            let part = part.unwrap_or(0.5);
            let needed = stats::needed_for_share(*off, part, sure.unwrap_or(SURE))?;
            out.put("needed, before rounding up", needed);
            out.put("needed", needed.ceil());
        }
        Ask::Pick(of, pick) => {
            let ways = super::curves::ways_to_pick(*of, *pick);
            out.put("combinations (order doesn't count)", ways);
            #[allow(clippy::cast_precision_loss)]
            let in_order: f64 = (0..*pick.min(&1000))
                .map(|k| (*of as f64 - k as f64).max(0.0))
                .product();
            out.put("permutations (order counts)", in_order);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worked(input: Value) -> String {
        figures(&read(&input).unwrap(), Like::Excel).unwrap()
    }

    #[test]
    fn figures_come_out_whole() {
        let all = worked(json!({ "kind": "describe", "values": [2, 4, 4, 9] }));
        for line in ["mean = 4.75", "sample sd = 2.986078811", "mode = 4"] {
            assert!(all.lines().any(|one| one == line), "{line} in {all}");
        }
        let all = worked(json!({
            "kind": "two_means", "n": 12, "mean": 30.5, "sd": 4, "n2": 15, "mean2": 27, "sd2": 5
        }));
        assert!(all.contains("(Welch)") && all.contains("(pooled)"), "{all}");
        let all = worked(json!({ "kind": "t_curve", "part": 0.975, "df": 10 }));
        assert!(all.contains("2.228138"), "{all}");
        let all = worked(json!({ "kind": "normal", "above": 1.5 }));
        assert!(all.contains("probability = 0.06680720"), "{all}");
        let all = worked(json!({ "kind": "choose", "of": 5, "count": 2 }));
        assert!(all.contains("= 10") && all.contains("= 20"), "{all}");
    }

    #[test]
    fn what_is_missing_is_named() {
        let missing = read(&json!({ "kind": "mean_interval", "n": 5, "mean": 3 }));
        assert_eq!(missing.unwrap_err(), "\"sd\" is missing");
        assert!(read(&json!({ "kind": "magic" })).is_err());
        assert!(read(&json!("nonsense")).is_err());
        let side = |side: &str| {
            let one =
                json!({ "kind": "one_mean", "values": [1, 2, 4], "claimed": 1, "side": side });
            read(&one)
        };
        assert!(side("more").is_ok() && side("greater").is_err());
        let few = read(&json!({ "kind": "line", "values": [1], "values2": [2] })).unwrap();
        assert!(figures(&few, Like::Excel).is_err());
    }

    #[test]
    fn every_kind_that_is_named_is_there() {
        for (kind, _) in KINDS {
            let read = read(&json!({ "kind": kind }));
            let unknown = read.is_err_and(|why| why.contains("no kind"));
            assert!(!unknown, "{kind}");
        }
    }

    #[test]
    fn ten_digits_and_no_more() {
        for (value, text) in [
            (0.1 + 0.2, "0.3"),
            (1_234.5, "1234.5"),
            (2.0 / 3.0, "0.6666666667"),
            (1e-9, "1.000000000e-9"),
            (0.0, "0"),
            (120.0, "120"),
        ] {
            assert_eq!(precise(value), text);
        }
    }
}
