// ============================================================================
// File: talkos-core/src/core/numbers.rs
// Module: Number Format
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Writes and reads numbers the way this user writes them: 13,000 here is
// 13.000 somewhere else.
//
//   - It goes by the region that is set on this computer. The program `locale`
//     is asked for it once.
//   - Used by: the calculator, to read what was typed and to show the result.
// ============================================================================

use std::sync::OnceLock;

/// The two marks that numbers are written with here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marks {
    /// Between the thousands.
    pub thousands: String,
    pub decimal: char,
}

impl Marks {
    /// What `locale thousands_sep decimal_point` says, a line each. Without a
    /// region there is no mark for thousands, and then it's as in English.
    fn read(said: &str) -> Self {
        let mut lines = said.lines();
        let thousands = lines.next().unwrap_or("").to_string();
        let decimal = lines.next().and_then(|line| line.chars().next());
        match (thousands.is_empty(), decimal) {
            (false, Some(decimal)) => Self { thousands, decimal },
            (true, Some(',')) => Self {
                thousands: ".".into(),
                decimal: ',',
            },
            _ => Self {
                thousands: ",".into(),
                decimal: '.',
            },
        }
    }

    /// Returns the marks of this computer. The first call asks `locale`, and
    /// the answer is kept. Without that program it is as in English.
    pub fn here() -> &'static Self {
        static HERE: OnceLock<Marks> = OnceLock::new();
        HERE.get_or_init(|| {
            let out = std::process::Command::new("locale")
                .args(["thousands_sep", "decimal_point"])
                .output();
            Self::read(&out.map_or(String::new(), |out| {
                String::from_utf8_lossy(&out.stdout).into_owned()
            }))
        })
    }

    /// Up to six places behind the point, and none that say nothing.
    ///
    /// `value` is written with the marks for thousands and decimals: 1234.5 is
    /// "1,234.5".
    pub fn write(&self, value: f64) -> String {
        // `abs` takes the minus sign off, so that only digits are grouped
        // below. It comes back at the end.
        let plain = format!("{}", ((value * 1e6).round() / 1e6).abs());
        let (whole, places) = plain.split_once('.').unwrap_or((&plain, ""));
        let mut out = String::new();
        for (at, digit) in whole.chars().enumerate() {
            if at > 0 && (whole.len() - at) % 3 == 0 {
                out.push_str(&self.thousands);
            }
            out.push(digit);
        }
        if !places.is_empty() {
            out.push(self.decimal);
            out.push_str(places);
        }
        // Nothing is less than nothing, but not less than zero after rounding.
        match value < 0.0 && out != "0" {
            true => format!("-{out}"),
            false => out,
        }
    }

    /// "1000+12000" to be read: "1,000 + 12,000".
    ///
    /// The signs for "times" and "divided by" become the ones that people write
    /// by hand. What is no number and no sign is copied.
    pub fn write_sum(&self, sum: &str) -> String {
        let mut out = String::new();
        let sum = sum.replace("*0.01*", "% of ");
        let mut rest = sum.as_str();
        // Behind a figure or a bracket a sign has two sides.
        let mut after_a_value = false;
        while let Some(first) = rest.chars().next() {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(rest.len());
            if digits > 0 {
                let (figure, after) = rest.split_at(digits);
                match figure.parse() {
                    Ok(value) => out.push_str(&self.write(value)),
                    Err(_) => out.push_str(figure),
                }
                (rest, after_a_value) = (after, true);
                continue;
            }
            rest = &rest[first.len_utf8()..];
            let sign = match first {
                '*' => '×',
                '/' => '÷',
                other => other,
            };
            match first {
                ' ' if rest.starts_with(' ') => continue,
                '%' => {
                    out.push_str("% of ");
                    rest = rest.trim_start_matches(" of").trim_start();
                    after_a_value = false;
                }
                ' ' => continue,
                '+' | '-' | '*' | '/' if after_a_value => {
                    out.extend([' ', sign, ' ']);
                    after_a_value = false;
                }
                _ => {
                    out.push(sign);
                    after_a_value = first == ')';
                }
            }
        }
        out
    }

    /// Turns "13,000" into "13000", as a calculator reads it.
    ///
    /// Returns `None` for anything that is not only a number. A mark for thousands
    /// needs groups of three digits behind it, so "1,2,3" is no number here.
    pub fn plain(&self, text: &str) -> Option<String> {
        let bare = text.trim();
        let digits = bare.strip_prefix('-').unwrap_or(bare);
        let (whole, places) = match digits.split_once(self.decimal) {
            Some((whole, places)) => (whole, Some(places)),
            None => (digits, None),
        };
        let mut groups = whole.split(self.thousands.as_str());
        let first = groups.next()?;
        let all_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let rest: Vec<&str> = groups.collect();
        let fits = all_digits(first)
            && (rest.is_empty() || first.len() <= 3)
            && rest.iter().all(|g| g.len() == 3 && all_digits(g))
            && places.is_none_or(all_digits);
        fits.then(|| {
            let sign = if bare.starts_with('-') { "-" } else { "" };
            let places = places.map_or(String::new(), |p| format!(".{p}"));
            format!("{sign}{first}{}{places}", rest.concat())
        })
    }

    /// The numbers in what someone typed, as a calculator reads them.
    ///
    /// Everything else in the text stays as it is.
    pub fn as_typed(&self, text: &str) -> String {
        let words = text.split(' ');
        words
            .map(|word| self.plain(word).unwrap_or_else(|| word.to_string()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers and sums are written and read right for two regions, and what
    /// only looks like a number is not taken for one.
    #[test]
    fn numbers_look_the_way_they_do_there() {
        let here = Marks::read(",\n.\n");
        let there = Marks::read(".\n,\n");
        let bare = Marks::read("\n.\n");
        assert_eq!(bare, here);
        for (value, one, other) in [
            (13000.0, "13,000", "13.000"),
            (-1234567.5, "-1,234,567.5", "-1.234.567,5"),
            (999.0, "999", "999"),
            (0.25, "0.25", "0,25"),
            (-0.0, "0", "0"),
            (-0.0000001, "0", "0"),
            (1e15, "1,000,000,000,000,000", "1.000.000.000.000.000"),
        ] {
            assert_eq!(here.write(value), one);
            assert_eq!(there.write(value), other);
            // And back again.
            let again: f64 = here.plain(one).unwrap().parse().unwrap();
            assert!((again - value).abs() < 1e-3, "{value}");
        }
        assert_eq!(there.as_typed("1.500,5 plus 2"), "1500.5 plus 2");
        assert_eq!(here.as_typed("1,500 plus 2.5"), "1500 plus 2.5");
        for (sum, one) in [
            ("1000+12000", "1,000 + 12,000"),
            ("(18/100)*240", "(18 ÷ 100) × 240"),
            ("-5 - -2.5", "-5 - -2.5"),
            ("2^10", "2^10"),
            ("15*0.01* 80", "15% of 80"),
        ] {
            assert_eq!(here.write_sum(sum), one);
        }
        // No number: a date, a version, a list, words.
        for text in ["12,5", "2026-12-24", "1,2,3", "", "about 3", "1.2.3"] {
            assert_eq!(here.plain(text), None, "{text}");
        }
    }
}

// END OF FILE
