//! The whole web, searched with a key of the person's own.
//!
//! Who searches for them is told by the key: Tavily gives some searches away
//! each month without a card, and Brave wants one. Only the words of a search
//! go out, with the key, over a line that nobody else reads. What comes back
//! is material to read.

use serde_json::{json, Value};
use std::time::Duration;

use super::web_page;

/// How many pages one search brings. More of them cost the same, and a small
/// model reads no more.
const HITS: usize = 6;
/// More than any answer to a search has.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// Who searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    Tavily,
    Brave,
}

/// One page that was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    pub address: String,
    /// The part of it that is about the words.
    pub about: String,
}

/// What the site counted so far this month. No limit is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
    pub used: u64,
    pub of: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    WrongKey,
    /// Nothing is left for this month.
    UsedUp,
    Busy,
    Unreachable(String),
    Other(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongKey => f.write_str("the key was turned down"),
            Self::UsedUp => f.write_str("the searches of this month are used up"),
            Self::Busy => f.write_str("too much to do"),
            Self::Unreachable(why) | Self::Other(why) => f.write_str(why),
        }
    }
}

impl Site {
    /// Whose key this is, by how it begins.
    pub fn of_key(key: &str) -> Option<Self> {
        let key = key.trim();
        let whole = key.len() >= 20
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        match key {
            _ if !whole => None,
            key if key.starts_with("tvly-") => Some(Self::Tavily),
            key if key.starts_with("BSA") => Some(Self::Brave),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Tavily => "Tavily",
            Self::Brave => "Brave",
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Self::Tavily => "https://api.tavily.com",
            Self::Brave => "https://api.search.brave.com",
        }
    }

    /// Where someone gets a key.
    pub fn keys_page(self) -> &'static str {
        match self {
            Self::Tavily => "https://app.tavily.com",
            Self::Brave => "https://api-dashboard.search.brave.com",
        }
    }

    /// What was used of the key so far. Asking that is no search. `None` where
    /// the site doesn't tell.
    pub fn used(self, at: &str, key: &str) -> Result<Option<Used>, Trouble> {
        match self {
            Self::Brave => Ok(None),
            Self::Tavily => {
                let ask = client()?.get(format!("{at}/usage")).bearer_auth(key);
                let said = answer(ask)?;
                let of = |part: &str, name: &str| said[part][name].as_u64();
                let limits = [of("key", "limit"), of("account", "plan_limit")];
                Ok(Some(Used {
                    used: of("account", "plan_usage")
                        .or(of("key", "usage"))
                        .unwrap_or(0),
                    of: limits.into_iter().flatten().min(),
                }))
            }
        }
    }

    pub fn search(self, at: &str, key: &str, words: &str) -> Result<Vec<Hit>, Trouble> {
        let (ask, list, about) = match self {
            Self::Tavily => {
                // "basic" is the one that counts as a single search.
                let body = json!({
                    "query": words, "search_depth": "basic", "max_results": HITS,
                    "include_answer": false, "auto_parameters": false,
                });
                let ask = client()?.post(format!("{at}/search")).bearer_auth(key);
                (ask.json(&body), "/results", "content")
            }
            Self::Brave => {
                let count = HITS.to_string();
                let ask = client()?
                    .get(format!("{at}/res/v1/web/search"))
                    .query(&[
                        ("q", words),
                        ("count", &count),
                        ("text_decorations", "false"),
                    ])
                    .header("X-Subscription-Token", key);
                (ask, "/web/results", "description")
            }
        };
        let said = answer(ask)?;
        let all = said.pointer(list).and_then(Value::as_array);
        Ok(all
            .into_iter()
            .flatten()
            .filter_map(|one| {
                let of = |name: &str| one[name].as_str().unwrap_or_default().trim().to_string();
                let more = one["extra_snippets"].as_array().into_iter().flatten();
                let more = more.filter_map(Value::as_str);
                let about = std::iter::once(of(about)).chain(more.map(str::to_string));
                Some(Hit {
                    title: of("title"),
                    address: web_page::from_the_web(&of("url"), at)?,
                    about: about.collect::<Vec<_>>().join("\n"),
                })
            })
            .take(HITS)
            .collect())
    }
}

fn client() -> Result<reqwest::blocking::Client, Trouble> {
    // The key goes to this one address, and never on to another.
    reqwest::blocking::Client::builder()
        .user_agent(concat!("TalkOS/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| Trouble::Other(e.without_url().to_string()))
}

fn answer(ask: reqwest::blocking::RequestBuilder) -> Result<Value, Trouble> {
    let away = |e: reqwest::Error| Trouble::Unreachable(e.without_url().to_string());
    let answer = ask.send().map_err(away)?;
    match answer.status().as_u16() {
        200 => web_page::json_of(answer, MOST_BYTES).map_err(Trouble::Other),
        401 | 403 => Err(Trouble::WrongKey),
        // Brave says this to a key that it can't read, too.
        422 => Err(match answer.text().unwrap_or_default() {
            text if text.contains("SUBSCRIPTION_TOKEN") => Trouble::WrongKey,
            _ => Trouble::Other("it answered 422".into()),
        }),
        // Tavily has numbers of its own for the end of a plan.
        402 | 432 | 433 => Err(Trouble::UsedUp),
        429 | 500..=599 => Err(Trouble::Busy),
        other => Err(Trouble::Other(format!("it answered {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_tells_whose_it_is() {
        let site = Site::of_key;
        assert_eq!(site(" tvly-dev-0123456789abcdef\n"), Some(Site::Tavily));
        assert_eq!(site("BSA0123456789abcdefghij"), Some(Site::Brave));
        for other in ["tvly-1", "sk-proj-0123456789abcdefghij", "BSA is a school"] {
            assert_eq!(site(other), None, "{other}");
        }
    }
}
