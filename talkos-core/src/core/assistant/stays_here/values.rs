//! What of a text is a password or a key, and how sure that is.
//!
//! A list of passwords says "bank: blue door" and "mail: hunter2". The second
//! may be blanked wherever it stands. "blue" may not, or no sentence about a
//! blue car would come through.

use crate::core::exec::journal::redact;
use std::collections::HashSet;
use std::sync::OnceLock;

/// Where a value is taken for what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    /// Nobody writes this by chance.
    Anywhere,
    /// Its words are ordinary, so its signs have to be there too.
    Exactly,
    /// An ordinary word: only where nothing else is on the line.
    Alone,
}

/// What kind of file it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A list that somebody wrote.
    Note,
    /// Names and values, most of them harmless.
    Settings,
    /// Commands: only what is given as a password in them counts.
    Lines,
    /// Its names say "token" on every line and mean nothing by it.
    Code,
}

/// What the word in front of a value says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Secret,
    /// A name, a place, a date: no secret by itself.
    Open,
    Other,
    None,
}

pub(super) type Value = (String, How);

const ENDS: [&str; 10] = ["", "s", "es", "ed", "d", "ing", "ly", "er", "r", "est"];

/// Words anybody writes: the ones that come along, and the ones of the
/// spelling, where this computer has it.
fn ordinary(word: &str) -> bool {
    static WORDS: OnceLock<HashSet<Box<str>>> = OnceLock::new();
    let words = WORDS.get_or_init(|| {
        let ours = include_str!("common_words.txt").lines();
        let ours = ours.filter(|line| !line.starts_with('#'));
        let mut all: HashSet<Box<str>> = ours
            .flat_map(str::split_whitespace)
            .map(Into::into)
            .collect();
        let spelling = std::fs::read("/usr/share/hunspell/en_US.dic").unwrap_or_default();
        for line in String::from_utf8_lossy(&spelling).lines() {
            let word = line.split('/').next().unwrap_or(line);
            all.insert(word.to_lowercase().into());
        }
        all
    });
    let low = word.to_lowercase();
    ENDS.iter()
        .filter_map(|end| low.strip_suffix(end))
        .any(|base| base.len() < 3 || words.contains(base))
}

/// The same, and it is written small: "california" isn't.
pub(in crate::core::assistant) fn is_written_small(word: &str) -> bool {
    static NAMES: OnceLock<HashSet<Box<str>>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let spelling = std::fs::read("/usr/share/hunspell/en_US.dic").unwrap_or_default();
        let spelling = String::from_utf8_lossy(&spelling);
        let all = || spelling.lines().filter_map(|line| line.split('/').next());
        let small: HashSet<&str> = all()
            .filter(|w| w.starts_with(char::is_lowercase))
            .collect();
        let names = all().filter(|w| w.starts_with(char::is_uppercase));
        let names = names.map(str::to_lowercase);
        names
            .filter(|name| !small.contains(name.as_str()))
            .map(Into::into)
            .collect()
    });
    ordinary(word) && !names.contains(word)
}

/// Everything in a file of this kind that has to stay here.
pub(super) fn in_text(text: &str, kind: Kind) -> Vec<Value> {
    let mut all = named_as_one(text, kind);
    match kind {
        Kind::Note => {
            in_a_note(text, &mut all);
            all.extend(packed(text));
        }
        Kind::Settings => in_settings(text, &mut all),
        Kind::Code => in_code(text, &mut all),
        Kind::Lines => {}
    }
    all
}

/// A program was asked for a password, so a word alone on its line is one.
pub(super) fn from_a_keeper(text: &str) -> Vec<Value> {
    let mut all = in_text(text, Kind::Note);
    for line in text.lines().map(str::trim) {
        all.extend(judge(line, Label::Secret).map(|how| (line.to_string(), how)));
    }
    all
}

/// The value of a variable of the environment, when its name says what it is.
pub(super) fn in_a_variable(name: &str, value: &str) -> Option<Value> {
    if label_of(name) != Label::Secret || value.starts_with('/') {
        return None;
    }
    judge(value, Label::Secret).map(|how| (value.to_string(), how))
}

/// What the filter for "password=x", keys and logins takes out. Here it is
/// needed as itself: the same word can stand alone a line further down.
fn named_as_one(text: &str, kind: Kind) -> Vec<Value> {
    let mut all = Vec::new();
    for line in text.lines().filter(|line| may_name_one(line)) {
        let without = redact(line);
        if without == line {
            continue;
        }
        let pairs = line.split_whitespace().zip(without.split_whitespace());
        let is_a_text = |word: &str| kind != Kind::Code || word.contains(['"', '\'']);
        for (word, left) in pairs.filter(|(word, left)| word != left && is_a_text(word)) {
            let value = what_went(word, left).trim_matches(is_wrapping);
            let how = judge(value, Label::Secret);
            all.extend(how.map(|how| (value.to_string(), how)));
        }
    }
    all
}

/// Most lines of a long history name nothing, and the filter takes its time.
fn may_name_one(line: &str) -> bool {
    const SIGNS: [&str; 12] = [
        "pass", "pwd", "token", "secret", "key", "auth", "://", "-p", "-P", "-u", "-U", "sudo",
    ];
    let low = line.to_ascii_lowercase();
    SIGNS.iter().any(|sign| low.contains(sign)) || line.split_whitespace().any(|w| w.len() >= 24)
}

/// The part of a word that the filter put something else for.
fn what_went<'a>(word: &'a str, left: &str) -> &'a str {
    let (Some(at), Some(end)) = (left.find("[hidden]"), left.rfind("[hidden]")) else {
        return word;
    };
    let after = left.len() - end - "[hidden]".len();
    let to = word.len().saturating_sub(after);
    word.get(at..to).unwrap_or(word)
}

fn in_a_note(text: &str, all: &mut Vec<Value>) {
    let table = columns_of(text);
    for line in text.lines().map(str::trim).filter(|line| line.len() > 2) {
        if let Some((sign, labels)) = &table {
            for (cell, label) in cells(line, *sign).into_iter().zip(labels) {
                all.extend(judge(&cell, *label).map(|how| (cell, how)));
            }
            all.push((line.to_string(), How::Alone));
            continue;
        }
        let known = all.len();
        in_a_line(line, all);
        let open = label_of(line.split([':', '=']).next().unwrap_or("")) == Label::Open;
        // A heading and a name say nothing.
        if !line.ends_with(':') && (all.len() > known || !open) {
            // Four words in this order nobody writes by chance.
            let how = match line.split_whitespace().count() {
                4.. => How::Anywhere,
                _ => How::Alone,
            };
            all.push((line.to_string(), how));
            if !line.contains(char::is_whitespace) {
                let bare = line.trim_matches(is_wrapping);
                all.extend(judge(bare, Label::Other).map(|how| (bare.to_string(), how)));
            }
        }
    }
}

/// "wifi: hunter2", "my pin is 4821", "sam / hunter2".
fn in_a_line(line: &str, all: &mut Vec<Value>) {
    let mut label = Label::None;
    let mut words = line.split_whitespace().enumerate().peekable();
    while let Some((at, word)) = words.next() {
        let bare = word.trim_matches(is_wrapping);
        let name = bare.trim_end_matches([':', '=']);
        if name.len() < bare.len() && !name.contains([':', '=']) {
            label = label_of(name);
            continue;
        }
        match bare {
            "is" | "was" | "=" | ":" => continue,
            "-" | "–" | "—" | "/" | "|" | "->" => {
                if at > 0 && label != Label::Secret {
                    label = Label::Other;
                }
                continue;
            }
            _ => {}
        }
        let said = label_of(bare);
        if said != Label::Other && !bare.contains([':', '=']) {
            label = said;
            continue;
        }
        let how = judge(bare, label);
        // One word of several is only itself where it is no ordinary one.
        let how = how.filter(|how| *how != How::Alone || words.peek().is_none());
        all.extend(how.map(|how| (bare.to_string(), how)));
        in_pieces(bare, all);
        label = Label::None;
    }
    the_whole_of_it(line, all);
}

/// "sam:hunter2" and "PIN=482113": what stands after the sign.
fn in_pieces(word: &str, all: &mut Vec<Value>) {
    if word.contains("://") {
        return;
    }
    let mut label = Label::None;
    for piece in word.split([':', '=', ',', ';', '|']) {
        if piece.len() < word.len() {
            all.extend(judge(piece, label).map(|how| (piece.to_string(), how)));
        }
        label = label_of(piece);
    }
}

/// "bank: blue door" is told by all of it, and "correct horse battery staple"
/// by its four words.
fn the_whole_of_it(line: &str, all: &mut Vec<Value>) {
    let after = [": ", "=", "\t", " - ", " – "]
        .iter()
        .filter_map(|sign| line.split_once(sign));
    let Some((name, value)) = after.min_by_key(|(name, _)| name.len()) else {
        return;
    };
    let value = value.trim().trim_matches(is_wrapping);
    let label = label_of(name);
    if label == Label::Open || value.is_empty() || name.trim().is_empty() {
        return;
    }
    let words = value.split_whitespace().count();
    if words > 1 {
        all.extend(judge(value, label).map(|how| (value.to_string(), how)));
        // The filter for "password: x" takes one word, and leaves the others.
        let rest = value.split_once(char::is_whitespace).map(|(_, rest)| rest);
        all.extend(rest.map(|rest| (["[hidden] ", rest].concat(), How::Exactly)));
    }
    all.push((line.to_string(), How::Exactly));
}

/// Of settings only what is named as a secret, and what looks like nothing
/// else but a key.
fn in_settings(text: &str, all: &mut Vec<Value>) {
    for line in text.lines() {
        let mut label = Label::None;
        let packed = line.trim_start().starts_with(['{', '"', '[']);
        for word in line.split(|c: char| c.is_whitespace() || packed && ",{}[]".contains(c)) {
            let word = word.trim_matches(is_wrapping);
            let (name, value) = match word.find([':', '=']) {
                Some(at) => (&word[..at], word[at + 1..].trim_matches(is_wrapping)),
                None if label_of(word) != Label::Other => (word, ""),
                None => ("", word),
            };
            if !name.is_empty() {
                label = label_of(name.trim_matches(is_wrapping));
            }
            let taken = match label {
                Label::Secret => judge(value, label),
                Label::Other if is_like_a_key(value) => Some(How::Anywhere),
                _ => None,
            };
            all.extend(taken.map(|how| (value.to_string(), how)));
        }
    }
}

fn is_like_a_key(value: &str) -> bool {
    value.len() >= 12 && !value.contains(['.', '/']) && judge(value, Label::None).is_some()
}

fn in_code(text: &str, all: &mut Vec<Value>) {
    for line in text.lines() {
        for quoted in line.split(['"', '\'']).skip(1).step_by(2) {
            if quoted.len() >= 8 && !quoted.contains([' ', '/']) {
                let how = judge(quoted, Label::None);
                all.extend(how.map(|how| (quoted.to_string(), how)));
            }
        }
    }
}

/// The whole of a small file the way `base64` prints it.
fn packed(text: &str) -> Vec<Value> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if text.len() > 8 * 1024 {
        return Vec::new();
    }
    let whole = STANDARD.encode(text);
    let lines = whole.as_bytes().chunks(76);
    let lines = lines.map(|line| String::from_utf8_lossy(line).into_owned());
    let mut all: Vec<Value> = lines.map(|line| (line, How::Exactly)).collect();
    all.push((whole, How::Exactly));
    all
}

/// The first line of a table can say which column is the secret one.
fn columns_of(text: &str) -> Option<(char, Vec<Label>)> {
    let mut lines = text.lines();
    let (first, second) = (lines.next()?, lines.next()?);
    let sign = ['\t', ',', ';'].into_iter().find(|s| first.contains(*s))?;
    if cells(first, sign).len() != cells(second, sign).len() {
        return None;
    }
    let labels: Vec<Label> = cells(first, sign).iter().map(|c| label_of(c)).collect();
    labels.contains(&Label::Secret).then_some((sign, labels))
}

/// The cells of a line, also "a, b" in quotes.
fn cells(line: &str, sign: char) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c == sign && !quoted => all.push(String::new()),
            c => all.last_mut().unwrap().push(c),
        }
    }
    all
}

fn is_wrapping(c: char) -> bool {
    "\"'`“”‘’,;()<>[]{}*•".contains(c)
}

fn label_of(name: &str) -> Label {
    const SECRET: &[&str] = &[
        "pass",
        "passcode",
        "passphrase",
        "pwd",
        "pw",
        "pin",
        "psk",
        "key",
        "code",
        "cvv",
        "cvc",
        "apikey",
        "credential",
        "credentials",
        "kennwort",
        "contraseña",
        "senha",
        "parola",
    ];
    const ENDS_SECRET: &[&str] = &[
        "password", "passwort", "passwd", "token", "secret", "apikey",
    ];
    const OPEN: &[&str] = &[
        "user", "username", "name", "machine", "url", "uri", "hostname", "phone", "tel", "address",
        "date", "updated", "changed", "region", "path", "file", "version",
    ];
    let name = name
        .trim_matches(|c| is_wrapping(c) || c == '-')
        .to_lowercase();
    if name.is_empty() {
        return Label::None;
    }
    // A sentence names nothing.
    if name.split_whitespace().count() > 6 {
        return Label::Other;
    }
    let parts: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let secret = |part: &&str| {
        SECRET.contains(part)
            || ENDS_SECRET
                .iter()
                .any(|end| part.trim_end_matches('s').ends_with(end))
    };
    match () {
        () if parts.iter().any(secret) => Label::Secret,
        () if parts.iter().any(|part| OPEN.contains(part)) => Label::Open,
        () => Label::Other,
    }
}

/// Whether this is a secret, and how far it can be told from other words.
fn judge(word: &str, label: Label) -> Option<How> {
    let word = word.trim_matches(is_wrapping);
    let word = match label {
        Label::Secret => word,
        _ => word.trim_end_matches(['.', '!', '?', ':']),
    };
    if label == Label::Open || stands_for_one(word) {
        return None;
    }
    let secret = label == Label::Secret;
    match word.split_whitespace().count() {
        4.. => return Some(How::Anywhere),
        3 if secret => return Some(How::Anywhere),
        2.. if label != Label::None => return Some(How::Alone),
        1 => {}
        _ => return None,
    }
    if !secret && (is_an_address(word) || is_a_figure(word)) {
        return None;
    }
    let long = word.chars().count();
    let has = |is: fn(char) -> bool| word.chars().any(is);
    let (letters, digits) = (has(char::is_alphabetic), has(|c| c.is_ascii_digit()));
    if !letters {
        return match digits.then_some(long) {
            Some(8..) => Some(How::Anywhere),
            Some(6..) if secret => Some(How::Anywhere),
            Some(3..) if secret => Some(How::Alone),
            _ => None,
        };
    }
    if digits {
        return (long >= 6 || secret && long >= 4).then_some(How::Anywhere);
    }
    judge_letters(word, label, long)
}

/// No digit in it: by its signs, its capitals, and whether it is a word.
fn judge_letters(word: &str, label: Label, long: usize) -> Option<How> {
    let named = matches!(label, Label::Secret | Label::Other);
    let parts: Vec<&str> = word
        .split(|c: char| !c.is_alphabetic())
        .filter(|p| !p.is_empty())
        .collect();
    let plain = parts.iter().all(|part| ordinary(part));
    if word.contains(|c| "!@#$%^&*+=?<>|~\\".contains(c)) && long >= 6 {
        return Some(match plain || parts.len() > 1 {
            true => How::Exactly,
            false => How::Anywhere,
        });
    }
    if parts.len() > 1 {
        return (named && parts.len() > 2 || label == Label::Secret).then_some(How::Exactly);
    }
    let letters: Vec<char> = word.chars().collect();
    let turns = letters
        .windows(2)
        .any(|two| two[0].is_lowercase() && two[1].is_uppercase());
    let small = letters.iter().all(|c| c.is_lowercase());
    match label {
        Label::Secret if !plain && long >= 5 => Some(How::Anywhere),
        Label::Other if !plain && long >= 6 && (small || turns) => Some(How::Anywhere),
        Label::Secret | Label::Other if long >= 3 => Some(How::Alone),
        _ => None,
    }
}

/// Names that look like a password and stand in a list as what it is for.
const PRODUCTS: &[&str] = &["windows10", "windows11", "office365", "microsoft365"];

/// "$TOKEN", "<your key>", "****", "get_token()": the place for one.
fn stands_for_one(word: &str) -> bool {
    word.is_empty()
        || word.starts_with(['$', '%'])
        || word.starts_with("~/")
        || word.starts_with('/') && word[1..].contains('/')
        || word.contains("${")
        || word.contains("[hidden]")
        || word.contains('(') && word.contains(')')
        || word.contains("your") && word.contains(['_', '-', ' '])
        || word.chars().all(|c| "*x.•-_X".contains(c))
        || word.starts_with('#') && word[1..].chars().all(|c| c.is_ascii_hexdigit())
        || PRODUCTS.contains(&word.to_lowercase().as_str())
        || ["true", "false", "none", "null", "yes", "no", "on", "off"]
            .contains(&word.to_lowercase().as_str())
}

/// A mail address, a site, a place on this disk.
fn is_an_address(word: &str) -> bool {
    let site = |text: &str| {
        let end = text.rsplit('.').next().unwrap_or("");
        text.contains('.')
            && (2..=6).contains(&end.len())
            && end.chars().all(char::is_alphabetic)
            && text
                .chars()
                .all(|c| c.is_alphanumeric() || ".-_/".contains(c))
    };
    word.contains("://")
        || word.starts_with(['/', '~'])
        || word.starts_with("./")
        || site(word)
        || word
            .split_once('@')
            .is_some_and(|(name, place)| !name.is_empty() && site(place))
}

/// A date, a time, a size, a count, an address of a computer.
fn is_a_figure(word: &str) -> bool {
    let low = word.to_lowercase();
    let unit = low.trim_start_matches(|c: char| c.is_ascii_digit() || ".,:-/".contains(c));
    let units = [
        "", "st", "nd", "rd", "th", "am", "pm", "h", "min", "s", "ms", "kb", "mb", "gb", "tb",
        "ghz", "mhz", "px", "x", "k", "m", "p", "mm", "cm", "km", "kg", "g", "usd", "eur",
    ];
    let digits = low.chars().filter(char::is_ascii_digit).count();
    let split = low.contains(['.', ':', '/', '-']);
    units.contains(&unit)
        && low.starts_with(|c: char| c.is_ascii_digit())
        && (digits < 6 || split || !unit.is_empty() || is_a_day(&low))
}

fn is_a_day(digits: &str) -> bool {
    digits.len() == 8 && (digits.starts_with("19") || digits.starts_with("20"))
}

/// "The wifi password is hunter2", in a chat, a note or something remembered.
pub(super) fn said(text: &str) -> Vec<Value> {
    let mut all = named_as_one(text, Kind::Lines);
    const NOUNS: [&str; 7] = ["pass", "pin", "token", "secret", "pw", "psk", "credential"];
    for sentence in text.split(['\n', ';']) {
        let low = sentence.to_lowercase();
        if !NOUNS.iter().any(|noun| low.contains(noun)) {
            continue;
        }
        let words: Vec<&str> = sentence.split_whitespace().collect();
        let nouns = |word: &&&str| {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            label_of(word) == Label::Secret && !["key", "code"].contains(&word)
        };
        let Some(at) = words.iter().position(|word| nouns(&word)) else {
            continue;
        };
        let near = words.iter().skip(at + 1).take(8);
        let Some(is) = near
            .clone()
            .position(|w| ["is", "was", "to", "now", "="].contains(w))
        else {
            continue;
        };
        let after = words.iter().skip(at + 2 + is).take(2);
        for word in after {
            let word = word.trim_end_matches(['.', ',', '!', '?']);
            let pin = word.len() >= 4 && word.chars().all(|c| c.is_ascii_digit());
            match judge(word, Label::Secret) {
                Some(_) if pin => all.push((word.to_string(), How::Anywhere)),
                Some(how) if how != How::Alone => all.push((word.to_string(), how)),
                _ => {}
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn how(all: &[Value], word: &str) -> Option<How> {
        all.iter().find(|(v, _)| v == word).map(|(_, how)| *how)
    }

    #[test]
    fn a_list_of_passwords_gives_its_values_and_no_ordinary_words() {
        let text = "My passwords, updated 2026-10-02:\n\
            bank: blue door\n\
            mail: sam@example.org / hunter2\n\
            wifi sunshine\n\
            Netflix - qwopzx\n\
            card pin is 4821\n\
            vault: correct horse battery staple\n\
            laptop: p@ss!word\n\
            user: samson\n\
            S3cr3t";
        let all = in_text(text, Kind::Note);
        for (word, want) in [
            ("hunter2", Some(How::Anywhere)),
            ("qwopzx", Some(How::Anywhere)),
            ("S3cr3t", Some(How::Anywhere)),
            ("correct horse battery staple", Some(How::Anywhere)),
            ("p@ss!word", Some(How::Exactly)),
            ("blue door", Some(How::Alone)),
            ("bank: blue door", Some(How::Exactly)),
            ("4821", Some(How::Alone)),
            ("wifi sunshine", Some(How::Alone)),
            ("sam@example.org", None),
            ("samson", None),
            ("2026-10-02", None),
            ("mail", None),
        ] {
            assert_eq!(how(&all, word), want, "{word}: {all:?}");
        }
        let blue = ["blue", "door", "bank"];
        assert!(blue.iter().all(|w| how(&all, w) != Some(How::Anywhere)));
    }

    #[test]
    fn a_table_says_which_column_it_is() {
        let text = "name,url,username,password\nBank,https://bank.example,sam,tulip\nMail,https://m.example,sam,\"kite,9!\"";
        let all = in_text(text, Kind::Note);
        assert_eq!(how(&all, "tulip"), Some(How::Alone));
        assert_eq!(how(&all, "kite,9!"), Some(How::Anywhere));
        assert_eq!(how(&all, "sam"), None);
    }

    #[test]
    fn settings_give_what_is_named_and_keep_the_rest() {
        let text = "PORT=3000\nNODE_ENV=production\nDATABASE_URL=postgres://sam:hunter2@db/x\n\
            API_KEY=zebra99\nSTRIPE=q8Zk22LmPw01Xy\nmachine example.org login sam password tango77\n\
            {\"auths\":{\"x.example\":{\"auth\":\"c2FtOmh1bnRlcjI5\"}}}\n";
        let all = in_text(text, Kind::Settings);
        for word in [
            "hunter2",
            "zebra99",
            "q8Zk22LmPw01Xy",
            "tango77",
            "c2FtOmh1bnRlcjI5",
        ] {
            assert_eq!(how(&all, word), Some(How::Anywhere), "{word}: {all:?}");
        }
        for word in ["3000", "production", "example.org", "sam"] {
            assert_eq!(how(&all, word), None, "{word}: {all:?}");
        }
    }

    #[test]
    fn commands_and_code_give_only_what_is_a_password_there() {
        let text = "cd boats2026\nmysql -u root -phunter2 shop\nexport GH_TOKEN=abcd1234\n\
            echo hunter3 | sudo -S ls\ncurl https://sam:hunter4@example.org";
        let all = in_text(text, Kind::Lines);
        for word in ["hunter2", "abcd1234", "hunter3", "hunter4"] {
            assert_eq!(how(&all, word), Some(How::Anywhere), "{word}: {all:?}");
        }
        assert_eq!(how(&all, "boats2026"), None);
        let code = "fn token(next_token: Token2) { let key = \"hunter2x9\"; }";
        let all = in_text(code, Kind::Code);
        assert_eq!(how(&all, "hunter2x9"), Some(How::Anywhere));
        assert!(how(&all, "next_token").is_none() && how(&all, "Token2").is_none());
    }

    #[test]
    fn a_password_that_is_told_in_a_sentence_is_one() {
        let told = |text: &str| said(text).first().map(|(word, _)| word.clone());
        for (text, want) in [
            ("The wifi password is hunter2.", Some("hunter2")),
            ("my password for the bank is now zxqpwo, ok", Some("zxqpwo")),
            ("the pin of the card is 4821", Some("4821")),
            ("the password is wrong", None),
            ("your password is in ~/Documents", None),
            ("does the password have to be long", None),
        ] {
            assert_eq!(told(text).as_deref(), want, "{text}");
        }
    }
}
