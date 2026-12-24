//! What a song or film says about itself: its title and album, and how it is
//! packed. Only the first piece of a file is read.

use std::io::Read;
use std::path::Path;

const PIECE: u64 = 96 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: String,
    pub album: String,
}

fn first_piece(path: &Path) -> Vec<u8> {
    let mut piece = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(PIECE).read_to_end(&mut piece);
    }
    piece
}

pub fn of(path: &Path) -> Tags {
    read(&first_piece(path))
}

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

/// "Track 7" says no more than its number.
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

fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b))
}

fn id3(piece: &[u8]) -> Tags {
    let version = piece.get(3).copied().unwrap_or(4);
    // The oldest kind has shorter names and sizes.
    let (name, head) = if version == 2 { (3, 6) } else { (4, 10) };
    let mut tags = Tags::default();
    let mut at = 10;
    while let Some(frame) = piece.get(at..at + head) {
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

fn id3_text(body: &[u8]) -> String {
    let Some((kind, text)) = body.split_first() else {
        return String::new();
    };
    match kind {
        0 => text.iter().map(|b| char::from(*b)).collect(),
        3 => String::from_utf8_lossy(text).into_owned(),
        _ => {
            let big = *kind == 2 || text.starts_with(&[0xfe, 0xff]);
            let units: Vec<u16> = text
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

fn place_of(piece: &[u8], what: &[u8]) -> Option<usize> {
    piece
        .windows(what.len())
        .position(|w| w.eq_ignore_ascii_case(what))
}

fn matroska_title(piece: &[u8]) -> String {
    let Some(at) = place_of(piece, &[0x7b, 0xa9]) else {
        return String::new();
    };
    let size = match piece.get(at + 2) {
        Some(b) if b & 0x80 != 0 => usize::from(b & 0x7f),
        _ => return String::new(),
    };
    piece
        .get(at + 3..at + 3 + size)
        .and_then(|text| std::str::from_utf8(text).ok())
        .unwrap_or_default()
        .to_string()
}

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

fn comment(piece: &[u8], name: &[u8]) -> String {
    let Some(at) = place_of(piece, name).filter(|at| *at >= 4) else {
        return String::new();
    };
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
