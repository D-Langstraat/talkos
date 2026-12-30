// ============================================================================
// File: talkos-core/src/core/calc/fraction.rs
// Module: Fractions (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works out a sum of fractions as a fraction: 1/2 + 1/5 is 7/10, and 0.7 alone
// is no help to whoever does their homework.
//
//   - Exact: it works with whole numbers above and below the line and never
//     with decimals.
//   - Limit: only + - * / and brackets. A sum with anything else in it, or
//     with numbers that get too long, has no answer here.
// ============================================================================

/// Returns the exact fraction that a sum of whole numbers comes to, as "7/10".
///
/// None when it is a whole number, no sum of fractions, or too long to be of
/// use.
pub fn of(sum: &str) -> Option<String> {
    const LONGEST: i128 = 1_000;
    let parts = sum.matches('/').count();
    let joined = sum.contains(['+', '-', '*']) || parts > 1;
    if parts == 0 || !joined || sum.contains('.') {
        return None;
    }
    let letters: Vec<char> = sum.chars().filter(|c| !c.is_whitespace()).collect();
    let mut read = Read { letters, at: 0 };
    let (up, down) = read.sum()?;
    if read.at < read.letters.len() || down == 1 || down > LONGEST || up.abs() > LONGEST * 100 {
        return None;
    }
    Some([up.to_string(), "/".into(), down.to_string()].concat())
}

/// A fraction: what stands above the line and what stands below it.
type Part = (i128, i128);

/// Shortens a fraction as far as it goes, and puts a minus above the line. None
/// if there is a zero below it.
fn least((up, down): Part) -> Option<Part> {
    let (mut a, mut b) = (up.abs(), down.abs());
    // The method of Euclid: at the end `a` is the largest number that divides
    // both.
    while b > 0 {
        (a, b) = (b, a % b);
    }
    let sign = if down < 0 { -1 } else { 1 };
    (down != 0).then(|| (sign * up / a.max(1), sign * down / a.max(1)))
}

/// Reads the sum from left to right. `at` is the next sign to read.
struct Read {
    letters: Vec<char>,
    at: usize,
}

impl Read {
    /// Returns the next sign and moves on, if it is one of these. Otherwise
    /// None, and nothing moves.
    fn take(&mut self, any: &[char]) -> Option<char> {
        let next = *self.letters.get(self.at)?;
        any.contains(&next).then(|| {
            self.at += 1;
            next
        })
    }

    /// Reads parts with + and - between them and returns what they come to. It
    /// asks `product` for each part, so * and / go first. None if the numbers
    /// get too big.
    fn sum(&mut self) -> Option<Part> {
        let mut all = self.product()?;
        while let Some(sign) = self.take(&['+', '-']) {
            let (up, down) = self.product()?;
            let up = if sign == '-' { -up } else { up };
            let top = all
                .0
                .checked_mul(down)?
                .checked_add(up.checked_mul(all.1)?)?;
            all = least((top, all.1.checked_mul(down)?))?;
        }
        Some(all)
    }

    /// Reads parts with * and / between them and returns what they come to.
    /// Dividing is multiplying by the fraction turned over.
    fn product(&mut self) -> Option<Part> {
        let mut all = self.one()?;
        while let Some(sign) = self.take(&['*', '/']) {
            let (up, down) = self.one()?;
            let (up, down) = if sign == '/' { (down, up) } else { (up, down) };
            all = least((all.0.checked_mul(up)?, all.1.checked_mul(down)?))?;
        }
        Some(all)
    }

    /// Reads one number, or a sum in brackets, with or without a minus before
    /// it. A whole number is itself over 1.
    fn one(&mut self) -> Option<Part> {
        if self.take(&['-']).is_some() {
            return self.one().map(|(up, down)| (-up, down));
        }
        if self.take(&['(']).is_some() {
            let inside = self.sum()?;
            return self.take(&[')']).map(|_| inside);
        }
        let from = self.at;
        while self.letters.get(self.at).is_some_and(char::is_ascii_digit) {
            self.at += 1;
        }
        let digits: String = self.letters[from..self.at].iter().collect();
        digits.parse().ok().map(|whole| (whole, 1))
    }
}

#[cfg(test)]
mod tests {
    use super::of;

    /// Sums of fractions come out exactly, and what is none gives no answer.
    #[test]
    fn a_sum_of_fractions_comes_to_one() {
        for (sum, is) in [
            ("1/3+1/6", Some("1/2")),
            ("3/4 - 1/8", Some("5/8")),
            ("(1/2+1/3)*3/5", Some("1/2")),
            ("2/3*-1", Some("-2/3")),
            ("1/2/2", Some("1/4")),
            // One division is a division, and nobody asked for a fraction.
            ("10/4", None),
            ("1/2+1/2", None),
            ("1.5/3+1", None),
            ("1/0+1", None),
            ("7*0.01*80", None),
            ("sqrt(2)/3+1", None),
        ] {
            assert_eq!(of(sum).as_deref(), is, "{sum}");
        }
    }
}

// END OF FILE
