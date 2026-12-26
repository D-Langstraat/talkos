//! Why a program can't read a file that is there: it's empty, the download
//! stopped early, or it is something else than its name says. A page that says
//! "not found", saved as an app, is the usual one.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::core::exec::journal::Record;
use crate::core::exec::lexer;
use crate::core::files::find::human_size;
use crate::t;

/// What a file is, by its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Deb,
    Zip,
    Gzip,
    Xz,
    Zstd,
    Pdf,
    Png,
    Jpeg,
    Page,
    Program,
    Text,
}

fn read(start: &[u8]) -> Option<Is> {
    const BYTES: &[(&[u8], Is)] = &[
        (b"!<arch>\ndebian", Is::Deb),
        (b"PK\x03\x04", Is::Zip),
        (b"PK\x05\x06", Is::Zip),
        (b"\x1f\x8b", Is::Gzip),
        (b"\xfd7zXZ\x00", Is::Xz),
        (b"\x28\xb5\x2f\xfd", Is::Zstd),
        (b"%PDF", Is::Pdf),
        (b"\x89PNG", Is::Png),
        (b"\xff\xd8\xff", Is::Jpeg),
        (b"\x7fELF", Is::Program),
    ];
    if let Some((_, is)) = BYTES.iter().find(|(bytes, _)| start.starts_with(bytes)) {
        return Some(*is);
    }
    let text = std::str::from_utf8(start).ok().or_else(|| {
        // A letter cut in two at the end is still a letter.
        let whole = start.len().saturating_sub(3);
        std::str::from_utf8(&start[..whole]).ok()
    })?;
    let low = text.trim_start().to_lowercase();
    if low.starts_with("<!doctype html") || low.starts_with("<html") {
        return Some(Is::Page);
    }
    let plain = text.chars().all(|c| !c.is_control() || c.is_whitespace());
    plain.then_some(Is::Text)
}

/// What its name says it is.
fn by_name(path: &Path) -> Option<(&'static [Is], &'static str)> {
    let name = path.file_name()?.to_str()?.to_lowercase();
    type Says = fn() -> &'static str;
    const NAMES: &[(&str, &[Is], Says)] = &[
        (".deb", &[Is::Deb], || t!("what_file.name_deb")),
        (".zip", &[Is::Zip], || t!("what_file.name_zip")),
        (".tar.gz", &[Is::Gzip], || {
            t!("what_file.name_packed_folder")
        }),
        (".tgz", &[Is::Gzip], || t!("what_file.name_packed_folder")),
        (".gz", &[Is::Gzip], || t!("what_file.name_packed")),
        (".tar.xz", &[Is::Xz], || t!("what_file.name_packed_folder")),
        (".xz", &[Is::Xz], || t!("what_file.name_packed")),
        (".zst", &[Is::Zstd], || t!("what_file.name_packed")),
        (".pdf", &[Is::Pdf], || t!("what_file.name_pdf")),
        (".png", &[Is::Png], || t!("what_file.name_png")),
        (".jpg", &[Is::Jpeg], || t!("what_file.name_jpg")),
        (".jpeg", &[Is::Jpeg], || t!("what_file.name_jpg")),
        (".docx", &[Is::Zip], || t!("what_file.name_word")),
        (".xlsx", &[Is::Zip], || t!("what_file.name_sheet")),
        (".appimage", &[Is::Program], || t!("what_file.name_app")),
    ];
    NAMES
        .iter()
        .find(|(end, ..)| name.ends_with(end))
        .map(|(_, is, says)| (*is, says()))
}

fn in_words(is: Is) -> &'static str {
    match is {
        Is::Deb => t!("what_file.deb"),
        Is::Zip => t!("what_file.zip"),
        Is::Gzip | Is::Xz | Is::Zstd => t!("what_file.packed"),
        Is::Pdf => t!("what_file.pdf"),
        Is::Png | Is::Jpeg => t!("what_file.picture"),
        Is::Page => t!("what_file.page"),
        Is::Program => t!("what_file.program"),
        Is::Text => t!("what_file.text"),
    }
}

/// The files that are named in a command and are there.
fn named_in(command: &str, here: &Path) -> Vec<PathBuf> {
    let Ok(script) = lexer::parse(command) else {
        return Vec::new();
    };
    let words = script.commands.iter().flat_map(|one| one.words.iter());
    words
        .filter(|word| !word.text.starts_with('-') && !word.expands)
        .map(|word| here.join(&word.text))
        .filter(|path| path.is_file())
        .collect()
}

/// `None` when nothing is wrong with any of them, as far as that shows.
pub(super) fn why_not(record: &Record) -> Option<String> {
    let said = format!("{}\n{}", record.stdout_tail, record.stderr_tail).to_lowercase();
    let cut_short = [
        "unexpected end of file",
        "unexpected eof",
        "unexpected end of archive",
        "truncated",
        "end-of-central-directory",
        "premature end",
    ]
    .iter()
    .any(|says| said.contains(says));
    named_in(&record.command, Path::new(&record.cwd))
        .iter()
        .find_map(|path| what_is_wrong(path, cut_short))
}

fn what_is_wrong(path: &Path, cut_short: bool) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let (should, says) = by_name(path)?;
    let size = path.metadata().ok()?.len();
    if size == 0 {
        return Some(t!("what_file.is_empty", name = name));
    }
    let mut start = Vec::new();
    File::open(path)
        .and_then(|file| file.take(512).read_to_end(&mut start))
        .ok()?;
    // Browsers put the rest beside it while it still comes.
    let beside = [".part", ".crdownload"]
        .iter()
        .map(|end| path.with_file_name(format!("{name}{end}")))
        .any(|other| other.exists());
    if beside {
        return Some(t!("what_file.still_comes", name = name));
    }
    match read(&start) {
        Some(is) if !should.contains(&is) => Some(match is {
            Is::Page => t!("what_file.is_a_page", name = name, says = says),
            is => t!(
                "what_file.is_something_else",
                name = name,
                is = in_words(is)
            ),
        }),
        Some(_) if cut_short => Some(t!(
            "what_file.isnt_whole",
            name = name,
            size = human_size(size)
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_what_its_first_bytes_say() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let page = file("kite.deb", b"<!DOCTYPE html><title>Not found</title>");
        let says = what_is_wrong(&page, false).unwrap();
        assert!(says.contains("web page"), "{says}");
        let empty = file("pond.zip", b"");
        assert!(what_is_wrong(&empty, false).unwrap().contains("empty"));
        let half = file("reed.zip", b"PK\x03\x04 and a bit");
        assert_eq!(what_is_wrong(&half, false), None);
        assert!(what_is_wrong(&half, true).unwrap().contains("isn't whole"));
        file("reed.zip.part", b"x");
        assert!(what_is_wrong(&half, false).unwrap().contains("downloading"));
        let picture = file("dune.jpg", b"\x89PNG....");
        assert!(what_is_wrong(&picture, false).unwrap().contains("picture"));
        // Any other name promises nothing.
        assert_eq!(what_is_wrong(&file("notes", b"hello"), true), None);
    }
}
