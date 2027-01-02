// ============================================================================
// File: talkos-core/src/core/calc/columns.rs
// Module: Table Columns (calculator)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads the numbers in a table that somebody saved: a CSV file, or a sheet
// written out with tabs.
//
//   - A column has the name above it, and that name can stand for all of its
//     numbers.
//   - Nobody has to say how the file is made. What stands between the columns
//     and whether there is a line of names is found out from the text.
//   - Limit: a cell has to be on one line, and only the first MOST_ROWS lines
//     are read.
//   - Status: nothing calls this at the moment.
// ============================================================================

/// Enough for ten years of days, and quick to work with.
const MOST_ROWS: usize = 200_000;
/// One column of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    /// One for each row, `None` where there is nothing or no number.
    pub numbers: Vec<Option<f64>>,
    /// As it stands there, for what is no number.
    words: Vec<String>,
}

impl Column {
    /// Returns the numbers of the column without the empty places.
    pub fn values(&self) -> Vec<f64> {
        self.numbers.iter().flatten().copied().collect()
    }
}

/// Reads one cell as a number. None if it isn't one.
///
/// It takes "1,200.50", "$12", "45%" (as 45), and "(3.20)" for less than
/// nothing. With `comma_is_point` a comma is what a point is elsewhere, and
/// points only group the digits.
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

/// Cuts one line at every `between` and returns the cells, with what stands
/// in quotes kept whole. Two quotes inside quotes stand for one.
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

/// Finds what stands between the columns: the first sign that cuts nearly all
/// of the first ten lines into the same number of cells.
///
/// Without one it is a line break. That never stands in a line, so the table
/// has a single column.
fn between(lines: &[&str]) -> char {
    let first: Vec<&&str> = lines.iter().take(10).collect();
    ['\t', ';', ',', '|']
        .into_iter()
        .find(|c| {
            let counts: Vec<usize> = first.iter().map(|l| cells(l, *c).len()).collect();
            counts[0] > 1
                // The same as "at least 80%", in whole numbers.
                && counts.iter().filter(|n| **n == counts[0]).count() * 5 >= counts.len() * 4
        })
        .unwrap_or('\n')
}

/// Reads a table and returns its columns. One without a name is called
/// "column 1", "column 2" and so on. An empty text gives an empty list.
pub fn read(text: &str) -> Vec<Column> {
    let lines: Vec<&str> = text
        // Some programs put this invisible mark at the start of a file.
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

// END OF FILE
