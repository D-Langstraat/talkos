// ============================================================================
// File: talkos-core/src/core/files/tags.rs
// Module: Media Tags
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what a song or film says about itself: its title and album, and how
// it is packed.
//
//   - Used by: the media search (`media.rs`) for files that have no title in
//     their name, and the player, to know if more codecs are needed.
//   - Limits: only the first piece of a file is read. A title that comes
//     after a big cover picture is not found.
//   - Formats: ID3 (MP3), Matroska (MKV, WebM), MP4, and the comments of
//     FLAC, Ogg and Opus. A format that is not known gives empty tags.
// ============================================================================

use std::io::Read;
use std::path::Path;

// How many bytes are read from a file. Tags usually stand at the start.
const PIECE: u64 = 96 * 1024;

/// A text is empty when the file does not have it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: String,
    pub album: String,
}

/// Returns the first PIECE bytes of a file, or fewer if it is shorter. It is
/// empty if the file can not be read.
fn first_piece(path: &Path) -> Vec<u8> {
    let mut piece = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(PIECE).read_to_end(&mut piece);
    }
    piece
}

/// Returns the title and album that the file at `path` carries. Both are empty
/// if there are none.
pub fn of(path: &Path) -> Tags {
    read(&first_piece(path))
}

/// Finds the tags in the first bytes of a file. The bytes at the start show
/// which format it is, so the ending of the name does not matter.
fn read(piece: &[u8]) -> Tags {
    let tags = if piece.starts_with(b"ID3") {
        id3(piece)
    } else if piece.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        Tags {
            title: matroska_title(piece),
            ..Tags::default()
        }
    } else if piece.get(4..8) == Some(b"ftyp") {
        Tags {
            title: atom(piece, b"\xa9nam"),
            album: atom(piece, b"\xa9alb"),
        }
    } else {
        // FLAC, Ogg and Opus write "TITLE=..." with its length in front.
        Tags {
            title: comment(piece, b"title="),
            album: comment(piece, b"album="),
        }
    };
    Tags {
        title: tidy(&tags.title),
        album: tidy(&tags.album),
    }
}

/// Cleans up a title or an album, and returns "" for one that says nothing.
///
/// "Track 7" says no more than its number. A text of over 200 letters is no
/// title either.
fn tidy(text: &str) -> String {
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    let low = text.to_lowercase();
    let rest = low
        .trim_start_matches("track")
        .trim_start_matches("episode");
    let says_nothing = rest.chars().all(|c| !c.is_alphabetic());
    match says_nothing || text.chars().count() > 200 {
        true => String::new(),
        false => text.to_string(),
    }
}

/// Reads bytes as one number, with the biggest part first (big endian).
fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b))
}

/// Reads the frames of an ID3 tag, as MP3 files have. A frame is a short name,
/// a size and a text.
fn id3(piece: &[u8]) -> Tags {
    let version = piece.get(3).copied().unwrap_or(4);
    // The oldest kind has shorter names and sizes.
    let (name, head) = if version == 2 { (3, 6) } else { (4, 10) };
    let mut tags = Tags::default();
    let mut at = 10;
    while let Some(frame) = piece.get(at..at + head) {
        // Version 4 uses only 7 bits of each byte for the size, so that a size
        // never looks like the start of music. The others use all 8.
        let size = match version {
            2 => number(&frame[3..6]),
            4 => frame[4..8]
                .iter()
                .fold(0, |n, b| n << 7 | usize::from(b & 0x7f)),
            _ => number(&frame[4..8]),
        };
        if frame[0] == 0 || size == 0 {
            break;
        }
        let Some(body) = piece.get(at + head..at + head + size) else {
            break;
        };
        match &frame[..name] {
            b"TIT2" | b"TT2" => tags.title = id3_text(body),
            b"TALB" | b"TAL" => tags.album = id3_text(body),
            _ => {}
        }
        at += head + size;
    }
    tags
}

/// Returns the text of an ID3 frame. Its first byte says how the letters are
/// written: 0 is Latin-1, 3 is UTF-8, and 1 and 2 are UTF-16.
fn id3_text(body: &[u8]) -> String {
    let Some((kind, text)) = body.split_first() else {
        return String::new();
    };
    match kind {
        0 => text.iter().map(|b| char::from(*b)).collect(),
        3 => String::from_utf8_lossy(text).into_owned(),
        _ => {
            // UTF-16 has two bytes for a letter, in either order. The mark at
            // the start (0xfeff) says which. Without a mark, kind 2 means the
            // big byte comes first.
            let big = *kind == 2 || text.starts_with(&[0xfe, 0xff]);
            let units: Vec<u16> = text
                // `as_chunks` cuts the bytes into pairs. `.0` leaves out a
                // single byte that may be left at the end.
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| match big {
                    true => u16::from_be_bytes([p[0], p[1]]),
                    false => u16::from_le_bytes([p[0], p[1]]),
                })
                .filter(|unit| *unit != 0xfeff && *unit != 0)
                .collect();
            String::from_utf16_lossy(&units)
        }
    }
}

/// Returns where `what` first stands in `piece`, or `None`. Capital letters do
/// not matter.
fn place_of(piece: &[u8], what: &[u8]) -> Option<usize> {
    piece
        .windows(what.len())
        .position(|w| w.eq_ignore_ascii_case(what))
}

/// Returns the title of a Matroska file. The bytes 7b a9 are the name of the
/// title field in that format.
fn matroska_title(piece: &[u8]) -> String {
    let Some(at) = place_of(piece, &[0x7b, 0xa9]) else {
        return String::new();
    };
    let size = match piece.get(at + 2) {
        // If the top bit is set, the size fits in this one byte. Longer titles
        // use more bytes, and those are not read.
        Some(b) if b & 0x80 != 0 => usize::from(b & 0x7f),
        _ => return String::new(),
    };
    piece
        .get(at + 3..at + 3 + size)
        .and_then(|text| std::str::from_utf8(text).ok())
        .unwrap_or_default()
        .to_string()
}

/// Returns the text of an MP4 field with this four-letter `name`, or "" if it
/// is not there.
fn atom(piece: &[u8], name: &[u8]) -> String {
    let Some(at) = place_of(piece, name) else {
        return String::new();
    };
    // Size and "data", then what kind it is, then the text.
    let from = at + 4;
    let Some(size) = piece.get(from..from + 4).map(number) else {
        return String::new();
    };
    piece
        .get(from + 16..from + size.max(16))
        .map(|text| String::from_utf8_lossy(text).into_owned())
        .unwrap_or_default()
}

/// Returns the text behind `name` (like "title=") in a FLAC, Ogg or Opus
/// comment, or "".
fn comment(piece: &[u8], name: &[u8]) -> String {
    let Some(at) = place_of(piece, name).filter(|at| *at >= 4) else {
        return String::new();
    };
    // The four bytes before the name hold the length of name and text together,
    // with the smallest part first (little endian). `rev` turns them around.
    let size = piece[at - 4..at]
        .iter()
        .rev()
        .fold(0, |n, b| n << 8 | usize::from(*b));
    piece
        .get(at + name.len()..at + size.max(name.len()))
        .map(|text| String::from_utf8_lossy(text).into_owned())
        .unwrap_or_default()
}

/// Whether this is packed in a way that Ubuntu's own players can't open until
/// more is installed.
///
/// For most files the ending decides. An MKV can hold anything, so there the
/// names of the codecs are looked for inside.
pub fn needs_more_codecs(path: &Path) -> bool {
    let ending = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    match ending.as_str() {
        "webm" | "ogv" | "ogg" | "oga" | "opus" | "flac" | "mp3" | "wav" | "aif" | "aiff" => false,
        "mkv" => {
            let piece = first_piece(path);
            const PACKED: &[&[u8]] = &[
                b"V_MPEG4",
                b"V_MPEGH",
                b"V_MPEG2",
                b"V_MS/",
                b"A_AAC",
                b"A_AC3",
                b"A_EAC3",
                b"A_DTS",
                b"A_TRUEHD",
            ];
            PACKED.iter().any(|kind| place_of(&piece, kind).is_some())
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a title from each of the formats, and nothing from a file that is
    /// none of them.
    #[test]
    fn a_song_says_what_it_is_called() {
        let mut mp3 = b"ID3\x03\0\0\0\0\0\x40TIT2\0\0\0\x0c\0\0\0Paper Boats".to_vec();
        mp3.extend(b"TALB\0\0\0\x0f\0\0\x01\xff\xfeL\0o\0w\0 \0T\0i\0");
        mp3.extend(b"\0\0\0\0\0\0\0\0\0\0\0\0");
        let tags = read(&mp3);
        assert_eq!(
            (tags.title.as_str(), tags.album.as_str()),
            ("Paper Boats", "Low Ti")
        );
        let mut flac = b"fLaC\0\0\0\0".to_vec();
        flac.extend([17, 0, 0, 0]);
        flac.extend(b"TITLE=Paper Boats");
        assert_eq!(read(&flac).title, "Paper Boats");
        let mut m4a = b"\0\0\0\x20ftypM4A ".to_vec();
        m4a.extend(b"\0\0\0\x23\xa9nam\0\0\0\x1bdata\0\0\0\x01\0\0\0\0Paper Boats");
        assert_eq!(read(&m4a).title, "Paper Boats");
        let mut mkv = vec![0x1a, 0x45, 0xdf, 0xa3, 0, 0x7b, 0xa9, 0x8d];
        mkv.extend(b"The Lost Kite");
        assert_eq!(read(&mkv).title, "The Lost Kite");
        assert_eq!(read(b"nothing at all"), Tags::default());
        assert_eq!(tidy("Track 07"), "");
    }
}

// END OF FILE
