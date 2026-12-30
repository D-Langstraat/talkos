// ============================================================================
// File: talkos-core/src/core/assistant/what_stands_in.rs
// Module: What Stands In (the text of any file)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What stands in a file, for whoever answers with the skills at hand: any
// kind of it, in plain words, and as much at once as fits.
//
//   - What the letters were written in, and how a program packs them, is
//     worked out here, so nobody has to try three commands for it.
//   - A picture, and a paper that is only pictures, goes to the model as
//     such.
//   - How it fits in: with_tools.rs calls this for the tools that read a
//     file or look at one, and looks_through.rs uses the kinds and the
//     scripts to search in many files.
//   - What looks like a secret is not handed on: `may_look_into` refuses
//     such files, and passwords in a text are blacked out.
// ============================================================================

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::engine::{looks_secret, Assistant, Session};
use super::pictures::{self, WIDE_THERE};
use crate::core::exec::journal::redact;
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::t;

/// A small Python program that prints the words of a document, such as a letter
/// or slides.
pub(super) const WORDS_IN_A_DOCUMENT: &str = include_str!("words.py");
/// A small Python program that prints what is inside of tables, mails, web
/// pages and packed files.
pub(super) const INSIDES: &str = include_str!("insides.py");

/// Letters that go along at once.
///
/// This is for a model in the cloud. The one on this computer gets as much as
/// it has room for.
const AT_ONCE: usize = 12_000;
/// A line longer than this goes in pieces.
const LONGEST_LINE: usize = 4_000;
/// Of a file that is bigger, only the beginning is read.
const MOST_BYTES: u64 = 20 * 1024 * 1024;
/// Of a paper that is only pictures, so many pages are shown.
const PAGES: usize = 3;

/// Which program put it together, by its first letters and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Pdf,
    /// Pages, slides or a book, all of it packed.
    Document,
    /// A table with one or more sheets.
    Sheets,
    /// Files packed into one, such as a zip file.
    Packed,
    /// A mail that was saved as a file.
    Mail,
    /// A web page.
    Page,
    /// Everything else. Whether it is text at all shows later.
    Plain,
}

impl Kind {
    /// Whether a program has to get the words out first. A `Packed` file is not
    /// one of these, because it has only the names of others.
    pub(super) fn is_packed(self) -> bool {
        matches!(
            self,
            Self::Pdf | Self::Document | Self::Sheets | Self::Mail | Self::Page
        )
    }

    /// The word for it that the little programs take.
    pub(super) fn short(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Document => "words",
            Self::Sheets => "sheets",
            Self::Packed | Self::Plain => "names",
            Self::Mail => "mail",
            Self::Page => "page",
        }
    }
}

// ============================================================================
// Public API
// ============================================================================

/// Returns the kind of a file. `None` for one that can't be opened, or that
/// only holds the names of others.
pub(super) fn kind_at(path: &Path) -> Option<Kind> {
    let kind = kind_of(path, &beginning(path, 8).ok()?);
    (kind != Kind::Packed).then_some(kind)
}

/// Returns the text of a file that is nothing but text, up to MOST_BYTES.
/// `None` when it can't be read or is no text.
pub(super) fn text_at(path: &Path) -> Option<String> {
    as_text(&beginning(path, MOST_BYTES).ok()?)
}

/// Returns the kind of a file from its first bytes and the ending of its name.
fn kind_of(path: &Path, begins: &[u8]) -> Kind {
    let end = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let is = |all: &[&str]| all.contains(&end.as_str());
    match begins {
        _ if begins.starts_with(b"%PDF") => Kind::Pdf,
        // Many programs save their files as a zip with things inside, so here
        // the ending has to say which.
        _ if begins.starts_with(b"PK\x03\x04") || begins.starts_with(b"PK\x05\x06") => match () {
            () if is(&[
                "docx", "docm", "dotx", "odt", "ott", "pptx", "pptm", "odp", "epub",
            ]) =>
            {
                Kind::Document
            }
            () if is(&["xlsx", "xlsm", "xltx", "ods", "ots"]) => Kind::Sheets,
            () => Kind::Packed,
        },
        _ if is(&["eml"]) => Kind::Mail,
        _ if is(&["html", "htm", "xhtml"]) => Kind::Page,
        _ => Kind::Plain,
    }
}

/// Returns the text in these bytes, whatever it was written in. `None` when
/// they are no text.
///
/// It tries, in this order: a mark at the beginning that names the way it was
/// written, two bytes a letter without a mark, UTF-8, and the old Western set
/// of Windows.
pub(super) fn as_text(bytes: &[u8]) -> Option<String> {
    // Reads two bytes as one letter (UTF-16). `big` says that the higher byte
    // comes first.
    let wide = |bytes: &[u8], big: bool| {
        let units = bytes.as_chunks::<2>().0.iter().map(|two| match big {
            true => u16::from_be_bytes([two[0], two[1]]),
            false => u16::from_le_bytes([two[0], two[1]]),
        });
        String::from_utf16_lossy(&units.collect::<Vec<u16>>())
    };
    // These bytes at the beginning are the mark of UTF-8 and of the two orders
    // of UTF-16.
    match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => return Some(String::from_utf8_lossy(rest).into_owned()),
        [0xff, 0xfe, rest @ ..] => return Some(wide(rest, false)),
        [0xfe, 0xff, rest @ ..] => return Some(wide(rest, true)),
        _ => {}
    }
    let start = &bytes[..bytes.len().min(4096)];
    if start.contains(&0) {
        // Two bytes a letter, and nothing in front that says so: every other
        // one is empty, and always the same half.
        let empty = |from: usize| {
            start
                .iter()
                .skip(from)
                .step_by(2)
                .filter(|b| **b == 0)
                .count()
        };
        let (first, second) = (empty(0), empty(1));
        let half = start.len() / 2;
        return match (first * 10, second * 10) {
            (0, some) if some >= half * 7 => Some(wide(bytes, false)),
            (some, 0) if some >= half * 7 => Some(wide(bytes, true)),
            _ => None,
        };
    }
    // A few control signs are usual in a text, like a tab or the colors of a
    // terminal. More than one in fifty of the others means that it is no text.
    let odd = |b: &&u8| **b < 0x20 && !b"\t\n\r\x0c\x1b\x08".contains(*b);
    if start.iter().filter(odd).count() * 50 > start.len() {
        return None;
    }
    Some(match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        // The first letter that isn't plain English is no letter of today.
        Err(e) if bytes[..e.valid_up_to()].is_ascii() => {
            bytes.iter().map(|b| western(*b)).collect()
        }
        // Cut in the middle of one, or a mistake somewhere in it.
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    })
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns one letter of the old Western set of Windows, which has the one of
/// Unix in it.
fn western(byte: u8) -> char {
    // Only the bytes from 0x80 to 0x9f are different there. All others have the
    // same number as in Unicode.
    const OWN: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => OWN[usize::from(byte - 0x80)],
        byte => char::from(byte),
    }
}

/// Some lines of a text: from which to which, and how many there are.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    /// The lines themselves.
    text: String,
    /// The first line, counted from 1.
    from: usize,
    /// The last line.
    to: usize,
    /// How many lines the whole text has.
    all: usize,
}

/// Returns as many whole lines as fit into `at_once` letters, from line `from`
/// on, counted from 1. `None` when it isn't that long.
///
/// At least one line always comes back, so whoever goes on reading gets to the
/// end.
fn part_of(text: &str, from: usize, at_once: usize) -> Option<Part> {
    let mut lines: Vec<&str> = Vec::new();
    for mut line in text.lines() {
        // A line that is too long is cut into pieces, and each counts as a line
        // of its own. The place is taken from the letters and not from the
        // bytes, so no letter is cut in two.
        while let Some((at, _)) = line.char_indices().nth(LONGEST_LINE.min(at_once)) {
            lines.push(&line[..at]);
            line = &line[at..];
        }
        lines.push(line);
    }
    let from = from.max(1);
    let rest = lines.get(from - 1..).filter(|rest| !rest.is_empty())?;
    let mut room = at_once;
    let fit = rest.iter().take_while(|line| {
        let weight = line.chars().count() + 1;
        let fits = weight <= room;
        room = room.saturating_sub(weight);
        fits
    });
    let count = fit.count().max(1);
    Some(Part {
        text: rest[..count].join("\n"),
        from,
        to: from + count - 1,
        all: lines.len(),
    })
}

/// Returns the beginning of a file, at most `most` bytes of it.
fn beginning(path: &Path, most: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let read = file.take(most).read_to_end(&mut bytes);
    read.map(|_| bytes).map_err(|e| e.to_string())
}

/// Returns the name of a file without its folder.
fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the file that a path means, when he may look into it.
    ///
    /// A path that is not in the folder of this chat is looked for in the home
    /// folder. `Err` says why not: a closed folder, a secret, or no real file.
    pub(super) fn may_look_into(&self, session: &Session, path: &str) -> Result<PathBuf, String> {
        let path = paths::expand_home(path);
        let here = self.cwd(session).join(&path);
        let path = match path.is_absolute() || here.exists() {
            true => here,
            false => self.parts.home.join(path),
        };
        if let Some(closed) = self.shut_out(&path, true) {
            return Err(closed.text);
        }
        // A link can have a harmless name.
        let real = path.canonicalize().map_err(|e| e.to_string())?;
        if looks_secret(&path) || looks_secret(&real) {
            return Err(super::with_tools::stays_with_them(&path));
        }
        let about = std::fs::metadata(&real).map_err(|e| e.to_string())?;
        match (about.is_dir(), about.is_file()) {
            (true, _) => Err(t!("tools.is_a_folder").to_string()),
            (_, true) => Ok(path),
            // A pipe or a device would never end.
            _ => Err(t!("tools.is_no_file").to_string()),
        }
    }

    /// Returns the text of a file of any kind, from line `from` on.
    ///
    /// Above it stands which part of the file this is, and below it how to go on
    /// when there is more. `Err` is a sentence for whoever asked.
    pub(super) fn what_stands_in(&self, path: &Path, from: usize) -> Result<String, String> {
        let begins = beginning(path, 8)?;
        let kind = kind_of(path, &begins);
        let text = match kind {
            Kind::Plain => as_text(&beginning(path, MOST_BYTES)?),
            kind => Some(self.unpacked(path, kind)?),
        };
        let Some(text) = text else {
            return Err(match pictures::is_one(path) && self.brain.can_see() {
                true => t!("tools.is_a_picture").to_string(),
                false => t!("tools.is_no_text", kind = self.kind_in_words(path)),
            });
        };
        let of_windows = kind == Kind::Plain && text.contains("\r\n");
        let text = redact(&text.replace("\r\n", "\n"));
        if text.trim().is_empty() {
            return Err(match kind {
                Kind::Pdf if self.brain.can_see() => t!("tools.only_pictures_in_it"),
                Kind::Pdf => t!("tools.no_text_in_it"),
                _ => t!("tools.nothing_in_it"),
            }
            .to_string());
        }
        let count = text.lines().count();
        let at_once = match self.has_tools_here() {
            true => super::read_here::letters_at_once(&text),
            false => AT_ONCE,
        };
        let Some(part) = part_of(&text, from, at_once) else {
            return Err(t!("tools.not_so_long", count = count));
        };
        let name = paths::friendly(path);
        let mut says = match part.from == 1 && part.to == part.all {
            true => t!("tools.all_of_it", name = name, count = part.all),
            false => t!(
                "tools.part_of_it",
                name = name,
                from = part.from,
                to = part.to,
                count = part.all
            ),
        };
        if of_windows {
            says.push_str(t!("tools.lines_of_windows"));
        }
        says.push('\n');
        says.push_str(&part.text);
        if part.to < part.all {
            says.push('\n');
            let (count, from) = (part.all - part.to, part.to + 1);
            says.push_str(&match kind == Kind::Plain && self.has_tools_here() {
                true => t!("tools.goes_on_here", count = count, from = from),
                false => t!("tools.goes_on", count = count, from = from),
            });
        } else if kind == Kind::Plain && std::fs::metadata(path).is_ok_and(|m| m.len() > MOST_BYTES)
        {
            says.push('\n');
            says.push_str(t!("tools.only_its_beginning"));
        }
        Ok(says)
    }

    /// Returns the words of a file that a program packed. They go to a file of
    /// ours first, since what a command prints is cut.
    fn unpacked(&self, path: &Path, kind: Kind) -> Result<String, String> {
        let folder = tempfile::Builder::new().prefix("talkos-").tempdir();
        let folder = folder.map_err(|e| e.to_string())?;
        let to = folder.path().join("text");
        let file = quote(&path.to_string_lossy());
        let into = quote(&to.to_string_lossy());
        let ours = |script: &str, how: &str| {
            let script = quote(script);
            // `-I` keeps Python away from modules in the current folder and
            // from settings in the environment.
            format!("python3 -I -c {script} {file} {how} > {into}")
        };
        let ran = self.look_up(&match kind {
            Kind::Pdf => format!("pdftotext -layout -- {file} {into}"),
            Kind::Document => ours(WORDS_IN_A_DOCUMENT, "all"),
            Kind::Sheets => ours(INSIDES, "sheets"),
            Kind::Packed | Kind::Plain => ours(INSIDES, "names"),
            Kind::Mail => ours(INSIDES, "mail"),
            Kind::Page => ours(INSIDES, "page"),
        });
        let text = beginning(&to, MOST_BYTES).unwrap_or_default();
        if !ran.success() && text.is_empty() {
            let why = ran.stderr.trim().lines().last().unwrap_or_default();
            return Err(t!("tools.cant_be_opened", why = why));
        }
        // "\u{c}" is the sign for a new page.
        Ok(String::from_utf8_lossy(&text).replace('\u{c}', "\n"))
    }

    /// Returns what the program `file` says about a file, for the message that
    /// it is no text.
    fn kind_in_words(&self, path: &Path) -> String {
        let name = quote(&path.to_string_lossy());
        let said = self.look_up(&format!("file -bL -- {name} | cut -c1-120"));
        said.stdout.trim().to_string()
    }

    /// Returns a picture as it goes to a model, or the first pages of a paper,
    /// each as a JPEG file in base64.
    ///
    /// It is made anew each time, since something may just have been done to it.
    /// `Err` when no program here can read it.
    pub(super) fn to_be_seen(&self, path: &Path) -> Result<Vec<String>, String> {
        if let Some(copy) = pictures::small_copy(path, WIDE_THERE) {
            return Ok(vec![copy]);
        }
        let folder = tempfile::Builder::new().prefix("talkos-").tempdir();
        let folder = folder.map_err(|e| e.to_string())?;
        let file = quote(&path.to_string_lossy());
        let into = |name: &str| quote(&folder.path().join(name).to_string_lossy());
        if kind_of(path, &beginning(path, 8)?) == Kind::Pdf {
            let pages = into("page");
            self.look_up(&format!(
                "pdftoppm -l {PAGES} -scale-to {WIDE_THERE} -jpeg -- {file} {pages}"
            ));
        } else {
            // One of these is there, for the kinds that a phone makes.
            let (jpg, png) = (into("a.jpg"), into("a.png"));
            self.look_up(&format!(
                "heif-convert -q 90 {file} {jpg} || gdk-pixbuf-thumbnailer -s {WIDE_THERE} {file} {png} \
                 || convert {file} {jpg}"
            ));
        }
        let made = std::fs::read_dir(folder.path()).map_err(|e| e.to_string())?;
        let mut made: Vec<PathBuf> = made.flatten().map(|one| one.path()).collect();
        made.sort();
        let small = |one: &PathBuf| pictures::small_file(one, WIDE_THERE);
        let all: Vec<String> = made
            .iter()
            .take(PAGES)
            .filter_map(small)
            .map(|file| BASE64.encode(file))
            .collect();
        match all.is_empty() {
            true => Err(t!("pictures.cant_be_read", name = name_of(path))),
            false => Ok(all),
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::super::office;
    use super::*;

    /// The same text comes out of each way to write it, and programs and
    /// pictures are no text.
    #[test]
    fn letters_of_every_kind_come_out_right() {
        let wide = |big: bool| -> Vec<u8> {
            let each = "Grüße, Zoë\n".encode_utf16();
            each.flat_map(|u| {
                if big {
                    u.to_be_bytes()
                } else {
                    u.to_le_bytes()
                }
            })
            .collect()
        };
        let text = "Grüße, Zoë\n";
        for bytes in [
            text.as_bytes().to_vec(),
            [b"\xef\xbb\xbf", text.as_bytes()].concat(),
            b"Gr\xfc\xdfe, Zo\xeb\n".to_vec(),
            [&[0xff, 0xfe][..], &wide(false)].concat(),
            [&[0xfe, 0xff][..], &wide(true)].concat(),
            wide(false),
            wide(true),
        ] {
            assert_eq!(as_text(&bytes).as_deref(), Some(text), "{bytes:?}");
        }
        assert_eq!(
            as_text(b"5 \x80 and \x93so\x94").as_deref(),
            Some("5 € and “so”")
        );
        assert_eq!(as_text(b"caf\xe9").as_deref(), Some("café"));
        // Cut in the middle of a letter.
        assert_eq!(
            as_text(&"été café".as_bytes()[..10]).as_deref(),
            Some("été caf\u{fffd}")
        );
        assert_eq!(as_text(b""), Some(String::new()));
        for no_text in [
            &b"\x7fELF\x02\x01\x01\0\0\0\x03\0>\0"[..],
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
        ] {
            assert_eq!(as_text(no_text), None);
        }
    }

    /// Reading on from part to part gives the whole text, also with one line
    /// that is far too long.
    #[test]
    fn a_long_text_comes_in_parts_with_nothing_lost() {
        let line = |n: usize| format!("{n} {}", "word ".repeat(20));
        let text: Vec<String> = (1..=500).map(line).collect();
        let text = text.join("\n");
        let (mut from, mut all) = (1, Vec::new());
        while let Some(part) = part_of(&text, from, AT_ONCE) {
            assert!(part.text.chars().count() <= AT_ONCE && part.all == 500);
            assert!(part.text.starts_with(&format!("{from} ")));
            all.push(part.text);
            from = part.to + 1;
        }
        assert!(all.len() > 3);
        assert_eq!(all.join("\n"), text);
        // One endless line has an end for each part too.
        let one = "ä".repeat(3 * AT_ONCE);
        let part = part_of(&one, 1, AT_ONCE).unwrap();
        assert!(part.to < part.all && part.text.chars().count() <= AT_ONCE + part.to);
        assert_eq!(part_of("a\nb", 0, AT_ONCE).unwrap().text, "a\nb");
        assert_eq!(part_of("a\nb", 3, AT_ONCE), None);
    }

    /// Runs one of the Python programs on a file with this name and these
    /// bytes, and returns what it prints.
    fn read(script: &str, how: &str, name: &str, bytes: &[u8]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut python = std::process::Command::new("python3");
        let ran = python
            .args(["-I", "-c", script])
            .arg(&path)
            .arg(how)
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        String::from_utf8(ran.stdout).unwrap()
    }

    /// A table comes with its sums, and a packed file with the names inside.
    #[test]
    fn a_table_comes_with_its_sums() {
        let table = office::spreadsheet("Boat\tPrice\nDinghy\t120.5\nKayak\t80\n\t=SUM(B2:B3)");
        assert_eq!(
            read(INSIDES, "sheets", "boats.xlsx", &table),
            "== Sheet1\nBoat\tPrice\nDinghy\t120.5\nKayak\t80\n\t(=SUM(B2:B3))\n"
        );
        let names = read(INSIDES, "names", "boats.zip", &table);
        assert!(names.contains("xl/workbook.xml\t"), "{names}");
    }

    /// A document, a mail and a web page come out as plain words, with their
    /// special letters.
    #[test]
    fn a_letter_a_mail_and_a_page_are_words() {
        let letter = office::document("# Dear Zoë\nthe mast & the sail");
        let said = read(WORDS_IN_A_DOCUMENT, "all", "a.docx", &letter);
        assert_eq!(said, "Dear Zoë\nthe mast & the sail\n");
        let mail =
            "From: Ana <ana@example.com>\nSubject: =?utf-8?q?Gr=C3=BC=C3=9Fe?=\n\nSee you.\n";
        let said = read(INSIDES, "mail", "a.eml", mail.as_bytes());
        assert_eq!(
            said,
            "From: Ana <ana@example.com>\nSubject: Grüße\n\nSee you.\n"
        );
        let page =
            b"<head><title>Boats</title><style>a{}</style></head><p>Zo\xeb &amp; I<br>row</p>";
        assert_eq!(
            read(INSIDES, "page", "a.html", page),
            "Boats\nZoë & I\nrow\n"
        );
    }

    /// The first bytes count more than the ending of the name.
    #[test]
    fn what_it_is_shows_in_the_file_and_not_only_in_its_name() {
        for (name, begins, kind) in [
            ("scan", &b"%PDF-1.7"[..], Kind::Pdf),
            ("a.DOCX", b"PK\x03\x04", Kind::Document),
            ("a.ods", b"PK\x03\x04", Kind::Sheets),
            ("a.jar", b"PK\x03\x04", Kind::Packed),
            ("a.docx", b"Dear", Kind::Plain),
            ("a.eml", b"From", Kind::Mail),
            ("notes", b"milk", Kind::Plain),
        ] {
            assert_eq!(kind_of(Path::new(name), begins), kind, "{name}");
        }
    }

    /// Whoever starts such a command as a person isn't held to closed folders.
    ///
    /// The scripts have no "&" in them, so that they are read as a command that
    /// only looks.
    #[test]
    fn the_scripts_count_as_a_look() {
        assert!(!INSIDES.contains('&') && !WORDS_IN_A_DOCUMENT.contains('&'));
    }
}

// END OF FILE
