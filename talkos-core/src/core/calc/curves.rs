// ============================================================================
// File: talkos-core/src/core/calc/curves.rs
// Module: Curves (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The curves that statistics rests on: how much lies below a value, and which
// value has so much below it.
//
//   - All of them come from two functions, the incomplete gamma and the
//     incomplete beta, worked out until nothing changes any more. There is no
//     table and no shortcut formula, so the far ends are right too.
//   - Small numbers: a tiny chance is worked out by itself and not as 1
//     minus a big one, because there its digits would be lost.
//   - Used by stats.rs for tests and intervals, and by steps.rs and typed.rs
//     for chances.
// ============================================================================

/// Small enough to leave out.
const ENOUGH: f64 = 1e-16;
/// Stands in for a zero that would be divided by.
const TINY: f64 = 1e-300;
/// Far more steps than any of them takes.
const MOST: usize = 100_000;

// ============================================================================
// Internal Helpers: Gamma and Beta
// ============================================================================

/// Returns the logarithm of the gamma function at `x`, by the method of
/// Lanczos. The logarithm, because gamma itself soon gets too big for a number.
fn ln_gamma(x: f64) -> f64 {
    const G: f64 = 7.0;
    const PARTS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    // The sum is only good for larger values. A smaller one is found from the
    // value on the other side of a half.
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let sum = PARTS[1..]
        .iter()
        .zip(1..)
        .fold(PARTS[0], |sum, (part, i)| sum + part / (x + f64::from(i)));
    let t = x + G + 0.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + sum.ln()
}

/// Returns how much of the gamma curve with shape `a` lies below and above
/// `x`. Both, because the small one of the two is lost when it is taken from 1.
fn gamma_parts(a: f64, x: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    if x.is_infinite() {
        return (1.0, 0.0);
    }
    let front = (a * x.ln() - x - ln_gamma(a)).exp();
    // Two ways to the same result. For a small `x` a sum of ever smaller terms
    // is quick, for a large one a continued fraction. Each gives the side that
    // is small there.
    if x < a + 1.0 {
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..MOST {
            n += 1.0;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * ENOUGH {
                break;
            }
        }
        let below = front * sum;
        return (below, 1.0 - below);
    }
    // The continued fraction, from the top down (the method of Lentz). `c` and
    // `d` hold the last two steps as quotients, and `h` is the result so far.
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    let mut i = 0.0;
    for _ in 0..MOST {
        i += 1.0;
        let an = -i * (i - a);
        b += 2.0;
        d = 1.0 / not_zero(an * d + b);
        c = not_zero(b + an / c);
        let change = d * c;
        h *= change;
        if (change - 1.0).abs() < ENOUGH {
            break;
        }
    }
    let above = front * h;
    (1.0 - above, above)
}

/// Returns `x`, or a tiny number in its place when it is too close to zero to
/// divide by.
fn not_zero(x: f64) -> f64 {
    match x.abs() < TINY {
        true => TINY,
        false => x,
    }
}

/// Returns how much of the beta curve with the shapes `a` and `b` lies below
/// `x`. `y` is `1 - x`, given by itself so that a tiny one isn't lost.
fn beta_below(a: f64, b: f64, x: f64, y: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if y <= 0.0 {
        return 1.0;
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * y.ln()).exp();
    // The fraction is quick on one side of the middle only.
    match x < (a + 1.0) / (a + b + 2.0) {
        true => front * beta_fraction(a, b, x) / a,
        false => 1.0 - front * beta_fraction(b, a, y) / b,
    }
}

/// Works out the continued fraction of the beta curve, by the same method as in
/// `gamma_parts`. Each round does two steps, an even and an odd one.
fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    let mut c = 1.0;
    let mut d = 1.0 / not_zero(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    let mut m = 0.0;
    for _ in 0..MOST {
        m += 1.0;
        let two = 2.0 * m;
        let even = m * (b - m) * x / ((a + two - 1.0) * (a + two));
        d = 1.0 / not_zero(1.0 + even * d);
        c = not_zero(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (a + b + m) * x / ((a + two) * (a + two + 1.0));
        d = 1.0 / not_zero(1.0 + odd * d);
        c = not_zero(1.0 + odd / c);
        let change = d * c;
        h *= change;
        if (change - 1.0).abs() < ENOUGH {
            break;
        }
    }
    h
}

// ============================================================================
// Public API: Areas
// ============================================================================

/// Returns the part of the normal curve below `z`, from 0 to 1.
pub fn normal_below(z: f64) -> f64 {
    if z.is_infinite() {
        return if z > 0.0 { 1.0 } else { 0.0 };
    }
    let (inside, outside) = gamma_parts(0.5, z * z / 2.0);
    match z < 0.0 {
        true => outside / 2.0,
        false => 0.5 + inside / 2.0,
    }
}

/// Returns the part of the t curve below `t`. The degrees of freedom `df` need
/// not be whole.
pub fn t_below(t: f64, df: f64) -> f64 {
    let tail = both_tails_of_t(t, df) / 2.0;
    if t < 0.0 {
        tail
    } else {
        1.0 - tail
    }
}

/// Returns the part of the t curve further from the middle than `t`, on both
/// sides together.
pub fn both_tails_of_t(t: f64, df: f64) -> f64 {
    if t.is_infinite() {
        return 0.0;
    }
    let sum = df + t * t;
    beta_below(df / 2.0, 0.5, df / sum, t * t / sum)
}

/// Returns the part of the chi-square curve above `x`, for `df` degrees of
/// freedom.
pub fn chi_square_above(x: f64, df: f64) -> f64 {
    gamma_parts(df / 2.0, x / 2.0).1
}

/// Returns the part of the F curve above `f`. `df1` belongs to what stands
/// above the line in F, `df2` to what stands below it.
pub fn f_above(f: f64, df1: f64, df2: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    let sum = df1 * f + df2;
    beta_below(df2 / 2.0, df1 / 2.0, df2 / sum, df1 * f / sum)
}

// ============================================================================
// Internal Helpers: From an Area Back to a Value
// ============================================================================

/// Returns the value that has this part of a curve below it. `below` is the
/// curve.
///
/// First two ends are found that have the value between them. Then the gap is
/// halved until there is nothing left between the two.
fn value_at(below: impl Fn(f64) -> f64, part: f64) -> f64 {
    if part <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if part >= 1.0 {
        return f64::INFINITY;
    }
    let (mut low, mut high) = (-1.0, 1.0);
    while below(low) > part {
        low *= 2.0;
    }
    while below(high) < part {
        high *= 2.0;
    }
    for _ in 0..200 {
        let middle = f64::midpoint(low, high);
        if middle <= low || middle >= high {
            break;
        }
        match below(middle) < part {
            true => low = middle,
            false => high = middle,
        }
    }
    f64::midpoint(low, high)
}

// ============================================================================
// Public API: Values and Counts
// ============================================================================

/// Returns the value on the normal curve that has this part below it.
pub fn normal_at(part: f64) -> f64 {
    // Near 1 the steps between two numbers are coarse, near 0 they are fine.
    match part > 0.5 {
        true => -value_at(normal_below, 1.0 - part),
        false => value_at(normal_below, part),
    }
}

/// Returns the value on the t curve that has this part below it. It is worked
/// out from the small end, like `normal_at`.
pub fn t_at(part: f64, df: f64) -> f64 {
    let below = |t: f64| t_below(t, df);
    match part > 0.5 {
        true => -value_at(below, 1.0 - part),
        false => value_at(below, part),
    }
}

/// Returns how many ways there are to pick `k` of `n`, when the order doesn't
/// count. Exact as long as the steps fit into 128 bits.
pub fn ways_to_pick(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    // Picking `k` is the same as leaving out the others, so the smaller of the
    // two is enough to work with.
    let k = k.min(n - k);
    let exact = (1..=k).try_fold(1_u128, |all, i| {
        all.checked_mul(u128::from(n - k + i))
            .map(|all| all / u128::from(i))
    });
    match exact {
        #[allow(clippy::cast_precision_loss)]
        Some(ways) => ways as f64,
        None => ln_ways(n, k).exp(),
    }
}

/// Returns the logarithm of `ways_to_pick`, for numbers that are too big for
/// whole steps.
#[allow(clippy::cast_precision_loss)]
fn ln_ways(n: u64, k: u64) -> f64 {
    let of = |x: u64| ln_gamma(x as f64 + 1.0);
    of(n) - of(k) - of(n - k)
}

/// Returns the chance for exactly `k` hits in `n` tries, each with chance `p`.
#[allow(clippy::cast_precision_loss)]
pub fn binomial(n: u64, p: f64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    if p <= 0.0 || p >= 1.0 {
        let always = if p <= 0.0 { 0 } else { n };
        return if k == always { 1.0 } else { 0.0 };
    }
    let (k_, rest) = (k as f64, (n - k) as f64);
    if n <= 60 {
        let powers = p.powf(k_) * (1.0 - p).powf(rest);
        return ways_to_pick(n, k) * powers;
    }
    // Logarithms are added here in place of a product: the ways are huge and
    // the powers tiny, and each alone would fall out of what a number can hold.
    (ln_ways(n, k) + k_ * p.ln() + rest * (-p).ln_1p()).exp()
}

/// Returns the chance for `k` hits or fewer in `n` tries. The sum over all of
/// them is the same as one area under the beta curve.
#[allow(clippy::cast_precision_loss)]
pub fn binomial_up_to(n: u64, p: f64, k: u64) -> f64 {
    if k >= n {
        return 1.0;
    }
    beta_below((n - k) as f64, k as f64 + 1.0, 1.0 - p, p)
}

/// Returns the chance for exactly `k` of something that happens `rate` times on
/// average.
#[allow(clippy::cast_precision_loss)]
pub fn poisson(rate: f64, k: u64) -> f64 {
    if rate <= 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    (k as f64 * rate.ln() - rate - ln_gamma(k as f64 + 1.0)).exp()
}

/// Returns the chance for `k` or fewer of something that happens `rate` times
/// on average.
#[allow(clippy::cast_precision_loss)]
pub fn poisson_up_to(rate: f64, k: u64) -> f64 {
    gamma_parts(k as f64 + 1.0, rate).1
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// As in R 4 and in Excel, to all the digits that they show.
    ///
    /// The values are held to nine digits.
    #[test]
    fn as_known_from_elsewhere() {
        let close = |is: f64, known: f64| {
            let off = (is - known).abs() / known.abs().max(1e-300);
            assert!(off < 1e-9, "{is} is not {known}");
        };
        close(normal_below(1.96), 0.975_002_104_851_779_5);
        close(normal_below(-3.0), 0.001_349_898_031_630_094_6);
        close(normal_below(-8.0), 6.220_960_574_271_785e-16);
        close(normal_at(0.975), 1.959_963_984_540_054);
        close(normal_at(0.9999), 3.719_016_485_455_709);
        close(normal_at(1e-9), -5.997_807_015_007_681);
        close(t_below(2.0, 10.0), 0.963_305_982_614_639_8);
        close(t_at(0.975, 10.0), 2.228_138_851_964_939_4);
        close(t_at(0.975, 1.0), 12.706_204_736_432_095);
        close(t_at(0.999, 1.0), 318.308_838_985_550_2);
        close(t_at(0.9995, 2.0), 31.599_054_576_443_62);
        close(chi_square_above(3.841_458_820_694_124, 1.0), 0.05);
        close(chi_square_above(18.307_038_053_275_146, 10.0), 0.05);
        close(f_above(4.964_602_743_730_711, 1.0, 10.0), 0.05);
        close(binomial(10, 0.5, 5), 0.246_093_75);
        close(binomial_up_to(10, 0.5, 5), 0.623_046_875);
        close(binomial(200, 0.3, 60), 0.06146171679476929);
        close(poisson(3.0, 2), 0.224_041_807_655_388_1);
        close(poisson_up_to(3.0, 2), 0.423_190_081_126_843_7);
    }

    /// What is above and what is below make a whole, and going there and back
    /// ends where it began.
    #[test]
    fn there_and_back() {
        for df in [1.0, 2.0, 3.7, 12.0, 80.0, 5_000.0] {
            for part in [1e-6, 0.01, 0.3, 0.5, 0.8, 0.999, 0.999_999] {
                let back = t_below(t_at(part, df), df);
                assert!((back - part).abs() < 1e-12, "{df} {part} {back}");
            }
        }
        for n in [5_u64, 40, 300] {
            let all: f64 = (0..=n).map(|k| binomial(n, 0.37, k)).sum();
            assert!((all - 1.0).abs() < 1e-10, "{all}");
            let some: f64 = (0..=n / 3).map(|k| binomial(n, 0.37, k)).sum();
            assert!((some - binomial_up_to(n, 0.37, n / 3)).abs() < 1e-10);
        }
    }

    /// Picks come out as whole numbers, also when there are very many.
    #[test]
    fn picks_are_counted_exactly() {
        assert_eq!(ways_to_pick(5, 2), 10.0);
        assert_eq!(ways_to_pick(52, 5), 2_598_960.0);
        assert_eq!(ways_to_pick(3, 4), 0.0);
        assert_eq!(ways_to_pick(60, 30), 118_264_581_564_861_424.0);
    }
}

// END OF FILE
