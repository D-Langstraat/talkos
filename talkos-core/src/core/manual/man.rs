// ============================================================================
// File: talkos-core/src/core/manual/man.rs
// Module: Manual Pages (man)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns the source of a manual page into plain text.
//
//   - The format: manual pages are written for a printer, in lines that begin
//     with a dot. A line like ".SH NAME" is an order, a macro, and "\fB"
//     inside a line changes the font.
//   - Two ways of writing them are read: the usual one, and the one from BSD.
//   - Limit: only what a reader needs is understood here: titles, options
//     with what they do, and which words belong together. Tables and macros
//     that a page makes for itself are left out.
// ============================================================================

use super::page::one_line;
use super::Part;

/// A manual page as text. The parts are in the order of the page, without the
/// one called "name".
#[derive(Debug, Default, PartialEq)]
pub struct Page {
    /// "ls, dir"
    pub names: String,
    /// "list directory contents"
    pub about: String,
    pub parts: Vec<Part>,
}

// ============================================================================
// Public API
// ============================================================================

/// Reads the source of a manual page.
///
/// Returns `None` when it only points to another page, or has no name.
pub fn read(text: &str) -> Option<Page> {
    let mut page = Page::default();
    let mut now = Part::default();
    // The big title that we are below. A small title gets it in front of its
    // own.
    let mut over = String::new();
    // The next line is the name of an option, and what follows says what it does.
    let mut names_one = false;
    let mut as_it_is = false;
    // The line that ends a block that is skipped, while we are in one.
    let mut skips: Option<String> = None;
    for line in text.lines() {
        if let Some(end) = &skips {
            if line.trim_end() == end {
                skips = None;
            }
            continue;
        }
        // A line that begins with a dot or an apostrophe is an order.
        // Everything else is text.
        let Some(rest) = line.strip_prefix(['.', '\'']).filter(|_| line.len() > 1) else {
            let words = said(line);
            if words.trim().is_empty() {
                continue;
            }
            // `take` returns the flag and sets it back to false in one step, so
            // only the first line after ".TP" becomes the name of an option.
            let gap = as_it_is || std::mem::take(&mut names_one);
            put(&mut now.text, &words, gap);
            if gap && !as_it_is {
                now.text.push_str(": ");
            }
            continue;
        };
        let rest = rest.trim_start();
        let (name, args) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
        let args = args.trim();
        if name.starts_with("\\\"") {
            continue;
        }
        match name {
            "so" => return None,
            "SH" | "Sh" | "SS" | "Ss" => {
                finish(&mut page, &mut now, &over);
                let title = calm(&words_of(args));
                if name.eq_ignore_ascii_case("sh") {
                    over = title.clone();
                }
                now.title = title;
                names_one = false;
            }
            "TP" | "TQ" => {
                now.text.push('\n');
                names_one = true;
            }
            "IP" | "It" => {
                let label = match name {
                    "It" => mdoc(args),
                    _ => first_word(args),
                };
                now.text.push('\n');
                let label = label.trim().to_string();
                if !label.is_empty() && !["-", "\u{2022}", "*", "o"].contains(&label.as_str()) {
                    now.text.push_str(&label);
                    now.text.push_str(": ");
                }
            }
            "P" | "PP" | "LP" | "Pp" | "sp" | "HP" => {
                if !now.text.ends_with('\n') {
                    now.text.push('\n');
                }
            }
            "nf" | "EX" | "Bd" => as_it_is = true,
            "fi" | "EE" | "Ed" => as_it_is = false,
            "de" | "de1" | "ig" | "am" => skips = Some("..".to_string()),
            "TS" => skips = Some(".TE".to_string()),
            "B" | "I" | "BR" | "RB" | "BI" | "IB" | "IR" | "RI" | "SM" | "SB" | "R" => {
                // In "BR" and the like the words change their font and are
                // joined without a space. With one font they stay apart.
                let joins = name.len() == 2 && name != "SM" && name != "SB";
                let words = match joins {
                    true => split(args).concat(),
                    false => words_of(args),
                };
                let gap = as_it_is || std::mem::take(&mut names_one);
                put(&mut now.text, &words, gap);
                if gap && !as_it_is {
                    now.text.push_str(": ");
                }
            }
            // The other way of writing them, from BSD.
            "Nm" if over.eq_ignore_ascii_case("name") => put(&mut now.text, &mdoc(args), false),
            "Nd" => put(&mut now.text, &format!("- {}", said(args)), false),
            "Nm" | "Fl" | "Ar" | "Op" | "Cm" | "Pa" | "Xr" | "Em" | "Sy" | "Dq" | "Ql" | "Li"
            | "Ev" | "Va" | "Dv" | "Oc" | "Oo" | "No" | "Pq" | "Sq" | "Ic" => {
                let line = match name {
                    "Fl" => format!("-{}", mdoc(args)),
                    _ => mdoc(args),
                };
                put(&mut now.text, &line, false);
            }
            _ => {}
        }
    }
    finish(&mut page, &mut now, &over);
    (!page.names.is_empty()).then_some(page)
}

// ============================================================================
// Internal Helpers: Building the Page
// ============================================================================

/// Closes the part that was being read, and puts it into the page. `now` is
/// empty again after it, and `over` is the big title above it. The part called
/// "name" gives the names and the one line about the page.
fn finish(page: &mut Page, now: &mut Part, over: &str) {
    let mut done = std::mem::take(now);
    let lines = done.text.lines().map(tidy).filter(|line| !line.is_empty());
    done.text = lines.collect::<Vec<_>>().join("\n");
    if done.title.eq_ignore_ascii_case("name") && page.names.is_empty() {
        let line = one_line(&done.text);
        let (names, about) = line.split_once(" - ").unwrap_or((&line, ""));
        page.names = names.trim().to_string();
        page.about = about.trim().to_string();
        return;
    }
    if done.text.is_empty() {
        return;
    }
    if !over.is_empty() && !done.title.eq_ignore_ascii_case(over) {
        done.title = format!("{over}: {}", done.title);
    }
    page.parts.push(done);
}

/// Returns the line with single spaces, and without those that the joining of
/// words has left before a colon or inside brackets.
fn tidy(line: &str) -> String {
    let line = one_line(line);
    line.replace(" :", ":")
        .replace("( ", "(")
        .replace(" )", ")")
}

/// Adds words to a text, with a space in between, or on a new line if
/// `own_line` is true.
fn put(text: &mut String, words: &str, own_line: bool) {
    if own_line && !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    } else if !text.is_empty() && !text.ends_with(['\n', ' ']) {
        text.push(' ');
    }
    text.push_str(words.trim());
}

/// Turns a title in capitals into plain writing, because "ENVIRONMENT
/// VARIABLES" is shouting. One that has small letters stays as it is.
fn calm(title: &str) -> String {
    if title.chars().any(|c| c.is_lowercase()) {
        return title.to_string();
    }
    let low = title.to_lowercase();
    let mut letters = low.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

// ============================================================================
// Internal Helpers: Macros and Letters
// ============================================================================

/// Splits the arguments of a macro into words. Quotes keep words together, and
/// the signs for the printer are taken out of each word.
fn split(args: &str) -> Vec<String> {
    // `any` is true once a word has begun, even if it is empty as in "".
    let (mut all, mut one, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut letters = args.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '\\' => {
                one.push(c);
                any = true;
                // "\ " is a space that doesn't end the word.
                one.extend(letters.next());
            }
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                one.push('"');
            }
            '"' if quoted || one.is_empty() => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    all.push(said(&std::mem::take(&mut one)));
                }
                any = false;
            }
            c => {
                one.push(c);
                any = true;
            }
        }
    }
    if any {
        all.push(said(&one));
    }
    all
}

/// Returns all arguments of a macro in one line.
fn words_of(args: &str) -> String {
    split(args).join(" ")
}

/// Returns the first argument of a macro, or "" if it has none.
fn first_word(args: &str) -> String {
    split(args).into_iter().next().unwrap_or_default()
}

/// Returns the text of a line in BSD's way, where one line can name more
/// macros: "Fl v Ar file" is "-v file".
fn mdoc(args: &str) -> String {
    let mut line = String::new();
    let mut minus = false;
    for word in split(args) {
        match word.as_str() {
            "Fl" => minus = true,
            "Ar" | "Cm" | "Op" | "Pa" | "Nm" | "Ns" | "No" | "Li" | "Em" | "Sy" | "Ic" | "Ev"
            | "Va" | "Dv" | "Xr" | "Oo" | "Oc" | "Dq" | "Ql" | "Pq" | "Sq" => {}
            "," | "." | ")" | ";" | ":" => line.push_str(&word),
            word => {
                if !line.is_empty() {
                    line.push(' ');
                }
                if std::mem::take(&mut minus) {
                    line.push('-');
                }
                line.push_str(word);
            }
        }
    }
    line
}

/// Returns the text without what is only for the printer: fonts, sizes and
/// moves of the pen. Signs that have a name become letters.
fn said(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(what) = letters.next() else {
            break;
        };
        match what {
            // The rest of the line is a remark.
            '"' | '#' => break,
            '-' => out.push('-'),
            'e' | '\\' => out.push('\\'),
            ' ' | '~' | '0' => out.push(' '),
            '&' | '|' | '^' | '%' | '/' | ',' | ')' | 'c' | ':' | 'a' | 't' => {}
            '\'' => out.push('\''),
            '`' => out.push('`'),
            // Its font and its size.
            'f' | 'F' | 's' | 'm' | 'M' | 'n' | '*' | 'k' => {
                if what == 's' {
                    letters.next_if(|c| ['+', '-'].contains(c));
                }
                let name = named(&mut letters);
                if what == '*' {
                    match name.as_str() {
                        "lq" | "Lq" | "rq" | "Rq" => out.push('"'),
                        "Aq" | "Tm" | "R" => {}
                        _ => {}
                    }
                }
            }
            '(' => {
                let sign: String = letters.by_ref().take(2).collect();
                out.push_str(sign_of(&sign));
            }
            '[' => {
                let sign: String = letters.by_ref().take_while(|c| *c != ']').collect();
                out.push_str(sign_of(&sign));
            }
            // "\h'0.5i'": moves the pen.
            'h' | 'v' | 'w' | 'l' | 'L' | 'o' | 'x' | 'X' | 'D' | 'R' | 'b' | 'Z' | 'A' | 'H'
            | 'S' | 'N' => {
                if let Some(mark) = letters.next() {
                    for c in letters.by_ref() {
                        if c == mark {
                            break;
                        }
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// "B", "(CW" or "[CB]" after a sign that wants a name.
///
/// It takes these letters from the text and returns the name without its
/// bracket.
fn named(letters: &mut std::iter::Peekable<std::str::Chars>) -> String {
    match letters.next() {
        Some('(') => letters.by_ref().take(2).collect(),
        Some('[') => letters.by_ref().take_while(|c| *c != ']').collect(),
        Some(c) => c.to_string(),
        None => String::new(),
    }
}

/// Returns the sign for its two-letter name in the printer's language. One that
/// is not known gives "".
fn sign_of(name: &str) -> &'static str {
    match name {
        "aq" | "cq" | "oq" => "'",
        "dq" | "lq" | "rq" => "\"",
        "em" | "en" => "-",
        "hy" | "mi" => "-",
        "bu" => "\u{2022}",
        "co" => "(c)",
        "ha" => "^",
        "ti" => "~",
        "rs" => "\\",
        "ga" => "`",
        "la" => "<",
        "ra" => ">",
        "ba" => "|",
        "->" => "->",
        "<=" => "<=",
        ">=" => ">=",
        "mu" => "x",
        "de" => "\u{b0}",
        "+-" => "+/-",
        _ => "",
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Names, titles, options and fonts of a usual page come out as plain text,
    /// and a page that only points to another gives nothing.
    #[test]
    fn a_manual_page_reads_like_a_page() {
        let text = r#".\" A remark
.TH KETTLE 1 "May 2026"
.SH NAME
kettle \- boil some water
.SH SYNOPSIS
.B kettle
[\fIOPTION\fR]...
.SH DESCRIPTION
.PP
Boils water in \fIFILE\fP, and says \(lqdone\(rq.
.TP
\fB\-k\fR, \fB\-\-keep\-warm\fR
keep it warm
for an hour
.TP
.BR \-t ", " \-\-to =\fIDEGREES\fR
stop at DEGREES
.SS "Safe use"
.IP \(bu 2
Never open it.
.SH "SEE ALSO"
.BR pot (1)
"#;
        let page = read(text).unwrap();
        assert_eq!(
            (page.names.as_str(), page.about.as_str()),
            ("kettle", "boil some water")
        );
        let titles: Vec<&str> = page.parts.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Synopsis",
                "Description",
                "Description: Safe use",
                "See also"
            ]
        );
        assert_eq!(
            page.parts[1].text,
            "Boils water in FILE, and says \"done\".\n\
             -k, --keep-warm: keep it warm for an hour\n\
             -t, --to=DEGREES: stop at DEGREES"
        );
        assert_eq!(page.parts[2].text, "Never open it.");
        assert_eq!(read(".so man1/pot.1\n"), None);
    }

    /// The same for a page in the way of BSD.
    #[test]
    fn and_so_does_one_from_bsd() {
        let text = ".Dd May 1, 2026\n.Dt POT 1\n.Sh NAME\n.Nm pot\n.Nd warm some soup\n\
                    .Sh DESCRIPTION\nThe\n.Nm pot\nutility warms\n.Ar soup .\n.Bl -tag\n\
                    .It Fl s Ar minutes\nStop after\n.Ar minutes .\n.El\n";
        let page = read(text).unwrap();
        assert_eq!(
            (page.names.as_str(), page.about.as_str()),
            ("pot", "warm some soup")
        );
        assert_eq!(
            page.parts[0].text,
            "The pot utility warms soup.\n-s minutes: Stop after minutes."
        );
    }
}

// END OF FILE
