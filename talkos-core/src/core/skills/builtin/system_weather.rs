// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_weather.rs
// Module: Built-in Skill - system.weather (v3.2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a deterministic placeholder weather report. This allows TalkOS to
// validate routing, UI wiring, and argument extraction before integrating any
// external weather API.
//
// Inputs (from arg_extract):
//   * args["location"] : string (best-guess extracted location)
//   * args["when"]     : optional string ("now", "today", "tomorrow", etc.)
//   * args["unit"]     : optional string ("f" or "c")
//
// Behavior:
//   * Always succeeds deterministically
//   * Returns machine-friendly and user-friendly fields
//   * No network calls, no randomness
//
// This skill is intended as a stable demonstration of multi-argument parsing.
// ============================================================================

use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// Stub constants to keep all magic values visible and editable in one place.
const DEFAULT_TEMP_F: i32 = 72;
const DEFAULT_TEMP_C: i32 = 22;
const DEFAULT_HUMIDITY: i32 = 30;
const DEFAULT_WIND_MPH: i32 = 5;

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct WeatherSkill;

impl SkillBackend for WeatherSkill {
    fn id(&self) -> &'static str {
        "system.weather"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // Extract structured arguments from deterministic router.
        let location = args
            .get("location")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Location");

        let when = args
            .get("when")
            .and_then(|v| v.as_str())
            .unwrap_or("now");

        let unit = args
            .get("unit")
            .and_then(|v| v.as_str())
            .unwrap_or("f");

        // Choose temperature in correct unit.
        let (temp_value, temp_unit) = match unit {
            "c" => (DEFAULT_TEMP_C, "C"),
            _ => (DEFAULT_TEMP_F, "F"),
        };

        SkillResult::ok(
            "Weather data (stub) returned.",
            json!({
                "location": location,
                "when": when,
                "unit": temp_unit,
                "temperature": temp_value,
                "conditions": "Clear Skies",
                "humidity": DEFAULT_HUMIDITY,
                "wind_mph": DEFAULT_WIND_MPH
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
