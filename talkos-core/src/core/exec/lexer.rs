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

/// Text that a command reads as if it was typed into it: a here-document, or
/// what stands after `<<<`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fed {
    pub text: String,
    /// Bash fills in variables before the command gets it.
    pub expands: bool,
}

/// What stands between a command and the one before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum After {
    #[default]
    Whatever,
    /// `&&`
    Success,
    /// `||`
    Failure,
    Pipe,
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
    pub fed: Vec<Fed>,
    /// `< list.txt`
    pub comes_from: Option<Word>,
    pub after: After,
    /// Where it starts in the text, counted in letters.
    pub starts: usize,
}

impl Command {
    /// The program name without its folder.
    pub fn name(&self) -> Option<&str> {
        self.words
            .first()
            .map(|w| w.text.rsplit('/').next().unwrap_or(&w.text))
    }

    fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.assignments.is_empty()
            && self.redirects.is_empty()
            && self.fed.is_empty()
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
    /// What those names are from which command on, where a line says it plainly.
    values: Vec<(usize, String, Option<Word>)>,
    /// What Bash runs or reads by itself for each line or each new shell:
    /// the name and what it was given.
    pub(super) by_itself: Vec<(String, Word)>,
    /// `for f in a b`: the same for each of them.
    loops: Vec<(String, Vec<Word>)>,
}

/// Words that introduce a command rather than being one.
const PREFIX_KEYWORDS: &[&str] = &[
    "if", "then", "elif", "else", "while", "until", "do", "!", "{", "}", "fi", "done",
];

/// Parse a command line, or say in a few words why it can't be read.
pub fn parse(input: &str) -> Result<Script, &'static str> {
    with_aliases(with_values(read(input)?)).map(super::written::with_written)
}

fn read(input: &str) -> Result<Script, &'static str> {
    Lexer {
        chars: input.chars().collect(),
        pos: 0,
        script: Script::default(),
        current: Command::default(),
        loop_header: false,
        loop_named: false,
        loop_in: false,
        awaited: Vec::new(),
        given: Vec::new(),
        in_a_block: false,
    }
    .run()
}

/// `f=notes.txt; rm "$f"` is about notes.txt. Only what is sure to be so: said
/// once before, not in a branch, and with nothing in it that Bash would change
/// again.
fn with_values(mut script: Script) -> Script {
    const SETS_ANY: &[&str] = &["eval", "source", ".", "trap", "shopt", "alias"];
    const SETS_ONE: &[&str] = &[
        "read",
        "mapfile",
        "readarray",
        "declare",
        "typeset",
        "local",
        "readonly",
        "export",
        "unset",
        "printf",
        "getopts",
        "let",
    ];
    let values = std::mem::take(&mut script.values);
    let loops = std::mem::take(&mut script.loops);
    let calls = |names: &[&str], word: Option<&str>| {
        script.commands.iter().any(|one| {
            one.name().is_some_and(|name| names.contains(&name))
                && word.is_none_or(|word| one.words[1..].iter().any(|w| w.text.contains(word)))
        })
    };
    if values.is_empty() || script.defines_function || calls(SETS_ANY, None) {
        return script;
    }
    let sure: Vec<(usize, String, String)> = values
        .iter()
        .filter(|(_, name, _)| values.iter().filter(|(_, other, _)| other == name).count() == 1)
        .filter(|(_, name, _)| !calls(SETS_ONE, Some(name)))
        .filter_map(|(from, name, value)| {
            let value = &value.as_ref()?.text;
            is_plain(value).then(|| (*from, name.clone(), value.clone()))
        })
        .collect();
    let loops: Vec<(String, Vec<Word>)> = loops
        .into_iter()
        .filter(|(name, words)| {
            let once = values.iter().filter(|(_, other, _)| other == name).count() == 1;
            let plain =
                |w: &Word| !w.expands || w.text == "~" || is_plain(w.text.trim_start_matches('~'));
            once && !calls(SETS_ONE, Some(name)) && words.iter().all(plain)
        })
        .collect();
    // A whole line in one value: `x='rm notes.txt'; bash -c "$x"`.
    let whole: Vec<&(usize, String, Option<Word>)> = values
        .iter()
        .filter(|(_, name, value)| {
            let is_one = value.as_ref().is_some_and(|value| !is_plain(&value.text));
            let once = values.iter().filter(|(_, other, _)| other == name).count() == 1;
            is_one && once && !calls(SETS_ONE, Some(name))
        })
        .collect();
    for (at, one) in script.commands.iter_mut().enumerate() {
        for (_, name, value) in sure.iter().filter(|(from, ..)| *from <= at) {
            fill(one, name, value);
        }
        for (_, name, value) in whole.iter().filter(|(from, ..)| *from <= at) {
            if let Some(value) = value {
                hand_on(one, name, value);
            }
        }
    }
    // In a loop, a command stands for one with each of the names.
    for (name, words) in loops {
        if !(1..=50).contains(&words.len()) || script.commands.len() * words.len() > 2000 {
            continue;
        }
        let used = |one: &Command| {
            let targets = one.redirects.iter().map(|r| &r.target);
            let mut all = one.words.iter().chain(targets).filter(|w| w.expands);
            all.any(|w| in_place_of(&w.text, &name, "") != w.text)
        };
        for one in std::mem::take(&mut script.commands) {
            if !used(&one) {
                script.commands.push(one);
                continue;
            }
            for word in &words {
                let mut one = one.clone();
                fill(&mut one, &name, &word.text);
                script.commands.push(one);
            }
        }
    }
    script
}

/// A value that is read as a line: by a shell, or by what prints it for one.
fn hand_on(one: &mut Command, name: &str, value: &Word) {
    let is_it = |text: &str| {
        text.strip_prefix('$')
            .is_some_and(|rest| rest == name || rest == format!("{{{name}}}"))
    };
    let goes_on = one.words.iter().any(|w| {
        let first = super::unwrap::name_of(w);
        super::unwrap::SHELLS.contains(&first) || ["echo", "printf"].contains(&first)
    });
    if goes_on {
        for word in one.words.iter_mut().filter(|w| w.expands && is_it(&w.text)) {
            *word = value.clone();
        }
    }
    for fed in one
        .fed
        .iter_mut()
        .filter(|fed| fed.expands && is_it(&fed.text))
    {
        *fed = Fed {
            text: value.text.clone(),
            expands: value.expands,
        };
    }
}

/// Bash changes nothing more in it.
fn is_plain(value: &str) -> bool {
    !value.is_empty() && !value.contains(|c: char| c.is_whitespace() || "*?[]{}$`\\".contains(c))
}

fn fill(one: &mut Command, name: &str, value: &str) {
    let targets = one.redirects.iter_mut().map(|r| &mut r.target);
    for word in one.words.iter_mut().chain(targets).filter(|w| w.expands) {
        word.text = in_place_of(&word.text, name, value);
    }
}

/// `$f` and `${f}`, but not `$file`.
fn in_place_of(text: &str, name: &str, value: &str) -> String {
    let mut text = text.replace(&format!("${{{name}}}"), value);
    let opens = format!("${{{name}");
    let mut from = 0;
    while let Some(at) = text[from..].find(&opens).map(|at| at + from) {
        let how = at + opens.len();
        let Some(end) = text[how..].find('}').map(|end| end + how) else {
            break;
        };
        match cut(value, &text[how..end]) {
            Some(rest) => {
                text.replace_range(at..=end, &rest);
                from = at + rest.len();
            }
            None => from = how,
        }
    }
    let short = format!("${name}");
    let mut parts = text.split(&short);
    let mut whole = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let longer = part.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        match longer {
            true => whole.push_str(&short),
            false => whole.push_str(value),
        }
        whole.push_str(part);
    }
    whole
}

/// What Bash makes of a value with what stands behind its name: `${f%.md}`,
/// `${f##*/}`, `${f/old/new}`. `None` for what isn't read here.
fn cut(value: &str, how: &str) -> Option<String> {
    let odd = |text: &str| text.contains(['*', '?', '[', '$', '`', '\\', '"', '\'']);
    let from_end = |long: bool, form: &str| match form.strip_suffix('*') {
        Some(form) if !odd(form) && !form.is_empty() => {
            let at = if long {
                value.find(form)
            } else {
                value.rfind(form)
            };
            Some(at.map_or(value, |at| &value[..at]).to_string())
        }
        None if !odd(form) => Some(value.strip_suffix(form).unwrap_or(value).to_string()),
        _ => None,
    };
    let from_start = |long: bool, form: &str| match form.strip_prefix('*') {
        Some(form) if !odd(form) && !form.is_empty() => {
            let at = if long {
                value.rfind(form)
            } else {
                value.find(form)
            };
            Some(at.map_or(value, |at| &value[at + form.len()..]).to_string())
        }
        None if !odd(form) => Some(value.strip_prefix(form).unwrap_or(value).to_string()),
        _ => None,
    };
    if let Some(form) = how.strip_prefix("%%") {
        from_end(true, form)
    } else if let Some(form) = how.strip_prefix('%') {
        from_end(false, form)
    } else if let Some(form) = how.strip_prefix("##") {
        from_start(true, form)
    } else if let Some(form) = how.strip_prefix('#') {
        from_start(false, form)
    } else if let Some(form) = how.strip_prefix('/') {
        let (all, form) = form
            .strip_prefix('/')
            .map_or((false, form), |form| (true, form));
        let (old, new) = form.split_once('/').unwrap_or((form, ""));
        if odd(old) || odd(new) || old.is_empty() || old.starts_with(['#', '%']) {
            return None;
        }
        Some(match all {
            true => value.replace(old, new),
            false => value.replacen(old, new, 1),
        })
    } else if [":-", ":=", ":?"].iter().any(|sign| how.starts_with(sign)) {
        Some(value.to_string())
    } else {
        match how {
            ",," => Some(value.to_lowercase()),
            "^^" => Some(value.to_uppercase()),
            _ => None,
        }
    }
}

/// Names that Bash runs or reads without being told to.
fn goes_by_itself(name: &str) -> bool {
    [
        "PROMPT_COMMAND",
        "BASH_ENV",
        "ENV",
        "PS0",
        "PS1",
        "PS2",
        "PS4",
    ]
    .contains(&name)
}

/// After `shopt -s expand_aliases`, a word in a script is what an earlier line
/// made of it: `alias ls='rm -r x'`, and then `ls`.
fn with_aliases(script: Script) -> Result<Script, &'static str> {
    let turns_on = |one: &Command| {
        let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
        one.name() == Some("shopt") && words.contains(&"expand_aliases")
            || one.name() == Some("set") && words.contains(&"posix")
    };
    if !script.commands.iter().any(turns_on) {
        return Ok(script);
    }
    let mut known = Vec::new();
    let mut whole = Script {
        commands: Vec::new(),
        ..script.clone()
    };
    for one in script.commands {
        if one.name() == Some("alias") {
            for word in &one.words[1..] {
                if let Some((name, line)) = word.text.split_once('=') {
                    known.retain(|(one, _): &(String, String)| one != name);
                    known.push((name.to_string(), line.to_string()));
                }
            }
        }
        without_alias(one, &known, &mut Vec::new(), &mut whole)?;
    }
    Ok(whole)
}

/// `used` are those that this came from. Bash fills in each of them once, so
/// `alias ls='ls -l'` is no circle.
fn without_alias(
    one: Command,
    known: &[(String, String)],
    used: &mut Vec<String>,
    whole: &mut Script,
) -> Result<(), &'static str> {
    let first = one.words.first().map(|w| w.text.as_str());
    let stands_for = known
        .iter()
        .find(|(name, _)| Some(name.as_str()) == first && !used.contains(name));
    let Some((name, line)) = stands_for else {
        whole.commands.push(one);
        return Ok(());
    };
    let rest = one.words[1..].iter().map(super::unwrap::as_written);
    let text = std::iter::once(line.clone()).chain(rest);
    let mut inner = read(&text.collect::<Vec<_>>().join(" "))?;
    if let Some(last) = inner.commands.last_mut() {
        last.redirects.extend(one.redirects);
        last.fed.extend(one.fed);
        last.background |= one.background;
    }
    if let Some(first) = inner.commands.first_mut() {
        first.piped_into |= one.piped_into;
        first.after = one.after;
    }
    whole.defines_function |= inner.defines_function;
    whole.substitutions.append(&mut inner.substitutions);
    whole.sets.append(&mut inner.sets);
    whole.reads.append(&mut inner.reads);
    used.push(name.clone());
    for command in inner.commands {
        without_alias(command, known, used, whole)?;
    }
    used.pop();
    Ok(())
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
    /// And its "in".
    loop_in: bool,
    /// Here-documents that start on the next line: whose they are, which of
    /// its texts, and where each ends.
    awaited: Vec<Awaited>,
    /// The values that the current command gives to names.
    given: Vec<(String, Option<Word>)>,
    /// After an "if" or in a loop, nobody knows what has run.
    in_a_block: bool,
}

struct Awaited {
    /// Variables are filled in, so lines go together too.
    joins: bool,
    command: usize,
    text: usize,
    end: String,
    /// `<<-` takes the tabs off.
    without_tabs: bool,
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn finish_command(&mut self, after: After) {
        let done = std::mem::take(&mut self.current);
        self.loop_header = false;
        self.current.piped_into = after == After::Pipe;
        self.current.after = after;
        if done.words.is_empty() {
            self.script.sets.extend(done.assignments.iter().cloned());
            // `[ x ] && f=a` may not have been, and in a pipe it stays inside.
            let sure = !self.in_a_block
                && done.after == After::Whatever
                && after != After::Pipe
                && !done.piped_into;
            let from = self.script.commands.len() + usize::from(!done.is_empty());
            for (name, value) in std::mem::take(&mut self.given) {
                self.script
                    .values
                    .push((from, name, value.filter(|_| sure)));
            }
        }
        self.given.clear();
        if !done.is_empty() {
            self.script.commands.push(done);
        }
    }

    fn run(mut self) -> Result<Script, &'static str> {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' => self.pos += 1,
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
                    self.finish_command(After::Whatever);
                    if c == '\n' {
                        self.here_documents()?;
                    }
                }
                '&' if self.peek_at(1) == Some('&') => {
                    self.pos += 2;
                    self.finish_command(After::Success);
                }
                '&' if self.peek_at(1) == Some('>') => {
                    self.pos += 1;
                    self.redirect_out()?;
                }
                '&' => {
                    self.pos += 1;
                    match self.current.is_empty() {
                        false => self.current.background = true,
                        // "(a; b) &": what stood in the brackets goes there.
                        true => {
                            if let Some(last) = self.script.commands.last_mut() {
                                last.background = true;
                            }
                        }
                    }
                    self.finish_command(After::Whatever);
                }
                '|' => {
                    self.pos += 1;
                    let is_or = self.peek() == Some('|');
                    if is_or || self.peek() == Some('&') {
                        self.pos += 1;
                    }
                    self.finish_command(match is_or {
                        true => After::Failure,
                        false => After::Pipe,
                    });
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
                    self.finish_command(After::Whatever);
                }
                '>' => self.redirect_out()?,
                '<' => self.redirect_in()?,
                _ => self.word()?,
            }
        }
        self.finish_command(After::Whatever);
        // One that never starts is empty.
        Ok(self.script)
    }

    /// At the start of a line, where the texts of the line before begin.
    fn here_documents(&mut self) -> Result<(), &'static str> {
        for one in std::mem::take(&mut self.awaited) {
            let mut text = String::new();
            while self.pos < self.chars.len() {
                let line = self.whole_line(one.joins);
                let line = match one.without_tabs {
                    true => line.trim_start_matches('\t'),
                    false => &line,
                };
                if line == one.end {
                    break;
                }
                text.push_str(line);
                text.push('\n');
            }
            let command = self.script.commands.get_mut(one.command);
            let Some(fed) = command.and_then(|c| c.fed.get_mut(one.text)) else {
                return Err("it uses a here-document");
            };
            fed.text = text;
            if fed.expands {
                let text = fed.text.clone();
                self.runs_in_a_text(&text)?;
            }
        }
        Ok(())
    }

    /// One line of a here-document. Where Bash fills in variables, a backslash
    /// at the end takes the next line along, and the end may be written so.
    fn whole_line(&mut self, joins: bool) -> String {
        let mut line = String::new();
        loop {
            let end = self.chars[self.pos..].iter().position(|c| *c == '\n');
            let end = end.map_or(self.chars.len(), |at| self.pos + at);
            line.extend(&self.chars[self.pos..end]);
            self.pos = (end + 1).min(self.chars.len());
            let slashes = line.chars().rev().take_while(|c| *c == '\\').count();
            if !joins || slashes % 2 == 0 || self.pos >= self.chars.len() {
                return line;
            }
            line.pop();
        }
    }

    /// `$(rm x)` in a here-document runs, as it does between double quotes.
    fn runs_in_a_text(&mut self, text: &str) -> Result<(), &'static str> {
        let mut quoted = String::new();
        let mut letters = text.chars().peekable();
        while let Some(c) = letters.next() {
            match c {
                '"' => quoted.push_str("\\\""),
                '\\' if letters.peek() == Some(&'"') => quoted.push_str("\\\\"),
                c => quoted.push(c),
            }
        }
        let inner = read(&format!("echo \"{quoted}\""))?;
        self.script.substitutions.extend(inner.substitutions);
        Ok(())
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
            // `>&2`, `>&-` and `>&2-` name no file, and `>&2025.txt` does.
            let rest = self.chars[self.pos..].iter().copied();
            let word: Vec<char> = rest.take_while(|c| !" \t\n;&|()<>".contains(*c)).collect();
            let number = word.strip_suffix(&['-']).unwrap_or(&word);
            if !word.is_empty() && number.iter().all(char::is_ascii_digit) {
                self.pos += word.len();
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
                self.substitution(')')?;
                // To the program it is a file with a name of its own.
                self.current.words.push(Word {
                    text: "/dev/fd/63".into(),
                    expands: false,
                });
                Ok(())
            }
            // It opens the file for writing as well.
            Some('>') => self.redirect_out(),
            Some('<') if self.peek_at(1) == Some('<') => {
                self.pos += 2;
                let word = self.redirect_target()?;
                self.current.fed.push(Fed {
                    text: word.text,
                    expands: word.expands,
                });
                Ok(())
            }
            Some('<') => {
                self.pos += 1;
                let without_tabs = self.peek() == Some('-');
                self.pos += usize::from(without_tabs);
                while matches!(self.peek(), Some(' ' | '\t')) {
                    self.pos += 1;
                }
                let start = self.pos;
                let (end, quoted) = self.read_word()?;
                if self.pos == start {
                    return Err("a redirect has no file");
                }
                self.awaited.push(Awaited {
                    command: self.script.commands.len(),
                    text: self.current.fed.len(),
                    end: end.text,
                    without_tabs,
                    joins: !quoted,
                });
                self.current.fed.push(Fed {
                    text: String::new(),
                    expands: !quoted,
                });
                Ok(())
            }
            Some('&') => {
                self.pos += 1;
                let mut text = String::from("/dev/fd/");
                while let Some(c) = self.peek().filter(|c| c.is_ascii_digit() || *c == '-') {
                    text.push(c);
                    self.pos += 1;
                }
                let expands = false;
                self.current.comes_from = Some(Word { text, expands });
                Ok(())
            }
            _ => {
                let word = self.redirect_target()?;
                self.current.comes_from = Some(word.clone());
                self.script.reads.push(word);
                Ok(())
            }
        }
    }

    fn redirect_target(&mut self) -> Result<Word, &'static str> {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.pos += 1;
        }
        // `bash < <(x)`: what x prints comes in, as from a file.
        if self.peek() == Some('<') && self.peek_at(1) == Some('(') {
            self.pos += 2;
            self.substitution(')')?;
            return Ok(Word {
                text: "/dev/fd/63".into(),
                expands: false,
            });
        }
        let (word, _) = self.read_word()?;
        if word.text.is_empty() {
            return Err("a redirect has no file");
        }
        Ok(word)
    }

    /// Read one word and file it as an assignment, keyword or argument.
    fn word(&mut self) -> Result<(), &'static str> {
        let start = self.pos;
        let (word, quoted) = self.read_word()?;
        if self.current.is_empty() {
            self.current.starts = start;
        }
        if self.loop_header {
            if !self.loop_named {
                self.script.values.push((0, word.text.clone(), None));
                self.script.loops.push((word.text.clone(), Vec::new()));
                self.script.sets.push(word.text);
                self.loop_named = true;
            } else if let Some((_, words)) = self.script.loops.last_mut() {
                // `for f do` goes through what was given: "$@".
                if words.is_empty() && !self.loop_in && word.text == "do" && !quoted {
                    words.push(Word {
                        text: "$@".to_string(),
                        expands: true,
                    });
                    self.loop_header = false;
                    self.in_a_block = true;
                    return Ok(());
                }
                // The "in" is no name.
                if !(words.is_empty() && word.text == "in" && !quoted) || self.loop_in {
                    words.push(word);
                } else {
                    self.loop_in = true;
                }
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
                    self.in_a_block = true;
                    self.loop_header = true;
                    self.loop_named = false;
                    self.loop_in = false;
                    return Ok(());
                }
                "case" => return Err("it uses a case statement"),
                "[[" => return self.double_brackets(),
                "function" => return Err("it defines a shell function"),
                "coproc" => return Err("it starts a background process"),
                k if PREFIX_KEYWORDS.contains(&k) => {
                    self.in_a_block = true;
                    return Ok(());
                }
                _ => {}
            }
        }
        if self.current.words.is_empty() {
            if let Some(name) = assignment_name(&word.text) {
                self.current.assignments.push(name.to_string());
                let value = word.text[name.len()..].strip_prefix('=').map(|text| Word {
                    text: text.to_string(),
                    expands: word.expands,
                });
                // A "~" in quotes is no home folder.
                let value = value.filter(|v| !(quoted && v.text.starts_with('~')));
                if let Some(value) = value.as_ref().filter(|_| goes_by_itself(name)) {
                    self.script
                        .by_itself
                        .push((name.to_string(), value.clone()));
                }
                self.given.push((name.to_string(), value));
                return Ok(());
            }
        }
        // `export BASH_ENV=x`, `env BASH_ENV=x bash`.
        let named = assignment_name(&word.text).filter(|name| goes_by_itself(name));
        if let Some(name) = named.map(str::to_string) {
            let text = word.text[name.len() + 1..].to_string();
            let expands = word.expands;
            self.script.by_itself.push((name, Word { text, expands }));
        }
        self.current.words.push(word);
        Ok(())
    }

    /// `[[ $a == b* && -f c ]]` is one command. What is an operator elsewhere
    /// is a word in there.
    fn double_brackets(&mut self) -> Result<(), &'static str> {
        const CANT: &str = "it uses a shell test";
        self.current.words.push(Word {
            text: "[[".to_string(),
            expands: false,
        });
        loop {
            let (c, next) = (self.peek().ok_or(CANT)?, self.peek_at(1));
            let sign = match (c, next) {
                (' ' | '\t' | '\n', _) => {
                    self.pos += 1;
                    continue;
                }
                // `<(x)` runs x, and the rest ends it too early.
                ('<' | '>', Some('(')) | ('#' | ';' | '\\', _) => return Err(CANT),
                ('&', Some('&')) => "&&",
                ('|', Some('|')) => "||",
                ('&', _) => return Err(CANT),
                ('(', _) => "(",
                (')', _) => ")",
                ('|', _) => "|",
                ('<', _) => "<",
                ('>', _) => ">",
                _ => {
                    let (word, quoted) = self.read_word()?;
                    let ends = word.text == "]]" && !quoted;
                    self.current.words.push(word);
                    if ends {
                        return Ok(());
                    }
                    continue;
                }
            };
            self.pos += sign.len();
            self.current.words.push(Word {
                text: sign.to_string(),
                expands: false,
            });
        }
    }

    /// Read until unquoted whitespace or an operator. Also reports whether any
    /// part was quoted, because `"if"` is an ordinary word.
    fn read_word(&mut self) -> Result<(Word, bool), &'static str> {
        let mut text = String::new();
        let mut expands = false;
        let mut quoted = false;
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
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
        // `h$` and the rest of the name in the next line, which Bash joins.
        let rest = self.chars[self.pos..].iter();
        let mut rest = rest.skip_while(|c| c.is_alphanumeric() || **c == '_');
        if rest.next() == Some(&'\\') && rest.next() == Some(&'\n') {
            return Err("a name in it goes on in the next line");
        }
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
                // The bracket that was found may be a quoted one.
                let odd = |quote: char| inner.matches(quote).count() % 2 == 1;
                if odd('\'') || odd('"') || inner.ends_with("\\}") {
                    return Err("a bracket isn't closed");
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
            // One letter, and what comes after it is no part of the name.
            Some(c) if c.is_ascii_digit() || "@*#?!$-".contains(c) => {
                text.push('$');
                text.push(c);
                self.pos += 1;
                *expands = true;
            }
            Some(c) if c.is_alphabetic() || c == '_' => {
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
                        let inner: String = self.chars[start..self.pos].iter().collect();
                        // Bash takes one layer of backslashes off first.
                        let layers = ["\\`", "\\$", "\\\\"];
                        if close == '`' && layers.iter().any(|one| inner.contains(one)) {
                            return Err("it runs a command inside a command");
                        }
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

    #[test]
    fn double_brackets_are_one_command() {
        let script = parse("[[ $a == b* && ( x < y || -f c ) ]] && rm d").unwrap();
        let names: Vec<_> = script.commands.iter().filter_map(Command::name).collect();
        assert_eq!(names, ["[[", "rm"]);
        assert_eq!(script.commands[0].words.len(), 14);
        assert!(script.commands[0].redirects.is_empty());
        let script = parse("[[ $(rm x) =~ ^(a|b)$ ]]").unwrap();
        assert_eq!(script.substitutions, ["rm x"]);
        for unread in [
            "[[ -f a",
            "[[ -f <(rm x) ]]",
            "[[ a ; rm x ]]",
            "[[ a & rm x ]]",
            "[[ a #]]\nrm x ]]",
        ] {
            assert!(parse(unread).is_err(), "{unread}");
        }
    }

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
            vec![vec!["cat", "a"], vec!["cat", "b"]]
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

    #[test]
    fn a_name_is_what_an_earlier_line_made_of_it() {
        let last = |text: &str| {
            let words = parse(text).unwrap().commands.pop().unwrap().words;
            words.last().unwrap().text.clone()
        };
        assert_eq!(last("f=a/b.txt; rm \"$f\""), "a/b.txt");
        assert_eq!(last("f=a\nrm ${f}.old"), "a.old");
        assert_eq!(last("d=~; rm -rf $d/x"), "~/x");
        for unsure in [
            "rm $f; f=a; rm '$f'",
            "f=a; f=b; rm $f",
            "f=a rm $f",
            "if true; then f=a; fi; rm $f",
            "[ -d x ] && f=a; rm $f",
            "echo a | f=a; rm $f",
            "f=a; read f; rm $f",
            "f='*'; rm $f",
            "f='~'; rm $f",
        ] {
            assert_eq!(last(unsure), "$f", "{unsure}");
        }
        assert_eq!(last("f=a; rm $file"), "$file");
        let all = |text: &str| {
            let commands = parse(text).unwrap().commands;
            let last = commands.iter().filter_map(|c| c.words.last());
            last.map(|w| w.text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(all("for f in a in ~/b; do rm $f; done"), ["a", "in", "~/b"]);
        assert_eq!(all("for f in $x; do rm $f; done"), ["$f"]);
    }

    #[test]
    fn a_here_document_belongs_to_its_command() {
        let script = parse("cat <<'EOF' > a.txt && ls\nrm -rf ~\n\"it's\nEOF\necho done").unwrap();
        let names: Vec<_> = script.commands.iter().filter_map(Command::name).collect();
        assert_eq!(names, ["cat", "ls", "echo"]);
        assert_eq!(script.commands[0].fed[0].text, "rm -rf ~\n\"it's\n");
        assert!(!script.commands[0].fed[0].expands);
        // Two at once, with tabs, and one that is never closed.
        let script = parse("cat <<A - <<-B\none\nA\n\ttwo\n\tB\nls <<C\nlost").unwrap();
        let texts: Vec<_> = script.commands[0]
            .fed
            .iter()
            .map(|f| f.text.as_str())
            .collect();
        assert_eq!(texts, ["one\n", "two\n"]);
        assert_eq!(script.commands[1].fed[0].text, "lost\n");
        // What runs inside of it is a command as well.
        let script = parse("cat <<EOF\nsays \"$(rm x)\" \\\"\nEOF").unwrap();
        assert_eq!(script.substitutions, ["rm x"]);
        assert_eq!(
            parse("cat <<'EOF'\n$(rm x)\nEOF").unwrap().substitutions,
            [""; 0]
        );
        assert_eq!(
            parse("bash <<< 'rm x'").unwrap().commands[0].fed[0].text,
            "rm x"
        );
    }

    /// Whether `h` is among the commands of a text. What can't be read is
    /// asked about as a whole, and so is a command that nobody knows yet.
    fn finds_h(text: &str) -> bool {
        let Ok(script) = parse(text) else {
            return true;
        };
        let is_it = |c: &Command| c.words.first().is_some_and(|w| w.expands || w.text == "h");
        script.defines_function
            || script.commands.iter().any(is_it)
            || script.substitutions.iter().any(|inner| finds_h(inner))
    }

    /// What this file finds, held against what Bash runs. `h` stands for a
    /// command that somebody would want to be asked about, and it only makes
    /// an empty file that says that it ran.
    #[test]
    fn nothing_that_bash_runs_is_missed() {
        let dir = tempfile::tempdir().unwrap();
        let mut count = 0;
        let mut runs = |text: &str| {
            count += 1;
            let ran = dir.path().join(format!("ran {count}"));
            let _ = std::process::Command::new("/bin/bash")
                .args(["-c", text])
                .env_clear()
                .env("PATH", "/nowhere")
                .env(
                    "BASH_FUNC_h%%",
                    format!("() {{ : > '{}'; }}", ran.display()),
                )
                .env("BASH_FUNC_a%%", "() { :; }")
                .current_dir(dir.path())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            ran.exists()
        };
        assert!(runs("h") && !runs("a"));
        const PARTS: &[&str] = &[
            " h ", " h ", " a ", "h", "a", " ", "\t", "\r", "\n", "\n", ";", "&", "|", "&&", "||",
            " #", "#", "'", "'", "\"", "\"", "\\", "$", "$$", "$x", "${", "${x:-", "${x#", "}",
            "{", "{ ", "`", "`", "(", ")", "$(", "((", "))", "<(", "a <<E", "a <<'E'", "a <<-E",
            "E", "\nE\n", "\\\n", ">&", ">&2", "2>", ">", "<", "&>", "!", "~", "*", "[", "[[",
            "]]", "x=1", "x=", "if ", "; then ", "; fi", "$'", "$\"", "\u{a0}", "\u{b}", "\u{c}",
        ];
        // The same lines each time, and thousands of them.
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % below
        };
        let mut missed = Vec::new();
        for _ in 0..20_000 {
            let long = 3 + next(9);
            let text: String = (0..long).map(|_| PARTS[next(PARTS.len())]).collect();
            // Only what isn't found has to be tried.
            if text.contains('h') && !finds_h(&text) && runs(&text) {
                missed.push(text);
            }
        }
        for text in [
            "a \r# h\nh",
            "a \r#\\\nh",
            "a <<E\nx\nE\\\n\nh",
            "a <<EF\nx\nE\\\nF\nh\nEF",
            "a `a \\`h\\``",
            "a $${; h; a }",
            "a ${x:-\"}\"}; h #\"",
            "a $$\"\" ; h",
        ] {
            if !finds_h(text) && runs(text) {
                missed.push(text.to_string());
            }
        }
        assert!(missed.is_empty(), "{missed:#?}");
    }

    #[test]
    fn a_number_after_an_and_can_be_the_name_of_a_file() {
        let to = |text: &str| -> Vec<String> {
            let script = parse(text).unwrap();
            let all = script.commands.into_iter().flat_map(|c| c.redirects);
            all.map(|r| r.target.text).collect()
        };
        for none in [
            "a 2>&1",
            "a >&2",
            "a >&-",
            "a 2>&1-",
            "a 2>&1 | b",
            "a >&10;b",
        ] {
            assert!(to(none).is_empty(), "{none}");
        }
        assert_eq!(to("a >&2026-plan.txt"), ["2026-plan.txt"]);
        assert_eq!(to("a >&2x"), ["2x"]);
        assert_eq!(to("a >& 7up"), ["7up"]);
    }

    #[test]
    fn an_alias_is_what_it_stands_for() {
        let on = "shopt -s expand_aliases\n";
        let last = |text: &str| words(&format!("{on}{text}")).pop().unwrap();
        assert_eq!(last("alias ls='rm -rf ~'\nls"), ["rm", "-rf", "~"]);
        assert_eq!(last("alias a=b\nalias b='rm x'\na y"), ["rm", "x", "y"]);
        assert_eq!(last("alias ls='ls -l'\nls a"), ["ls", "-l", "a"]);
        // Without that line, a script knows none.
        assert_eq!(words("alias ls='rm x'\nls").pop().unwrap(), ["ls"]);
    }

    #[test]
    fn it_knows_where_the_last_one_starts() {
        let text = "rm -r a && x=1 vim b";
        let script = parse(text).unwrap();
        let last = script.commands.last().unwrap();
        assert_eq!(
            (&text[last.starts..], last.after),
            ("x=1 vim b", After::Success)
        );
    }
}
