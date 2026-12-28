//! The numbers in a table that somebody saved: a CSV file, or a sheet written
//! out with tabs. A column has the name above it, and that name can stand for
//! all of its numbers.

/// Enough for ten years of days, and quick to work with.
const MOST_ROWS: usize = 200_000;
/// More kinds than this are no groups to hold against each other.
const MOST_GROUPS: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    /// One for each row, `None` where there is nothing or no number.
    pub numbers: Vec<Option<f64>>,
    /// As it stands there, for what is no number.
    words: Vec<String>,
}

impl Column {
    pub fn values(&self) -> Vec<f64> {
        self.numbers.iter().flatten().copied().collect()
    }

    /// Whether what stands in it are numbers.
    pub fn is_numbers(&self) -> bool {
        let there = self.words.iter().filter(|w| !w.is_empty()).count();
        there > 0 && self.values().len() * 5 >= there * 4
    }

    /// The different words in it, when they are few.
    fn kinds(&self) -> Option<Vec<&str>> {
        let mut kinds: Vec<&str> = Vec::new();
        for word in self.words.iter().filter(|w| !w.is_empty()) {
            if !kinds.contains(&word.as_str()) {
                kinds.push(word);
            }
            if kinds.len() > MOST_GROUPS {
                return None;
            }
        }
        (kinds.len() > 1).then_some(kinds)
    }

    /// Whether it sorts the rows into a few groups.
    pub fn is_groups(&self) -> bool {
        !self.is_numbers() && self.kinds().is_some()
    }
}

/// "1,200.50", "$12", "45%", "(3.20)" for less than nothing. With `;` between
/// the columns a comma is what a point is elsewhere.
fn number(cell: &str, comma_is_point: bool) -> Option<f64> {
    let cell = cell.trim();
    let (cell, less) = match cell.strip_prefix('(').and_then(|c| c.strip_suffix(')')) {
        Some(inside) => (inside, true),
        None => (cell, false),
    };
    let bare: String = cell
        .chars()
        .filter(|c| !c.is_whitespace() && !"$€£%\u{a0}".contains(*c))
        .collect();
    let bare = match comma_is_point {
        true => bare.replace('.', "").replace(',', "."),
        false => {
            // Commas only every three digits, or it's no number.
            let whole = bare.split('.').next().unwrap_or_default();
            let mut parts = whole.trim_start_matches('-').split(',');
            let first = parts.next().unwrap_or_default().len();
            if whole.contains(',') && (first > 3 || !parts.all(|part| part.len() == 3)) {
                return None;
            }
            bare.replace(',', "")
        }
    };
    if !bare.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let value: f64 = bare.parse().ok()?;
    value
        .is_finite()
        .then_some(if less { -value } else { value })
}

/// One line, with what stands in quotes kept whole.
fn cells(line: &str, between: char) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let last = all.last_mut().expect("starts with one");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                last.push('"');
            }
            '"' => quoted = !quoted,
            c if c == between && !quoted => all.push(String::new()),
            c => last.push(c),
        }
    }
    all.into_iter()
        .map(|cell| cell.trim().to_string())
        .collect()
}

/// What stands between the columns: whatever there is the same number of on
/// the first lines.
fn between(lines: &[&str]) -> char {
    let first: Vec<&&str> = lines.iter().take(10).collect();
    ['\t', ';', ',', '|']
        .into_iter()
        .find(|c| {
            let counts: Vec<usize> = first.iter().map(|l| cells(l, *c).len()).collect();
            counts[0] > 1
                && counts.iter().filter(|n| **n == counts[0]).count() * 5 >= counts.len() * 4
        })
        .unwrap_or('\n')
}

/// Every column of the table, with a name of its own.
pub fn read(text: &str) -> Vec<Column> {
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(MOST_ROWS)
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let between = between(&lines);
    let comma_is_point = between == ';';
    let rows: Vec<Vec<String>> = lines.iter().map(|line| cells(line, between)).collect();
    let is_number = |cell: &String| number(cell, comma_is_point).is_some();
    // Names stand above numbers, and are none.
    let named =
        !rows[0].iter().any(is_number) && rows.iter().skip(1).any(|row| row.iter().any(is_number));
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    let below = &rows[usize::from(named)..];
    (0..wide)
        .map(|at| {
            let words: Vec<String> = below
                .iter()
                .map(|row| row.get(at).cloned().unwrap_or_default())
                .collect();
            let name = match named {
                true => rows[0].get(at).cloned().unwrap_or_default(),
                false => String::new(),
            };
            Column {
                name: match name.is_empty() {
                    true => format!("column {}", at + 1),
                    false => name,
                },
                numbers: words.iter().map(|w| number(w, comma_is_point)).collect(),
                words,
            }
        })
        .collect()
}

/// "average price" with the prices in the place of the name. Two columns after
/// each other keep only the rows that have both, and "price by shop" becomes
/// one row of prices for each shop. `None` when no column is named.
pub fn filled_in(call: &str, columns: &[Column]) -> Option<String> {
    let mut by_length: Vec<&Column> = columns.iter().collect();
    by_length.sort_by_key(|column| std::cmp::Reverse(column.name.len()));
    let low = call.to_lowercase();
    // Where each name stands, the longest first, and none inside another.
    let mut found: Vec<(usize, usize, &Column)> = Vec::new();
    for column in by_length {
        let name = column.name.to_lowercase();
        let mut from = 0;
        while let Some(at) = low[from..].find(&name).map(|at| at + from) {
            let end = at + name.len();
            from = end;
            let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
            let whole = edge(low[..at].chars().next_back()) && edge(low[end..].chars().next());
            let taken = found.iter().any(|(a, b, _)| at < *b && *a < end);
            if whole && !taken {
                found.push((at, end, column));
            }
        }
    }
    found.sort_by_key(|(at, ..)| *at);
    // What it was asked to do comes first, even when a column is called so.
    found.retain(|(at, ..)| *at > 0);
    let written = |all: &[f64]| -> String {
        let all: Vec<String> = all.iter().map(f64::to_string).collect();
        all.join(" ")
    };
    let head = |end: usize| call[..end].trim_end().to_string();
    match found.as_slice() {
        [] => None,
        [(at, _, numbers), (_, end, groups)] if numbers.is_numbers() && groups.is_groups() => {
            let rows: Vec<String> = groups
                .kinds()?
                .into_iter()
                .map(|kind| {
                    let of = numbers.numbers.iter().zip(&groups.words);
                    let all: Vec<f64> = of
                        .filter(|(_, word)| *word == kind)
                        .filter_map(|(number, _)| *number)
                        .collect();
                    written(&all)
                })
                .filter(|row| !row.is_empty())
                .collect();
            Some([&head(*at), &rows.join(" | "), &call[*end..]].join(" "))
        }
        [(at, _, one), (_, end, other)] if one.is_numbers() && other.is_numbers() => {
            let both: Vec<(f64, f64)> = one
                .numbers
                .iter()
                .zip(&other.numbers)
                .filter_map(|(a, b)| Some(((*a)?, (*b)?)))
                .collect();
            let (one, other): (Vec<f64>, Vec<f64>) = both.into_iter().unzip();
            let rows = [written(&one), written(&other)].join(" | ");
            Some([&head(*at), &rows, &call[*end..]].join(" "))
        }
        [(at, end, column), ..] if column.is_numbers() => {
            let all = written(&column.values());
            Some([&head(*at), &all, &call[*end..]].join(" "))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COSTS: &str = "Item,Shop,Price,\"Qty, total\"\n\
                         pens,Kay,\"$1,200.50\",3\n\
                         \"paper, white\",Lou,12,4\n\
                         ink,Kay,(3.5),\n";

    #[test]
    fn a_table_has_columns_with_names() {
        let all = read(COSTS);
        let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Item", "Shop", "Price", "Qty, total"]);
        assert_eq!(all[2].values(), [1200.5, 12.0, -3.5]);
        assert_eq!(all[3].values(), [3.0, 4.0]);
        assert!(!all[0].is_numbers() && all[1].is_groups());
        // Written where a comma is a point.
        let all = read("Wert;Zahl\n1.200,5;3\n12,25;4\n");
        assert_eq!(all[0].values(), [1200.5, 12.25]);
        // One number a line, and nothing above them.
        let all = read("4\n8\n15\n");
        assert_eq!((all.len(), all[0].name.as_str()), (1, "column 1"));
        assert_eq!(all[0].values(), [4.0, 8.0, 15.0]);
    }

    #[test]
    fn a_name_stands_for_its_numbers() {
        let all = read(COSTS);
        let is = |call: &str| filled_in(call, &all).map(|c| c.trim().to_string());
        assert_eq!(
            is("average price").as_deref(),
            Some("average 1200.5 12 -3.5")
        );
        assert_eq!(
            is("related price | qty, total").as_deref(),
            Some("related 1200.5 12 | 3 4")
        );
        assert_eq!(
            is("differ price by shop").as_deref(),
            Some("differ 1200.5 -3.5 | 12")
        );
        assert_eq!(is("average 1 2 3"), None);
        assert_eq!(
            is("percentile price 90%").as_deref(),
            Some("percentile 1200.5 12 -3.5  90%")
        );
    }
}
