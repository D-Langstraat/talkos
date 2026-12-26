//! What a file is, by what is in it, where its name says nothing or says
//! something else.
//!
//! "photo" without an ending is still a photo, and "tool.bin" can be an app to
//! install. And a program that is called "photo.jpg" is no photo: that one is
//! told and not opened.

use std::io::Read;
use std::path::Path;

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::exec::right_name;
use crate::t;

/// Endings that a download has when nobody knows better.
const SAYS_NOTHING: &[&str] = &["bin", "download", "dat", "tmp", "file", "unknown", "obj"];
const TO_LOOK_AT: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "bmp", "tif", "tiff", "svg", "mp3", "ogg",
    "flac", "wav", "m4a", "mp4", "mkv", "mov", "avi", "webm", "pdf", "doc", "docx", "odt", "xls",
    "xlsx", "ods", "ppt", "pptx", "odp", "epub", "rtf",
];
/// Made of words, so a first line that names a program is usual there.
const WORDS: &[&str] = &["txt", "md", "csv", "log", "json", "xml", "html"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Starts {
    AsProgram,
    /// The first line says which program runs it.
    AsScript,
    AsAnythingElse,
}

fn starts(path: &Path) -> Starts {
    let mut first = [0; 4];
    let read = std::fs::File::open(path).and_then(|mut file| file.read(&mut first));
    match &first[..read.unwrap_or(0)] {
        [0x7f, b'E', b'L', b'F'] | [b'M', b'Z', ..] => Starts::AsProgram,
        [b'#', b'!', ..] => Starts::AsScript,
        _ => Starts::AsAnythingElse,
    }
}

fn ending(path: &Path) -> String {
    let end = path.extension().unwrap_or_default();
    end.to_string_lossy().to_lowercase()
}

/// Whether the name says one thing and the file is a program.
pub(super) fn is_in_disguise(path: &Path) -> bool {
    let end = ending(path);
    let end = end.as_str();
    path.is_file()
        && match starts(path) {
            Starts::AsProgram => TO_LOOK_AT.contains(&end) || WORDS.contains(&end),
            Starts::AsScript => TO_LOOK_AT.contains(&end),
            Starts::AsAnythingElse => false,
        }
}

pub(super) fn a_warning(name: &str) -> Reply {
    Reply::sorry(t!("what_it_is.in_disguise", name = name))
}

impl Assistant {
    /// For a file that is to be opened. `None` when its usual app is right.
    pub(super) fn by_what_is_in_it(&mut self, name: &str, path: &Path) -> Option<Reply> {
        if !path.is_file() {
            return None;
        }
        if right_name::is_an_installer(path) {
            // Whoever takes this asks once, and then it goes in.
            self.to_install = Some(path.to_path_buf());
            return Some(Reply::say(name.to_string()));
        }
        if is_in_disguise(path) {
            return Some(a_warning(name));
        }
        let end = ending(path);
        if !end.is_empty() && !SAYS_NOTHING.contains(&end.as_str()) {
            return None;
        }
        if starts(path) == Starts::AsProgram {
            return Some(Reply::sorry(t!("what_it_is.a_program", name = name)));
        }
        let said = self.look_up(&format!(
            "xdg-mime query default \"$(file -b --mime-type -- {})\"",
            quote(&path.to_string_lossy())
        ));
        let id = said.stdout.trim().strip_suffix(".desktop")?.to_string();
        let app = (self.parts.apps)().into_iter().find(|app| app.id == id)?;
        (app.id != "talkos").then(|| self.launch_in(name, &app, &path.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_called_a_picture_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, inside: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, inside).unwrap();
            path
        };
        for (name, inside) in [
            ("beach.jpg", &b"\x7fELF\x02\x01"[..]),
            ("letter.pdf", b"#!/bin/sh\nrm"),
            ("list.txt", b"MZ\x90\x00"),
        ] {
            assert!(is_in_disguise(&file(name, inside)), "{name}");
        }
        for (name, inside) in [
            ("beach.jpg", &b"\xff\xd8\xff\xe0"[..]),
            ("build.sh", b"#!/bin/sh\nls"),
            ("notes.txt", b"#!/bin/sh is how it starts"),
            ("tool", b"\x7fELF"),
            ("empty.pdf", b""),
        ] {
            assert!(!is_in_disguise(&file(name, inside)), "{name}");
        }
    }
}
