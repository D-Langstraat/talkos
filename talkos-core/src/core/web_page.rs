//! One answer from an address on the web, as it comes: nothing in it runs,
//! and nothing that it points at is fetched.

use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

use reqwest::Url;

/// More than any page is long. Without an end, one could fill the memory.
pub const MOST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// No connection, or no answer.
    Unreachable(String),
    /// It answered, with something else than what was asked for.
    Refused(String),
    /// There is no such page.
    Missing,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(why) | Self::Refused(why) => f.write_str(why),
            Self::Missing => f.write_str("no such page"),
        }
    }
}

/// Where an answer may come from, when the first address sends on to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// The words that were asked with are for this site and no other one.
    SameSite,
    /// Someone gave the address, and it may have moved. Never from the web
    /// into this network.
    Anywhere,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Got {
    pub bytes: Vec<u8>,
    /// "text/html"
    pub kind: String,
    /// Where it came from in the end.
    pub address: String,
}

/// Whether anything may be asked at this address: over a line nobody else
/// reads, or on this computer itself.
pub fn may_ask(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| safe(&url))
}

/// "a.org", for "https://a.org/b". None is no address.
pub fn host_of(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(str::to_string)
}

fn safe(url: &Url) -> bool {
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => is_here(url),
        _ => false,
    }
}

fn number(url: &Url) -> Option<IpAddr> {
    url.host_str()?.trim_matches(['[', ']']).parse().ok()
}

/// Whether that is this computer.
pub fn is_this_computer(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| is_here(&url))
}

/// On this computer.
fn is_here(url: &Url) -> bool {
    url.host_str() == Some("localhost") || number(url).is_some_and(|ip| ip.is_loopback())
}

/// At home: a router, a printer, a computer in the next room.
fn is_near(url: &Url) -> bool {
    is_here(url)
        || match number(url) {
            Some(IpAddr::V4(ip)) => {
                ip.is_private() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast()
            }
            Some(IpAddr::V6(ip)) => {
                let first = ip.segments()[0];
                ip.is_unspecified()
                    || first & 0xfe00 == 0xfc00
                    || first & 0xffc0 == 0xfe80
                    || ip.to_ipv4_mapped().is_some()
            }
            None => url
                .host_str()
                .is_some_and(|h| !h.contains('.') || h.ends_with(".local") || h.ends_with(".lan")),
        }
}

pub fn get(
    address: &str,
    query: &[(&str, &str)],
    follow: Follow,
    most: u64,
) -> Result<Got, Trouble> {
    let away = |e: reqwest::Error| Trouble::Unreachable(e.without_url().to_string());
    if !may_ask(address) {
        return Err(Trouble::Refused("the line there is open to others".into()));
    }
    let goes_on = reqwest::redirect::Policy::custom(move |next| {
        let ok = next.previous().first().is_some_and(|first| match follow {
            Follow::SameSite => {
                first.host_str() == next.url().host_str()
                    && first.port_or_known_default() == next.url().port_or_known_default()
            }
            Follow::Anywhere => is_near(first) || !is_near(next.url()),
        });
        match ok && safe(next.url()) && next.previous().len() < 6 {
            true => next.follow(),
            false => next.stop(),
        }
    });
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("TalkOS/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(30))
        .redirect(goes_on)
        .build()
        .map_err(away)?;
    let answer = client.get(address).query(query).send().map_err(away)?;
    let status = answer.status();
    if [reqwest::StatusCode::NOT_FOUND, reqwest::StatusCode::GONE].contains(&status) {
        return Err(Trouble::Missing);
    }
    if !status.is_success() {
        return Err(Trouble::Refused(format!("it answered {status}")));
    }
    let kind = answer
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .and_then(|kind| kind.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let address = answer.url().to_string();
    let mut bytes = Vec::new();
    answer
        .take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Trouble::Unreachable(e.to_string()))?;
    if bytes.len() as u64 > most {
        return Err(Trouble::Refused("it answered with too much".into()));
    }
    Ok(Got {
        bytes,
        kind,
        address,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_near_is_known() {
        let near = |a: &str| is_near(&Url::parse(a).unwrap());
        for address in [
            "http://127.0.0.1:8080",
            "https://192.168.1.1/",
            "https://10.0.0.7",
            "https://[fe80::1]/",
            "https://[fd00::1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://169.254.1.1",
            "https://router/",
            "https://printer.local",
        ] {
            assert!(near(address), "{address}");
        }
        for address in [
            "https://example.com",
            "https://8.8.8.8",
            "https://a.b.org/x",
        ] {
            assert!(!near(address), "{address}");
        }
    }
}
