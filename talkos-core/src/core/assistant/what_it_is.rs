// ============================================================================
// File: talkos-core/src/core/assistant/what_it_is.rs
// Module: What It Is (a look inside before opening)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What a file is, by what is in it, where its name says nothing or says
// something else.
//
//   - "photo" without an ending is still a photo, and "tool.bin" can be an
//     app to install.
//   - A program that is called "photo.jpg" is no photo: that one is told and
//     not opened.
//   - How it fits in: launch.rs asks here before it opens a file, and
//     dropped.rs when a file is dropped into the chat.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::exec::right_name;
use crate::t;
use std::io::Read;
use std::path::Path;

/// Endings that a download has when nobody knows better.
const SAYS_NOTHING: &[&str] = &["bin", "download", "dat", "tmp", "file", "unknown", "obj"];
/// Endings of files that are only looked at or listened to. None of them is
/// ever a program.
const TO_LOOK_AT: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "bmp", "tif", "tiff", "svg", "mp3", "ogg",
    "flac", "wav", "m4a", "mp4", "mkv", "mov", "avi", "webm", "pdf", "doc", "docx", "odt", "xls",
    "xlsx", "ods", "ppt", "pptx", "odp", "epub", "rtf",
];
/// Made of words, so a first line that names a program is usual there.
const WORDS: &[&str] = &["txt", "md", "csv", "log", "json", "xml", "html"];

/// What the first bytes of a file say about running it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Starts {
    /// A program for Linux or for Windows.
    Program,
    /// The first line says which program runs it.
    Script,
    AnythingElse,
}

/// Reads the first four bytes of a file and says what they mean. A file that
/// can't be read is `AnythingElse`.
fn starts(path: &Path) -> Starts {
    let mut first = [0; 4];
    let read = std::fs::File::open(path).and_then(|mut file| file.read(&mut first));
    match &first[..read.unwrap_or(0)] {
        // The first is the mark of a program for Linux (ELF), the second that
        // of one for Windows.
        [0x7f, b'E', b'L', b'F'] | [b'M', b'Z', ..] => Starts::Program,
        [b'#', b'!', ..] => Starts::Script,
        _ => Starts::AnythingElse,
    }
}

/// Returns the ending of the name in small letters, or "" if it has none.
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
            Starts::Program => TO_LOOK_AT.contains(&end) || WORDS.contains(&end),
            Starts::Script => TO_LOOK_AT.contains(&end),
            Starts::AnythingElse => false,
        }
}

/// Returns the reply that warns about such a file and does not open it.
pub(super) fn a_warning(name: &str) -> Reply {
    Reply::sorry(t!("what_it_is.in_disguise", name = name))
}

impl Assistant {
    /// Decides about a file that is to be opened, by what is in it.
    ///
    /// `name` is what the reply calls it. `None` when its usual app is right, and
    /// the caller opens it as always.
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
        if starts(path) == Starts::Program {
            return Some(Reply::sorry(t!("what_it_is.a_program", name = name)));
        }
        // The desktop knows which app opens a kind of file. The kind is found
        // by what is in the file, because the name does not say it.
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

    /// Programs with the name of a picture or a text are found. Real pictures,
    /// scripts and programs with an honest name are not.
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

// END OF FILE
