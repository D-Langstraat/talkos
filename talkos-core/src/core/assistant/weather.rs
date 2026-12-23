//! The weather, the way someone who just looked outside would say it.
//!
//! The numbers come from the weather skill. The town is asked for once.

use serde_json::{json, Value};

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::skills::builtin::system_weather::WeatherSkill;
use crate::core::skills::skill::SkillBackend;

impl Assistant {
    /// `said` is what came after "the weather": a town, a day, both or none.
    pub(super) fn weather(&mut self, session: &mut Session, said: &str) -> Reply {
        let (town, when) = town_and_day(said);
        let town = if town.is_empty() {
            self.settings.weather.town.clone()
        } else {
            town
        };
        if town.is_empty() {
            session.pending = Some(Pending::Town(when));
            return Reply::ask_back("For which town? I'll remember it.");
        }
        look_up(&town, &when, said)
    }

    /// The answer to "for which town?"
    pub(super) fn town(&mut self, session: &mut Session, said: &str, when: &str) -> Reply {
        let town = said
            .trim()
            .trim_end_matches(['.', '!'])
            .trim_start_matches("in ")
            .trim_start_matches("for ");
        let mut reply = look_up(town, when, "");
        if !reply.ok {
            session.pending = Some(Pending::Town(when.to_string()));
            reply.asks = true;
            return reply;
        }
        self.settings.weather.town = town.to_string();
        if let Err(e) = self.settings.save() {
            self.log("WARN", &format!("town not kept: {e}"));
        }
        reply
    }
}

/// "denver tomorrow" is Denver, tomorrow.
fn town_and_day(said: &str) -> (String, String) {
    let mut town = said.trim().trim_end_matches(['?', '.', '!']).to_string();
    let mut when = String::from("now");
    for day in ["right now", "today", "tomorrow", "tonight", "now"] {
        let low = town.to_lowercase();
        if let Some(rest) = low
            .strip_suffix(day)
            .filter(|r| r.is_empty() || r.ends_with(' '))
        {
            town.truncate(rest.trim_end().len());
            when = day.trim_start_matches("right ").to_string();
        } else if let Some(rest) = low.strip_prefix(day).filter(|r| r.starts_with(' ')) {
            let rest = rest.trim_start().trim_start_matches("in ").len();
            town = town[town.len() - rest..].to_string();
            when = day.trim_start_matches("right ").to_string();
        }
    }
    (town.trim_start_matches("in ").trim().to_string(), when)
}

fn look_up(town: &str, when: &str, said: &str) -> Reply {
    let result = WeatherSkill.execute(json!({ "location": town, "when": when }));
    if result.success {
        if let Some(text) = in_words(&result.data, &said.to_lowercase()) {
            return Reply::say(text);
        }
    }
    let text = result.speech_text.unwrap_or(result.message);
    if result.success {
        Reply::say(text)
    } else {
        Reply::sorry(text)
    }
}

fn in_words(data: &Value, said: &str) -> Option<String> {
    let whole = |key: &str| data[key].as_f64().map(|v| v.round() as i64);
    let place = data["location_resolved"]
        .as_str()?
        .split(',')
        .next()?
        .trim();
    let sky = sky(data["conditions"].as_str()?);
    let metric = data["unit"]
        .as_str()
        .is_some_and(|u| u.eq_ignore_ascii_case("c"));
    let speed = if metric { "km/h" } else { "mph" };
    let mut text = if let Some(degrees) = whole("temperature") {
        format!("It's {degrees} and {sky} in {place}.")
    } else {
        let day = match data["when"].as_str()?.to_lowercase().as_str() {
            "today" => "Today".to_string(),
            "tomorrow" => "Tomorrow".to_string(),
            other => other.to_string(),
        };
        format!(
            "{day} it's {sky} in {place}, between {} and {}.",
            whole("temperature_low")?,
            whole("temperature_high")?
        )
    };
    if let Some(chance) = whole("precipitation_probability").filter(|c| *c >= 20) {
        text.push_str(&format!(" The chance of rain or snow is {chance}%."));
    }
    let wind = whole("wind").or_else(|| whole("wind_max"));
    let strong = if metric { 40 } else { 25 };
    if let Some(wind) = wind.filter(|w| *w >= strong || said.contains("wind")) {
        text.push_str(&format!(" The wind is at {wind} {speed}."));
    }
    if let Some(damp) = whole("humidity").filter(|_| said.contains("humid")) {
        text.push_str(&format!(" Humidity is {damp}%."));
    }
    Some(text)
}

/// Fits after "it's 17 and".
fn sky(conditions: &str) -> String {
    let low = conditions.to_lowercase();
    match low.as_str() {
        "clear sky" => "clear".into(),
        "mainly clear" => "mostly clear".into(),
        "fog" | "depositing rime fog" => "foggy".into(),
        "unknown conditions" => "hard to read".into(),
        _ if low.contains("thunderstorm") => "stormy".into(),
        _ => {
            let much = if low.starts_with("light") || low.starts_with("slight") {
                " lightly"
            } else if low.starts_with("heavy")
                || low.starts_with("dense")
                || low.starts_with("violent")
            {
                " hard"
            } else {
                ""
            };
            if low.contains("freezing") {
                "raining ice".into()
            } else if low.contains("snow") {
                format!("snowing{much}")
            } else if low.contains("drizzle") {
                "drizzling".into()
            } else if low.contains("rain") {
                format!("raining{much}")
            } else {
                low
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn said_like_a_person() {
        let now = json!({"location_resolved": "Denver, Colorado, United States", "unit": "F",
            "conditions": "Partly cloudy", "temperature": 17.4, "humidity": 45, "wind": 3.8});
        assert_eq!(
            in_words(&now, "").unwrap(),
            "It's 17 and partly cloudy in Denver."
        );
        assert_eq!(
            in_words(&now, "how humid is it").unwrap(),
            "It's 17 and partly cloudy in Denver. Humidity is 45%."
        );
        let later = json!({"location_resolved": "Oslo", "unit": "C", "when": "tomorrow",
            "conditions": "Slight snowfall", "temperature_low": -6.2, "temperature_high": -1.0,
            "precipitation_probability": 80, "wind_max": 52.0});
        assert_eq!(
            in_words(&later, "").unwrap(),
            "Tomorrow it's snowing lightly in Oslo, between -6 and -1. The chance of rain or snow \
             is 80%. The wind is at 52 km/h."
        );
    }

    #[test]
    fn town_and_day_come_apart() {
        for (said, town, when) in [
            ("", "", "now"),
            ("tomorrow", "", "tomorrow"),
            ("Denver tomorrow", "Denver", "tomorrow"),
            ("tomorrow in new york", "new york", "tomorrow"),
            ("in Oslo", "Oslo", "now"),
            ("Paris right now", "Paris", "now"),
        ] {
            assert_eq!(town_and_day(said), (town.into(), when.into()), "{said}");
        }
    }
}
