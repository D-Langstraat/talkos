// ============================================================================
// File: talkos-core/src/core/assistant/stays_here/blank.rs
// Module: Known Values (finding and blanking)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Known passwords and keys, and where they stand in a text.
//
//   - What is kept: a value is kept as salted numbers of its words, never as
//     itself. The salt is new each time TalkOS starts.
//   - What is compared: letters and digits, so a value is also found where a
//     program put slashes in front of its signs. For values made of ordinary
//     words the signs count as well.
//   - How it fits in: values.rs decides what is a password, and find.rs
//     collects them. mod.rs calls `blanked` on the texts that go to a model or
//     to the cloud voice.
//   - Speed: only the first word of a value is looked up at each place, so a
//     long text and thousands of values take little time.
// ============================================================================

use super::values::How;
use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::ops::Range;

/// A value longer than this is held by its beginning.
const MOST_WORDS: usize = 64;
/// More than anybody has. It keeps a strange file from filling the memory.
const MOST: usize = 200_000;

/// One known value, as far as it is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// So many words of letters and digits.
    words: usize,
    /// The salted number made of its words, or of the whole value for
    /// `How::Exactly`.
    sum: u64,
    how: How,
    /// Signs in front of the first word and after the last.
    before: usize,
    after: usize,
}

/// All known values, each under the number of its first word.
#[derive(Default)]
pub(super) struct Known {
    salt: RandomState,
    by_first: HashMap<u64, Vec<Entry>>,
    count: usize,
}

// ============================================================================
// Public API
// ============================================================================

impl Known {
    /// Adds a value. `how` says where it is taken for what it is. A value
    /// without a letter or digit is not added, and one that is known already
    /// changes nothing.
    pub(super) fn learn(&mut self, value: &str, how: How) {
        let mut words = words_in(value);
        // A whole key file is compared to its last letter, however long it is.
        if how != How::Exactly {
            words.truncate(MOST_WORDS);
        }
        let (Some(first), Some(last)) = (words.first(), words.last()) else {
            return;
        };
        let (before, after) = (first.start, value.len() - last.end);
        // The value goes on after what is compared.
        let goes_on = how != How::Exactly && words.len() == MOST_WORDS;
        let after = if goes_on { 0 } else { after };
        let entry = Entry {
            words: words.len(),
            sum: match how {
                How::Exactly => self.sum_as_is(value),
                _ => self.sum_of(value, &words),
            },
            how,
            before,
            after,
        };
        let first = self.sum_of(value, &words[..1]);
        let all = self.by_first.entry(first).or_default();
        if !all.contains(&entry) && self.count < MOST {
            all.push(entry);
            self.count += 1;
        }
    }

    /// Returns the text with `instead` in every place of a known value, or None
    /// when there was none.
    ///
    /// `printed` is true for what a program or a file gave. There a line that
    /// is nothing but one of the values is one, also where it is an ordinary
    /// word.
    pub(super) fn blanked(&self, text: &str, printed: bool, instead: &str) -> Option<String> {
        if self.by_first.is_empty() {
            return None;
        }
        let words = words_in(text);
        let mut found: Vec<Range<usize>> = Vec::new();
        for at in 0..words.len() {
            let Some(all) = self.by_first.get(&self.sum_of(text, &words[at..=at])) else {
                continue;
            };
            let here = all
                .iter()
                .filter_map(|one| self.stands_at(one, text, &words[at..], printed));
            // Several values can begin at the same word. The longest one covers
            // the others.
            if let Some(range) = here.max_by_key(|range| range.end) {
                add(&mut found, range, text);
            }
        }
        if found.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = 0;
        for range in found {
            out.push_str(&text[rest..range.start]);
            out.push_str(instead);
            rest = range.end;
        }
        out.push_str(&text[rest..]);
        Some(out)
    }

    /// Returns the place of `one` in the text if it stands at the first of
    /// these words, with its own signs around it. None if it doesn't.
    fn stands_at(
        &self,
        one: &Entry,
        text: &str,
        words: &[Range<usize>],
        printed: bool,
    ) -> Option<Range<usize>> {
        let words = words.get(..one.words)?;
        let (start, end) = (words[0].start, words[one.words - 1].end);
        let with_signs = around(text, start, end, one);
        let same = match one.how {
            How::Exactly => self.sum_as_is(text.get(with_signs.clone())?) == one.sum,
            _ => self.sum_of(text, words) == one.sum,
        };
        let there = same && (one.how != How::Alone || printed && is_its_own_line(text, start, end));
        there.then_some(with_signs)
    }

    /// Returns the salted number of these words. Capitals and what stands
    /// between the words don't count.
    fn sum_of(&self, text: &str, words: &[Range<usize>]) -> u64 {
        let mut sum = self.salt.build_hasher();
        for word in words {
            // "HUNTER2" is no secret either once somebody has "hunter2".
            for byte in text[word.clone()].bytes() {
                sum.write_u8(byte.to_ascii_lowercase());
            }
            // No text has this byte, so it marks where a word ends. Else "ab c"
            // and "a bc" would be the same.
            sum.write_u8(0xff);
        }
        sum.finish()
    }

    /// Returns the salted number of a text exactly as it is.
    pub(super) fn sum_as_is(&self, text: &str) -> u64 {
        self.salt.hash_one(text)
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns where the words of letters and digits stand. In "\n" that a program
/// wrote out as two signs, the "n" is part of a line break and doesn't belong
/// to the next word.
fn words_in(text: &str) -> Vec<Range<usize>> {
    let mut all = Vec::with_capacity(text.len() / 6);
    let mut start = None;
    let mut skip = false;
    let bytes = text.as_bytes();
    for (at, c) in text.char_indices() {
        let part = !std::mem::take(&mut skip) && c.is_alphanumeric();
        match (part, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                all.push(from..at);
                start = None;
            }
            _ => {}
        }
        skip = c == '\\' && matches!(bytes.get(at + 1), Some(b'n' | b'r' | b't'));
    }
    if let Some(from) = start {
        all.push(from..text.len());
    }
    all
}

/// Returns the place from `start` to `end` made wider by the value's own signs
/// at both ends, where as many signs stand there too.
fn around(text: &str, start: usize, end: usize, one: &Entry) -> Range<usize> {
    let signs = |piece: &str| !piece.contains(|c: char| c.is_alphanumeric() || c.is_whitespace());
    let from = start.checked_sub(one.before);
    let from = from.filter(|from| text.get(*from..start).is_some_and(signs));
    let to = Some(end + one.after).filter(|to| text.get(end..*to).is_some_and(signs));
    from.unwrap_or(start)..to.unwrap_or(end)
}

/// Returns true if there is nothing else on the line but the name of a file or
/// a number in front, the way `grep -r` and `cat -n` print it.
fn is_its_own_line(text: &str, start: usize, end: usize) -> bool {
    let from = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let to = text[end..].find('\n').map_or(text.len(), |at| end + at);
    let before = text[from..start].trim();
    let after = &text[end..to];
    let signs = |piece: &str| !piece.contains(char::is_alphanumeric);
    let file = before.ends_with(':') && before.contains(['.', '/']);
    let number = before.trim_end_matches(':').parse::<u32>().is_ok();
    signs(after) && (signs(before) || file || number)
}

/// Adds a place to those that were found. Places that stand side by side
/// become one, because a key has twenty lines and needs only one gap.
fn add(found: &mut Vec<Range<usize>>, new: Range<usize>, text: &str) {
    match found.last_mut() {
        Some(last)
            if new.start <= last.end
                || text[last.end..new.start]
                    .chars()
                    .all(|c| c.is_whitespace() || "+/=".contains(c)) =>
        {
            last.end = last.end.max(new.end);
        }
        _ => found.push(new),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a `Known` that has learned these values.
    fn known(all: &[(&str, How)]) -> Known {
        let mut known = Known::default();
        for (value, how) in all {
            known.learn(value, *how);
        }
        known
    }

    /// Returns what is left of a printed text, with "#" in place of the values.
    fn left(known: &Known, text: &str) -> String {
        known.blanked(text, true, "#").unwrap_or(text.into())
    }

    /// Values go in many surroundings, words that only look alike stay, and an
    /// ordinary word goes only where it has the line to itself.
    #[test]
    fn a_long_key_goes_to_its_last_letter() {
        for many in [63, 64, 65, 400] {
            let words: Vec<String> = (0..many).map(|n| format!("k{n}x+")).collect();
            let key = [&words.join("/"), "=="].concat();
            let all = known(&[(&key, How::Exactly)]);
            let text = ["key: ", &key, " end"].concat();
            assert_eq!(left(&all, &text), "key: # end", "{many}");
        }
    }

    #[test]
    fn a_value_goes_and_the_rest_stays() {
        let all = known(&[
            ("hunter2", How::Anywhere),
            ("p@ss-w0rd!", How::Anywhere),
            ("blue@door", How::Exactly),
            ("sunshine", How::Alone),
        ]);
        for (text, want) in [
            ("a.txt:mail: hunter2 (old)", "a.txt:mail: # (old)"),
            ("['mail: hunter2\\n', 'x']", "['mail: #\\n', 'x']"),
            ("mail: x\\nhunter2\\n", "mail: x\\n#\\n"),
            ("HUNTER2 hunter22 xhunter2", "# hunter22 xhunter2"),
            ("it is p@ss-w0rd! there", "it is # there"),
            ("\"p\\u0040ss\"", "\"p\\u0040ss\""),
            ("blue@door, the blue door", "#, the blue door"),
            (
                "sunshine\nsunshine today\n./a b.txt:sunshine\n  3\tsunshine",
                "#\nsunshine today\n./a b.txt:#\n  3\t#",
            ),
            ("hunter2\n  hunter2", "#"),
        ] {
            assert_eq!(left(&all, text), want);
        }
        assert!(all.blanked("sunshine", false, "#").is_none());
    }

    /// A long text and thousands of values work together. The time is printed,
    /// and not checked.
    #[test]
    fn a_long_text_takes_no_time() {
        let all: Vec<String> = (0..5000).map(|n| format!("k{n}ey{}", n * 7)).collect();
        let mut known = Known::default();
        for one in &all {
            known.learn(one, How::Anywhere);
        }
        let text = "The boat of k7ey49 lies in the harbour, and 12 more do too.\n".repeat(6000);
        let start = std::time::Instant::now();
        let out = known.blanked(&text, true, "#").unwrap();
        println!("{} KB in {:?}", text.len() / 1000, start.elapsed());
        assert!(!out.contains("k7ey49") && out.contains("harbour"));
    }
}

// END OF FILE
