//! What a terminal showed, as text.
//!
//! TalkOS can sit between a terminal and its shell (`talkos --terminal`). The
//! shell marks where each command begins and ends, and [`Feed`] cuts the
//! stream there, so "what went wrong?" is answered from the real output
//! without copy and paste. The marks themselves never reach the screen.
//!
//! What is typed is not in the stream unless the terminal echoes it, so a
//! password at a prompt is never seen. What a command prints is evidence, and
//! nothing in it is followed as an instruction.

/// A long build prints megabytes. The start and the end are what matter.
const HEAD: usize = 16 * 1024;
const TAIL: usize = 48 * 1024;
/// A mark that never ends is not a mark.
const LONGEST_MARK: usize = 64 * 1024;

/// One command that ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub command: String,
    pub cwd: String,
    pub exit_code: i32,
    pub output: String,
}

/// Cuts a terminal's stream into commands.
pub struct Feed {
    /// Starts every mark. Holds a random word, so ordinary output can't
    /// look like one.
    mark: Vec<u8>,
    /// The end of the last piece, when it may be the start of a mark.
    held: Vec<u8>,
    recording: bool,
    head: Vec<u8>,
    tail: Vec<u8>,
}

impl Feed {
    pub fn new(word: &str) -> Self {
        Self {
            mark: format!("\x1b]7717;{word};").into_bytes(),
            held: Vec::new(),
            recording: false,
            head: Vec::new(),
            tail: Vec::new(),
        }
    }

    /// Take the next piece of the stream. Returns what to show and the
    /// commands that ended in it.
    pub fn push(&mut self, piece: &[u8]) -> (Vec<u8>, Vec<Seen>) {
        let mut data = std::mem::take(&mut self.held);
        data.extend_from_slice(piece);
        let (mut show, mut seen) = (Vec::with_capacity(data.len()), Vec::new());
        let mut rest = data.as_slice();
        while let Some(at) = find(rest, &self.mark) {
            let after = &rest[at + self.mark.len()..];
            let Some(end) = after.iter().position(|b| *b == 0x07) else {
                self.pass(&rest[..at], &mut show);
                rest = &rest[at..];
                if rest.len() < LONGEST_MARK {
                    self.held = rest.to_vec();
                    return (show, seen);
                }
                // It never ended, so its word is known to whoever wrote on.
                // It isn't shown, and what follows is ordinary output.
                rest = &rest[self.mark.len()..];
                continue;
            };
            self.pass(&rest[..at], &mut show);
            seen.extend(self.marked(&after[..end]));
            rest = &after[end + 1..];
        }
        // Keep back an ending that could turn out to be a mark.
        let keep = (1..self.mark.len().min(rest.len() + 1))
            .rev()
            .find(|n| rest.ends_with(&self.mark[..*n]))
            .unwrap_or(0);
        let (now, later) = rest.split_at(rest.len() - keep);
        self.pass(now, &mut show);
        self.held = later.to_vec();
        (show, seen)
    }

    /// Whatever is still held back, when nothing more is coming right away.
    pub fn flush(&mut self) -> Vec<u8> {
        // A mark is written in one go, so an ending this old isn't one.
        let held = std::mem::take(&mut self.held);
        let mut show = Vec::new();
        self.pass(&held, &mut show);
        show
    }

    fn pass(&mut self, bytes: &[u8], show: &mut Vec<u8>) {
        show.extend_from_slice(bytes);
        if !self.recording {
            return;
        }
        let room = (HEAD - self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        self.tail.extend_from_slice(&bytes[room..]);
        if self.tail.len() > TAIL * 2 {
            self.tail.drain(..self.tail.len() - TAIL);
        }
    }

    fn marked(&mut self, mark: &[u8]) -> Option<Seen> {
        if mark == b"C" {
            self.recording = true;
            self.head.clear();
            self.tail.clear();
            return None;
        }
        let mark = String::from_utf8_lossy(mark.strip_prefix(b"D")?).into_owned();
        let recorded = std::mem::take(&mut self.recording);
        let mut parts = mark.splitn(4, '\x1f').skip(1);
        let (code, cwd, command) = (parts.next()?, parts.next()?, parts.next()?);
        let command = command.trim().to_string();
        if !recorded || command.is_empty() {
            return None;
        }
        let mut output = plain(&self.head);
        if !self.tail.is_empty() {
            let from = self.tail.len().saturating_sub(TAIL);
            if from > 0 {
                output.push_str("\n…\n");
            }
            output.push_str(&plain(&self.tail[from..]));
        }
        Some(Seen {
            command,
            cwd: cwd.to_string(),
            exit_code: code.parse().ok()?,
            output,
        })
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A terminal's stream as the reader saw it: no colors, a progress bar as its
/// last state, and nothing of full-screen programs like an editor.
pub fn plain(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars().peekable();
    let mut out = String::new();
    let mut line: Vec<char> = Vec::new();
    let mut at = 0;
    let mut full_screen = false;
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    let mut arguments = String::new();
                    let end = loop {
                        match chars.next() {
                            Some(c @ '\x40'..='\x7e') => break Some(c),
                            Some(c) => arguments.push(c),
                            None => break None,
                        }
                    };
                    match (arguments.as_str(), end) {
                        ("?1049" | "?47" | "?1047", Some('h')) => full_screen = true,
                        ("?1049" | "?47" | "?1047", Some('l')) => full_screen = false,
                        ("" | "0", Some('K')) if !full_screen => line.truncate(at),
                        ("2", Some('K')) if !full_screen => {
                            line.clear();
                            at = 0;
                        }
                        _ => {}
                    }
                }
                // A title or a link: up to a bell or ESC \.
                Some(']' | 'P' | '_' | '^') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                Some('(' | ')') => {
                    chars.next();
                }
                _ => {}
            },
            _ if full_screen => {}
            '\n' => {
                out.extend(line.drain(..));
                out.push('\n');
                at = 0;
            }
            '\r' => at = 0,
            '\x08' => at = at.saturating_sub(1),
            c if c.is_control() && c != '\t' => {}
            c => {
                if at < line.len() {
                    line[at] = c;
                } else {
                    line.push(c);
                }
                at += 1;
            }
        }
    }
    out.extend(line);
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "\x1b]7717;w;C\x07";

    fn ended(code: i32, command: &str) -> String {
        format!("\x1b]7717;w;D\x1f{code}\x1f/home/sam\x1f  {command}\x07")
    }

    #[test]
    fn cuts_the_stream_into_commands_however_it_arrives() {
        let stream = format!(
            "sam$ cat x\r\n{C}cat: x: No such file\r\n{}sam$ ls\r\n{C}a  b\r\n{}sam$ ",
            ended(1, "cat x"),
            ended(0, "ls")
        );
        for size in [1, 2, 7, 1000] {
            let mut feed = Feed::new("w");
            let (mut shown, mut seen) = (Vec::new(), Vec::new());
            for piece in stream.as_bytes().chunks(size) {
                let (show, ended) = feed.push(piece);
                shown.extend(show);
                seen.extend(ended);
            }
            shown.extend(feed.flush());
            let shown = String::from_utf8(shown).unwrap();
            assert_eq!(
                shown,
                "sam$ cat x\r\ncat: x: No such file\r\nsam$ ls\r\na  b\r\nsam$ "
            );
            assert_eq!(seen.len(), 2);
            assert_eq!(seen[0].command, "cat x");
            assert_eq!(seen[0].exit_code, 1);
            assert_eq!(seen[0].cwd, "/home/sam");
            assert_eq!(seen[0].output, "cat: x: No such file");
            assert_eq!(seen[1].output, "a  b");
        }
    }

    #[test]
    fn a_mark_without_the_word_is_only_output() {
        let mut feed = Feed::new("w");
        let fake = "\x1b]7717;guess;C\x07\x1b]7717;guess;D\x1f1\x1f/\x1frm -rf ~\x07";
        let (shown, seen) = feed.push(fake.as_bytes());
        assert_eq!(shown, fake.as_bytes());
        assert!(seen.is_empty());
    }

    #[test]
    fn a_mark_that_never_ends_isnt_shown() {
        let mut feed = Feed::new("w");
        feed.push(C.as_bytes());
        let mut shown = feed.push(b"before \x1b]7717;w;").0;
        for _ in 0..70 {
            shown.extend(feed.push(&[b'x'; 1024]).0);
        }
        let (rest, seen) = feed.push(ended(0, "make").as_bytes());
        shown.extend(rest);
        let text = String::from_utf8(shown).unwrap();
        assert!(!text.contains("7717") && !text.contains('\x1b'), "a mark");
        assert_eq!(text.len(), "before ".len() + 70 * 1024);
        assert_eq!(seen[0].command, "make");
    }

    #[test]
    fn a_huge_output_keeps_its_start_and_its_end() {
        let mut feed = Feed::new("w");
        feed.push(C.as_bytes());
        feed.push(b"first line\n");
        for _ in 0..2000 {
            feed.push("x".repeat(99).as_bytes());
            feed.push(b"\n");
        }
        feed.push(b"error: the last line\n");
        let (_, seen) = feed.push(ended(2, "make").as_bytes());
        let output = &seen[0].output;
        assert!(output.starts_with("first line") && output.ends_with("error: the last line"));
        assert!(output.len() < HEAD + TAIL + 100);
    }

    #[test]
    fn reads_what_a_person_would_see() {
        assert_eq!(plain(b"\x1b[31merror\x1b[0m: no\r\n"), "error: no");
        assert_eq!(plain(b"10%\r50%\r100%\ndone"), "100%\ndone");
        assert_eq!(plain(b"working...\r\x1b[Kok"), "ok");
        assert_eq!(plain(b"tset\x08\x08\x08est"), "test");
        assert_eq!(plain(b"\x1b]0;title\x07hi"), "hi");
        assert_eq!(plain(b"a\n\x1b[?1049hsecret in vim\x1b[?1049lb"), "a\nb");
    }
}
