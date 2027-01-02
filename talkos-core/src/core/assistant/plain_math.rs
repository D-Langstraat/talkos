// ============================================================================
// File: talkos-core/src/core/assistant/plain_math.rs
// Module: Plain Math (readable formulas)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns formulas into text that anybody can read.
//
// Models write mathematics as LaTeX: \(x=\frac{-b\pm\sqrt{b^2-4ac}}{2a}\).
// Nothing here draws that, so it becomes what one would type by hand, on one
// line. The fraction gets a "/" with brackets on both sides, and there are
// real signs for plus or minus, for the root and for the small raised 2.
//
//   - Brackets: a formula with a bracket missing is another formula, so what
//     stood in one group stays in one.
//   - Unknown commands: what has no sign of its own keeps its name.
//   - Code: anything between backticks stays as it is.
//   - How it works: Reader cuts a formula into parts, each with a kind.
//     written() joins them and decides about blanks and brackets.
//   - How it fits: brain.rs uses readable() for a whole answer and InPieces
//     while an answer is still coming in.
// ============================================================================

/// How a formula begins and ends.
///
/// The longer sign comes first, because "$$" begins with "$" too.
const FENCES: [(&str, &str); 4] = [("\\(", "\\)"), ("\\[", "\\]"), ("$$", "$$"), ("$", "$")];

// ============================================================================
// Public API
// ============================================================================

/// What a model says, with its formulas made readable.
///
/// Returns a copy of `text`. Text without a "\" or "$" comes back unchanged.
pub(super) fn readable(text: &str) -> String {
    if !text.contains(['\\', '$']) {
        return text.to_string();
    }
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        // Code first: a "$" in it is Bash, and a "\" too.
        if let Some(mark) = ["```", "`"].into_iter().find(|m| rest.starts_with(m)) {
            let inside = &rest[mark.len()..];
            let end = match inside.find(mark) {
                Some(end) => mark.len() * 2 + end,
                None if mark == "```" => rest.len(),
                None => mark.len(),
            };
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if let Some((formula, after, own_line)) = formula_at(rest, out.chars().next_back()) {
            let plain = plain(formula);
            match own_line {
                true => out.push_str(plain.trim()),
                false => out.push_str(&plain.replace('\n', " ")),
            }
            rest = after;
            continue;
        }
        // Without anything around it: "so \frac{1}{2} of it".
        if let Some(after) = bare_at(rest) {
            out.push_str(&plain(&rest[..after]));
            rest = &rest[after..];
            continue;
        }
        let first = rest.chars().next().map_or(1, char::len_utf8);
        out.push_str(&rest[..first]);
        rest = &rest[first..];
    }
    out
}

/// The same for an answer that comes in pieces: a formula waits until all of
/// it is there.
///
/// Feed it with add(), one piece after the other.
#[derive(Default)]
pub(super) struct InPieces {
    /// What came in and can not be shown yet.
    held: String,
    /// True between the two lines with three backticks.
    in_code: bool,
}

impl InPieces {
    /// What can be shown now.
    ///
    /// `piece` is the next part of the answer. The result can be empty while a
    /// formula is still open. What is held back at the very end stays inside,
    /// so the caller has to use the whole answer in the end.
    pub(super) fn add(&mut self, piece: &str) -> String {
        self.held.push_str(piece);
        let mut out = String::new();
        loop {
            // Up to the end of this line, or up to where a formula may begin.
            let line = self.held.find('\n').map(|at| at + 1);
            let may_begin = self.held.find(['\\', '$', '`']);
            let mut end = match (line, may_begin) {
                (Some(line), _) => line,
                (None, Some(at)) => at,
                (None, None) => self.held.len(),
            };
            let one = &self.held[..end];
            // These two kinds may go over several lines. They wait for their
            // closing sign, and not only for the end of the line.
            let opens = ["\\[", "$$"].iter().filter_map(|open| one.find(open)).min();
            if let Some(at) = opens.filter(|_| !self.in_code) {
                let close = if one[at..].starts_with("$$") {
                    "$$"
                } else {
                    "\\]"
                };
                let Some(closed) = self.held[at + 2..].find(close) else {
                    return out;
                };
                // `closed` counts from behind the opening sign. Opening and
                // closing sign have two letters each, which makes four.
                end = end.max(at + closed + 4);
            }
            // A formula may begin right at the start and its line is not
            // complete yet.
            if end == 0 {
                return out;
            }
            let one: String = self.held.drain(..end).collect();
            if one.trim_start().starts_with("```") {
                self.in_code = !self.in_code;
                out.push_str(&one);
            } else if self.in_code {
                out.push_str(&one);
            } else {
                out.push_str(&readable(&one));
            }
        }
    }
}

// ============================================================================
// Internal Helpers: Finding a Formula
// ============================================================================

/// The formula that begins right here, what comes after it, and whether it
/// has a line of its own.
///
/// `text` starts where the formula may start, and `before` is the letter in
/// front of it. None when no formula begins here.
fn formula_at(text: &str, before: Option<char>) -> Option<(&str, &str, bool)> {
    let (open, close) = FENCES
        .into_iter()
        .find(|(open, _)| text.starts_with(open))?;
    let inside = &text[open.len()..];
    let own_line = matches!(open, "\\[" | "$$");
    if open != "$" {
        // An answer can end in the middle of one.
        let end = inside.find(close);
        // With "\(" the end may be missing. Then the formula ends with its
        // line.
        let to = end.or_else(|| (!own_line).then(|| inside.find('\n')).flatten());
        let to = to.unwrap_or(inside.len());
        let after = &inside[to..];
        let after = after.strip_prefix(close).unwrap_or(after);
        return Some((&inside[..to], after, own_line));
    }
    // "$5 and $10" are prices, and "$HOME" is a name.
    if before.is_some_and(char::is_alphanumeric) || inside.starts_with(char::is_whitespace) {
        return None;
    }
    let line = inside.lines().next().unwrap_or_default();
    let to = line.find('$')?;
    let formula = &line[..to];
    let next = line[to + 1..].chars().next();
    // A single "$" is also a price. Only something that looks like mathematics,
    // or one single letter, counts as a formula.
    let is_one = !formula.is_empty()
        && !formula.ends_with(char::is_whitespace)
        && !next.is_some_and(char::is_alphanumeric)
        && (formula.contains(['\\', '^', '=', '_', '+', '<', '>'])
            || formula.chars().count() == 1 && formula.chars().all(char::is_alphabetic));
    is_one.then(|| (formula, &inside[to + 1..], false))
}

/// Where a formula that has nothing around it ends. Only what can be nothing
/// else begins one: a path has a "\" too.
///
/// Returns the position behind it, or None when no such formula begins at the
/// start of `text`.
fn bare_at(text: &str) -> Option<usize> {
    let sure = ["\\frac{", "\\dfrac{", "\\tfrac{", "\\sqrt{", "\\sqrt["];
    if !sure.iter().any(|begins| text.starts_with(begins)) {
        return None;
    }
    let mut depth = 0;
    let mut end = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            '\n' => break,
            _ if depth == 0 && at > 0 && !c.is_ascii_alphabetic() && c != '\\' => break,
            _ => {}
        }
        end = at + c.len_utf8();
        // "\frac{1}{2}" has a second group right behind the first, so it goes
        // on there.
        let next = text[end..].chars().next();
        if depth == 0 && matches!(c, '}' | ']') && !matches!(next, Some('{')) {
            break;
        }
    }
    Some(end)
}

// ============================================================================
// Internal Helpers: Parts and How They Are Written
// ============================================================================

/// What a part of a formula is. The kind decides about the blanks and brackets
/// around it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// A number, a letter, a word.
    One,
    /// "sin", "log": what follows stands apart.
    Name,
    /// "a/b", in brackets as soon as something stands right beside it.
    Over,
    /// What a root is taken of.
    Root,
    /// A small raised or lowered sign, a prime or "%": belongs to what is
    /// before it.
    Up,
    /// "=", "+": with room on both sides.
    Between,
    /// An opening bracket of any shape.
    Open,
    /// A closing bracket of any shape.
    Close,
    /// ",".
    Comma,
    /// As it was typed.
    Text,
    /// A blank. One blank means nothing in LaTeX, two are a blank that was
    /// asked for.
    Space,
    /// The end of a line.
    Line,
}

/// One piece of a formula: its kind and the text for it.
#[derive(Debug, Clone)]
struct Part {
    kind: Kind,
    says: String,
}

/// Makes a Part from its kind and its text.
fn part(kind: Kind, says: impl Into<String>) -> Part {
    let says = says.into();
    Part { kind, says }
}

/// Turns one formula, without the signs around it, into readable text.
fn plain(formula: &str) -> String {
    let mut reader = Reader {
        left: formula.trim(),
        deep: 0,
    };
    let mut all = Vec::new();
    while !reader.left.is_empty() {
        all.extend(reader.parts(None));
        // parts() stops at such a bracket. It is written down and stepped over,
        // else this loop would never end.
        // A "}" that nothing opened.
        if let Some(c) = reader.left.chars().next() {
            all.push(part(Kind::Close, c));
            reader.left = &reader.left[c.len_utf8()..];
        }
    }
    written(&all, false)
}

/// Whether it is more than one thing, so that it needs brackets beside a "/".
///
/// Only what stands outside of all brackets counts.
fn is_several(parts: &[Part]) -> bool {
    let things = |p: &&Part| matches!(p.kind, Kind::One | Kind::Name | Kind::Root | Kind::Text);
    let mut depth = 0;
    let mut outside = Vec::new();
    for one in parts {
        depth -= i32::from(one.kind == Kind::Close);
        if depth == 0 && one.kind != Kind::Space {
            outside.push(one.clone());
        }
        depth += i32::from(one.kind == Kind::Open);
    }
    let brackets = outside.iter().filter(|p| p.kind == Kind::Open).count();
    let split = |p: &Part| matches!(p.kind, Kind::Between | Kind::Over | Kind::Comma);
    outside.iter().any(split) || outside.iter().filter(things).count() + brackets > 1
}

/// Whether something is added or compared in it, so that a "/" behind it would
/// only take the last of it.
///
/// A fraction or a comma counts too. What stands inside brackets does not.
fn is_a_sum(parts: &[Part]) -> bool {
    let mut depth = 0;
    parts.iter().any(|one| {
        // The depth goes down before the look and up after it. So the brackets
        // themselves count as outside, and only what is between them as inside.
        depth -= i32::from(one.kind == Kind::Close);
        let outside = depth == 0;
        depth += i32::from(one.kind == Kind::Open);
        outside && matches!(one.kind, Kind::Between | Kind::Over | Kind::Comma)
    })
}

/// Returns `says` with round brackets around it.
fn in_brackets(says: &str) -> String {
    ["(", says, ")"].concat()
}

/// Joins the parts to one text.
///
/// With `tight` nothing gets a blank around it, as for a power or an index. The
/// loop looks at the kind before and the kind after each part, because the same
/// part is written in another way beside a neighbour: a fraction gets brackets
/// as soon as something touches it.
fn written(parts: &[Part], tight: bool) -> String {
    let mut out = String::new();
    let mut before: Option<Kind> = None;
    let mut after_a_name = false;
    // The kind of the next part that is not a blank.
    let next_after = |at: usize| {
        let mut rest = parts[at + 1..].iter();
        rest.find(|p| p.kind != Kind::Space).map(|p| p.kind)
    };
    for (at, one) in parts.iter().enumerate() {
        let next = next_after(at);
        let beside = |kind: Option<Kind>| {
            matches!(
                kind,
                Some(Kind::One | Kind::Name | Kind::Over | Kind::Root | Kind::Open | Kind::Up)
            )
        };
        // Adds one blank, but never two and never at the start of a line.
        let apart = |out: &mut String| {
            if !tight && !out.is_empty() && !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
        };
        match one.kind {
            Kind::Space => {
                if one.says.len() > 1 {
                    apart(&mut out);
                }
                continue;
            }
            Kind::Line => {
                out.truncate(out.trim_end().len());
                out.push('\n');
                before = None;
                after_a_name = false;
                continue;
            }
            Kind::Between => {
                let first = matches!(
                    before,
                    None | Some(Kind::Between | Kind::Open | Kind::Comma | Kind::Name)
                );
                // "-b" has nothing on its left.
                let is_a_sign = first && matches!(one.says.as_str(), "-" | "+" | "±" | "∓");
                if !is_a_sign {
                    apart(&mut out);
                }
                out.push_str(&one.says);
                if !is_a_sign && !tight {
                    out.push(' ');
                }
            }
            Kind::Comma => {
                out.push_str(&one.says);
                if !tight {
                    out.push(' ');
                }
            }
            Kind::Over => {
                let left = matches!(
                    before,
                    Some(Kind::One | Kind::Close | Kind::Over | Kind::Root | Kind::Up)
                );
                if after_a_name {
                    apart(&mut out);
                }
                match left || beside(next) {
                    true => out.push_str(&in_brackets(&one.says)),
                    false => out.push_str(&one.says),
                }
            }
            Kind::Root => {
                if after_a_name {
                    apart(&mut out);
                }
                // The root sign and what is under it come in one text, with a
                // zero character between them. See "sqrt" in command().
                let (sign, inside) = one.says.split_once('\u{0}').unwrap_or(("√", &one.says));
                out.push_str(sign);
                let closed = inside.starts_with('(');
                match !closed && matches!(next, Some(Kind::One | Kind::Up)) {
                    true => out.push_str(&in_brackets(inside)),
                    false => out.push_str(inside),
                }
            }
            Kind::Up => out.push_str(&one.says),
            Kind::Name | Kind::Text => {
                if matches!(
                    before,
                    Some(Kind::One | Kind::Close | Kind::Up | Kind::Name)
                ) {
                    apart(&mut out);
                }
                out.push_str(&one.says);
            }
            Kind::One => {
                if after_a_name || before == Some(Kind::Text) && one.says.len() > 1 {
                    apart(&mut out);
                }
                out.push_str(&one.says);
            }
            Kind::Open | Kind::Close => out.push_str(&one.says),
        }
        // A small sign behind a name still belongs to the name, so "sin" with a
        // raised 2 keeps the blank before what follows.
        after_a_name = one.kind == Kind::Name || after_a_name && one.kind == Kind::Up;
        before = Some(one.kind);
    }
    out.trim_end().to_string()
}

/// A power in small raised signs, for example for "2".
///
/// None when one of the letters has no such sign, or only one that a font may
/// not have. The caller then writes it with "^".
fn raised(says: &str) -> Option<String> {
    let one = |c: char| {
        Some(match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '+' => '⁺',
            '-' => '⁻',
            'n' => 'ⁿ',
            '°' => '°',
            '′' => '′',
            _ => return None,
        })
    };
    says.chars().map(one).collect()
}

/// An index in small lowered digits. None when `says` has anything else than
/// digits.
fn lowered(says: &str) -> Option<String> {
    let one = |c: char| {
        let digit = c.to_digit(10)?;
        char::from_u32('₀' as u32 + digit)
    };
    says.chars().map(one).collect()
}

// ============================================================================
// Internal Helpers: Names of Signs
// ============================================================================

/// Signs that stand between two things.
///
/// `name` is the LaTeX name without the "\". None when it is not one of these.
fn between(name: &str) -> Option<&'static str> {
    Some(match name {
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "div" => "÷",
        "cdot" | "ast" => "·",
        "neq" | "ne" => "≠",
        "leq" | "le" | "leqslant" => "≤",
        "geq" | "ge" | "geqslant" => "≥",
        "lt" => "<",
        "gt" => ">",
        "ll" => "≪",
        "gg" => "≫",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "~",
        "cong" => "≅",
        "propto" => "∝",
        "to" | "rightarrow" | "longrightarrow" | "mapsto" => "→",
        "leftarrow" | "gets" => "←",
        "Rightarrow" | "implies" | "Longrightarrow" => "⇒",
        "iff" | "Leftrightarrow" => "⇔",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "mid" => "|",
        "parallel" => "∥",
        "perp" => "⊥",
        _ => return None,
    })
}

/// Signs that are a thing by themselves.
///
/// `name` is the LaTeX name without the "\". None when it is not one of these.
fn sign(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "forall" => "∀",
        "exists" => "∃",
        "emptyset" | "varnothing" => "∅",
        "circ" | "degree" => "°",
        "prime" => "′",
        "ldots" | "dots" | "cdots" | "vdots" => "…",
        "angle" => "∠",
        "hbar" => "ħ",
        "ell" => "ℓ",
        "therefore" => "∴",
        "because" => "∵",
        "neg" | "lnot" => "¬",
        _ => return None,
    })
}

// ============================================================================
// Internal Helpers: Reading a Formula
// ============================================================================

/// Walks through a formula from left to right.
struct Reader<'a> {
    /// What was not read yet.
    left: &'a str,
    /// How many groups are open around the place where it reads.
    deep: usize,
}

impl<'a> Reader<'a> {
    /// Takes the next character away from what is left and returns it. None at
    /// the end.
    fn next(&mut self) -> Option<char> {
        let c = self.left.chars().next()?;
        self.left = &self.left[c.len_utf8()..];
        Some(c)
    }

    /// Steps over blanks and line ends.
    fn skip_spaces(&mut self) {
        self.left = self.left.trim_start();
    }

    /// All up to this sign, or to the end of what there is.
    ///
    /// With None as `until` it reads to the end. A "}" that it was not told to
    /// look for belongs to a group further out, so it stops in front of it.
    fn parts(&mut self, until: Option<char>) -> Vec<Part> {
        let mut all: Vec<Part> = Vec::new();
        self.deep += 1;
        // Nobody writes so many into each other. The functions call each other for
        // every group, so without a limit a strange text could use up the stack.
        while self.deep < 64 {
            let Some(c) = self.left.chars().next() else {
                break;
            };
            if Some(c) == until {
                self.next();
                break;
            }
            if c == '}' {
                break;
            }
            self.one(&mut all);
        }
        self.deep -= 1;
        all
    }

    /// `{a + b}`, `\pi` or the one sign that comes next.
    ///
    /// Returns its parts. The list is empty when nothing is left, or when the
    /// group around it ends here.
    fn group(&mut self) -> Vec<Part> {
        self.skip_spaces();
        match self.left.chars().next() {
            Some('{') => {
                self.next();
                self.parts(Some('}'))
            }
            None | Some('}') => Vec::new(),
            // Without brackets only one digit belongs to it: "\frac12" is one
            // half.
            Some(c) if c.is_ascii_digit() => {
                self.next();
                vec![part(Kind::One, c)]
            }
            Some(_) => {
                let mut one = Vec::new();
                self.one(&mut one);
                one
            }
        }
    }

    /// `{as it is}`, for words.
    ///
    /// Returns the text as it is, without brackets inside it. Without a "{" the
    /// next part is taken.
    fn words(&mut self) -> String {
        self.skip_spaces();
        let Some(inside) = self.left.strip_prefix('{') else {
            return written(&self.group(), false);
        };
        let mut depth = 1;
        let end = inside.find(|c| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            depth == 0
        });
        let end = end.unwrap_or(inside.len());
        self.left = inside[end..].strip_prefix('}').unwrap_or_default();
        let words = inside[..end].replace(['{', '}'], "");
        // In LaTeX these signs need a "\" in front. A reader does not.
        ["\\%", "\\$", "\\&", "\\#", "\\_"]
            .iter()
            .fold(words, |words, sign| words.replace(sign, &sign[1..]))
    }

    /// Reads one thing, from one sign up to a whole group or command, and adds
    /// its parts to `all`.
    fn one(&mut self, all: &mut Vec<Part>) {
        let Some(c) = self.next() else {
            return;
        };
        match c {
            '\\' => self.command(all),
            '{' => {
                let inside = self.parts(Some('}'));
                all.extend(inside);
            }
            '^' => {
                let up = self.group();
                self.put_up(all, &up);
            }
            '_' => {
                let down = self.group();
                self.put_down(all, &down);
            }
            '\'' => all.push(part(Kind::Up, "′")),
            // Where the lines of several stand under each other.
            '&' => all.push(part(Kind::Space, " ")),
            '~' => all.push(part(Kind::Space, "  ")),
            c if c.is_whitespace() => all.push(part(Kind::Space, " ")),
            '=' | '+' | '-' | '<' | '>' | '/' | '*' | '\u{2212}' => {
                let says = match c {
                    '*' => "·".to_string(),
                    '\u{2212}' => "-".to_string(),
                    c => c.to_string(),
                };
                all.push(part(Kind::Between, says));
            }
            '(' | '[' => all.push(part(Kind::Open, c)),
            ')' | ']' => all.push(part(Kind::Close, c)),
            ',' | ';' | ':' => all.push(part(Kind::Comma, c)),
            c if c.is_ascii_digit() => {
                // A dot or a comma belongs to a number only when another digit
                // follows: "1,200.50" is one number, "x_1, x_2" is not.
                let more = self.left;
                let mut end = 0;
                for (at, c) in more.char_indices() {
                    let goes_on = c.is_ascii_digit()
                        || matches!(c, '.' | ',')
                            && more[at + 1..].starts_with(|c: char| c.is_ascii_digit());
                    if !goes_on {
                        break;
                    }
                    end = at + 1;
                }
                all.push(part(Kind::One, [&c.to_string(), &more[..end]].concat()));
                self.left = &more[end..];
            }
            c => all.push(part(Kind::One, c)),
        }
    }

    /// Adds `up` as a power behind the last part. Behind a sum or an integral
    /// that has its lower limit, it becomes the upper limit.
    fn put_up(&self, all: &mut Vec<Part>, up: &[Part]) {
        let says = written(up, true);
        // From here to there: "[0 to 1]" behind the integral sign. put_down()
        // wrote "[0]", and that is opened again for the rest.
        if let Some(last) = all.last_mut().filter(|last| last.says.ends_with(']')) {
            if last.kind == Kind::Name {
                last.says.truncate(last.says.len() - 1);
                last.says.push_str(&format!(" to {says}]"));
                return;
            }
        }
        let says = match raised(&says) {
            Some(raised) => raised,
            None if is_several(up) || is_a_sum(up) => format!("^({says})"),
            None => format!("^{says}"),
        };
        all.push(part(Kind::Up, says));
    }

    /// Adds `down` as an index behind the last part. Behind a sum, an integral
    /// or "lim" it becomes the lower limit, in square brackets.
    fn put_down(&self, all: &mut Vec<Part>, down: &[Part]) {
        if let Some(last) = all.last_mut() {
            let takes_limits = ["Σ", "Π", "∫", "∬", "∮", "lim", "max", "min"];
            if last.kind == Kind::Name && takes_limits.contains(&&*last.says) {
                last.says.push_str(&format!("[{}]", written(down, false)));
                return;
            }
        }
        let says = written(down, true);
        let says = match lowered(&says) {
            Some(lowered) => lowered,
            None if is_a_sum(down) => format!("_({says})"),
            None => format!("_{says}"),
        };
        all.push(part(Kind::Up, says));
    }

    /// Reads one command, the "\" before it is already gone, and adds what it
    /// stands for to `all`.
    fn command(&mut self, all: &mut Vec<Part>) {
        let end = self
            .left
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(self.left.len());
        // No letter behind the "\": a single sign like "\," or "\{".
        if end == 0 {
            match self.next() {
                Some('\\') => all.push(part(Kind::Line, "")),
                Some(',' | '!') => {}
                Some(' ' | ';' | ':') => all.push(part(Kind::Space, "  ")),
                Some(c @ ('{' | '(' | '[')) => all.push(part(Kind::Open, c)),
                Some(c @ ('}' | ')' | ']')) => all.push(part(Kind::Close, c)),
                Some('|') => all.push(part(Kind::One, "‖")),
                Some('%') => all.push(part(Kind::Up, "%")),
                Some(c) => all.push(part(Kind::One, c)),
                None => {}
            }
            return;
        }
        let name = &self.left[..end];
        self.left = &self.left[end..];
        // A `return` with a value of type () is short for doing it and leaving.
        if let Some(says) = between(name) {
            return all.push(part(Kind::Between, says));
        }
        if let Some(says) = sign(name) {
            return all.push(part(Kind::One, says));
        }
        match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                // The two groups are read in this order because the text has
                // them so. A top like "sin x" gets brackets too, else the "/"
                // would seem to belong to x alone.
                let (top, under) = (self.group(), self.group());
                let of_a_name = top.len() > 1 && top.iter().any(|p| p.kind == Kind::Name);
                let several = (is_a_sum(&top) || of_a_name, is_several(&under));
                let (top, under) = (written(&top, false), written(&under, false));
                all.push(part(
                    Kind::Over,
                    match several {
                        (false, false) => [&*top, "/", &under].concat(),
                        (true, false) => [&in_brackets(&top), " / ", &under].concat(),
                        (false, true) => [&*top, " / ", &in_brackets(&under)].concat(),
                        (true, true) => [in_brackets(&top), in_brackets(&under)].join(" / "),
                    },
                ));
            }
            "sqrt" => {
                let mut root = "√".to_string();
                if let Some(inside) = self.left.strip_prefix('[') {
                    self.left = inside;
                    let which = written(&self.parts(Some(']')), true);
                    root = match (which.as_str(), raised(&which)) {
                        ("2", _) => root,
                        ("3", _) => "∛".into(),
                        ("4", _) => "∜".into(),
                        (_, Some(raised)) => raised + "√",
                        _ => format!("({which})√"),
                    };
                }
                let of = self.group();
                let says = written(&of, false);
                let says = match is_several(&of) || of.iter().any(|p| p.kind == Kind::Up) {
                    true => in_brackets(&says),
                    false => says,
                };
                // The zero character can not come from the formula's meaning,
                // so written() can split the text there again.
                all.push(part(Kind::Root, format!("{root}\u{0}{says}")));
            }
            "text" | "textbf" | "textit" | "textrm" | "mathrm" | "mathbf" | "mathit" | "mathsf"
            | "operatorname" | "boldsymbol" | "mbox" => {
                let words = self.words();
                let one = words.chars().count() == 1;
                let kind = match name {
                    _ if one => Kind::One,
                    "operatorname" => Kind::Name,
                    _ => Kind::Text,
                };
                let spaced = words.starts_with(' ');
                if spaced {
                    all.push(part(Kind::Space, "  "));
                }
                all.push(part(kind, words.trim()));
                if words.trim() != words && words.ends_with(' ') {
                    all.push(part(Kind::Space, "  "));
                }
            }
            "mathbb" => {
                let which = self.words();
                all.push(part(
                    Kind::One,
                    match which.as_str() {
                        "R" => "ℝ",
                        "N" => "ℕ",
                        "Z" => "ℤ",
                        "Q" => "ℚ",
                        "C" => "ℂ",
                        other => other,
                    },
                ));
            }
            "boxed" | "displaystyle" | "textstyle" | "mathcal" | "phantom" => {
                if name == "boxed" || name == "mathcal" {
                    let inside = self.group();
                    all.extend(inside);
                }
            }
            "sum" => all.push(part(Kind::Name, "Σ")),
            "prod" => all.push(part(Kind::Name, "Π")),
            "int" => all.push(part(Kind::Name, "∫")),
            "iint" => all.push(part(Kind::Name, "∬")),
            "oint" => all.push(part(Kind::Name, "∮")),
            "limits" | "nolimits" | "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "Bigl"
            | "Bigr" | "bigg" | "Bigg" | "nonumber" => {
                // "\left." closes nothing that can be seen.
                if matches!(name, "left" | "right") {
                    self.left = self.left.strip_prefix('.').unwrap_or(self.left);
                }
            }
            "quad" | "qquad" => all.push(part(Kind::Space, "  ")),
            "lvert" | "rvert" | "vert" => all.push(part(Kind::One, "|")),
            "lVert" | "rVert" | "Vert" => all.push(part(Kind::One, "‖")),
            "langle" => all.push(part(Kind::Open, "⟨")),
            "rangle" => all.push(part(Kind::Close, "⟩")),
            "lfloor" => all.push(part(Kind::Open, "⌊")),
            "rfloor" => all.push(part(Kind::Close, "⌋")),
            "lceil" => all.push(part(Kind::Open, "⌈")),
            "rceil" => all.push(part(Kind::Close, "⌉")),
            "binom" | "dbinom" | "tbinom" => {
                let (of, some) = (self.group(), self.group());
                let (of, some) = (written(&of, false), written(&some, false));
                all.push(part(
                    Kind::One,
                    ["C", &in_brackets(&[of, some].join(", "))].concat(),
                ));
            }
            // A bar, a hat, an arrow or a dot over one letter.
            "bar" | "overline" | "hat" | "widehat" | "vec" | "tilde" | "dot" => {
                let inside = written(&self.group(), false);
                let over = match name {
                    "bar" | "overline" => '\u{304}',
                    "hat" | "widehat" => '\u{302}',
                    "vec" => '\u{20d7}',
                    "tilde" => '\u{303}',
                    _ => '\u{307}',
                };
                let says = match inside.chars().count() {
                    1 => format!("{inside}{over}"),
                    _ => format!("{name}({inside})"),
                };
                all.push(part(Kind::One, says));
            }
            "begin" | "end" => {
                self.words();
            }
            "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
            | "sinh" | "cosh" | "tanh" | "log" | "ln" | "lg" | "exp" | "lim" | "max" | "min"
            | "sup" | "inf" | "det" | "gcd" | "mod" | "dim" | "ker" | "arg" | "deg" => {
                all.push(part(Kind::Name, name));
            }
            // It keeps its name, and what belongs to it.
            _ => {
                if self.left.starts_with('{') {
                    let inside = written(&self.group(), false);
                    return all.push(part(Kind::One, [name, &in_brackets(&inside)].concat()));
                }
                all.push(part(Kind::Name, name));
            }
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves for many formulas what is written for them.
    #[test]
    fn a_formula_reads_like_one_that_is_typed() {
        for (written, reads) in [
            (r"ax^2+bx+c=0", "ax² + bx + c = 0"),
            (r"a\neq0", "a ≠ 0"),
            (
                r"x=\frac{-b\pm\sqrt{b^2-4ac}}{2a}",
                "x = (-b ± √(b² - 4ac)) / (2a)",
            ),
            (r"\frac{1}{2}", "1/2"),
            (r"\frac12", "1/2"),
            // Beside a half, x is in no way under the line.
            (r"\frac{1}{2}x", "(1/2)x"),
            (r"\frac{1}{2x}", "1 / (2x)"),
            (r"\frac{a}{b+c}", "a / (b + c)"),
            (r"\frac{a+b}{c}", "(a + b) / c"),
            (r"\frac{\frac{a}{b}}{c}", "(a/b) / c"),
            (r"\frac{a}{\frac{b}{c}}", "a / (b/c)"),
            (r"\frac{1}{a(b+c)}", "1 / (a(b + c))"),
            (r"\left(\frac{a}{b}\right)^2", "(a/b)²"),
            (r"\frac{a}{b}^2", "(a/b)²"),
            (r"\sqrt2", "√2"),
            (r"\sqrt{2}x", "√(2)x"),
            (r"2\sqrt{3}", "2√3"),
            (r"\sqrt{x^2}", "√(x²)"),
            (r"\sqrt[3]{8}", "∛8"),
            (r"\sqrt[5]{a+b}", "⁵√(a + b)"),
            (r"e^{i\pi}+1=0", "e^(iπ) + 1 = 0"),
            (r"x^{n+1}", "xⁿ⁺¹"),
            (r"x^{-1}", "x⁻¹"),
            (r"2^{x+y}", "2^(x+y)"),
            (r"x_1, x_2", "x₁, x₂"),
            (r"v_{max}", "v_max"),
            (r"a_{i+1}", "a_(i+1)"),
            (r"\sum_{i=1}^{n} i", "Σ[i = 1 to n] i"),
            (r"\int_0^1 x^2\,dx", "∫[0 to 1] x²dx"),
            (
                r"\lim_{x\to 0}\frac{\sin x}{x}=1",
                "lim[x → 0] (sin x) / x = 1",
            ),
            (r"\sin^2\theta+\cos^2\theta=1", "sin² θ + cos² θ = 1"),
            (r"\bar{x}=\frac{\sum x}{n}", "x̄ = (Σ x) / n"),
            (r"90^\circ", "90°"),
            (r"50\%", "50%"),
            (r"A=\pi r^2", "A = πr²"),
            (
                r"v=\frac{\text{distance}}{\text{time}}",
                "v = distance/time",
            ),
            (r"x>0 \text{ and } y<0", "x > 0 and y < 0"),
            (r"P(A\mid B)", "P(A | B)"),
            (r"x\in\mathbb{R}", "x ∈ ℝ"),
            (r"1,200.50+3", "1,200.50 + 3"),
            // What it has no sign for keeps its name, and what is in it.
            (r"\strange{a+b}", "strange(a + b)"),
            // Cut off in the middle, and still every bracket has its other.
            (r"\frac{a+b}{c+", "(a + b) / (c +)"),
        ] {
            assert_eq!(plain(written), reads, "{written}");
        }
    }

    /// Proves that formulas are found inside of sentences, in all four ways to
    /// mark them and without any mark.
    #[test]
    fn a_formula_is_found_in_what_is_said() {
        for (says, reads) in [
            (
                r"It has the form \(ax^2+bx+c=0\), where \(a\neq0\); use it.",
                "It has the form ax² + bx + c = 0, where a ≠ 0; use it.",
            ),
            ("So:\n\\[\nx=2\n\\]\nDone.", "So:\nx = 2\nDone."),
            ("$$a^2+b^2=c^2$$", "a² + b² = c²"),
            ("Here $x$ is $x^2=4$.", "Here x is x² = 4."),
            (r"That is \frac{1}{2} of it.", "That is 1/2 of it."),
            (
                "\\[\\begin{aligned}x&=1\\\\y&=2\\end{aligned}\\]",
                "x = 1\ny = 2",
            ),
        ] {
            assert_eq!(readable(says), reads);
        }
    }

    /// Cuts an answer into pieces of 1 to 11 letters. Proves that no raw LaTeX
    /// is ever shown and that the end is the same as for the whole text.
    #[test]
    fn a_formula_is_never_seen_half_written() {
        let whole =
            "Use \\(x^2\\) here.\n\\[\n\\frac{a}{b}\n\\]\n```\necho $A\n```\nDone, all of it.\n";
        for size in 1..12 {
            let mut pieces = InPieces::default();
            let mut seen = String::new();
            let letters: Vec<char> = whole.chars().collect();
            for piece in letters.chunks(size) {
                seen.push_str(&pieces.add(&piece.iter().collect::<String>()));
                assert!(!seen.contains(['\\', '^', '{']), "{seen}");
            }
            assert_eq!(seen, readable(whole), "in pieces of {size}");
        }
    }

    /// Proves that prices, paths, names of the shell and code stay as they are.
    #[test]
    fn what_is_no_formula_stays() {
        for says in [
            "It costs $5 and the other one $10.",
            "Between $5-$10, or $3=no.",
            "Look in C:\\Users\\nora\\frac.",
            "Type `echo $HOME \\(x^2\\)` for that.",
            "```\nA=$((2^3)); echo \"\\frac{1}{2}\" $A\n```",
            "```\nsed 's/\\(a\\)/b/'",
            "echo $PATH and $HOME",
        ] {
            assert_eq!(readable(says), says);
        }
    }

    /// Builds 2000 strange formulas. Proves that brackets are never lost and
    /// never added alone.
    #[test]
    fn brackets_always_come_in_twos() {
        // Made up of all that opens and closes, in any order.
        let bits = [
            "\\frac{", "}", "{", "\\sqrt{", "a+b", "^{", "_{", "\\left(", "\\right)", "2x", "\\pm",
        ];
        let mut seed = 7_u32;
        for _ in 0..2000 {
            let mut text = String::new();
            for _ in 0..9 {
                // A simple formula for random numbers. The start is fixed, so a
                // failure can be seen again in the next run.
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                text.push_str(bits[(seed >> 16) as usize % bits.len()]);
            }
            // These two commands write a bracket of their own, so they may
            // differ.
            let given =
                text.matches("\\left(").count() as i32 - text.matches("\\right)").count() as i32;
            let reads = plain(&text);
            let count = |c: char| reads.matches(c).count() as i32;
            assert_eq!(count('(') - count(')'), given, "{text} => {reads}");
        }
    }
}

// END OF FILE
