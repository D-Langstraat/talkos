//! What the user has told TalkOS about themselves and how they like things.
//!
//! Only things the user said outright are kept, on this computer, in words
//! they can read, change and delete. Nothing is inferred behind their back.

use serde::{Deserialize, Serialize};

use crate::core::memory::MemoryCache;

const KEY: &str = "assistant.learned";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lesson {
    CallMe(String),
    /// Short answers when true, fuller ones when false.
    Brief(bool),
    /// "When I say music, open Spotify."
    Means {
        word: String,
        app: String,
    },
    /// Anything else the user asked to be remembered, in their words.
    Note(String),
}

impl Lesson {
    /// How it reads in a list.
    pub fn describe(&self) -> String {
        match self {
            Lesson::CallMe(name) => format!("You go by {name}."),
            Lesson::Brief(true) => "You like short answers.".to_string(),
            Lesson::Brief(false) => "You like fuller answers.".to_string(),
            Lesson::Means { word, app } => format!("When you say {word}, you mean {app}."),
            Lesson::Note(text) => format!("You told me: {text}"),
        }
    }

    /// Whether a new lesson takes the place of this one.
    fn replaced_by(&self, new: &Lesson) -> bool {
        match (self, new) {
            (Lesson::CallMe(_), Lesson::CallMe(_)) | (Lesson::Brief(_), Lesson::Brief(_)) => true,
            (Lesson::Means { word: a, .. }, Lesson::Means { word: b, .. }) => a == b,
            (Lesson::Note(a), Lesson::Note(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Learned {
    lessons: Vec<Lesson>,
}

impl Learned {
    pub fn load(memory: &MemoryCache) -> Self {
        let lessons = memory
            .get_value(KEY)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { lessons }
    }

    pub fn all(&self) -> &[Lesson] {
        &self.lessons
    }

    pub fn add(&mut self, lesson: Lesson, memory: &MemoryCache) -> Result<(), String> {
        self.lessons.retain(|old| !old.replaced_by(&lesson));
        self.lessons.push(lesson);
        self.save(memory)
    }

    /// Forget what matches the words, or everything when there are none.
    /// Returns what was forgotten.
    pub fn forget(&mut self, words: &str, memory: &MemoryCache) -> Result<Vec<Lesson>, String> {
        let words: Vec<String> = words
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let matches = |lesson: &Lesson| {
            let mut text = lesson.describe().to_lowercase();
            // "forget my name" should find "You go by Sam."
            text.push_str(match lesson {
                Lesson::CallMe(_) => " name",
                Lesson::Brief(_) => " answers length",
                _ => "",
            });
            words.iter().all(|w| text.contains(w.as_str()))
        };
        let (gone, kept) = self.lessons.drain(..).partition(matches);
        self.lessons = kept;
        self.save(memory)?;
        Ok(gone)
    }

    fn save(&self, memory: &MemoryCache) -> Result<(), String> {
        let text = serde_json::to_string(&self.lessons).map_err(|e| e.to_string())?;
        memory.set(KEY, &text).map_err(|e| e.to_string())
    }

    pub fn name(&self) -> Option<&str> {
        self.lessons.iter().find_map(|l| match l {
            Lesson::CallMe(name) => Some(name.as_str()),
            _ => None,
        })
    }

    pub fn brief(&self) -> Option<bool> {
        self.lessons.iter().find_map(|l| match l {
            Lesson::Brief(brief) => Some(*brief),
            _ => None,
        })
    }

    /// The application a word stands for, if the user has said.
    pub fn app_for(&self, said: &str) -> Option<&str> {
        self.lessons.iter().find_map(|l| match l {
            Lesson::Means { word, app } if word.eq_ignore_ascii_case(said) => Some(app.as_str()),
            _ => None,
        })
    }

    /// Lines for the model, so a chat takes them into account.
    pub fn for_prompt(&self) -> String {
        self.lessons
            .iter()
            .map(|l| format!("- {}\n", l.describe()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lessons_last_replace_each_other_and_can_be_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryCache::at(dir.path().join("m.db")).unwrap();
        let mut learned = Learned::load(&memory);
        learned.add(Lesson::CallMe("Sam".into()), &memory).unwrap();
        learned.add(Lesson::CallMe("Alex".into()), &memory).unwrap();
        let means = Lesson::Means {
            word: "music".into(),
            app: "Spotify".into(),
        };
        learned.add(means, &memory).unwrap();

        let mut again = Learned::load(&memory);
        assert_eq!(again.name(), Some("Alex"));
        assert_eq!(again.app_for("Music"), Some("Spotify"));
        assert_eq!(again.all().len(), 2);

        assert_eq!(again.forget("name", &memory).unwrap().len(), 1);
        assert_eq!(Learned::load(&memory).name(), None);
        again.forget("", &memory).unwrap();
        assert!(Learned::load(&memory).all().is_empty());
    }
}
