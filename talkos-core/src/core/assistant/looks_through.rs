//! A look through their files for a few words, in names and in what stands in
//! them, whatever kind of file it is. A command that reads text finds nothing
//! in a letter from an office program, and whoever answers would try one after
//! the other.

use super::engine::{looks_secret, Assistant, Session};
use super::read_here;
use super::what_stands_in::Kind;
use crate::core::exec::journal::redact;
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::core::text::shorten;
use crate::t;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// So many files are looked at, the newest first.
const MOST_FILES: usize = 20_000;
/// Those that have to be unpacked take longer.
const MOST_PACKED: usize = 600;
const MOST_BYTES: u64 = 4 * 1024 * 1024;
const FILES_TOLD: usize = 30;
const LINES_TOLD: usize = 4;
const LONGEST_LINE: usize = 220;

struct Hit {
    path: PathBuf,
    when: SystemTime,
    by_name: usize,
    /// How many of the words stand in it.
    words: usize,
    lines: Vec<String>,
    more: usize,
}

/// Small letters without their accents: "Año" is found by "ano".
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for letter in text.chars().flat_map(char::to_lowercase) {
        plain.push_str(match letter {
            '\u{300}'..='\u{36f}' => "",
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' | 'č' | 'ć' => "c",
            'è' | 'é' | 'ê' | 'ë' | 'ę' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' | 'ń' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'š' | 'ś' => "s",
            'ž' | 'ź' | 'ż' => "z",
            'ß' => "ss",
            other => {
                plain.push(other);
                continue;
            }
        });
    }
    plain
}

/// The lines that have one of the words, and how many of the words there are.
fn found_in(text: &str, words: &[String]) -> (usize, Vec<String>, usize) {
    let mut seen = vec![false; words.len()];
    let mut lines = Vec::new();
    let mut more = 0;
    for (nth, line) in text.lines().enumerate() {
        let low = plain(line);
        let mut here = false;
        for (word, seen) in words.iter().zip(&mut seen) {
            let is = low.contains(word.as_str());
            (*seen, here) = (*seen || is, here || is);
        }
        if !here {
            continue;
        }
        if lines.len() == LINES_TOLD {
            more += 1;
            continue;
        }
        // The word may stand far behind in a long line.
        let at = words
            .iter()
            .filter_map(|word| low.find(word.as_str()))
            .min();
        let skip = at.map_or(0, |at| low[..at].chars().count().saturating_sub(60));
        let part: String = line.chars().skip(skip).collect();
        let part = part.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(format!("  {}: {}", nth + 1, shorten(&part, LONGEST_LINE)));
    }
    (seen.iter().filter(|seen| **seen).count(), lines, more)
}

impl Assistant {
    /// Every file below here that he may read, the newest first. Whatever is
    /// hidden belongs to a program.
    fn files_below(&self, folder: &Path) -> (Vec<(PathBuf, SystemTime)>, usize) {
        let mut files = Vec::new();
        let mut closed = 0;
        let mut left = vec![folder.to_path_buf()];
        while let Some(folder) = left.pop() {
            if self.shut_out(&folder, true).is_some() {
                closed += 1;
                continue;
            }
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                let Ok(about) = entry.metadata() else {
                    continue;
                };
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                if about.is_dir() {
                    left.push(path);
                } else if about.is_file() && files.len() < MOST_FILES {
                    files.push((path, about.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
                }
            }
        }
        files.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
        (files, closed)
    }

    /// What stands in those that a program packed, all in one go.
    fn unpack_all(&self, packed: &[(PathBuf, Kind)], to: &Path) {
        let list: String = packed
            .iter()
            .enumerate()
            .map(|(nth, (path, kind))| {
                let out = to.join(nth.to_string());
                [
                    kind.short(),
                    &path.to_string_lossy(),
                    &out.to_string_lossy(),
                    "",
                ]
                .join("\0")
            })
            .collect();
        let names = to.join("list");
        if packed.is_empty() || std::fs::write(&names, list).is_err() {
            return;
        }
        let each = "case $0 in pdf) pdftotext -layout -- \"$1\" \"$2\";; \
                    words) python3 -I \"$WORDS\" \"$1\" all > \"$2\";; \
                    *) python3 -I \"$INSIDES\" \"$1\" \"$0\" > \"$2\";; esac 2>/dev/null";
        let (words, insides) = (to.join("words.py"), to.join("insides.py"));
        let written = std::fs::write(&words, super::what_stands_in::WORDS_IN_A_DOCUMENT)
            .and_then(|()| std::fs::write(&insides, super::what_stands_in::INSIDES));
        if written.is_err() {
            return;
        }
        let shown = |path: &Path| quote(&path.to_string_lossy());
        self.look_up(&format!(
            "WORDS={} INSIDES={} xargs -0 -n 3 -P 4 -a {} bash -c {}; true",
            shown(&words),
            shown(&insides),
            shown(&names),
            quote(each)
        ));
    }

    pub(super) fn looks_through_files(
        &self,
        session: &Session,
        words: &[String],
        folder: Option<&str>,
    ) -> Result<String, String> {
        let words: Vec<String> = words
            .iter()
            .map(|word| plain(word.trim()))
            .filter(|word| !word.is_empty())
            .collect();
        if words.is_empty() {
            return Err("\"words\" is missing".into());
        }
        let folder = match folder {
            Some(folder) => {
                let folder = paths::expand_home(folder);
                let here = self.cwd(session).join(&folder);
                match folder.is_absolute() || here.is_dir() {
                    true => here,
                    false => self.parts.home.join(folder),
                }
            }
            None => self.parts.home.clone(),
        };
        if !folder.is_dir() {
            return Err(t!("tools.no_such_folder", name = paths::friendly(&folder)));
        }
        if let Some(closed) = self.shut_out(&folder, true) {
            return Err(closed.text);
        }
        let (files, closed) = self.files_below(&folder);
        let count = files.len();
        let place = tempfile::Builder::new().prefix("talkos-").tempdir();
        let place = place.map_err(|e| e.to_string())?;
        let mut packed = Vec::new();
        let mut plain_ones = Vec::new();
        for (path, when) in files {
            match super::what_stands_in::kind_at(&path) {
                Some(kind) if kind.is_packed() && packed.len() < MOST_PACKED => {
                    packed.push(((path, kind), when));
                }
                kind => plain_ones.push((path, when, kind)),
            }
        }
        let (packed, times): (Vec<_>, Vec<_>) = packed.into_iter().unzip();
        self.unpack_all(&packed, place.path());
        let mut hits = Vec::new();
        let mut look = |path: PathBuf, when: SystemTime, text: Option<String>| {
            // "Recipes" is mostly the folder, and what lies in it has the name
            // of a dish.
            let below = path.strip_prefix(&folder).unwrap_or(&path);
            let name = plain(&below.to_string_lossy());
            let by_name = words
                .iter()
                .filter(|word| name.contains(word.as_str()))
                .count();
            let text = text.filter(|_| !looks_secret(&path)).unwrap_or_default();
            let (inside, lines, more) = found_in(&redact(&text), &words);
            if by_name + inside > 0 {
                let words = inside.max(by_name);
                hits.push(Hit {
                    path,
                    when,
                    by_name,
                    words,
                    lines,
                    more,
                });
            }
        };
        for (nth, ((path, _), when)) in packed.into_iter().zip(times).enumerate() {
            let text = std::fs::read(place.path().join(nth.to_string())).ok();
            look(
                path,
                when,
                text.map(|t| String::from_utf8_lossy(&t).into_owned()),
            );
        }
        for (path, when, kind) in plain_ones {
            let small = std::fs::metadata(&path).is_ok_and(|about| about.len() <= MOST_BYTES);
            let text = kind
                .filter(|_| small)
                .and_then(|_| super::what_stands_in::text_at(&path));
            look(path, when, text);
        }
        if hits.is_empty() {
            return Ok(t!("tools.found_nowhere", count = count, closed = closed));
        }
        hits.sort_by_key(|hit| std::cmp::Reverse((hit.words, hit.by_name, hit.when)));
        let (files, lines) = match self.has_tools_here() {
            true => (read_here::FILES_TOLD, read_here::LINES_TOLD),
            false => (FILES_TOLD, LINES_TOLD),
        };
        let left = hits.len().saturating_sub(files);
        let mut told = t!(
            "tools.found_in",
            hits = hits.len(),
            count = count,
            closed = closed
        );
        for hit in hits.into_iter().take(files) {
            let when: chrono::DateTime<chrono::Local> = hit.when.into();
            told.push_str(&format!(
                "\n{} ({})",
                paths::friendly(&hit.path),
                when.format("%Y-%m-%d")
            ));
            for line in hit.lines.iter().take(lines) {
                told.push('\n');
                told.push_str(line);
            }
            let more = hit.more + hit.lines.len().saturating_sub(lines);
            if more > 0 {
                told.push('\n');
                told.push_str(&t!("tools.more_lines_in_it", count = more));
            }
        }
        if left > 0 {
            told.push('\n');
            told.push_str(&t!("tools.more_files", count = left));
        }
        Ok(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_found_without_its_accents() {
        let words = vec![plain("Año"), plain("café")];
        let (count, lines, more) = found_in("nothing\nel ano nuevo\nCafe\u{301} at nine", &words);
        assert_eq!((count, more), (2, 0));
        assert_eq!(lines, ["  2: el ano nuevo", "  3: Cafe\u{301} at nine"]);
    }

    #[test]
    fn far_behind_in_a_long_line_it_is_still_shown() {
        let line = ["lamp ".repeat(200).as_str(), "the red kite"].concat();
        let (_, lines, _) = found_in(&line, &["kite".to_string()]);
        assert!(lines[0].contains("red kite"), "{lines:?}");
    }
}
