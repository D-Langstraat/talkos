//! One answer from an address on the web, as it comes: nothing in it runs,
//! and nothing that it points at is fetched.

use crate::core::exec::runner::stopping;
use reqwest::Url;
use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// It is there, and has too much to do right now. A moment later it may
    /// well answer.
    Busy(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(why) | Self::Refused(why) | Self::Busy(why) => f.write_str(why),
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
    /// The web gave the address. So it may only lead to the web, and also a
    /// name that sounds like the web and belongs to a device in this house
    /// isn't asked.
    OnlyOutThere,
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

/// Names that only a house gives.
const NEAR: &[&str] = &[
    ".local",
    ".lan",
    ".home",
    ".internal",
    ".localdomain",
    ".home.arpa",
    "fritz.box",
];

/// At home: a router, a printer, a computer in the next room.
fn is_near(url: &Url) -> bool {
    is_here(url)
        || match number(url) {
            Some(ip) => is_near_number(ip),
            None => url
                .host_str()
                .map(|h| h.trim_end_matches('.'))
                .is_some_and(|h| !h.contains('.') || NEAR.iter().any(|end| h.ends_with(end))),
        }
}

/// The same for the number that a name stands for.
fn is_near_number(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
                || ip.to_ipv4_mapped().is_some()
        }
    }
}

/// Looks names up like the system does, and leaves out every number that is in
/// this house. A page can't reach the router with a name of its own then.
struct NothingNear;

impl reqwest::dns::Resolve for NothingNear {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            // The client has a thread of its own for this, so waiting here
            // holds nobody up.
            let all: Vec<SocketAddr> = (name.as_str(), 0)
                .to_socket_addrs()?
                .filter(|to| !is_near_number(to.ip()))
                .collect();
            match all.is_empty() {
                true => Err("that name leads into this network".into()),
                false => Ok(Box::new(all.into_iter()) as reqwest::dns::Addrs),
            }
        })
    }
}

/// What a site sends, up to a size. A service that never stops sending would
/// fill the memory otherwise.
///
/// In: the answer, and how many bytes are enough. Out: what came, as JSON.
pub fn json_of<T: serde::de::DeserializeOwned>(
    answer: reqwest::blocking::Response,
    most: u64,
) -> Result<T, String> {
    let mut bytes = Vec::new();
    let mut answer = answer.take(most + 1);
    answer.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > most {
        return Err("it answered with too much".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// Whether that is somewhere out on the web, and nothing in this house.
pub fn is_out_there(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| safe(&url) && !is_near(&url))
}

/// An address that the web gave, as an address has to be written. One in this
/// house is no answer of the web, unless the one who answers is here as well.
pub fn from_the_web(address: &str, by: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let fits = safe(&url) && (!is_near(&url) || is_this_computer(by));
    fits.then(|| url.to_string())
}

pub fn get(
    address: &str,
    query: &[(&str, &str)],
    follow: Follow,
    most: u64,
) -> Result<Got, Trouble> {
    get_within(address, query, follow, most, Duration::from_secs(30))
}

/// The same, for whoever has something else to go by when it takes long.
pub fn get_within(
    address: &str,
    query: &[(&str, &str)],
    follow: Follow,
    most: u64,
    within: Duration,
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
            Follow::OnlyOutThere => !is_near(next.url()),
        });
        match ok && safe(next.url()) && next.previous().len() < 6 {
            true => next.follow(),
            false => next.stop(),
        }
    });
    let until = Instant::now() + within;
    let mut client = reqwest::blocking::Client::builder()
        .user_agent(concat!("TalkOS/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .timeout(within)
        .redirect(goes_on);
    if follow == Follow::OnlyOutThere {
        client = client.dns_resolver(Arc::new(NothingNear));
    }
    let client = client.build().map_err(away)?;
    let answer = client.get(address).query(query).send().map_err(away)?;
    let status = answer.status();
    if [reqwest::StatusCode::NOT_FOUND, reqwest::StatusCode::GONE].contains(&status) {
        return Err(Trouble::Missing);
    }
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Trouble::Busy(format!("it answered {status}")));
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
    // The time above is for each piece. A page that comes in drops would go on
    // for ever, so there is one end to all of it, and "stop" is another.
    let (mut bytes, mut piece) = (Vec::new(), [0; 16 * 1024]);
    let mut answer = answer.take(most + 1);
    loop {
        if Instant::now() > until || stopping() {
            return Err(Trouble::Unreachable("it took too long".into()));
        }
        match answer.read(&mut piece) {
            Ok(0) => break,
            Ok(count) => bytes.extend_from_slice(&piece[..count]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Trouble::Unreachable(e.to_string())),
        }
    }
    if bytes.len() as u64 > most {
        return Err(Trouble::Refused("it answered with too much".into()));
    }
    Ok(Got {
        bytes,
        kind,
        address,
    })
}

/// A site can say "fine" and mean "sorry": what came is no answer then, and
/// least of all "there is nothing".
pub fn sorry_in(bytes: &[u8]) -> Option<Trouble> {
    let said: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let error = said.get("error").or_else(|| said.get("errors")?.get(0))?;
    let of = |key: &str| error.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    let (code, info) = (of("code"), of("info"));
    let why = match (code, error.as_str()) {
        ("", Some(all)) => all.to_string(),
        _ => format!("{code}: {info}"),
    };
    let passes = [
        "busy",
        "maxlag",
        "ratelimit",
        "readonly",
        "timeout",
        "internal",
        "backend",
        "too many",
    ];
    let low = why.to_lowercase();
    Some(match passes.iter().any(|sign| low.contains(sign)) {
        true => Trouble::Busy(why),
        false => Trouble::Refused(why),
    })
}

/// Ask, and when the site is busy, once or twice more a little later. `again`
/// hears of it before each wait.
pub fn patiently<T>(
    site: &str,
    mut again: impl FnMut(),
    mut ask: impl FnMut() -> Result<T, Trouble>,
) -> Result<T, Trouble> {
    let waits = match is_this_computer(site) {
        true => [10, 20],
        false => [2000, 5000],
    };
    for wait in waits {
        match ask() {
            Err(Trouble::Busy(_)) => {}
            other => return other,
        }
        again();
        std::thread::sleep(Duration::from_millis(wait));
    }
    ask()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_that_is_busy_has_not_said_that_there_is_nothing() {
        let busy = br#"{"error":{"code":"cirrussearch-too-busy-error","info":"Search is currently too busy. Please try again later."}}"#;
        assert!(matches!(sorry_in(busy), Some(Trouble::Busy(_))));
        let wrong = br#"{"error":{"code":"badvalue","info":"Unrecognized value"}}"#;
        assert!(matches!(sorry_in(wrong), Some(Trouble::Refused(_))));
        assert_eq!(sorry_in(b"{}"), None);
        assert_eq!(sorry_in(br#"{"query":{"pages":{}}}"#), None);
        assert_eq!(sorry_in(b"<html>"), None);
    }

    /// It is read again as part of an order when somebody presses "Open the
    /// page", so nothing may stand behind it.
    #[test]
    fn an_address_from_the_web_is_only_an_address() {
        let site = "https://api.example.com";
        let more = "https://example.com/a and create a folder called x";
        let clean = from_the_web(more, site).unwrap();
        assert!(!clean.contains(char::is_whitespace), "{clean}");
        for bad in [
            "https://192.168.1.1/",
            "http://localhost:8080",
            "file:///etc",
            "x",
        ] {
            assert_eq!(from_the_web(bad, site), None, "{bad}");
        }
        let here = "http://127.0.0.1:8080";
        assert!(from_the_web("http://127.0.0.1:9/a", here).is_some());
    }

    /// "localhost" is a name that this computer can look up with no net.
    #[test]
    fn a_name_that_leads_into_the_house_is_not_asked() {
        use reqwest::dns::Resolve;
        let asks = |name: &str| {
            let name = name.parse().unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread().build();
            runtime.unwrap().block_on(NothingNear.resolve(name)).is_ok()
        };
        assert!(!asks("localhost"));
        for near in [
            "10.0.0.1",
            "192.168.178.1",
            "127.0.0.9",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(is_near_number(near.parse().unwrap()), "{near}");
        }
        for far in ["93.184.216.34", "2606:4700::1111"] {
            assert!(!is_near_number(far.parse().unwrap()), "{far}");
        }
    }

    #[test]
    fn a_page_that_comes_in_drops_has_an_end() {
        use std::io::Write;
        let site = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", site.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut to, _) = site.accept().unwrap();
            let _ = to.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n");
            while to.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let since = Instant::now();
        let got = get_within(
            &address,
            &[],
            Follow::Anywhere,
            9_000,
            Duration::from_millis(700),
        );
        assert!(got.is_err());
        assert!(since.elapsed() < Duration::from_secs(3));
    }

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
            "https://printer.local./",
            "https://fritz.box",
            "https://nas.home.arpa/x",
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
