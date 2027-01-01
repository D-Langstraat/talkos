// ============================================================================
// File: talkos-core/src/core/assistant/weather_tool.rs
// Module: Weather (the folder for the weather)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Is it gonna snow tomorrow", "and sunday?": the AI fills in the day and maybe
// a town, and weather.rs looks it up.
//
//   - No town means where they live. When nobody said that yet, they are asked
//     once and it stays.
//   - A day is read from words, like "tomorrow" or "sunday", because it is a
//     time. What isn't a day looks nothing up.
//   - Nothing changes by looking, so a question does it at once.
// ============================================================================

use super::blanks::{self, text, Did, Stop, Takes};
use super::engine::{Assistant, Session};
use super::weather::{self, Ask, When};
use super::with_tools::{Found, Ran};
use crate::t;
use serde_json::Value;

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let words = Takes::Words;
    blanks::inputs(
        &[
            ("place", words(|| t!("folders.weather_place"))),
            ("day", words(|| t!("folders.weather_day"))),
        ],
        &[],
    )
}

/// Whether an order in words asks for the weather. To keep a town has no blank
/// here.
pub(super) fn is_its(order: &str) -> bool {
    weather::understand(order).is_some_and(|ask| !ask.keep)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "weather".
    pub(super) fn in_weather(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.weather_by_blanks(session, input))
    }

    fn weather_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let when = match text(input, "day") {
            None => When::Now,
            Some(day) if ["now", "right now"].contains(&day.to_lowercase().as_str()) => When::Now,
            Some(day) => weather::only_a_day(&day).ok_or_else(|| {
                let ask = blanks::ask();
                Stop::Exact(t!("folders.day_unclear", day = day, ask = ask))
            })?,
        };
        let ask = Ask {
            town: text(input, "place").unwrap_or_default(),
            when,
            ..Ask::default()
        };
        let mut reply = self.weather(session, ask);
        if reply.asks || !reply.ok {
            return self.hands_on(session, reply);
        }
        Ok(Found {
            offers: std::mem::take(&mut reply.choices),
            ..Found::facts(reply.text)
        })
    }
}

// END OF FILE
