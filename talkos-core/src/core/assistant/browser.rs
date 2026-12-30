// ============================================================================
// File: talkos-core/src/core/assistant/browser.rs
// Module: Browser and Sites
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands any site in any browser: "open firefox to google", "go to
// wikipedia", "youtube in brave".
//
//   - Browsers: they come from this computer, so a new one is known at once.
//   - Addresses: one is only used when it was said, or belongs to a name on
//     the list below. For any other name TalkOS searches the web and says so,
//     because a guessed address can lead anywhere.
//   - How it fits in: the engine calls understand() and browse() when no
//     browser is named. open_parts.rs uses the helpers here to read a sentence
//     that names one.
//   - Limit: the forms are English.
// ============================================================================

use super::engine::Assistant;
use super::everyday::for_an_address;
use super::reply::Reply;
use crate::core::desktop::apps::App;
use crate::core::text::is_typo_of;
use crate::t;

/// Names and the addresses that go with them.
const SITES: &[(&str, &str)] = &[
    ("Airbnb", "https://www.airbnb.com"),
    ("Amazon", "https://www.amazon.com"),
    ("AP News", "https://apnews.com"),
    ("Apple", "https://www.apple.com"),
    ("Ask Ubuntu", "https://askubuntu.com"),
    ("BBC", "https://www.bbc.com"),
    ("Bing", "https://www.bing.com"),
    ("ChatGPT", "https://chatgpt.com"),
    ("Claude", "https://claude.ai"),
    ("CNN", "https://www.cnn.com"),
    ("Craigslist", "https://www.craigslist.org"),
    ("Discord", "https://discord.com"),
    ("DuckDuckGo", "https://duckduckgo.com"),
    ("eBay", "https://www.ebay.com"),
    ("ESPN", "https://www.espn.com"),
    ("Etsy", "https://www.etsy.com"),
    ("Facebook", "https://www.facebook.com"),
    ("GitHub", "https://github.com"),
    ("Gmail", "https://mail.google.com"),
    ("Google", "https://www.google.com"),
    ("Google Calendar", "https://calendar.google.com"),
    ("Google Docs", "https://docs.google.com"),
    ("Google Drive", "https://drive.google.com"),
    ("Google Maps", "https://maps.google.com"),
    ("Google News", "https://news.google.com"),
    ("Google Translate", "https://translate.google.com"),
    ("Hacker News", "https://news.ycombinator.com"),
    ("Hulu", "https://www.hulu.com"),
    ("IMDb", "https://www.imdb.com"),
    ("Instagram", "https://www.instagram.com"),
    ("Internet Archive", "https://archive.org"),
    ("LinkedIn", "https://www.linkedin.com"),
    ("Microsoft", "https://www.microsoft.com"),
    ("Netflix", "https://www.netflix.com"),
    ("Notion", "https://www.notion.so"),
    ("NPR", "https://www.npr.org"),
    ("OpenStreetMap", "https://www.openstreetmap.org"),
    ("Outlook", "https://outlook.com"),
    ("PayPal", "https://www.paypal.com"),
    ("Pinterest", "https://www.pinterest.com"),
    ("Reddit", "https://www.reddit.com"),
    ("Spotify Web Player", "https://open.spotify.com"),
    ("Stack Overflow", "https://stackoverflow.com"),
    ("Steam Store", "https://store.steampowered.com"),
    ("TikTok", "https://www.tiktok.com"),
    ("Twitch", "https://www.twitch.tv"),
    ("Twitter", "https://x.com"),
    ("Ubuntu", "https://ubuntu.com"),
    ("USPS", "https://www.usps.com"),
    ("Walmart", "https://www.walmart.com"),
    ("WhatsApp", "https://web.whatsapp.com"),
    ("Wikipedia", "https://www.wikipedia.org"),
    ("Yahoo", "https://www.yahoo.com"),
    ("Yelp", "https://www.yelp.com"),
    ("YouTube", "https://www.youtube.com"),
    ("Zillow", "https://www.zillow.com"),
];

/// Sites that can be searched from outside, up to where the words go.
const SEARCHES: &[(&str, &str)] = &[
    ("google", "https://www.google.com/search?q="),
    ("youtube", "https://www.youtube.com/results?search_query="),
    ("wikipedia", "https://en.wikipedia.org/w/index.php?search="),
    ("amazon", "https://www.amazon.com/s?k="),
    ("ebay", "https://www.ebay.com/sch/i.html?_nkw="),
    ("reddit", "https://www.reddit.com/search/?q="),
    ("github", "https://github.com/search?q="),
    ("duckduckgo", "https://duckduckgo.com/?q="),
    ("google maps", "https://www.google.com/maps/search/"),
];
/// The one that keeps no record of who asked.
const ANY_SEARCH: &str = "https://duckduckgo.com/?q=";

/// Browsers people name, here or not. The ones that are here are added.
pub(super) const BROWSERS: &[&str] = &[
    "google chrome",
    "microsoft edge",
    "brave browser",
    "gnome web",
    "tor browser",
    "zen browser",
    "firefox",
    "chrome",
    "chromium",
    "brave",
    "librewolf",
    "edge",
    "opera",
    "vivaldi",
    "epiphany",
    "waterfox",
    "falkon",
    "konqueror",
    "tor",
    "zen",
];

/// Where to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum To {
    /// A name or an address, as it was said.
    Site(String),
    /// Words to look for, on a site when one was named.
    Search(String, Option<&'static str>),
}

// ============================================================================
// Internal Helpers: Names and Addresses
// ============================================================================

/// Returns the name and address of a site on the list, for its exact name,
/// whatever the case.
pub(super) fn well_known(said: &str) -> Option<(&'static str, &'static str)> {
    SITES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(said))
        .copied()
}

/// An address the way people type it: "example.com/page".
///
/// Returns the address with https:// in front, or None when it does not look
/// like one. An address that begins with http:// or https:// stays as it is.
pub(super) fn address(said: &str) -> Option<String> {
    let low = said.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return (!said.contains(char::is_whitespace)).then(|| said.to_string());
    }
    const ENDINGS: &[&str] = &[
        "com", "org", "net", "io", "dev", "gov", "edu", "app", "ai", "co", "uk", "de", "tv", "me",
        "us", "ca", "info", "fr", "eu", "nl", "au", "in", "jp", "gg", "fm", "so", "to", "xyz",
        "mil", "biz", "ch", "es", "it", "se", "no", "nz", "mx", "br", "be", "at", "ie", "store",
        "shop", "blog", "news", "online", "site", "tech", "cloud", "page",
    ];
    let host = said.split(['/', '?', '#']).next()?;
    let (host, port) = host.split_once(':').unwrap_or((host, "80"));
    let (name, ending) = host.rsplit_once('.')?;
    let fits = !name.is_empty()
        && !said.contains(char::is_whitespace)
        && port.chars().all(|c| c.is_ascii_digit())
        && ENDINGS.contains(&ending.to_lowercase().as_str())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
    fits.then(|| format!("https://{said}"))
}

/// "www.example.com" and "example.com/page" are addresses beyond doubt.
/// "notes.me" may be a file.
fn is_plainly_an_address(said: &str) -> bool {
    let low = said.to_lowercase();
    address(said).is_some()
        && (low.starts_with("www.") || low.contains("://") || {
            let host = low.split('/').next().unwrap_or_default();
            [".com", ".org", ".net", ".gov", ".edu", ".io"]
                .iter()
                .any(|end| host.ends_with(end))
        })
}

/// Returns the name and address of a site that people name, also by a nickname
/// or with a slip of the finger. None when the list has no such site, or when
/// more than one is as close.
pub(super) fn known_name(said: &str) -> Option<(&'static str, &'static str)> {
    let said = said.trim();
    let bare = said
        .strip_prefix("the ")
        .unwrap_or(said)
        .trim_end_matches("'s");
    let called = match bare {
        "you tube" | "yt" => "youtube",
        "x" => "twitter",
        "wiki" => "wikipedia",
        "spotify" | "spotify web" => "spotify web player",
        "maps" => "google maps",
        "steam" => "steam store",
        "insta" => "instagram",
        "chat gpt" => "chatgpt",
        "git hub" => "github",
        "stackoverflow" => "stack overflow",
        "google mail" => "gmail",
        other => other,
    };
    well_known(called).or_else(|| {
        // A slip of the finger in a name that is long enough to tell.
        let mut near = SITES.iter().filter(|(name, _)| {
            let name = name.to_lowercase();
            // "Switch" is a word, and not Twitch.
            let starts = name.chars().next() == called.chars().next();
            called.len() >= 5 && starts && is_typo_of(called, &name)
        });
        near.next().filter(|_| near.next().is_none()).copied()
    })
}

// Said before an order. The space at the end makes sure that only whole words
// come off.
const POLITE: &[&str] = &[
    "please ",
    "hey ",
    "paco ",
    "ok ",
    "okay ",
    "can you please ",
    "could you please ",
    "can you ",
    "could you ",
    "would you ",
    "will you ",
    "just ",
    "now ",
    "i want you to ",
    "i need you to ",
    "i'd like you to ",
    "i want to ",
    "i need to ",
    "i'd like to ",
    "i wanna ",
    "let's ",
    "lets ",
];
/// What starts a browser.
pub(super) const OPENS: &[&str] = &[
    "open up", "open", "start up", "start", "launch", "run", "use", "fire up", "bring up",
    "pull up", "load", "load up", "show me", "get", "get me",
];
/// What only ever leads to a site.
const GOES: &[&str] = &[
    "go to",
    "go on",
    "go over to",
    "head to",
    "head over to",
    "browse to",
    "browse",
    "navigate to",
    "surf to",
    "visit",
    "take me to",
    "bring me to",
    "send me to",
    "get me to",
    "get on",
    "check",
    "look at",
];
// What starts a search.
const LOOKS: &[&str] = &[
    "search for",
    "search",
    "look up",
    "look for",
    "google",
    "find",
];

// ============================================================================
// Internal Helpers: Taking Words Off
// ============================================================================

/// Returns what follows one of these beginnings, or None when the text starts
/// with none of them. The longest one is tried first, and only whole words count.
pub(super) fn after<'a>(text: &'a str, starts: &[&str]) -> Option<&'a str> {
    let mut all: Vec<&&str> = starts.iter().collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.len()));
    all.into_iter().find_map(|start| {
        let rest = strip(text, start)?;
        (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim_start())
    })
}

/// Take a beginning off, whatever the size of its letters.
///
/// None when the text does not start with it.
fn strip<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    // get() gives None instead of a panic when the cut would be in the middle
    // of a letter.
    let head = text.get(..start.len())?;
    head.eq_ignore_ascii_case(start)
        .then(|| &text[start.len()..])
}

/// Returns the request without polite words before and after it.
pub(super) fn without_politeness(text: &str) -> String {
    let mut text = text.trim().replace('\u{2019}', "'");
    while let Some(rest) = POLITE.iter().find_map(|p| strip(&text, p)) {
        text = rest.trim_start_matches([',', ' ']).to_string();
    }
    loop {
        let short = text.trim_end_matches(['.', '!', '?', ',', ' ']).to_string();
        let shorter = [" please", " for me", " now", " thanks", " paco"]
            .iter()
            .find_map(|end| {
                let at = short.len().checked_sub(end.len())?;
                let tail = short.get(at..)?;
                tail.eq_ignore_ascii_case(end)
                    .then(|| short[..at].to_string())
            });
        match shorter {
            Some(cut) => text = cut,
            None => return short,
        }
    }
}

/// Returns the option that opens a private window, by the program that the
/// browser runs. None for a browser that is not known here.
pub(super) fn private_option(app: &App) -> Option<&'static str> {
    let is = |name: &str| app.program.contains(name) || app.id.contains(name);
    Some(if is("edge") {
        "--inprivate"
    } else if is("firefox") || is("librewolf") || is("waterfox") {
        "--private-window"
    } else if is("chrom") || is("brave") || is("vivaldi") {
        "--incognito"
    } else if is("opera") {
        "--private"
    } else if is("epiphany") {
        "--incognito-mode"
    } else {
        return None;
    })
}

/// Whether an app says of itself that it is a web browser.
pub(super) fn is_browser(app: &App) -> bool {
    app.categories.iter().any(|c| c == "WebBrowser")
}

// ============================================================================
// Internal Helpers: Reading
// ============================================================================

/// Reads a site or a search from a message that says nothing about a browser.
/// Returns None when it is about something else, or when that is not sure.
pub(super) fn understand(text: &str) -> Option<To> {
    if text.contains('\n') || text.len() > 300 {
        return None;
    }
    let text = without_politeness(text);
    let low = text.to_lowercase();
    let first = low.split(' ').next()?;
    let asks = [
        "what",
        "what's",
        "why",
        "who",
        "how",
        "when",
        "which",
        "does",
        "is",
        "don't",
        "dont",
        "never",
        "close",
        "install",
        "uninstall",
        "remove",
        "delete",
        "every",
        "remind",
    ];
    let private = ["private", "incognito", "inprivate"];
    if asks.contains(&first) || low.split(' ').any(|w| private.contains(&w)) {
        return None;
    }
    if let Some(search) = search(&text, false) {
        return Some(search);
    }
    let goes = after(&text, GOES);
    let name = goes.or_else(|| after(&text, OPENS)).unwrap_or(&text);
    // A name has to be one of a site for sure.
    let (site, said_so) = without_kind(name);
    let known = known_name(&site.to_lowercase()).is_some() || address(&site).is_some();
    let sure = is_plainly_an_address(&site) || said_so || goes.is_some() && known;
    (sure && !name.is_empty()).then(|| To::Site(name.to_string()))
}

/// Reads a search and returns what to look for, and where. With `in_browser`
/// any search counts. Without it, one that names no site and no web is left
/// alone, because it may be about files.
pub(super) fn search(text: &str, in_browser: bool) -> Option<To> {
    let site_in = |name: &str| {
        let low = name.to_lowercase();
        SEARCHES
            .iter()
            .map(|(site, _)| *site)
            .find(|site| *site == low.trim())
    };
    // "google cats"
    if let Some(words) = after(text, &["google"]).filter(|w| !w.is_empty()) {
        // "Google Maps" is a site.
        if known_name(&text.to_lowercase()).is_some() {
            return None;
        }
        let words = after(words, &["for"]).unwrap_or(words);
        return Some(To::Search(words.to_string(), Some("google")));
    }
    let rest = after(text, LOOKS)?;
    // "search youtube for cats", "search the web for cats"
    let low = rest.to_lowercase();
    if let Some(at) = low.find(" for ").filter(|_| low.len() == rest.len()) {
        let (site, words) = (&rest[..at], rest[at + 5..].trim());
        if let Some(site) = site_in(site).filter(|_| !words.is_empty()) {
            return Some(To::Search(words.to_string(), Some(site)));
        }
        if ["the web", "the internet", "online", "web"].contains(&&low[..at]) {
            return Some(To::Search(words.to_string(), None));
        }
    }
    // "look up cats on youtube"
    let on = low.rfind(" on ").filter(|_| low.len() == rest.len());
    let site = on.and_then(|at| Some((at, site_in(&rest[at + 4..])?)));
    if let Some((at, site)) = site {
        let words = after(rest[..at].trim(), &["for"]).unwrap_or(rest[..at].trim());
        return (!words.is_empty()).then(|| To::Search(words.to_string(), Some(site)));
    }
    let words = after(rest, &["for"]).unwrap_or(rest);
    (in_browser && !words.is_empty()).then(|| To::Search(words.to_string(), None))
}

/// Takes the words for a website off: "the wikipedia website" is Wikipedia.
/// Returns the rest, and true when such words were there, so it is a site.
pub(super) fn without_kind(said: &str) -> (String, bool) {
    let mut said = said.trim();
    let mut sure = false;
    for start in [
        "the website of ",
        "the site of ",
        "the home page of ",
        "the ",
    ] {
        if let Some(rest) = strip(said, start) {
            said = rest;
            sure |= start != "the ";
            break;
        }
    }
    for end in [
        " official website",
        " website",
        " web site",
        " webpage",
        " web page",
        " homepage",
        " home page",
        " site",
    ] {
        if let Some(cut) = said.len().checked_sub(end.len()) {
            if said.get(cut..).is_some_and(|t| t.eq_ignore_ascii_case(end)) {
                return (said[..cut].trim().to_string(), true);
            }
        }
    }
    (said.to_string(), sure)
}

/// Returns what to call a search, and the address of its page. `place` is one of
/// SEARCHES, or None for the web.
pub(super) fn search_address(words: &str, place: Option<&str>) -> (String, String) {
    let start = place
        .and_then(|place| SEARCHES.iter().find(|(name, _)| *name == place))
        .map_or(ANY_SEARCH, |(_, start)| start);
    let at = place.map_or("the web".to_string(), |place| {
        known_name(place).map_or(place.to_string(), |(name, _)| name.to_string())
    });
    let address = format!("{start}{}", for_an_address(words));
    (format!("a search of {at} for {words}"), address)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Opens a site or a search in the usual browser and returns the answer.
    pub(super) fn browse(&mut self, to: &To) -> Reply {
        // Said by name, or in full.
        let (what, address) = match to {
            To::Search(words, place) => search_address(words, *place),
            To::Site(said) => {
                let (site, _) = without_kind(said);
                match (address(&site), known_name(&site.to_lowercase())) {
                    (Some(address), _) => (site, address),
                    (None, Some((name, address))) => (name.to_string(), address.to_string()),
                    (None, None) => {
                        let (_, address) = search_address(&site, None);
                        let mut reply =
                            self.launch_target(&format!("a web search for {site}"), &address);
                        if reply.ok {
                            reply.text = t!("browser.i_dont_know_the_address_of", site = site);
                        }
                        return reply;
                    }
                }
            }
        };
        self.launch_target(&what, &address)
    }
}

// ============================================================================
// Internal Helpers: Browsers
// ============================================================================

/// The installed browser that a name means.
///
/// `here` are the installed browsers, and `name` is in small letters. None when
/// it is not installed.
pub(super) fn named(here: &[App], name: &str) -> Option<App> {
    let same = |app: &&App| {
        let program = app.program.to_lowercase();
        let id = app.id.to_lowercase();
        let called = app.name.to_lowercase();
        let last = name.split(' ').next_back().unwrap_or(name);
        called == name
            || called.split(' ').any(|w| w == name)
            || name == "gnome web" && id.contains("epiphany")
            || last != "browser" && (program.contains(last) || id.contains(last))
            || name
                .strip_suffix(" browser")
                .is_some_and(|n| id.contains(n))
    };
    // Chrome is not Chromium, though one name starts like the other.
    let not_mixed_up = |app: &&App| {
        !(name.ends_with("chrome")
            && format!("{} {}", app.id, app.program)
                .to_lowercase()
                .contains("chromium"))
    };
    here.iter().filter(not_mixed_up).find(same).cloned()
}

/// Returns the text with a capital letter at the beginning of each word.
pub(super) fn with_capitals(name: &str) -> String {
    name.split(' ')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or(String::new(), |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<String>>()
        .join(" ")
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a browser for the tests.
    fn here(name: &str, id: &str, program: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            generic_name: "Web Browser".into(),
            keywords: vec![],
            categories: vec!["Network".into(), "WebBrowser".into()],
            program: program.into(),
            file: format!("/usr/share/applications/{id}.desktop").into(),
        }
    }

    /// Returns the browsers that these tests take as installed.
    fn installed() -> Vec<App> {
        vec![
            here("Firefox", "firefox_firefox", "firefox"),
            here("Chromium Web Browser", "chromium_chromium", "chromium"),
            here("Brave", "com.brave.Browser", "flatpak"),
            here("Ladybird", "org.ladybird.Ladybird", "ladybird"),
        ]
    }

    /// Returns what understand() read as one short text: a site, or
    /// "site?words" for a search.
    fn u(text: &str) -> Option<String> {
        Some(match understand(text)? {
            To::Site(site) => without_kind(&site).0,
            To::Search(words, None) => format!("?{words}"),
            To::Search(words, Some(site)) => format!("{site}?{words}"),
        })
    }

    /// Checks the sites and searches that are read without a word about a
    /// browser.
    #[test]
    fn a_site_needs_no_browser_beside_it() {
        for (text, to) in [
            ("go to wikipedia", "wikipedia"),
            ("take me to youtube", "youtube"),
            ("visit example.org", "example.org"),
            ("go to the bobs burgers website", "bobs burgers"),
            ("google pancake recipes", "google?pancake recipes"),
            ("google for pancake recipes", "google?pancake recipes"),
            ("search google for pancakes", "google?pancakes"),
            ("look up pancakes on wikipedia", "wikipedia?pancakes"),
            ("open www.example.com", "www.example.com"),
        ] {
            assert_eq!(u(text).as_deref(), Some(to), "{text}");
        }
    }

    /// Checks that requests for apps, files and named browsers are left alone.
    #[test]
    fn other_things_are_left_alone() {
        for text in [
            "open firefox",
            "firefox",
            "open a new firefox window",
            "close firefox",
            "install firefox",
            "is firefox open",
            "open firefox on the left",
            "put firefox on the left side",
            "open firefox and calculator",
            "open firefox in private mode",
            "open youtube in a private window",
            "open firefox every day at 8 am",
            "go to downloads",
            "open my downloads",
            "go to sleep",
            "open notes.me",
            "find my taxes",
            "search for budget",
            "check my disk space",
            "open the garage",
            "who made firefox",
            "make firefox the default browser",
            "open google maps",
            "remind me to open firefox to pay rent",
            "firefox is slow",
            "open settings",
        ] {
            assert_eq!(u(text), None, "{text}");
        }
    }

    /// Checks which installed browser a name means, and that Chrome is not
    /// Chromium.
    #[test]
    fn a_name_is_matched_to_what_is_installed() {
        let here = installed();
        let is = |name: &str| named(&here, name).map(|app| app.name);
        assert_eq!(is("firefox").as_deref(), Some("Firefox"));
        assert_eq!(is("chromium").as_deref(), Some("Chromium Web Browser"));
        assert_eq!(is("brave browser").as_deref(), Some("Brave"));
        assert_eq!(is("ladybird").as_deref(), Some("Ladybird"));
        assert_eq!(is("chrome"), None);
        assert_eq!(is("google chrome"), None);
        assert_eq!(is("edge"), None);
        assert_eq!(is("tor browser"), None);
    }

    /// Checks that only names on the list, with small slips, and real addresses
    /// give an address.
    #[test]
    fn an_address_is_never_made_up() {
        assert_eq!(known_name("youtub").map(|s| s.0), Some("YouTube"));
        assert_eq!(known_name("wikipedai").map(|s| s.0), Some("Wikipedia"));
        assert_eq!(known_name("bobs burgers"), None);
        assert_eq!(known_name("hula"), None);
        assert_eq!(address("bobs burgers"), None);
        assert_eq!(address("bobs"), None);
        assert_eq!(address("notes.txt"), None);
        assert_eq!(
            address("example.com/a?b=c").as_deref(),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(address("a b.com"), None);
        for (name, address) in SITES {
            assert!(
                address.starts_with("https://") && !address.contains(' '),
                "{name}"
            );
        }
    }
}

// END OF FILE
