// ============================================================================
// File: talkos-core/src/core/exec/lexer.rs
// Module: Bash Lexer
// ----------------------------------------------------------------------------
// PURPOSE (ST-1104)
// --------
// Splits a bash command line into the simple commands inside it, so the safety
// classifier can look at each one. It understands quoting, pipes, lists,
// redirects, substitutions and the common keywords.
//
// It does not try to be bash. Anything it cannot read with confidence is an
// error, and the classifier treats an error as "ask first".
// ============================================================================

/// One word of a command, with quotes and escapes removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// Bash would change this word before using it: a variable, a glob, a
    /// leading tilde or a substitution, outside of quotes that prevent it.
    pub expands: bool,
}

/// An output redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub target: Word,
    pub append: bool,
}

/// A command with its arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Command {
    /// Leading `NAME=value` words. Only the names are kept.
    pub assignments: Vec<String>,
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
    /// Reads the output of the command before it.
    pub piped_into: bool,
    /// Ends in `&`.
    pub background: bool,
}

impl Command {
    /// The program name without its folder.
    pub fn name(&self) -> Option<&str> {
        self.words
            .first()
            .map(|w| w.text.rsplit('/').next().unwrap_or(&w.text))
    }

    fn is_empty(&self) -> bool {
        self.words.is_empty() && self.assignments.is_empty() && self.redirects.is_empty()
    }
}

/// Everything found in a command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub commands: Vec<Command>,
    /// The text inside every `$(...)`, `` `...` ``, `<(...)` and `>(...)`.
    pub substitutions: Vec<String>,
    pub defines_function: bool,
    /// The names that get a value on their own (`x=1;`) or in a loop, for
    /// everything that comes after.
    pub sets: Vec<String>,
    /// What stands after a `<`.
    pub reads: Vec<Word>,
}

/// Words that introduce a command rather than being one.
const PREFIX_KEYWORDS: &[&str] = &[
    "if", "then", "elif", "else", "while", "until", "do", "!", "{", "}", "fi", "done",
];

/// Parse a command line, or say in a few words why it can't be read.
pub fn parse(input: &str) -> Result<Script, &'static str> {
    Lexer {
        chars: input.chars().collect(),
        pos: 0,
        script: Script::default(),
        current: Command::default(),
        loop_header: false,
        loop_named: false,
    }
    .run()
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    script: Script,
    current: Command,
    /// Inside `for x in a b c`, where the words are data and not a command.
    loop_header: bool,
    /// The first word after `for` was read: the name.
    loop_named: bool,
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn finish_command(&mut self, next_is_piped: bool) {
        let done = std::mem::take(&mut self.current);
        self.loop_header = false;
        self.current.piped_into = next_is_piped;
        if done.words.is_empty() {
            self.script.sets.extend(done.assignments.iter().cloned());
        }
        if !done.is_empty() {
            self.script.commands.push(done);
        }
    }

    fn run(mut self) -> Result<Script, &'static str> {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' => self.pos += 1,
                '\\' if self.peek_at(1) == Some('\n') => self.pos += 2,
                '#' => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.pos += 1;
                    }
                }
                '\n' | ';' => {
                    self.pos += 1;
                    if self.peek() == Some(';') {
                        return Err("it uses a case statement");
                    }
                    self.finish_command(false);
                }
                '&' if self.peek_at(1) == Some('&') => {
                    self.pos += 2;
                    self.finish_command(false);
                }
                '&' if self.peek_at(1) == Some('>') => {
                    self.pos += 1;
                    self.redirect_out()?;
                }
                '&' => {
                    self.pos += 1;
                    self.current.background = true;
                    self.finish_command(false);
                }
                '|' => {
                    self.pos += 1;
                    let is_or = self.peek() == Some('|');
                    if is_or || self.peek() == Some('&') {
                        self.pos += 1;
                    }
                    self.finish_command(!is_or);
                }
                '(' => {
                    self.pos += 1;
                    if self.peek() == Some('(') {
                        return Err("it uses shell arithmetic");
                    }
                    if !self.current.is_empty() {
                        // name() — a function definition.
                        if self.peek() == Some(')') {
                            self.pos += 1;
                            self.script.defines_function = true;
                            self.current = Command::default();
                        } else {
                            return Err("it has an unexpected bracket");
                        }
                    }
                }
                ')' => {
                    self.pos += 1;
                    self.finish_command(false);
                }
                '>' => self.redirect_out()?,
                '<' => self.redirect_in()?,
                _ => self.word()?,
            }
        }
        self.finish_command(false);
        Ok(self.script)
    }

    /// At `>`: handles `>`, `>>`, `>|`, `>&N` and `>(...)`.
    fn redirect_out(&mut self) -> Result<(), &'static str> {
        self.pos += 1;
        if self.peek() == Some('(') {
            self.pos += 1;
            return self.substitution(')');
        }
        let append = self.peek() == Some('>');
        if append || self.peek() == Some('|') {
            self.pos += 1;
        }
        if self.peek() == Some('&') {
            self.pos += 1;
            if self.peek().is_some_and(|c| c.is_ascii_digit() || c == '-') {
                self.pos += 1;
                return Ok(());
            }
        }
        let target = self.redirect_target()?;
        self.current.redirects.push(Redirect { target, append });
        Ok(())
    }

    /// At `<`: input redirects are harmless, but their words must be consumed.
    fn redirect_in(&mut self) -> Result<(), &'static str> {
        self.pos += 1;
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                self.substitution(')')
            }
            Some('<') if self.peek_at(1) == Some('<') => {
                self.pos += 2;
                self.redirect_target().map(|_| ())
            }
            Some('<') => Err("it uses a here-document"),
            Some('>') => Err("it opens a file for reading and writing"),
            Some('&') => {
                self.pos += 2;
                Ok(())
            }
            _ => {
                let word = self.redirect_target()?;
                self.script.reads.push(word);
                Ok(())
            }
        }
    }

    fn redirect_target(&mut self) -> Result<Word, &'static str> {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.pos += 1;
        }
        let (word, _) = self.read_word()?;
        if word.text.is_empty() {
            return Err("a redirect has no file");
        }
        Ok(word)
    }

    /// Read one word and file it as an assignment, keyword or argument.
    fn word(&mut self) -> Result<(), &'static str> {
        let (word, quoted) = self.read_word()?;
        if self.loop_header {
            if !self.loop_named {
                self.script.sets.push(word.text);
                self.loop_named = true;
            }
            return Ok(());
        }
        // `2>` — the digit belongs to the redirect that follows.
        if !quoted
            && matches!(self.peek(), Some('>' | '<'))
            && !word.text.is_empty()
            && word.text.chars().all(|c| c.is_ascii_digit())
        {
            return Ok(());
        }
        if self.current.words.is_empty() && !quoted {
            match word.text.as_str() {
                "for" | "select" => {
                    self.loop_header = true;
                    self.loop_named = false;
                    return Ok(());
                }
                "case" => return Err("it uses a case statement"),
                "[[" => return Err("it uses a shell test"),
                "function" => return Err("it defines a shell function"),
                "coproc" => return Err("it starts a background process"),
                k if PREFIX_KEYWORDS.contains(&k) => return Ok(()),
                _ => {}
            }
        }
        if self.current.words.is_empty() {
            if let Some(name) = assignment_name(&word.text) {
                self.current.assignments.push(name.to_string());
                return Ok(());
            }
        }
        self.current.words.push(word);
        Ok(())
    }

    /// Read until unquoted whitespace or an operator. Also reports whether any
    /// part was quoted, because `"if"` is an ordinary word.
    fn read_word(&mut self) -> Result<(Word, bool), &'static str> {
        let mut text = String::new();
        let mut expands = false;
        let mut quoted = false;
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
                '\\' => {
                    quoted = true;
                    self.pos += 1;
                    match self.peek() {
                        Some('\n') => self.pos += 1,
                        Some(c) => {
                            text.push(c);
                            self.pos += 1;
                        }
                        None => return Err("it ends in a backslash"),
                    }
                }
                '\'' => {
                    quoted = true;
                    self.pos += 1;
                    loop {
                        match self.peek() {
                            Some('\'') => break,
                            Some(c) => text.push(c),
                            None => return Err("a quote isn't closed"),
                        }
                        self.pos += 1;
                    }
                    self.pos += 1;
                }
                '"' => {
                    quoted = true;
                    self.pos += 1;
                    self.double_quoted(&mut text, &mut expands)?;
                }
                '$' => self.dollar(&mut text, &mut expands)?,
                '`' => {
                    self.pos += 1;
                    self.substitution('`')?;
                    expands = true;
                    text.push_str("`...`");
                }
                '*' | '?' | '[' => {
                    // A lone [ is the test command, not a glob.
                    expands |= !(c == '[' && text.is_empty());
                    text.push(c);
                    self.pos += 1;
                }
                '{' if text.is_empty() && matches!(self.peek_at(1), Some(' ' | '\n')) => {
                    text.push('{');
                    self.pos += 1;
                    break;
                }
                '{' | '~' => {
                    expands |= c == '{' || text.is_empty();
                    text.push(c);
                    self.pos += 1;
                }
                _ => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
        Ok((Word { text, expands }, quoted))
    }

    fn double_quoted(&mut self, text: &mut String, expands: &mut bool) -> Result<(), &'static str> {
        loop {
            match self.peek() {
                None => return Err("a quote isn't closed"),
                Some('"') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some('\\') => {
                    self.pos += 1;
                    match self.peek() {
                        Some(c @ ('"' | '\\' | '$' | '`')) => text.push(c),
                        Some('\n') => {}
                        Some(c) => {
                            text.push('\\');
                            text.push(c);
                        }
                        None => return Err("a quote isn't closed"),
                    }
                    self.pos += 1;
                }
                Some('$') => self.dollar(text, expands)?,
                Some('`') => {
                    self.pos += 1;
                    self.substitution('`')?;
                    *expands = true;
                    text.push_str("`...`");
                }
                Some(c) => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    /// At `$`: a variable, `${...}`, `$(...)` or a literal dollar sign.
    fn dollar(&mut self, text: &mut String, expands: &mut bool) -> Result<(), &'static str> {
        self.pos += 1;
        match self.peek() {
            Some('(') if self.peek_at(1) == Some('(') => {
                self.arithmetic()?;
                text.push_str("$((...))");
                *expands = true;
            }
            Some('(') => {
                self.pos += 1;
                self.substitution(')')?;
                text.push_str("$(...)");
                *expands = true;
            }
            Some('{') => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c != '}') {
                    self.pos += 1;
                }
                if self.peek().is_none() {
                    return Err("a bracket isn't closed");
                }
                let inner: String = self.chars[start..=self.pos].iter().collect();
                if inner.contains('(') || inner.contains('`') {
                    return Err("it runs a command inside a variable");
                }
                if works_something_out(&inner) {
                    return Err("it works something out inside a variable");
                }
                self.pos += 1;
                text.push('$');
                text.push_str(&inner);
                *expands = true;
            }
            Some('\'') => return Err("it uses escaped characters"),
            Some(c) if c.is_alphanumeric() || "_@*#?!$-".contains(c) => {
                text.push('$');
                *expands = true;
            }
            _ => text.push('$'),
        }
        Ok(())
    }

    /// At `((` of `$((a + 1))`. Sums only: with a command or an index inside,
    /// Bash may run something.
    fn arithmetic(&mut self) -> Result<(), &'static str> {
        const SUMS: &str = " \t_+-*/%()<>=!&|^~?:,$";
        let mut depth = 0;
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                '(' if self.chars.get(self.pos.wrapping_sub(2)) == Some(&'$') && depth > 0 => {
                    return Err("it uses shell arithmetic")
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return self.names_hold_numbers();
                    }
                }
                c if c.is_ascii_alphanumeric() || SUMS.contains(c) => {}
                _ => return Err("it uses shell arithmetic"),
            }
        }
        Err("a bracket isn't closed")
    }

    /// Bash works out what is in a name, and that may be a command in an
    /// index: `x='a[$(rm b)]'; echo $((x))`. So nothing here may put one there.
    fn names_hold_numbers(&self) -> Result<(), &'static str> {
        let all: String = self.chars.iter().collect();
        let all = all.replace("$((", "((");
        let index = all
            .split('[')
            .skip(1)
            .any(|after| !after.starts_with([' ', '[']) && !after.is_empty());
        let filled = [
            "=$(",
            "=`",
            "=\"$(",
            "=\"`",
            "read ",
            "printf -v",
            "mapfile",
            "$'",
        ]
        .iter()
        .any(|way| all.contains(way));
        match index || filled {
            true => Err("it uses shell arithmetic"),
            false => Ok(()),
        }
    }

    /// Collect the text up to the matching close, minding nesting and quotes.
    fn substitution(&mut self, close: char) -> Result<(), &'static str> {
        let start = self.pos;
        let mut depth = 1;
        let mut quote: Option<char> = None;
        while let Some(c) = self.peek() {
            match (quote, c) {
                (Some('\''), '\'') | (Some('"'), '"') => quote = None,
                (Some('\''), _) => {}
                (_, '\\') => self.pos += 1,
                (None, '\'' | '"') if close != '`' => quote = Some(c),
                (_, c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        let inner = self.chars[start..self.pos].iter().collect();
                        self.script.substitutions.push(inner);
                        self.pos += 1;
                        return Ok(());
                    }
                }
                (_, '(') if close == ')' => depth += 1,
                _ => {}
            }
            self.pos += 1;
        }
        Err("a bracket isn't closed")
    }
}

/// `NAME=value` or `NAME+=value` gives `NAME`.
/// Bash goes on from what is in a name here, and that may be a command:
/// `${x@P}`, `${!x}`, `${x:y}` and `${x[y]}`. Cutting a text, a value for when
/// there is none, and numbers are fine.
fn works_something_out(inner: &str) -> bool {
    let inner = inner.trim_start_matches('{').trim_end_matches('}');
    let inner = inner.strip_prefix('#').unwrap_or(inner);
    let end = inner
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(inner.len());
    let (name, rest) = inner.split_at(end);
    if name.is_empty() {
        // `${@}`, `${*}`, `${?}`
        return !["@", "*", "?", "$", ""].contains(&rest);
    }
    match rest.chars().next() {
        None | Some('%' | '#' | '/' | '^' | ',' | '-' | '+' | '=' | '?') => false,
        Some(':') => {
            let after = &rest[1..];
            let or = after.starts_with(['-', '+', '=', '?']);
            !or && !after
                .chars()
                .all(|c| c.is_ascii_digit() || " :-".contains(c))
        }
        Some('[') => {
            let index = rest[1..].split(']').next().unwrap_or_default();
            !(index == "@" || index == "*" || index.chars().all(|c| c.is_ascii_digit()))
        }
        _ => true,
    }
}

fn assignment_name(text: &str) -> Option<&str> {
    let (name, _) = text.split_once('=')?;
    let name = name.strip_suffix('+').unwrap_or(name);
    let mut chars = name.chars();
    let starts_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    (starts_ok && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(name)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn words(input: &str) -> Vec<Vec<String>> {
        parse(input)
            .unwrap()
            .commands
            .iter()
            .map(|c| c.words.iter().map(|w| w.text.clone()).collect())
            .collect()
    }

    #[test]
    fn splits_on_every_separator() {
        assert_eq!(
            words("a 1; b && c || d | e\nf"),
            vec![
                vec!["a", "1"],
                vec!["b"],
                vec!["c"],
                vec!["d"],
                vec!["e"],
                vec!["f"]
            ]
        );
    }

    #[test]
    fn removes_quotes_and_escapes() {
        assert_eq!(
            words(r#"echo 'a b' "c d" e\ f g"h"i"#),
            vec![vec!["echo", "a b", "c d", "e f", "ghi"]]
        );
    }

    #[test]
    fn quoted_operators_are_text() {
        assert_eq!(
            words("echo 'a; rm b' \"| c\""),
            vec![vec!["echo", "a; rm b", "| c"]]
        );
    }

    #[test]
    fn finds_nested_substitutions() {
        let s = parse("echo $(ls $(pwd)) \"$(date)\" `id`").unwrap();
        assert_eq!(s.substitutions, vec!["ls $(pwd)", "date", "id"]);
    }

    #[test]
    fn single_quotes_block_substitution() {
        assert!(parse("echo '$(rm x)'").unwrap().substitutions.is_empty());
    }

    #[test]
    fn redirects_are_separate_from_words() {
        let s = parse("cmd >out 2>>err 2>&1 <in &>both").unwrap();
        let c = &s.commands[0];
        assert_eq!(c.words.len(), 1);
        let targets: Vec<_> = c
            .redirects
            .iter()
            .map(|r| (r.target.text.as_str(), r.append))
            .collect();
        assert_eq!(
            targets,
            vec![("out", false), ("err", true), ("both", false)]
        );
    }

    #[test]
    fn marks_expansion() {
        let s = parse("rm $X ~/a '~' '$X' \"$X\" *.log plain").unwrap();
        let flags: Vec<bool> = s.commands[0].words[1..].iter().map(|w| w.expands).collect();
        assert_eq!(flags, vec![true, true, false, false, true, true, false]);
    }

    #[test]
    fn keywords_are_skipped() {
        assert_eq!(
            words("if true; then rm x; fi"),
            vec![vec!["true"], vec!["rm", "x"]]
        );
        assert_eq!(
            words("for f in a b; do cat $f; done"),
            vec![vec!["cat", "$f"]]
        );
        assert_eq!(words("\"if\" x"), vec![vec!["if", "x"]]);
    }

    #[test]
    fn assignments_are_kept_apart() {
        let s = parse("A=1 B=2 cmd C=3").unwrap();
        assert_eq!(s.commands[0].assignments, vec!["A", "B"]);
        assert_eq!(s.commands[0].words.len(), 2);
    }

    #[test]
    fn reads_a_plain_sum() {
        for sum in [
            "echo $((1+1))",
            "n=0; n=$((n + 1)); echo \"$n\"",
            "echo $(( (2+3) * 4 ))",
        ] {
            assert!(parse(sum).is_ok(), "{sum}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        for bad in [
            "echo 'x",
            "echo \"x",
            "echo $(x",
            "cat <<EOF\nx\nEOF",
            "case x in a) ;; esac",
            "echo $((1+$(rm a)))",
            "echo $((a[0]))",
            "x='a[$(rm b)]'; echo $((x))",
            "x=$(cat list); echo $((x + 1))",
            "echo $'\\x72m'",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should not parse");
        }
    }
}
