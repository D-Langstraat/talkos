// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_weather.rs
// Module: Builtin Skill - system.weather (Demo Stub)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a deterministic, placeholder weather report. This stub allows
// TalkOS to validate routing, UI wiring, and skill execution flow before
// any real network/API integration is added.
//
// Behavior:
//   • Accepts a free-text location via args["raw"]
//   • Returns a static JSON weather payload
//
// This preserves consistent parameter handling with other built-in skills
// (echo, math_eval, calc, etc.).
// ============================================================================

use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// Stub constants to reduce magic numbers
const DEFAULT_TEMP_F: i32 = 72;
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
        // Extract location: consistent with Shell's argument model
        let query = args
            .get("raw")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Location");

        SkillResult::ok(
            format!("Weather for {} fetched successfully.", query),
            json!({
                "location": query,
                "temperature_f": DEFAULT_TEMP_F,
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
