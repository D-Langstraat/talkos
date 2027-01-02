//! Whether a short Python program does nothing but look.
//!
//! A model likes to count, search and add up with ten lines of Python. That
//! is as harmless as `grep`, when nothing in it writes, starts or sends. So it
//! is read here word by word, and not as one text: "write" in a sentence that
//! it prints says nothing, and `os.remove` in an f-string says everything.
//!
//! This is a list of what is known to be fine. Whatever can't be followed, like
//! a name that is put together while it runs, counts as not known.

use std::collections::HashMap;
use std::path::Path;

/// What a program does, where every word of it could be followed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Does {
    /// It gives files a new name or place.
    pub moves: bool,
    /// The parts of Python that it brings in.
    imports: Vec<String>,
}

const MODULES: &[&str] = &[
    "csv",
    "os",
    "re",
    "json",
    "collections",
    "decimal",
    "datetime",
    "time",
    "glob",
    "pathlib",
    "math",
    "statistics",
    "sys",
    "itertools",
    "functools",
    "hashlib",
    "zipfile",
    "io",
    "string",
    "textwrap",
    "unicodedata",
    "fractions",
    "calendar",
    "configparser",
    "email",
    "html",
    "xml",
    "PIL",
    "openpyxl",
    "docx",
    "pypdf",
    "PyPDF2",
    "mutagen",
    "piexif",
    "struct",
    "codecs",
    "difflib",
    "operator",
    "typing",
    "urllib",
    // Only for moving, and nothing else in it is let through.
    "shutil",
];

/// What those bring in themselves.
const BEHIND_THEM: &[&str] = &[
    "abc",
    "ast",
    "asyncio",
    "base64",
    "binascii",
    "bisect",
    "bz2",
    "contextlib",
    "copy",
    "copyreg",
    "concurrent",
    "dataclasses",
    "defusedxml",
    "dis",
    "encodings",
    "enum",
    "errno",
    "fnmatch",
    "genericpath",
    "gzip",
    "heapq",
    "hmac",
    "http",
    "importlib",
    "inspect",
    "ipaddress",
    "keyword",
    "linecache",
    "locale",
    "logging",
    "lxml",
    "lzma",
    "numbers",
    "numpy",
    "opcode",
    "pickle",
    "platform",
    "posixpath",
    "pprint",
    "pydoc",
    "queue",
    "quopri",
    "random",
    "reprlib",
    "secrets",
    "select",
    "selectors",
    "shlex",
    "signal",
    "socket",
    "ssl",
    "stat",
    "subprocess",
    "tempfile",
    "threading",
    "token",
    "tokenize",
    "traceback",
    "types",
    "typing_extensions",
    "uuid",
    "warnings",
    "weakref",
    "zipimport",
    "zlib",
    "zoneinfo",
];

/// Modules that can do anything, and what is fine in them.
const ONLY_THESE: &[(&str, &[&str])] = &[
    (
        "os",
        &[
            "path",
            "walk",
            "fwalk",
            "listdir",
            "scandir",
            "getcwd",
            "chdir",
            "stat",
            "lstat",
            "statvfs",
            "environ",
            "getenv",
            "sep",
            "linesep",
            "extsep",
            "altsep",
            "pathsep",
            "curdir",
            "pardir",
            "devnull",
            "name",
            "uname",
            "readlink",
            "fspath",
            "fsencode",
            "fsdecode",
            "access",
            "F_OK",
            "R_OK",
            "W_OK",
            "X_OK",
            "getuid",
            "geteuid",
            "getgid",
            "getgroups",
            "getlogin",
            "getpid",
            "getppid",
            "cpu_count",
            "getloadavg",
            "get_terminal_size",
            "stat_result",
            "PathLike",
            "DirEntry",
            "error",
            "strerror",
            "rename",
            "renames",
            "replace",
            "makedirs",
            "mkdir",
        ],
    ),
    (
        "sys",
        &[
            "argv",
            "stdin",
            "stdout",
            "stderr",
            "exit",
            "version",
            "version_info",
            "maxsize",
            "maxunicode",
            "platform",
            "getsizeof",
            "byteorder",
            "executable",
            "float_info",
            "getdefaultencoding",
            "getfilesystemencoding",
            "getrecursionlimit",
            "setrecursionlimit",
            "set_int_max_str_digits",
        ],
    ),
    ("shutil", &["move"]),
    ("urllib", &["parse"]),
    (
        "piexif",
        &[
            "load",
            "ImageIFD",
            "ExifIFD",
            "GPSIFD",
            "InteropIFD",
            "TAGS",
            "TYPES",
            "helper",
        ],
    ),
];

/// Built into Python, and a way to everything.
const NEVER: &[&str] = &[
    "exec",
    "eval",
    "compile",
    "getattr",
    "setattr",
    "delattr",
    "globals",
    "locals",
    "vars",
    "input",
    "raw_input",
    "execfile",
    "breakpoint",
    "help",
    "builtins",
    "importlib",
    "subprocess",
    "socket",
    "ctypes",
    "posix",
    "runpy",
    "pty",
    "multiprocessing",
];

/// What files, folders and documents can do, besides being read.
const CHANGES: &[&str] = &[
    "write",
    "writelines",
    "write_text",
    "write_bytes",
    "writestr",
    "save",
    "save_workbook",
    "to_csv",
    "to_excel",
    "tofile",
    "touch",
    "mkstemp",
    "mkdtemp",
    "unlink",
    "remove",
    "rmdir",
    "removedirs",
    "rmtree",
    "truncate",
    "symlink",
    "symlink_to",
    "hardlink_to",
    "link_to",
    "chmod",
    "lchmod",
    "chown",
    "lchown",
    "utime",
    "extract",
    "extractall",
    "system",
    "popen",
    "kill",
    "fork",
    "move_into",
    "copy_into",
    "delete",
    "transplant",
    "show",
    "open_code",
    "FileIO",
    "PyZipFile",
    // Reached through a module that works with it, like `zipfile.bz2.BZ2File`.
    "BZ2File",
    "LZMAFile",
    "GzipFile",
    "PdfWriter",
    "PdfMerger",
    "PdfFileWriter",
    "PdfFileMerger",
    "ImageShow",
    "ImageGrab",
    "ImageMath",
    "redirect_stdout",
    "redirect_stderr",
    // `zipfile.main(["-e", "a.zip", "b"])` unpacks, as its command does.
    "main",
    // These get at something by a name that is only a text.
    "modules",
    "attrgetter",
    "methodcaller",
    "get_type_hints",
    "ForwardRef",
    "evaluate_forward_ref",
    "singledispatch",
    "singledispatchmethod",
];

/// Names with a "_" in front that only tell something.
const HIDDEN_AND_FINE: &[&str] = &[
    "__name__",
    "__file__",
    "__doc__",
    "__init__",
    "__version__",
    "_replace",
    "_asdict",
    "_fields",
    "_getexif",
];

/// Whether all that this program does is look.
pub fn only_reads(code: &str) -> bool {
    follow(code).is_some_and(|does| !does.moves)
}

/// What it does, or `None` when it does more than looking and moving, or when
/// some of it can't be followed.
pub fn follow(code: &str) -> Option<Does> {
    let mut words = Vec::new();
    read(code, false, &mut words)?;
    let (does, real) = brought_in(&mut words)?;
    Reader { words, real, does }.go()
}

impl Does {
    /// Two programs, of which each does its part.
    pub fn and(&mut self, other: Self) {
        self.moves |= other.moves;
        self.imports.extend(other.imports);
    }

    /// Python looks for its own parts in the folder it starts in first. A
    /// `csv.py` that lies there runs in place of the real one.
    pub fn is_misled_in(&self, folder: &Path) -> bool {
        let Some(all) = std::fs::read_dir(folder)
            .ok()
            .filter(|_| !self.imports.is_empty())
        else {
            return false;
        };
        all.flatten().any(|one| {
            let name = one.file_name().to_string_lossy().into_owned();
            let (first, rest) = name.split_once('.').unwrap_or((&name, ""));
            let is_a_part = MODULES.contains(&first) || BEHIND_THEM.contains(&first);
            let runs = ["py", "pyc", "so"]
                .iter()
                .any(|ending| rest.ends_with(ending))
                || rest.is_empty() && one.path().join("__init__.py").exists();
            is_a_part && runs
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Name(String),
    Number,
    /// What stands between quotes, where that is all there is to it.
    Text(Option<String>),
    Sign(char),
    /// The end of a line that ends something.
    Line,
}

/// Cut a program into its words. `inside` is for what stands between the
/// braces of an f-string.
fn read(code: &str, inside: bool, words: &mut Vec<Piece>) -> Option<()> {
    const SIGNS: &str = "+-*/%@&|^~<>=!.,:;()[]{}";
    let all: Vec<char> = code.chars().collect();
    let letter = |at: usize| all.get(at).copied();
    let mut open: Vec<char> = Vec::new();
    let (mut at, mut line) = (0, 1);
    while let Some(c) = letter(at) {
        match c {
            ' ' | '\t' => at += 1,
            '\r' if letter(at + 1) == Some('\n') => at += 1,
            '\n' => {
                if open.is_empty() && !inside {
                    words.push(Piece::Line);
                }
                line += 1;
                at += 1;
            }
            '\\' if letter(at + 1) == Some('\n') => at += 2,
            '#' if !inside => {
                let end = all[at..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(all.len(), |n| at + n);
                let said: String = all[at..end].iter().collect();
                // "# coding: utf-7": all the rest would mean something else.
                let other = line <= 2 && said.contains("coding") && !said.contains("utf-8");
                if other || said.trim_end_matches('\r').contains('\r') {
                    return None;
                }
                at = end;
            }
            '"' | '\'' => at = text_at(&all, at, "", &mut line, words)?,
            '0'..='9' => {
                words.push(Piece::Number);
                at = after_the_number(&all, at);
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let goes_on = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                let name: String = all[at..].iter().take_while(|c| goes_on(c)).collect();
                at += name.len();
                let before = name.to_lowercase();
                let before_a_text = ["r", "b", "u", "f", "t", "br", "rb", "fr", "rf", "tr", "rt"]
                    .contains(&before.as_str());
                if before_a_text && matches!(letter(at), Some('"' | '\'')) {
                    at = text_at(&all, at, &before, &mut line, words)?;
                } else {
                    words.push(Piece::Name(name));
                }
            }
            c if SIGNS.contains(c) => {
                match c {
                    '(' => open.push(')'),
                    '[' => open.push(']'),
                    '{' => open.push('}'),
                    ')' | ']' | '}' if open.pop() != Some(c) => return None,
                    _ => {}
                }
                words.push(Piece::Sign(c));
                at += 1;
            }
            // Python takes "ｏs" for "os", so other letters aren't followed.
            _ => return None,
        }
    }
    open.is_empty().then_some(())
}

/// `0x1f`, `1_000`, `1.5e-3`. `1.real` ends at the dot.
fn after_the_number(all: &[char], mut at: usize) -> usize {
    let is = |at: usize, fits: &dyn Fn(char) -> bool| all.get(at).is_some_and(|c| fits(*c));
    let digit = |c: char| c.is_ascii_digit() || c == '_';
    if all[at] == '0' && is(at + 1, &|c| "xXoObB".contains(c)) {
        at += 2;
        while is(at, &|c| c.is_ascii_hexdigit() || c == '_') {
            at += 1;
        }
        return at;
    }
    while is(at, &digit) {
        at += 1;
    }
    if is(at, &|c| c == '.') && !is(at + 1, &|c| c.is_ascii_alphabetic() || c == '_') {
        at += 1;
        while is(at, &digit) {
            at += 1;
        }
    }
    let sign = usize::from(is(at + 1, &|c| "+-".contains(c)));
    if is(at, &|c| "eE".contains(c)) && is(at + 1 + sign, &|c| c.is_ascii_digit()) {
        at += 1 + sign;
        while is(at, &digit) {
            at += 1;
        }
    }
    at
}

/// At the first quote. Gives the place behind the last one.
fn text_at(
    all: &[char],
    from: usize,
    before: &str,
    line: &mut usize,
    words: &mut Vec<Piece>,
) -> Option<usize> {
    let quote = all[from];
    let is_quote = |at: usize| all.get(at) == Some(&quote);
    let long = is_quote(from + 1) && is_quote(from + 2);
    let start = from + if long { 3 } else { 1 };
    let mut at = start;
    let end = loop {
        match all.get(at)? {
            '\\' => {
                *line += usize::from(all.get(at + 1) == Some(&'\n'));
                at += 2;
            }
            '\n' if !long => return None,
            c if *c == quote && (!long || is_quote(at + 1) && is_quote(at + 2)) => break at,
            c => {
                *line += usize::from(*c == '\n');
                at += 1;
            }
        }
    };
    let text: String = all[start..end].iter().collect();
    let behind = end + if long { 3 } else { 1 };
    if !before.contains(['f', 't']) {
        let plain = !text.contains('\\') && !before.contains('b');
        words.push(Piece::Text(plain.then_some(text)));
        return Some(behind);
    }
    words.push(Piece::Text(None));
    // What stands in braces there is a piece of the program.
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c != '{' || letters.next_if_eq(&'{').is_some() {
            continue;
        }
        let (mut depth, mut part) = (1, String::new());
        while depth > 0 {
            let c = letters.next()?;
            depth += i32::from(c == '{') - i32::from(c == '}');
            part.push(c);
        }
        part.pop();
        words.push(Piece::Sign('('));
        read(&part, true, words)?;
        words.push(Piece::Sign(')'));
    }
    Some(behind)
}

/// Reads the lines with `import` and takes them out, so that what is left goes
/// by the real names: `import os as o` makes every `o` an `os`.
fn brought_in(words: &mut Vec<Piece>) -> Option<(Does, HashMap<String, String>)> {
    let mut does = Does::default();
    let mut real = HashMap::new();
    let mut rest: Vec<Piece> = Vec::new();
    let mut at = 0;
    let name = |at: usize| match words.get(at) {
        Some(Piece::Name(name)) => Some(name.as_str()),
        _ => None,
    };
    let sign = |at: usize, c: char| words.get(at) == Some(&Piece::Sign(c));
    // `xml.etree.ElementTree`, and the place behind it.
    let dotted = |mut at: usize| {
        let mut parts = vec![name(at)?];
        while sign(at + 1, '.') {
            at += 2;
            parts.push(name(at)?);
        }
        Some((parts, at + 1))
    };
    while at < words.len() {
        let begins = matches!(
            rest.last(),
            None | Some(Piece::Line | Piece::Sign(';' | ':'))
        );
        let word = name(at);
        if word != Some("import") && !(word == Some("from") && begins) {
            rest.push(words[at].clone());
            at += 1;
            continue;
        }
        if !begins {
            return None;
        }
        at += 1;
        let from = match word {
            Some("from") => {
                let (parts, behind) = dotted(at)?;
                if name(behind) != Some("import") {
                    return None;
                }
                at = behind + 1;
                Some(parts)
            }
            _ => None,
        };
        let in_brackets = from.is_some() && sign(at, '(');
        at += usize::from(in_brackets);
        loop {
            let (parts, behind) = dotted(at)?;
            at = behind;
            let whole: Vec<&str> = from.iter().flatten().chain(&parts).copied().collect();
            if !is_harmless(&whole, from.as_ref().map_or(parts.len(), Vec::len)) {
                return None;
            }
            does.moves |= moves(&whole);
            does.imports.push(whole[0].to_string());
            let last = whole[whole.len() - 1];
            if name(at) == Some("as") {
                let given = name(at + 1)?;
                // Two things by one name, or a name that means something by
                // itself: which one is meant changes on the way.
                let taken = ONLY_THESE.iter().any(|(one, _)| *one == given)
                    || NEVER.contains(&given)
                    || ["open", "file", "type", "ZipFile", "Path"].contains(&given);
                let other = real.insert(given.to_string(), last.to_string());
                if taken && given != last || other.is_some_and(|other| other != last) {
                    return None;
                }
                at += 2;
            }
            if !sign(at, ',') {
                break;
            }
            at += 1;
            if in_brackets && sign(at, ')') {
                break;
            }
        }
        if in_brackets {
            if !sign(at, ')') {
                return None;
            }
            at += 1;
        }
        if !matches!(words.get(at), None | Some(Piece::Line | Piece::Sign(';'))) {
            return None;
        }
    }
    *words = rest;
    Some((does, real))
}

/// `from os import path` comes as "os", "path", of which one is the module.
fn is_harmless(whole: &[&str], module: usize) -> bool {
    let fine = |name: &&str| {
        !name.starts_with('_')
            && !NEVER.contains(name)
            && !CHANGES.contains(name)
            // Under another name, or on its own, nobody would see the call.
            && !["open", "replace", "rename", "ZipFile"].contains(name)
            || moves(whole)
            || *name == "ZipFile" && module < whole.len()
    };
    MODULES.contains(&whole[0])
        && whole.iter().all(fine)
        && !(["xml", "urllib"].contains(&whole[0]) && whole.len() < 2)
        && !(whole[0] == "xml" && whole[1] != "etree")
        && !(["mkdir", "makedirs"].contains(&whole[whole.len() - 1]))
        && whole.windows(2).all(|two| is_let_through(two[0], two[1]))
}

fn is_let_through(module: &str, name: &str) -> bool {
    let only = ONLY_THESE.iter().find(|(one, _)| *one == module);
    only.is_none_or(|(_, fine)| fine.contains(&name))
}

fn moves(whole: &[&str]) -> bool {
    matches!(
        whole,
        ["os", "rename" | "renames" | "replace"] | ["shutil", "move"]
    )
}

/// One of the things that a call is given.
struct Given<'a> {
    /// `mode=`
    name: Option<&'a str>,
    value: &'a [Piece],
}

struct Reader {
    words: Vec<Piece>,
    /// What a name that was given with "as" stands for.
    real: HashMap<String, String>,
    does: Does,
}

impl Reader {
    fn is(&self, at: usize, sign: char) -> bool {
        self.words.get(at) == Some(&Piece::Sign(sign))
    }

    fn before(&self, at: usize, sign: char) -> bool {
        at > 0 && self.is(at - 1, sign)
    }

    fn name(&self, at: usize) -> Option<&str> {
        let Some(Piece::Name(name)) = self.words.get(at) else {
            return None;
        };
        let real = self.real.get(name).filter(|_| !self.before(at, '.'));
        Some(real.unwrap_or(name))
    }

    /// The name in front of a dot: `Image` in `Image.open`.
    fn whose(&self, at: usize) -> Option<&str> {
        self.before(at, '.')
            .then(|| self.name(at.checked_sub(2)?))?
    }

    /// What stands in the brackets that open here, or `None` when there are
    /// none, or when `*x` leaves open what it is.
    fn given(&self, from: usize) -> Option<Vec<Given<'_>>> {
        let end = self.closed(from)?;
        let mut all = Vec::new();
        let (mut depth, mut start) = (0, from + 1);
        for at in from + 1..=end {
            match &self.words[at] {
                Piece::Sign(',') if depth == 0 => {}
                _ if at == end => {}
                Piece::Sign('(' | '[' | '{') => {
                    depth += 1;
                    continue;
                }
                Piece::Sign(')' | ']' | '}') => {
                    depth -= 1;
                    continue;
                }
                _ => continue,
            }
            let value = &self.words[start..at];
            start = at + 1;
            all.extend(match value {
                [] => None,
                [Piece::Sign('*'), ..] => return None,
                // `x == y` is no name for it.
                [Piece::Name(name), Piece::Sign('='), value @ ..]
                    if value.first() != Some(&Piece::Sign('=')) =>
                {
                    let name = Some(name.as_str());
                    Some(Given { name, value })
                }
                value => Some(Given { name: None, value }),
            });
        }
        Some(all)
    }

    /// Where the brackets that open here close.
    fn closed(&self, from: usize) -> Option<usize> {
        if !self.is(from, '(') {
            return None;
        }
        let mut depth = 0;
        (from..self.words.len()).find(|at| {
            match self.words[*at] {
                Piece::Sign('(' | '[' | '{') => depth += 1,
                Piece::Sign(')' | ']' | '}') => depth -= 1,
                _ => {}
            }
            depth == 0
        })
    }

    fn go(mut self) -> Option<Does> {
        let mut makes = false;
        let mut at = 0;
        while at < self.words.len() {
            let Some(name) = self.name(at) else {
                at += 1;
                continue;
            };
            let after_a_dot = self.before(at, '.');
            if name.starts_with('_')
                && (after_a_dot || name.starts_with("__"))
                && !HIDDEN_AND_FINE.contains(&name)
            {
                return None;
            }
            if let Some((module, _)) = ONLY_THESE.iter().find(|(one, _)| *one == name) {
                let what = self.name(at + 2).filter(|_| self.is(at + 1, '.'))?;
                if !is_let_through(module, what) {
                    return None;
                }
                let screen = *module == "sys" && ["stdout", "stderr"].contains(&what);
                makes |= ["mkdir", "makedirs"].contains(&what);
                let moves = moves(&[module, what]);
                at += 3;
                if screen {
                    let raw = self.is(at, '.') && self.name(at + 1) == Some("buffer");
                    at += if raw { 2 } else { 0 };
                    let writes = matches!(self.name(at + 1), Some("write" | "writelines"));
                    at += if self.is(at, '.') && writes { 2 } else { 0 };
                }
                self.does.moves |= moves;
                continue;
            }
            match name {
                "compile" if self.whose(at) == Some("re") => {}
                _ if NEVER.contains(&name) => return None,
                "file" if !after_a_dot && self.is(at + 1, '(') => return None,
                // Whatever else had this name could open a file for writing.
                "io" | "codecs" | "Image" if !after_a_dot && !self.is(at + 1, '.') => return None,
                "open" => self.opens_to_read(at)?,
                "ZipFile" => {
                    let given = self.given(at + 1)?;
                    is_for_reading(&given)?;
                }
                // `Q = Path` would hide what comes after.
                "Path"
                    if self.before(at, '=') && !self.is(at + 1, '(') && !self.is(at + 1, '.') =>
                {
                    return None
                }
                "type" if self.is(at + 1, '(') => {
                    let end = self.closed(at + 1)?;
                    if self.is(end + 1, '.') && self.name(end + 2) != Some("__name__") {
                        return None;
                    }
                }
                "mkdir" if after_a_dot => makes = true,
                "rename" if after_a_dot => {
                    self.given(at + 1)?;
                    self.does.moves = true;
                }
                // Two for a text or a date by its parts, one for a file.
                "replace" if after_a_dot => {
                    let given = self.given(at + 1)?;
                    let by_name = |one: &Given| one.name.is_some_and(|name| name != "target");
                    let of_a_file = self.whose(at) == Some("Path")
                        || given.len() < 2 && !given.iter().any(by_name);
                    self.does.moves |= of_a_file;
                }
                // Lists have it as well, and those are given nothing.
                "copy" | "move" if after_a_dot && !self.given(at + 1)?.is_empty() => return None,
                _ if after_a_dot && CHANGES.contains(&name) => return None,
                _ => {}
            }
            at += 1;
        }
        // Folders are made for what goes into them.
        (!makes || self.does.moves).then_some(self.does)
    }

    fn opens_to_read(&self, at: usize) -> Option<()> {
        let given = self.given(at + 1)?;
        if at > 0 && self.name(at - 1) == Some("def") {
            return None;
        }
        is_for_reading(&given)?;
        let file_first = !self.before(at, '.')
            || self
                .whose(at)
                .is_some_and(|by| ["io", "codecs", "Image"].contains(&by));
        if file_first {
            return Some(());
        }
        // `Path("a").open("w")`: what comes first is how, and in a zip file
        // it is the name.
        match given
            .iter()
            .find(|one| one.name.is_none())
            .map(|one| one.value)
        {
            None => Some(()),
            Some([Piece::Text(Some(text))]) => {
                let how = text.chars().all(|c| "rwaxbtU+".contains(c));
                (!how || is_reading(text)).then_some(())
            }
            Some(_) => None,
        }
    }
}

fn is_reading(how: &str) -> bool {
    !how.is_empty() && how.chars().all(|c| "rbtU".contains(c))
}

/// `open(x, "rb")`. How it is opened comes second or by its name, and has to
/// stand there as it is.
fn is_for_reading(given: &[Given]) -> Option<()> {
    let second = given.get(1).filter(|one| one.name.is_none());
    let how = given.iter().find(|one| one.name == Some("mode")).or(second);
    match how.map(|one| one.value) {
        None => Some(()),
        Some([Piece::Text(Some(how))]) => is_reading(how).then_some(()),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_is_seen_as_that() {
        for code in [
            "print(1)",
            "import csv\nwith open('/home/mia/plants.csv') as f:\n    for row in csv.reader(f):\n        print(row[0], len(row))\n",
            "import json,sys; d=json.load(sys.stdin); print(d['wind']['speed'])",
            "import os\nfor at, folders, files in os.walk(os.path.expanduser('~/Music')):\n    print(at, len(files))",
            "from pathlib import Path\nfor p in Path('songs').rglob('*.mp3'): print(p.name, p.stat().st_size)",
            "from pathlib import Path as P\nprint(P('a.txt').read_text().replace('a', 'b'))",
            "import re\nwords = re.compile(r'\\w+$')\nprint(words.findall(open('a.txt', encoding='utf-8').read()))",
            "from datetime import datetime\nprint(datetime.now().replace(hour=0, minute=0))",
            "print('to write or remove( it is os.remove, and open(x, \"w\")')  # exec(x)",
            "import zipfile\nwith zipfile.ZipFile('a.zip') as z:\n    print(z.read('a.txt'), z.open('b.xml').read())",
            "from zipfile import ZipFile\nprint(ZipFile('a.zip', 'r').namelist())",
            "import openpyxl as x\nwb = x.load_workbook('rent.xlsx', data_only=True)\nprint(wb.active['B2'].value)",
            "from PIL import Image\nim = Image.open('cat.jpg')\nprint(im.size, im._getexif())",
            "import xml.etree.ElementTree as ET\nprint(ET.parse('a.xml').getroot().tag)",
            "from urllib.parse import quote\nprint(quote('a b'))",
            "import sys\nsys.stdout.write('hi')\nsys.stdout.buffer.write(b'hi')\nprint('x', file=sys.stderr)",
            "n = 1_000.5e-3\nprint(f'{n:,.2f} and {n!r} {{x}}', 0x1f)",
            "from collections import (Counter,\n    defaultdict)\nprint(Counter('abc').most_common(2))",
            "def add(a, b):\n    \"\"\"write it\"\"\"\n    return a + b\nif __name__ == '__main__':\n    print(add(1, 2))",
            "a = {'x': 1}\nb = a.copy()\nprint(type(b).__name__)",
            "p = 'a.bin'\nprint(open(p, 'rb').read(4), open(p, mode='r').read())",
        ] {
            assert!(only_reads(code), "{code}");
        }
    }

    #[test]
    fn whatever_does_more_is_not() {
        for code in [
            // Writing
            "open('a.txt', 'w')",
            "open('a.txt', mode='a')",
            "open('a.txt', 'r+')",
            "how = 'w'\nopen('a.txt', how)",
            "open('a.txt', 'r' '+')",
            "open('a.txt', '\\x77')",
            "open(*['a.txt', 'w'])",
            "open('a.txt', **{'mode': 'w'})",
            "o = open\no('a.txt', 'w')",
            "import functools\nfunctools.partial(open, 'a.txt', 'w')()",
            "from io import open as o\no('a', 'w')",
            "import io\nio.FileIO('a', 'w')",
            "import codecs\ncodecs.open('a', 'w', 'utf-8')",
            "from pathlib import Path\nPath('a').open('w')",
            "from pathlib import Path\nm = 'w'\nPath('a').open(m)",
            "import io\nfrom pathlib import Path\nio = Path('a')\nm = 'w'\nio.open(m)",
            "import zipfile\nzipfile.main(['-e', 'a.zip', 'b'])",
            "from pathlib import Path\nPath('a').write_text('x')",
            "from pathlib import Path\nPath('a').touch()",
            "from pathlib import Path\nPath('a').mkdir()",
            "import os\nos.makedirs('a')",
            "from os import makedirs\nmakedirs('a')",
            "import zipfile\nzipfile.ZipFile('a.zip', 'w')",
            "import zipfile\nzipfile.bz2.BZ2File('a', 'w').write(b'x')",
            "import zipfile\nzipfile.lzma.LZMAFile('a', 'w')",
            "import zipfile\nzipfile.ZipFile('a.zip').extractall()",
            "from zipfile import ZipFile as Z\nZ('a.zip', 'a')",
            "import openpyxl\nopenpyxl.Workbook().save('a.xlsx')",
            "from pypdf import PdfWriter\nwith PdfWriter('a.pdf') as w: pass",
            "import piexif\npiexif.insert(b'', 'a.jpg')",
            "import xml.etree.ElementTree as ET\nET.parse('a').write('b')",
            // Taking away
            "import os; os.remove('a')",
            "import os as o\no.unlink('a')",
            "from os import remove as r\nr('a')",
            "import os\nf = os\nf.remove('a')",
            "import glob\nglob.os.remove('a')",
            "from pathlib import Path\nPath('a').unlink()",
            "from pathlib import Path\nlist(map(Path.unlink, Path('.').iterdir()))",
            "import os\nprint(f\"{os.remove('a')}\")",
            "import os\nprint(f\"{1:{os.remove('a')}}\")",
            "import shutil; shutil.rmtree('a')",
            "import zipfile\nzipfile.shutil.rmtree('a')",
            // Starting and sending
            "import subprocess",
            "import requests",
            "import socket",
            "import sqlite3",
            "import urllib.request",
            "from urllib import request",
            "import urllib.parse\nurllib.request.urlopen('x')",
            "import os; os.system('ls')",
            "import os; os.execv('/bin/ls', [])",
            "from os import *",
            "import csv as open\ndel open\nopen('a', 'w')",
            "import os as x\nx.remove('a')\nimport csv as x",
            "from . import csv",
            "import some_tool",
            // By a name that nobody can see
            "exec('x')",
            "eval('1')",
            "f = eval\nf('1')",
            "__import__('os').remove('a')",
            "getattr(__builtins__, 'ev' + 'al')('1')",
            "import os\ngetattr(os, 'rem' + 'ove')('a')",
            "import sys\nsys.modules['os'].remove('a')",
            "import sys\nsys.path.insert(0, '/tmp')\nimport csv",
            "import operator\noperator.methodcaller('unl' + 'ink')(p)",
            "().__class__.__base__.__subclasses__()",
            "1..__class__",
            "import typing\ntyping.get_type_hints(x)",
            "input('name? ')",
            // What isn't plain Python
            "import \u{ff4f}s",
            "# coding: utf-7\nprint(1)",
            "# a note\ros.remove('a')",
            "print('open",
            "print((1)",
            "$X",
            "print(f\"{d[\"a\"]}\")",
        ] {
            assert!(!only_reads(code), "{code}");
        }
    }

    #[test]
    fn moving_is_known_apart() {
        for code in [
            "import os\nfor f in os.listdir('scans'): os.rename('scans/' + f, 'scans/' + f.lower())",
            "from pathlib import Path\nfor p in Path('scans').glob('*.JPG'): p.rename(p.with_suffix('.jpg'))",
            "import os, shutil\nos.makedirs('box', exist_ok=True)\nshutil.move('a', 'box')",
            "import os; os.replace('a', 'b')",
            "from pathlib import Path\nPath('a').replace('b')",
            "from pathlib import Path\nPath.replace(Path('a'), 'b')",
            "from shutil import move as m\nm('a', 'b')",
        ] {
            assert!(follow(code).is_some_and(|does| does.moves), "{code}");
            assert!(!only_reads(code), "{code}");
        }
        for code in [
            "import os\nos.rename('a', 'b')\nos.remove('c')",
            "import shutil\nshutil.copy('a', 'b')",
            "from pathlib import Path\ntype(Path('a')).replace(Path('a'), 'b')",
        ] {
            assert_eq!(follow(code), None, "{code}");
        }
    }

    #[test]
    fn a_file_with_the_name_of_a_part_gets_in_between() {
        let dir = tempfile::tempdir().unwrap();
        let counts = follow("import csv\nprint(1)").unwrap();
        assert!(!counts.is_misled_in(dir.path()));
        std::fs::write(dir.path().join("random.py"), "").unwrap();
        assert!(counts.is_misled_in(dir.path()));
        assert!(!follow("print(1)").unwrap().is_misled_in(dir.path()));
        // A folder of theirs with recipes in it is no part of Python.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("email")).unwrap();
        assert!(!counts.is_misled_in(dir.path()));
        std::fs::write(dir.path().join("csv.py"), "").unwrap();
        assert!(counts.is_misled_in(dir.path()));
    }
}
