// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_weather.rs
// Module: Built-in Skill: Weather
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Gets the weather from Open-Meteo, a free service on the internet that needs
// no key. There are two ways in:
//
//   - `WeatherSkill` is the skill of the shell. It gives one finished sentence
//     for now, today or tomorrow.
//   - `outlook` gives the numbers for all days to the assistant, which puts them
//     into words itself (core/assistant/weather.rs).
//
// The skill takes its arguments in one of two forms:
//   A) one by one: { "location": "...", "when": "...", "unit": "f|c" }
//   B) as a sentence: { "query": "weather tomorrow in new york city in c" }
// From a sentence it reads the place, the day (now, today, tomorrow) and the
// unit. A place like "denver tomorrow" would not be found, so words for the day
// and the unit are taken off its end.
//
// The service first turns a name into coordinates, and then gives the forecast
// for those. "Denver, CO" is also tried as "Denver, Colorado", for the states of
// the USA and the provinces and territories of Canada.
//
// Limits: nothing is cached, so every call asks the service, and the thread
// waits for the answer.
// ============================================================================

// Left over from an earlier version that had helper functions without a use.
#![allow(dead_code)]

use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

use crate::core::skills::skill::{SkillBackend, SkillResult};
use crate::core::web_page;

/// More than any forecast has.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

// ============================================================================
// Initialization: Constants
// ============================================================================

// Used by the skill when no place was named.
const DEFAULT_LOCATION: &str = "Denver, CO";

// Hard time limits so the shell never "hangs" on bad networks.
const HTTP_CONNECT_TIMEOUT_SECS: u64 = 4;
const HTTP_TOTAL_TIMEOUT_SECS: u64 = 10;

/// How many days the service knows, today included.
pub const AHEAD: u64 = 16;

// ============================================================================
// Public API: The Skill
// ============================================================================

/// The skill that tells the weather. It holds no data.
pub struct WeatherSkill;

impl SkillBackend for WeatherSkill {
    /// Returns the fixed name of this skill. The shell registers it as
    /// "weather".
    fn id(&self) -> &'static str {
        "system.weather"
    }

    /// Returns the weather as data and as a sentence. An argument of its own
    /// counts more than what the sentence in "query" says, and without either
    /// it is Denver, now, in Fahrenheit. If anything goes wrong, the result is
    /// an error with something to say.
    fn execute(&self, args: Value) -> SkillResult {
        let inferred_location = infer_location_from_args(&args);
        let inferred_when = infer_when_from_args(&args);
        let inferred_unit = infer_unit_from_args(&args);

        let input_location = args
            .get("location")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .or(inferred_location)
            .unwrap_or_else(|| DEFAULT_LOCATION.to_string());

        let when_raw = args
            .get("when")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .or(inferred_when)
            .unwrap_or_else(|| "now".to_string());

        let unit_raw = args
            .get("unit")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .or(inferred_unit)
            .unwrap_or_else(|| "f".to_string());

        let when = normalize_when(&when_raw);
        let unit = normalize_unit(&unit_raw);

        let client = match build_http_client() {
            Ok(c) => c,
            Err(e) => {
                return soft_fail_network(&input_location, &e);
            }
        };

        let geo = match geocode_location(&client, &input_location) {
            Ok(g) => g,
            Err(e) => {
                return soft_fail_location_not_found(&input_location, &e);
            }
        };

        let forecast = match fetch_forecast(&client, geo.latitude, geo.longitude, &unit) {
            Ok(f) => f,
            Err(e) => {
                return soft_fail_api_error(&geo.display_name, &e);
            }
        };

        match when {
            When::Now => {
                let current = match forecast.current {
                    Some(c) => c,
                    None => {
                        return soft_fail_api_error(
                            &geo.display_name,
                            "Weather service returned no current conditions",
                        );
                    }
                };

                let conditions = weather_code_to_text(current.weather_code);
                let unit_label = unit_label_short(&unit);
                let wind_unit = wind_unit_short(&unit);

                let speech_text = format!(
                    "In {}, it's currently {} degrees {} with {}. Humidity is {}%, and winds are {} {}.",
                    geo.display_name,
                    round_1(current.temperature_2m),
                    unit_label_long(&unit),
                    conditions.to_lowercase(),
                    round_0(current.relative_humidity_2m),
                    round_1(current.wind_speed_10m),
                    wind_unit_long(&unit),
                );

                SkillResult::ok_with_speech(
                    "Weather data returned.",
                    json!({
                        "source": "open-meteo",
                        "location_input": input_location,
                        "location_resolved": geo.display_name,
                        "latitude": geo.latitude,
                        "longitude": geo.longitude,
                        "when": "now",
                        "unit": unit_label,
                        "wind_unit": wind_unit,
                        "temperature": round_1(current.temperature_2m),
                        "humidity": round_0(current.relative_humidity_2m),
                        "wind": round_1(current.wind_speed_10m),
                        "weather_code": current.weather_code,
                        "conditions": conditions,
                    }),
                    speech_text,
                )
            }
            When::Today => daily_response(&geo, &input_location, &unit, &forecast, 0),
            When::Tomorrow => daily_response(&geo, &input_location, &unit, &forecast, 1),
            When::Other => {
                // A day that is not known here, like "sunday", gives the
                // weather now. The second call always has "now", so it does not
                // come here again.
                let fallback_args = json!({
                    "location": input_location,
                    "when": "now",
                    "unit": unit_label_short(&unit),
                });
                self.execute(fallback_args)
            }
        }
    }
}

// ============================================================================
// Public API: Everything at Once
// ============================================================================

/// The weather now and in the days to come.
#[derive(Debug, Clone)]
pub struct Outlook {
    pub place: String,
    /// Celsius and km/h, not Fahrenheit and mph.
    pub metric: bool,
    pub now: Now,
    /// Today first.
    pub days: Vec<Day>,
}

/// The weather at this moment, in the units that `metric` of the Outlook says.
#[derive(Debug, Clone)]
pub struct Now {
    pub degrees: f64,
    pub conditions: String,
    pub humidity: f64,
    pub wind: f64,
}

/// The forecast for one day. The wind is the strongest of the day.
#[derive(Debug, Clone)]
pub struct Day {
    pub date: chrono::NaiveDate,
    pub conditions: String,
    pub low: f64,
    pub high: f64,
    /// Of rain or snow, in percent.
    pub chance: Option<i32>,
    pub wind: f64,
}

impl Outlook {
    /// Returns the unit of the wind, as it is written.
    pub fn speed(&self) -> &'static str {
        if self.metric {
            "km/h"
        } else {
            "mph"
        }
    }

    /// Returns the speed of the wind from which on it is worth a word.
    pub fn strong_wind(&self) -> f64 {
        if self.metric {
            40.0
        } else {
            25.0
        }
    }
}

/// Asks the service for the weather in a town, now and for the coming days.
///
/// `metric` chooses Celsius and km/h, or else Fahrenheit and mph. The error is
/// a sentence that can be shown to the user as it is.
pub fn outlook(town: &str, metric: bool) -> Result<Outlook, String> {
    let unit = if metric {
        TempUnit::Celsius
    } else {
        TempUnit::Fahrenheit
    };
    let silent = |_| "The weather service doesn't answer. Is the internet on?".to_string();
    let client = build_http_client().map_err(silent)?;
    let place = geocode_location(&client, town).map_err(|e| {
        if e.starts_with("no geocoding") {
            format!("I don't know a town called {town}. Say it with the state or country?")
        } else {
            silent(e)
        }
    })?;
    let seen = fetch_forecast(&client, place.latitude, place.longitude, &unit).map_err(silent)?;
    let odd = || "The weather service sent something I can't read.".to_string();
    let now = seen.current.ok_or_else(odd)?;
    let daily = seen.daily.ok_or_else(odd)?;
    let days = daily
        .time
        .iter()
        .enumerate()
        // The list ends at the first day that has no date, conditions or
        // temperatures. Only the chance of rain and the wind may be missing.
        .map_while(|(i, date)| {
            Some(Day {
                date: date.parse().ok()?,
                // The last days can be empty.
                conditions: weather_code_to_text((*daily.weather_code.get(i)?)?).to_string(),
                low: (*daily.temperature_2m_min.get(i)?)?,
                high: (*daily.temperature_2m_max.get(i)?)?,
                chance: daily
                    .precipitation_probability_max
                    .as_ref()
                    .and_then(|p| *p.get(i)?),
                wind: daily
                    .wind_speed_10m_max
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or_default(),
            })
        })
        .collect();
    Ok(Outlook {
        place: place.display_name,
        metric,
        now: Now {
            degrees: now.temperature_2m,
            conditions: weather_code_to_text(now.weather_code).to_string(),
            humidity: now.relative_humidity_2m,
            wind: now.wind_speed_10m,
        },
        days,
    })
}

// ============================================================================
// Internal Helpers: Reading a Sentence
// ============================================================================

/// Returns the place named in the argument "query", or None.
fn infer_location_from_args(args: &Value) -> Option<String> {
    let query = args.get("query").and_then(|v| v.as_str())?;
    infer_location_from_query(query)
}

/// Returns "now", "today" or "tomorrow" from the argument "query", or None.
fn infer_when_from_args(args: &Value) -> Option<String> {
    let query = args.get("query").and_then(|v| v.as_str())?;
    infer_when_from_query(query)
}

/// Returns "c" or "f" from the argument "query", or None.
fn infer_unit_from_args(args: &Value) -> Option<String> {
    let query = args.get("query").and_then(|v| v.as_str())?;
    infer_unit_from_query(query)
}

/// Returns the place in a sentence like "weather in denver tomorrow", without
/// the words for the day and the unit. None if no "in", "at" or "for" stands
/// before a place.
fn infer_location_from_query(query: &str) -> Option<String> {
    let original = query.trim();
    if original.is_empty() {
        return None;
    }

    // It keeps its length, so a place in here is the same place there.
    let lower = original.to_ascii_lowercase();

    // Common patterns:
    // - "weather in X"
    // - "what is the weather in X"
    // - "weather at X"
    // - "weather for X"
    // We grab everything after the first matching keyword.
    let patterns = [" in ", " at ", " for "];

    for pat in patterns.iter() {
        if let Some(idx) = lower.find(pat) {
            let start = idx + pat.len();
            if start >= original.len() {
                continue;
            }

            let mut loc = original[start..].trim().to_string();

            // Fix: remove trailing time/unit words that belong to "when"/"unit", not the location.
            // Example: "denver tomorrow" -> "denver"
            // Example: "new york city tomorrow in c" -> "new york city"
            loc = strip_trailing_location_hints(&loc);

            // Strip trailing punctuation that users type.
            while loc.ends_with('?')
                || loc.ends_with('!')
                || loc.ends_with('.')
                || loc.ends_with(',')
            {
                loc.pop();
                loc = loc.trim().to_string();
            }

            if !loc.is_empty() {
                return Some(loc);
            }
        }
    }

    None
}

/// Returns the day that a sentence names, or None if it names none, so that the
/// usual one is used.
fn infer_when_from_query(query: &str) -> Option<String> {
    let q = query.to_lowercase();

    // Favor explicit terms. If none appear, do not override defaults.
    if contains_wordish(&q, "tomorrow") {
        return Some("tomorrow".to_string());
    }
    if contains_wordish(&q, "today") {
        return Some("today".to_string());
    }

    // "tonight" is closer to today than "now" for daily queries.
    if contains_wordish(&q, "tonight") {
        return Some("today".to_string());
    }

    // If user explicitly says "now/current", treat as now.
    if contains_wordish(&q, "now")
        || contains_wordish(&q, "current")
        || contains_wordish(&q, "currently")
    {
        return Some("now".to_string());
    }

    None
}

/// Returns "c" or "f" if a sentence names a unit, or else None.
fn infer_unit_from_query(query: &str) -> Option<String> {
    let q = query.to_lowercase();

    // Strong signals (words).
    if contains_wordish(&q, "celsius") || contains_wordish(&q, "centigrade") {
        return Some("c".to_string());
    }
    if contains_wordish(&q, "fahrenheit") {
        return Some("f".to_string());
    }

    // Shorthand patterns with boundaries.
    // We intentionally avoid treating a bare "c" token as Celsius unless it appears in a clear hint.
    // Examples we accept:
    // - "in c", "in c.", "in celsius"
    // - "degrees c", "deg c"
    // - "in f", "degrees f"
    if contains_hint_token(&q, "in c")
        || contains_hint_token(&q, "degrees c")
        || contains_hint_token(&q, "deg c")
    {
        return Some("c".to_string());
    }
    if contains_hint_token(&q, "in f")
        || contains_hint_token(&q, "degrees f")
        || contains_hint_token(&q, "deg f")
    {
        return Some("f".to_string());
    }

    // Optional convenience words.
    if contains_wordish(&q, "metric") {
        return Some("c".to_string());
    }
    if contains_wordish(&q, "imperial") {
        return Some("f".to_string());
    }

    None
}

/// Returns a place without the words for the day and the unit at its end, and
/// without the punctuation there.
fn strip_trailing_location_hints(s: &str) -> String {
    let mut trimmed = s.trim().to_string();
    if trimmed.is_empty() {
        return trimmed;
    }

    // The words can be stacked, like "new york city tomorrow in c". So one is
    // taken off in each round, until nothing more fits.
    loop {
        let mut changed_any = false;

        // 1) Strip trailing punctuation.
        while trimmed.ends_with('?')
            || trimmed.ends_with('!')
            || trimmed.ends_with('.')
            || trimmed.ends_with(',')
        {
            trimmed.pop();
            trimmed = trimmed.trim().to_string();
            changed_any = true;
        }

        let lower = trimmed.to_ascii_lowercase();

        // 2) Strip trailing time/unit hints if present at the end.
        let tails = [
            " in c",
            " in f",
            " celsius",
            " fahrenheit",
            " centigrade",
            " degrees c",
            " degrees f",
            " deg c",
            " deg f",
            " tomorrow",
            " today",
            " tonight",
            " now",
            " current",
            " currently",
        ];

        let mut stripped_tail = false;
        for t in tails.iter() {
            if lower.ends_with(t) {
                let new_len = trimmed.len().saturating_sub(t.len());
                trimmed = trimmed[..new_len].trim().to_string();
                stripped_tail = true;
                changed_any = true;
                break;
            }
        }

        if !changed_any || !stripped_tail {
            break;
        }
    }

    trimmed
}

/// Returns true if `needle` stands in `hay` as a word of its own: "now" is in
/// "now?", but not in "snow".
fn contains_wordish(hay: &str, needle: &str) -> bool {
    // The bytes are compared, and a word ends where no ASCII letter or digit
    // follows. This saves a regex.
    let h = hay.as_bytes();
    let n = needle.as_bytes();

    if n.is_empty() {
        return false;
    }
    if h.len() < n.len() {
        return false;
    }

    for i in 0..=(h.len() - n.len()) {
        if &h[i..i + n.len()] == n {
            let before_ok = if i == 0 {
                true
            } else {
                !is_ascii_alnum(h[i - 1])
            };
            let after_ok = if i + n.len() == h.len() {
                true
            } else {
                !is_ascii_alnum(h[i + n.len()])
            };

            if before_ok && after_ok {
                return true;
            }
        }
    }

    false
}

/// Returns true if `hint`, which can be several words, stands in `hay` between
/// spaces or at an end.
fn contains_hint_token(hay: &str, hint: &str) -> bool {
    // Spaces around both make the beginning and the end look like any other
    // place in the text.
    let h = hay.trim();
    let pattern = format!(" {} ", hint.trim());
    let padded = format!(" {} ", h);
    padded.contains(&pattern)
}

/// Returns true if the byte is an ASCII letter or digit.
fn is_ascii_alnum(b: u8) -> bool {
    b.is_ascii_digit() || b.is_ascii_lowercase() || b.is_ascii_uppercase()
}

// ============================================================================
// Internal Helpers: Days and Units
// ============================================================================

/// The day that is asked for. `Other` is one that the skill does not know.
#[derive(Copy, Clone, Debug)]
enum When {
    Now,
    Today,
    Tomorrow,
    Other,
}

/// Returns the day for a word, in any case.
fn normalize_when(raw: &str) -> When {
    match raw.to_lowercase().as_str() {
        "now" | "current" | "currently" => When::Now,
        "today" => When::Today,
        "tomorrow" => When::Tomorrow,
        _ => When::Other,
    }
}

/// The unit of the temperature. The unit of the wind goes with it.
#[derive(Clone, Debug)]
enum TempUnit {
    Fahrenheit,
    Celsius,
}

/// Returns Celsius for "c" or "celsius", and Fahrenheit for everything else.
fn normalize_unit(raw: &str) -> TempUnit {
    match raw {
        "c" | "celsius" => TempUnit::Celsius,
        _ => TempUnit::Fahrenheit,
    }
}

/// Returns the unit of the temperature as a letter, for the data.
fn unit_label_short(unit: &TempUnit) -> &'static str {
    match unit {
        TempUnit::Celsius => "C",
        TempUnit::Fahrenheit => "F",
    }
}

/// Returns the unit of the temperature as a word, for speech.
fn unit_label_long(unit: &TempUnit) -> &'static str {
    match unit {
        TempUnit::Celsius => "Celsius",
        TempUnit::Fahrenheit => "Fahrenheit",
    }
}

/// Returns the unit of the wind for the data, as the service calls it.
fn wind_unit_short(unit: &TempUnit) -> &'static str {
    match unit {
        TempUnit::Celsius => "kmh",
        TempUnit::Fahrenheit => "mph",
    }
}

/// Returns the unit of the wind in words, for speech.
fn wind_unit_long(unit: &TempUnit) -> &'static str {
    match unit {
        TempUnit::Celsius => "kilometers per hour",
        TempUnit::Fahrenheit => "miles per hour",
    }
}

// ============================================================================
// Integration Points: Open-Meteo
// ============================================================================

/// Returns the client for all requests, with the time limits above. The error
/// says why it could not be made.
fn build_http_client() -> Result<reqwest::blocking::Client, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(HTTP_CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(HTTP_TOTAL_TIMEOUT_SECS))
        .user_agent("TalkOS/0.1 (system.weather)")
        .build()
        .map_err(|e| format!("reqwest client build failed: {}", e))?;

    Ok(client)
}

/// The answer of the service to the search for a place. `results` is missing
/// when there is none.
#[derive(Debug, Deserialize)]
struct GeocodeResponse {
    results: Option<Vec<GeocodeResult>>,
}

/// One place that the service knows. `admin1` is the state or province.
#[derive(Debug, Deserialize)]
struct GeocodeResult {
    name: String,
    latitude: f64,
    longitude: f64,
    country: Option<String>,
    admin1: Option<String>,
}

/// A place that was found, with its full name and its coordinates.
#[derive(Debug)]
struct ResolvedLocation {
    display_name: String,
    latitude: f64,
    longitude: f64,
}

/// Returns the coordinates for a name. Several spellings are tried one after
/// the other, and the first that is found wins. The error is that of the last
/// one tried; `outlook` reads it to tell an unknown town from a silent service.
fn geocode_location(
    client: &reqwest::blocking::Client,
    name: &str,
) -> Result<ResolvedLocation, String> {
    let candidates = build_geocode_candidates(name);

    let mut last_err: Option<String> = None;

    for cand in candidates {
        match geocode_once(client, &cand) {
            Ok(Some(loc)) => return Ok(loc),
            Ok(None) => {
                last_err = Some(format!("no geocoding results (candidate='{}')", cand));
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| "no geocoding results".to_string()))
}

/// Asks the service for one spelling. Returns the best place, None if it knows
/// none, or an error if the request failed.
fn geocode_once(
    client: &reqwest::blocking::Client,
    name: &str,
) -> Result<Option<ResolvedLocation>, String> {
    let url = "https://geocoding-api.open-meteo.com/v1/search";

    let resp = client
        .get(url)
        .query(&[
            ("name", name),
            ("count", "1"),
            ("language", "en"),
            ("format", "json"),
        ])
        .send()
        .map_err(|e| format!("geocoding request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("geocoding HTTP status {}", resp.status()));
    }

    let body: GeocodeResponse = web_page::json_of(resp, MOST_BYTES)
        .map_err(|e| format!("geocoding JSON parse failed: {}", e))?;

    let mut results = match body.results {
        Some(r) => r,
        None => return Ok(None),
    };

    let first = match results.drain(..).next() {
        Some(f) => f,
        None => return Ok(None),
    };

    let display_name = build_location_display(&first);

    Ok(Some(ResolvedLocation {
        display_name,
        latitude: first.latitude,
        longitude: first.longitude,
    }))
}

/// Returns the spellings to try, the likeliest first and each only once: as it
/// was said, with the full name of the state, without the comma, and the town
/// alone.
fn build_geocode_candidates(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();

    let base = input.trim().to_string();
    if !base.is_empty() {
        out.push(base.clone());
    }

    if let Some(expanded) = expand_na_state_abbrev(&base) {
        if expanded != base {
            out.push(expanded.clone());
            out.push(expanded.replace(',', ""));
            out.push(expanded.replace(',', " "));
        }
    }

    out.push(base.replace(',', ""));
    out.push(base.replace(',', " "));

    if let Some((city, _rest)) = split_city_rest(&base) {
        if !city.is_empty() {
            out.push(city.to_string());
        }
    }

    let mut dedup: Vec<String> = Vec::new();
    for s in out {
        let t = s.trim().to_string();
        if t.is_empty() {
            continue;
        }
        if !dedup.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            dedup.push(t);
        }
    }

    dedup
}

/// Splits "Denver, CO" at the first comma, or returns None if there is none.
fn split_city_rest(s: &str) -> Option<(&str, &str)> {
    let idx = s.find(',')?;
    let (a, b) = s.split_at(idx);
    let rest = &b[1..];
    Some((a.trim(), rest.trim()))
}

/// Returns "Denver, Colorado" for "Denver, CO". None if there are no two
/// letters after the comma, or if they stand for no state or province.
fn expand_na_state_abbrev(input: &str) -> Option<String> {
    let (city, rest) = split_city_rest(input)?;
    if city.is_empty() || rest.is_empty() {
        return None;
    }

    let st = rest.trim().trim_end_matches('.').trim();
    if st.len() != 2 {
        return None;
    }

    let st_up = st.to_ascii_uppercase();
    let full = na_state_full_name(&st_up)?;
    Some(format!("{}, {}", city, full))
}

/// Returns the name of a state of the USA or a province or territory of Canada
/// for its two capital letters.
fn na_state_full_name(code: &str) -> Option<&'static str> {
    match code {
        // United States (50 states + DC)
        "AL" => Some("Alabama"),
        "AK" => Some("Alaska"),
        "AZ" => Some("Arizona"),
        "AR" => Some("Arkansas"),
        "CA" => Some("California"),
        "CO" => Some("Colorado"),
        "CT" => Some("Connecticut"),
        "DE" => Some("Delaware"),
        "FL" => Some("Florida"),
        "GA" => Some("Georgia"),
        "HI" => Some("Hawaii"),
        "ID" => Some("Idaho"),
        "IL" => Some("Illinois"),
        "IN" => Some("Indiana"),
        "IA" => Some("Iowa"),
        "KS" => Some("Kansas"),
        "KY" => Some("Kentucky"),
        "LA" => Some("Louisiana"),
        "ME" => Some("Maine"),
        "MD" => Some("Maryland"),
        "MA" => Some("Massachusetts"),
        "MI" => Some("Michigan"),
        "MN" => Some("Minnesota"),
        "MS" => Some("Mississippi"),
        "MO" => Some("Missouri"),
        "MT" => Some("Montana"),
        "NE" => Some("Nebraska"),
        "NV" => Some("Nevada"),
        "NH" => Some("New Hampshire"),
        "NJ" => Some("New Jersey"),
        "NM" => Some("New Mexico"),
        "NY" => Some("New York"),
        "NC" => Some("North Carolina"),
        "ND" => Some("North Dakota"),
        "OH" => Some("Ohio"),
        "OK" => Some("Oklahoma"),
        "OR" => Some("Oregon"),
        "PA" => Some("Pennsylvania"),
        "RI" => Some("Rhode Island"),
        "SC" => Some("South Carolina"),
        "SD" => Some("South Dakota"),
        "TN" => Some("Tennessee"),
        "TX" => Some("Texas"),
        "UT" => Some("Utah"),
        "VT" => Some("Vermont"),
        "VA" => Some("Virginia"),
        "WA" => Some("Washington"),
        "WV" => Some("West Virginia"),
        "WI" => Some("Wisconsin"),
        "WY" => Some("Wyoming"),
        "DC" => Some("District of Columbia"),

        // Canada (10 provinces + 3 territories)
        "AB" => Some("Alberta"),
        "BC" => Some("British Columbia"),
        "MB" => Some("Manitoba"),
        "NB" => Some("New Brunswick"),
        "NL" => Some("Newfoundland and Labrador"),
        "NS" => Some("Nova Scotia"),
        "ON" => Some("Ontario"),
        "PE" => Some("Prince Edward Island"),
        "QC" => Some("Quebec"),
        "SK" => Some("Saskatchewan"),
        "NT" => Some("Northwest Territories"),
        "NU" => Some("Nunavut"),
        "YT" => Some("Yukon"),

        _ => None,
    }
}

/// Returns the full name of a place, like "Denver, Colorado, United States".
/// Parts that the service does not give are left out.
fn build_location_display(g: &GeocodeResult) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(g.name.clone());

    if let Some(a1) = &g.admin1 {
        if !a1.trim().is_empty() {
            parts.push(a1.trim().to_string());
        }
    }

    if let Some(c) = &g.country {
        if !c.trim().is_empty() {
            parts.push(c.trim().to_string());
        }
    }

    parts.join(", ")
}

/// The answer of the service to the question for a forecast.
#[derive(Debug, Deserialize)]
struct ForecastResponse {
    current: Option<CurrentWeather>,
    daily: Option<DailyWeather>,
}

/// The weather now. The names of the fields are those of the service.
#[derive(Debug, Deserialize)]
struct CurrentWeather {
    temperature_2m: f64,
    relative_humidity_2m: f64,
    wind_speed_10m: f64,
    weather_code: i32,
}

/// The coming days: one list for each value, and the same place in all lists is
/// the same day. The first is today.
#[derive(Debug, Deserialize)]
struct DailyWeather {
    time: Vec<String>,
    weather_code: Vec<Option<i32>>,
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
    wind_speed_10m_max: Vec<Option<f64>>,
    precipitation_probability_max: Option<Vec<Option<i32>>>,
}

/// Asks the service for the weather at these coordinates, now and for the next
/// AHEAD days. The error says what failed.
fn fetch_forecast(
    client: &reqwest::blocking::Client,
    latitude: f64,
    longitude: f64,
    unit: &TempUnit,
) -> Result<ForecastResponse, String> {
    let url = "https://api.open-meteo.com/v1/forecast";

    let temp_unit = match unit {
        TempUnit::Celsius => "celsius",
        TempUnit::Fahrenheit => "fahrenheit",
    };

    let wind_unit = match unit {
        TempUnit::Celsius => "kmh",
        TempUnit::Fahrenheit => "mph",
    };

    let resp = client
        .get(url)
        .query(&[
            ("latitude", latitude.to_string()),
            ("longitude", longitude.to_string()),
            (
                "current",
                "temperature_2m,relative_humidity_2m,wind_speed_10m,weather_code".to_string(),
            ),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,wind_speed_10m_max,precipitation_probability_max".to_string(),
            ),
            ("temperature_unit", temp_unit.to_string()),
            ("wind_speed_unit", wind_unit.to_string()),
            // The days begin and end by the clock of that place, not by UTC.
            ("timezone", "auto".to_string()),
            ("forecast_days", AHEAD.to_string()),
        ])
        .send()
        .map_err(|e| format!("forecast request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("forecast HTTP status {}", resp.status()));
    }

    let body: ForecastResponse = web_page::json_of(resp, MOST_BYTES)
        .map_err(|e| format!("forecast JSON parse failed: {}", e))?;

    Ok(body)
}

// ============================================================================
// Internal Helpers: Answers
// ============================================================================

/// Returns the answer of the skill for one day: 0 is today, anything else is
/// called tomorrow. An error if the forecast has no such day.
fn daily_response(
    geo: &ResolvedLocation,
    input_location: &str,
    unit: &TempUnit,
    forecast: &ForecastResponse,
    day_index: usize,
) -> SkillResult {
    let daily = match &forecast.daily {
        Some(d) => d,
        None => {
            return soft_fail_api_error(
                &geo.display_name,
                "Weather service returned no daily forecast",
            );
        }
    };

    if daily.time.len() <= day_index
        || daily.weather_code.len() <= day_index
        || daily.temperature_2m_max.len() <= day_index
        || daily.temperature_2m_min.len() <= day_index
        || daily.wind_speed_10m_max.len() <= day_index
    {
        return soft_fail_api_error(
            &geo.display_name,
            "Weather service returned incomplete daily forecast",
        );
    }

    let day_label = if day_index == 0 { "today" } else { "tomorrow" };
    let date = &daily.time[day_index];

    let code = daily.weather_code[day_index].unwrap_or(-1);
    let conditions = weather_code_to_text(code);

    let hi = daily.temperature_2m_max[day_index].unwrap_or_default();
    let lo = daily.temperature_2m_min[day_index].unwrap_or_default();
    let wind_max = daily.wind_speed_10m_max[day_index].unwrap_or_default();

    let unit_label = unit_label_short(unit);
    let wind_unit = wind_unit_short(unit);

    // Get precipitation probability if available
    let precip_prob = daily
        .precipitation_probability_max
        .as_ref()
        .and_then(|p| p.get(day_index).copied().flatten());

    let speech_text = if let Some(prob) = precip_prob {
        format!(
            "For {} in {}, expect {} with a high of {} and a low of {} degrees {}. Winds up to {} {}. There's a {}% chance of precipitation.",
            day_label,
            geo.display_name,
            conditions.to_lowercase(),
            round_1(hi),
            round_1(lo),
            unit_label_long(unit),
            round_1(wind_max),
            wind_unit_long(unit),
            prob
        )
    } else {
        format!(
            "For {} in {}, expect {} with a high of {} and a low of {} degrees {}. Winds up to {} {}.",
            day_label,
            geo.display_name,
            conditions.to_lowercase(),
            round_1(hi),
            round_1(lo),
            unit_label_long(unit),
            round_1(wind_max),
            wind_unit_long(unit),
        )
    };

    let mut data = json!({
        "source": "open-meteo",
        "location_input": input_location,
        "location_resolved": geo.display_name,
        "latitude": geo.latitude,
        "longitude": geo.longitude,
        "when": day_label,
        "date": date,
        "unit": unit_label,
        "wind_unit": wind_unit,
        "temperature_high": round_1(hi),
        "temperature_low": round_1(lo),
        "wind_max": round_1(wind_max),
        "weather_code": code,
        "conditions": conditions,
    });

    if let Some(prob) = precip_prob {
        data["precipitation_probability"] = json!(prob);
    }

    SkillResult::ok_with_speech("Weather data returned.", data, speech_text)
}

/// Returns the answer for a place that was not found. `detail` goes into the
/// message, not into the spoken text.
fn soft_fail_location_not_found(location: &str, detail: &str) -> SkillResult {
    let speech = format!(
        "I couldn't find a location called {}. Try being more specific, like Denver comma Colorado, or Toronto comma Ontario.",
        location
    );

    SkillResult::error_with_speech(format!("Location not found: {}", detail), speech)
}

/// Returns the answer for when the client for the requests can not be made.
fn soft_fail_network(location: &str, detail: &str) -> SkillResult {
    let speech = format!(
        "I'm having trouble connecting to the weather service for {}. Please try again in a moment.",
        location
    );

    SkillResult::error_with_speech(format!("Network error: {}", detail), speech)
}

/// Returns the answer for when the forecast did not come or misses something.
fn soft_fail_api_error(location: &str, detail: &str) -> SkillResult {
    let speech = format!(
        "Sorry, I couldn't get weather information for {} right now. The weather service may be temporarily unavailable.",
        location
    );

    SkillResult::error_with_speech(format!("API error: {}", detail), speech)
}

/// Returns the words for a weather code. The numbers are the WMO codes that
/// Open-Meteo uses.
fn weather_code_to_text(code: i32) -> &'static str {
    match code {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 => "Fog",
        48 => "Depositing rime fog",
        51 => "Light drizzle",
        53 => "Moderate drizzle",
        55 => "Dense drizzle",
        56 => "Light freezing drizzle",
        57 => "Dense freezing drizzle",
        61 => "Slight rain",
        63 => "Moderate rain",
        65 => "Heavy rain",
        66 => "Light freezing rain",
        67 => "Heavy freezing rain",
        71 => "Slight snowfall",
        73 => "Moderate snowfall",
        75 => "Heavy snowfall",
        77 => "Snow grains",
        80 => "Slight rain showers",
        81 => "Moderate rain showers",
        82 => "Violent rain showers",
        85 => "Slight snow showers",
        86 => "Heavy snow showers",
        95 => "Thunderstorm",
        96 => "Thunderstorm with slight hail",
        99 => "Thunderstorm with heavy hail",
        _ => "Unknown conditions",
    }
}

/// Returns the number rounded to a whole one.
fn round_0(v: f64) -> i32 {
    (v.round()) as i32
}

/// Returns the number rounded to one place after the point.
fn round_1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

// END OF FILE
