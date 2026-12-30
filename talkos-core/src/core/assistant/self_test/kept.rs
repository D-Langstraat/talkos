//! What a test has done so far, one line for each thing that is finished.
//!
//! A test takes hours, and a computer is switched off before that. So each
//! half is on the disk the moment it is there, and the next start goes on
//! after the last one. A line that was cut in half is asked again.

use crate::core::{paths, stores};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const FOLDER: &str = "self_test";
/// Held for as long as a test works, so that there is never a second one.
const WORKS: &str = "works";
/// There as soon as they want it to end.
const STOP: &str = "stop";
/// Touched when they ask Paco something, so that the test steps aside.
const SOMEONE: &str = "someone";

/// Which model it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Which {
    Here,
    Cloud,
    /// Questions about the world, which are looked up on the real web.
    WebHere,
    WebCloud,
}

impl Which {
    pub fn word(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Cloud => "cloud",
            Self::WebHere => "webhere",
            Self::WebCloud => "webcloud",
        }
    }

    const ALL: [Self; 4] = [Self::Here, Self::Cloud, Self::WebHere, Self::WebCloud];

    pub fn is_cloud(self) -> bool {
        matches!(self, Self::Cloud | Self::WebCloud)
    }

    pub fn is_web(self) -> bool {
        matches!(self, Self::WebHere | Self::WebCloud)
    }

    pub fn called(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|which| which.word() == word)
    }
}

/// Who answered: the model by itself, or Paco with the same model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Who {
    Bare,
    Paco,
}

/// What a test was begun with. With another model or other questions the
/// answers from before belong to another test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Begun {
    pub which: Which,
    pub model: String,
    pub questions: String,
    pub items: usize,
    pub at: DateTime<Local>,
    /// Chosen at the start, so that stopping and going on fills one file.
    pub report: PathBuf,
}

/// How much went to the model at once, in short.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Sent {
    /// Letters of the instructions in front of the chat.
    pub system: usize,
    pub messages: usize,
    pub tools: usize,
}

/// One question and what came back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Turn {
    pub answer: String,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sent: Vec<Sent>,
    /// What would have run for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ran: Vec<String>,
    /// What he would have looked at for himself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looked: Vec<String>,
    /// Pages on the web that the answer rests on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Half {
    pub nth: usize,
    pub who: Who,
    pub turns: Vec<Turn>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Line {
    Begun(Begun),
    Half(Half),
    /// Dollars, as far as they can be estimated.
    Spent(f64),
    /// Why it ended before it was done.
    Ended(String),
}

/// One test, as far as it is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Kept {
    place: Place,
    pub begun: Begun,
    pub halves: Vec<Half>,
    pub spent: f64,
    pub ended: Option<String>,
}

impl Kept {
    fn add(&mut self, line: Line) {
        match line {
            Line::Begun(begun) => self.begun = begun,
            Line::Half(half) => {
                // It went on after whatever had ended it.
                self.ended = None;
                self.halves.push(half);
            }
            Line::Spent(dollars) => self.spent += dollars,
            Line::Ended(why) => self.ended = Some(why),
        }
    }

    /// Write it down now, and know it.
    pub fn note(&mut self, line: Line) -> Result<(), String> {
        self.place.append(self.begun.which, &line)?;
        self.add(line);
        Ok(())
    }

    pub fn of(&self, nth: usize, who: Who) -> Option<&Half> {
        self.halves.iter().find(|h| h.nth == nth && h.who == who)
    }

    /// Items that both have answered.
    pub fn done(&self) -> usize {
        let bare = self.halves.iter().filter(|h| h.who == Who::Bare);
        bare.filter(|h| self.of(h.nth, Who::Paco).is_some()).count()
    }

    pub fn is_done(&self) -> bool {
        self.done() >= self.begun.items
    }

    /// How long the rest takes, going by what is done.
    pub fn left(&self) -> Option<Duration> {
        const ENOUGH_TO_TELL: usize = 6;
        let count = self.halves.len();
        let turns = self.halves.iter().flat_map(|h| &h.turns);
        let took: u64 = turns.map(|t| t.ms).sum();
        let rest = (self.begun.items * 2).saturating_sub(count) as u64;
        let each = took.checked_div(count as u64)?;
        (count >= ENOUGH_TO_TELL).then(|| Duration::from_millis(each * rest))
    }
}

/// The folder it is all in. The test itself moves into other folders than the
/// person's, so whoever writes here has to know the place from before.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Place(pub PathBuf);

impl Place {
    pub fn usual() -> Self {
        Self(stores::at(FOLDER))
    }

    fn file(&self, which: Which) -> PathBuf {
        self.0.join([which.word(), ".jsonl"].concat())
    }

    pub fn read(&self, which: Which) -> Option<Kept> {
        let text = std::fs::read_to_string(self.file(which)).ok()?;
        let mut lines = text.lines().filter_map(|l| serde_json::from_str(l).ok());
        let Some(Line::Begun(begun)) = lines.next() else {
            return None;
        };
        let mut kept = Kept {
            place: self.clone(),
            begun,
            halves: Vec::new(),
            spent: 0.0,
            ended: None,
        };
        lines.for_each(|line| kept.add(line));
        Some(kept)
    }

    /// The one that was worked on last.
    pub fn last(&self) -> Option<Kept> {
        let when = |which: &Which| self.file(*which).metadata().ok()?.modified().ok();
        Which::ALL
            .into_iter()
            .filter(|which| when(which).is_some())
            .max_by_key(when)
            .and_then(|which| self.read(which))
    }

    /// Throw away the test before this one and begin.
    pub fn begin(&self, begun: Begun) -> Result<Kept, String> {
        paths::create_private_dir(&self.0).map_err(|e| e.to_string())?;
        let which = begun.which;
        match std::fs::remove_file(self.file(which)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        self.append(which, &Line::Begun(begun))?;
        let unread = || self.file(which).display().to_string();
        self.read(which).ok_or_else(unread)
    }

    fn append(&self, which: Which, line: &Line) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            let path = self.file(which);
            // The one before may have been cut in half.
            let before = std::fs::read(&path).unwrap_or_default();
            let start = match before.last() {
                Some(b'\n') | None => "",
                Some(_) => "\n",
            };
            let text = [start, &serde_json::to_string(line)?, "\n"].concat();
            let mut file = OpenOptions::new().create(true).append(true).open(path)?;
            file.write_all(text.as_bytes())?;
            file.sync_data()
        };
        write().map_err(|e| e.to_string())
    }

    /// Begin to work, when nobody else does. It ends when this is dropped, or
    /// with the program.
    pub fn work_alone(&self) -> Option<Works> {
        let until = Instant::now() + Duration::from_secs(2);
        let works = Works(self.works().ok()?);
        // Someone may be looking right now whether one works.
        while !works.take() {
            if Instant::now() > until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(works)
    }

    fn works(&self) -> std::io::Result<File> {
        let mut options = OpenOptions::new();
        options.create(true).append(true).open(self.0.join(WORKS))
    }

    pub fn is_working(&self) -> bool {
        let there = self.0.join(WORKS).exists();
        there && self.works().is_ok_and(|file| !Works(file).take())
    }

    pub fn say_stop(&self) -> std::io::Result<()> {
        std::fs::write(self.0.join(STOP), "")
    }

    pub fn nobody_said_stop(&self) {
        let _ = std::fs::remove_file(self.0.join(STOP));
    }

    pub fn has_to_stop(&self) -> bool {
        self.0.join(STOP).exists()
    }

    /// They ask Paco something. One look at the disk where there is no test.
    pub fn someone_asks(&self) {
        if self.is_working() {
            let _ = std::fs::write(self.0.join(SOMEONE), "");
        }
    }

    /// Whether they asked Paco something in the last while.
    pub fn someone_is_here(&self, quiet: Duration) -> bool {
        let seen = self.0.join(SOMEONE).metadata().and_then(|m| m.modified());
        // A clock that was set back is no reason to wait until it catches up.
        let ago = |at| SystemTime::now().duration_since(at);
        seen.is_ok_and(|at| ago(at).is_ok_and(|ago| ago < quiet))
    }
}

/// The lock on that file, which goes with whoever holds it.
pub(super) struct Works(File);

impl Works {
    fn take(&self) -> bool {
        // SAFETY: the file is open for as long as the call takes.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
    }
}

impl Drop for Works {
    /// A program that is just being started still has this file open, so it is
    /// given back and not only closed.
    fn drop(&mut self) {
        // SAFETY: the file is open until this is over.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in super::super) fn begun(items: usize) -> Begun {
        Begun {
            which: Which::Here,
            model: "small".into(),
            questions: "q".into(),
            items,
            at: Local::now(),
            report: "/nowhere".into(),
        }
    }

    pub(in super::super) fn half(nth: usize, who: Who, answer: &str) -> Line {
        let turn = Turn {
            answer: answer.into(),
            ms: 2_000,
            ..Turn::default()
        };
        Line::Half(Half {
            nth,
            who,
            turns: vec![turn],
        })
    }

    #[test]
    fn it_goes_on_after_a_line_that_was_cut_in_half() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place(dir.path().join("self_test"));
        let mut kept = place.begin(begun(2)).unwrap();
        kept.note(half(0, Who::Bare, "one\ntwo")).unwrap();
        kept.note(half(0, Who::Paco, "three")).unwrap();
        let file = place.file(Which::Here);
        let all = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{all}{{\"half\":{{\"nth\":1,\"wh")).unwrap();
        let mut again = place.last().unwrap();
        assert_eq!((again.halves.len(), again.done()), (2, 1));
        assert!(!again.is_done());
        again.note(Line::Spent(0.01)).unwrap();
        again.note(half(1, Who::Bare, "x")).unwrap();
        again.note(Line::Ended("why".into())).unwrap();
        let read = place.read(Which::Here).unwrap();
        assert_eq!(read, again);
        assert_eq!(read.ended.as_deref(), Some("why"));
        again.note(half(1, Who::Paco, "y")).unwrap();
        assert!(again.is_done() && again.ended.is_none());
    }

    #[test]
    fn only_one_works_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place(dir.path().into());
        assert!(!place.is_working());
        place.someone_asks();
        assert!(!place.someone_is_here(Duration::from_secs(60)));
        let works = place.work_alone().unwrap();
        assert!(place.is_working());
        assert!(place.work_alone().is_none());
        place.someone_asks();
        assert!(place.someone_is_here(Duration::from_secs(60)));
        assert!(!place.someone_is_here(Duration::ZERO));
        drop(works);
        assert!(!place.is_working());
    }
}
