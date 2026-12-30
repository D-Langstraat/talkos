//! The words of a page: its paragraphs, its lists, and its tables as plain
//! rows. What stands around them on a page of the web is left out.
//!
//! This reads what the encyclopedia sends to any browser. Nothing in it runs,
//! nothing it points at is fetched, and what can't be read is skipped.

/// Whole parts of a page that nobody reads for an answer.
const LEFT_OUT: &[&str] = &["style", "script", "figure", "sup", "audio", "video", "math"];
/// The same, by the name of their class.
const AROUND: &[&str] = &[
    "navbox",
    "reference",
    "reflist",
    "mw-editsection",
    "hatnote",
    "noprint",
    "metadata",
    "ambox",
    "sidebar",
    "IPA",
    "respell",
    "ext-phonos",
    "toc",
    "catlinks",
    "mw-empty-elt",
    "shortdescription",
    "sortkey",
    "authority-control",
    "sistersitebox",
];
/// They have no end.
const ALONE: &[&str] = &[
    "br", "img", "hr", "link", "meta", "input", "wbr", "source", "track", "col", "area", "base",
    "embed",
];
/// After these nothing is said about the subject itself.
const LAST_PARTS: &[&str] = &[
    "references",
    "external links",
    "further reading",
    "see also",
    "notes",
    "bibliography",
    "citations",
    "sources",
];

struct Open<'a> {
    name: &'a str,
    /// Nothing in it is read.
    out: bool,
}

#[derive(Default)]
struct Table {
    heads: Vec<String>,
    row: Vec<(String, bool)>,
}

/// On other pages of the web: ways to go on, and things to press.
const NOT_READ: &[&str] = &[
    "nav", "footer", "aside", "form", "button", "noscript", "svg", "iframe", "template", "select",
    "textarea", "dialog", "head", "canvas", "object",
];
/// What stands in them is no part of the page, and may look like one.
const RAW: &[&str] = &["script", "style", "textarea"];

/// Deeper than any page goes. One that never closes anything would be looked
/// through from the end to the start for each tag.
const MOST_OPEN: usize = 400;

/// The parts of a page, one to a line. A heading starts with "== ".
pub fn words_of(html: &str) -> String {
    read(html, true)
}

/// The same for any page of the web.
pub fn words_of_any(html: &str) -> String {
    read(html, false)
}

pub fn title_of(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let from = low.find("<title")?;
    let from = from + low[from..].find('>')? + 1;
    let to = from + low[from..].find("</title")?;
    let title = tidy(&html[from..to]);
    (!title.is_empty()).then_some(title)
}

fn read(html: &str, encyclopedia: bool) -> String {
    let mut out = Lines {
        to_the_end: !encyclopedia,
        ..Lines::default()
    };
    let mut open: Vec<Open> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let quiet = open.last().is_some_and(|o| o.out);
        if !quiet {
            out.add(&rest[..at]);
        }
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let Some(end) = end_of_tag(rest) else {
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let closes = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default();
        if closes {
            let Some(at) = open.iter().rposition(|o| o.name.eq_ignore_ascii_case(name)) else {
                continue;
            };
            let was_out = open[at].out;
            open.truncate(at);
            if !was_out {
                end_of(name, &mut out, &mut tables);
            }
            continue;
        }
        if RAW.iter().any(|raw| name.eq_ignore_ascii_case(raw)) && !tag.ends_with('/') {
            rest = closing(rest, name).map_or("", |at| &rest[at..]);
            continue;
        }
        if ALONE.contains(&name) {
            if name == "br" && !quiet {
                // In a cell a new line would start another row.
                out.add(if tables.is_empty() { "\n" } else { ", " });
            }
            continue;
        }
        let class = attribute(tag, "class").unwrap_or_default();
        let hidden =
            attribute(tag, "style").is_some_and(|s| s.replace(' ', "").contains("display:none"));
        let left_out = quiet
            || hidden
            || LEFT_OUT.contains(&name)
            || !encyclopedia && NOT_READ.iter().any(|n| name.eq_ignore_ascii_case(n))
            || class.split_whitespace().any(|c| {
                AROUND
                    .iter()
                    .any(|a| c.eq_ignore_ascii_case(a) || c.starts_with("mw-ref"))
            });
        if !tag.ends_with('/') && open.len() < MOST_OPEN {
            open.push(Open {
                name,
                out: left_out,
            });
        }
        if !left_out {
            start_of(name, &mut out, &mut tables);
        }
    }
    if !open.last().is_some_and(|o| o.out) {
        out.add(rest);
    }
    out.done()
}

/// Where "</script" stands, in whatever letters. The rest of a page isn't
/// copied for it, since there can be thousands of these.
fn closing(rest: &str, name: &str) -> Option<usize> {
    let is_it = |at: &usize| {
        let named = rest.as_bytes().get(at + 2..at + 2 + name.len());
        named.is_some_and(|it| it.eq_ignore_ascii_case(name.as_bytes()))
    };
    rest.match_indices("</").map(|(at, _)| at).find(is_it)
}

/// A ">" inside of a quoted value doesn't end the tag.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, byte) in text.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(at),
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(q), _) if q == byte => quote = None,
            _ => {}
        }
    }
    None
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(at) = tag[from..].find(name) {
        let start = from + at;
        let after = &tag[start + name.len()..];
        if tag[..start].ends_with(char::is_whitespace) {
            if let Some(value) = after.strip_prefix("=\"") {
                return value.split('"').next();
            }
            if let Some(value) = after.strip_prefix("='") {
                return value.split('\'').next();
            }
        }
        from = start + name.len();
    }
    None
}

fn start_of(name: &str, out: &mut Lines, tables: &mut Vec<Table>) {
    match name {
        "table" => {
            out.end();
            tables.push(Table::default());
        }
        "tr" => {
            if let Some(table) = tables.last_mut() {
                table.row.clear();
            }
            out.end();
        }
        "h1" | "h2" | "h3" | "h4" | "h5" => {
            out.end();
            out.add("== ");
        }
        "li" if tables.is_empty() => {
            out.end();
            out.add("- ");
        }
        "li" => out.add(", "),
        "p" | "div" | "dd" | "dt" | "section" | "blockquote" if tables.is_empty() => out.end(),
        "td" | "th" => {
            out.take();
        }
        "p" | "div" => out.add(" "),
        _ => {}
    }
}

fn end_of(name: &str, out: &mut Lines, tables: &mut Vec<Table>) {
    match name {
        "td" | "th" => {
            let cell = out.take();
            if let Some(table) = tables.last_mut() {
                table.row.push((cell, name == "th"));
            }
        }
        "tr" => {
            let Some(table) = tables.last_mut() else {
                return;
            };
            let row = std::mem::take(&mut table.row);
            if row.iter().all(|(cell, _)| cell.is_empty()) {
                return;
            }
            // One title over all of the columns is the name of the table.
            if row.len() > 1 && row.iter().all(|(cell, _)| *cell == row[0].0) {
                out.whole(&row[0].0.clone());
                return;
            }
            if row.len() > 1 && row.iter().all(|(_, head)| *head) {
                table.heads = row.into_iter().map(|(cell, _)| cell).collect();
                return;
            }
            let line = as_a_row(&row, &table.heads);
            out.whole(&line);
        }
        "table" => {
            out.end();
            tables.pop();
        }
        "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "div" | "dd" | "dt" | "caption"
            if tables.is_empty() || name == "caption" =>
        {
            out.end();
        }
        _ => {}
    }
}

/// "Name: Ada Low; Term: 1861 to 1863". A row alone says nothing, so each
/// cell comes with the head of its column.
fn as_a_row(row: &[(String, bool)], heads: &[String]) -> String {
    let named = !heads.is_empty() && row.len() <= heads.len() && row.len() > 1;
    if !named {
        let cells: Vec<&str> = row
            .iter()
            .map(|(cell, _)| cell.as_str())
            .filter(|cell| !cell.is_empty())
            .collect();
        // "Born | May 3, 1820" of the box beside a page.
        return match row.first() {
            Some((_, true)) if cells.len() == 2 => cells.join(": "),
            _ => cells.join(" | "),
        };
    }
    // A cell that goes over many rows is only in the first one.
    let gone = heads.len() - row.len();
    row.iter()
        .zip(&heads[gone..])
        .filter(|((cell, _), _)| !cell.is_empty())
        .map(|((cell, _), head)| match head.is_empty() || head == cell {
            true => cell.clone(),
            false => [head.as_str(), cell.as_str()].join(": "),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Default)]
struct Lines {
    all: Vec<String>,
    now: String,
    /// The rest is about where it was read.
    over: bool,
    /// On other pages the notes may be the point.
    to_the_end: bool,
}

impl Lines {
    fn add(&mut self, text: &str) {
        self.now.push_str(text);
    }

    fn take(&mut self) -> String {
        tidy(&std::mem::take(&mut self.now))
    }

    fn end(&mut self) {
        let line = self.take();
        self.whole(&line);
    }

    fn whole(&mut self, line: &str) {
        if let Some(head) = line.strip_prefix("== ") {
            self.over = !self.to_the_end && LAST_PARTS.contains(&head.to_lowercase().as_str());
        }
        if !self.over && !["", "-", "=="].contains(&line) {
            self.all.push(line.to_string());
        }
    }

    fn done(mut self) -> String {
        self.end();
        self.all.join("\n")
    }
}

/// Signs as they are read, one space at a time, and no brackets that hold
/// nothing any more: "Denver ( ; DEN-ver) is".
fn tidy(text: &str) -> String {
    let plain = signs(text);
    let mut out = String::with_capacity(plain.len());
    for word in plain.split_whitespace() {
        let sticks =
            word.starts_with([',', '.', ';', ')']) && !out.is_empty() && !word.starts_with("..");
        if !out.is_empty() && !sticks && !out.ends_with('(') {
            out.push(' ');
        }
        out.push_str(word);
    }
    without_holes(&out)
}

/// A bracket that lost what it had, or that only tells how a name sounds.
pub fn without_holes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('(') {
        let inside = &rest[at + 1..];
        let Some(end) = inside.find([')', '(']) else {
            break;
        };
        out.push_str(&rest[..at]);
        if inside[end..].starts_with('(') {
            out.push('(');
            rest = inside;
            continue;
        }
        let all = || inside[..end].split(';').map(str::trim);
        // "LOH" and "DEN-vur" beside a sound are the same said once more.
        let sounds = all().any(|part| part.is_empty() || is_a_sound(part));
        let again = |part: &str| {
            sounds && part.starts_with(char::is_uppercase) && part == part.to_uppercase()
        };
        let kept: Vec<&str> = all()
            .filter(|part| part.chars().any(char::is_alphanumeric))
            .filter(|part| !is_a_sound(part) && !again(part))
            .collect();
        rest = &inside[end + 1..];
        match kept.is_empty() {
            true => {
                let cut = out.trim_end().len();
                out.truncate(cut);
                if rest.starts_with(char::is_alphanumeric) {
                    out.push(' ');
                }
            }
            false => {
                out.push('(');
                out.push_str(&kept.join("; "));
                out.push(')');
            }
        }
    }
    out.push_str(rest);
    out.trim().trim_matches(',').trim().to_string()
}

/// "DEN-vər", "/ˈdɛnvər/": how something is said, which nobody asked for.
fn is_a_sound(part: &str) -> bool {
    let sounds = |c: char| ('\u{250}'..='\u{2ff}').contains(&c) || "\u{259}θ".contains(c);
    part.split_whitespace().count() <= 4 && part.chars().any(sounds)
        || part.to_lowercase().contains("pronunciation")
        || part.to_lowercase().contains("pronounced")
}

fn signs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';');
        let found = end.and_then(|(end, _)| Some((end, sign(&rest[1..end])?)));
        match found {
            Some((end, c)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    // Signs that nobody sees split words in two.
    out.retain(|c| {
        !matches!(
            c,
            '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{ad}'
        )
    });
    out
}

fn sign(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| !c.is_control() || *c == '\n');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page can be made so that reading it takes minutes, by mistake or not.
    #[test]
    fn no_page_takes_long_to_read() {
        for piece in [
            "<b></i>",
            "<script></script>",
            "<table><tr><td>a",
            "<div><p>a</span>",
            "<a href='",
            "<!-- ",
            "</",
            "<textarea>",
            "<ul><li>a</ol>",
        ] {
            let page = piece.repeat(1_000_000 / piece.len());
            let since = std::time::Instant::now();
            let _ = (words_of_any(&page), words_of(&page), title_of(&page));
            let took = since.elapsed();
            assert!(took.as_secs() < 30, "{piece}: {took:?}");
        }
    }

    #[test]
    fn a_page_is_read_as_a_person_reads_it() {
        let html = r##"<!DOCTYPE html><html><head><title>Low Harbor</title><style>.a{}</style></head><body>
<section data-mw-section-id="0"><div class="hatnote">For the film, see <a href="x">Low Harbor (film)</a>.</div>
<table class="infobox vcard"><tbody><tr><th colspan="2">Low Harbor</th></tr><tr><th scope="row">Mayor</th><td>Ada Low</td></tr>
<tr><th>Founded</th><td>May 3, 1820<span style="display:none"> (1820-05-03)</span></td></tr></tbody></table>
<p id="a"><b>Low Harbor</b> (<span class="IPA">/ləʊ/</span>; <i>LOH</i> <span class="respell">HAR-bər</span>) is a town&nbsp;by the sea.<sup class="mw-ref reference">[1]</sup> It has &gt; 900 people &amp; a lighthouse.</p></section>
<section><h2 id="Mayors">Mayors</h2><table class="wikitable" title="a > b"><caption>All mayors</caption><tbody>
<tr><th>No.</th><th>Name</th><th>Term</th></tr>
<tr><td>1</td><td><a href="./Bo_Finch">Bo Finch</a></td><td>1821<br/>1824</td></tr>
<tr><td>2</td><td>Ada Low</td><td>1824–1830</td></tr></tbody></table>
<ul><li>The <b>old</b> pier</li><li>The mill<ul><li>its wheel</li></ul></li></ul></section>
<section><h2>References</h2><ol><li>A book</li></ol></section><div class="navbox"><table><tr><td>Towns</td></tr></table></div></body></html>"##;
        let words = words_of(html);
        let lines: Vec<&str> = words.lines().collect();
        assert_eq!(
            lines[1..],
            [
                "Low Harbor",
                "Mayor: Ada Low",
                "Founded: May 3, 1820",
                "Low Harbor is a town by the sea. It has > 900 people & a lighthouse.",
                "== Mayors",
                "All mayors",
                "No.: 1; Name: Bo Finch; Term: 1821, 1824",
                "No.: 2; Name: Ada Low; Term: 1824–1830",
                "- The old pier",
                "- The mill",
                "- its wheel",
            ],
            "{words}"
        );
    }

    #[test]
    fn brackets_with_nothing_in_them_go() {
        for (said, read) in [
            ("Denver ( DEN-vər) is a city", "Denver is a city"),
            ("Oslo ( ) lies there", "Oslo lies there"),
            ("Ada (; born 1820) wrote", "Ada (born 1820) wrote"),
            (
                "The band (from Oslo (Norway)) plays",
                "The band (from Oslo (Norway)) plays",
            ),
            ("An open ( bracket", "An open ( bracket"),
        ] {
            assert_eq!(without_holes(said), read);
        }
    }

    #[test]
    fn any_page_is_read_without_what_is_around_it() {
        let html = "<!DOCTYPE html><html><head><title>Opening  hours &amp; more</title>\
            <script>if (a<b && c>'d') { document.write('<p>no</p>') }</script></head><body>\
            <nav><a>Home</a></nav><main><h1>Library</h1><p>Open 9 to 5.</p>\
            <h2>Notes</h2><p>Closed on Sundays.</p></main><footer>Cookies</footer></body></html>";
        assert_eq!(title_of(html).as_deref(), Some("Opening hours & more"));
        assert_eq!(
            words_of_any(html),
            "== Library\nOpen 9 to 5.\n== Notes\nClosed on Sundays."
        );
    }

    #[test]
    fn a_broken_page_is_no_trouble() {
        for html in [
            "<p>One <b>two",
            "<p",
            "<td>x</td></table></p>",
            "&#x110000; &bogus; &",
            "<!-- a",
            "<a title='>'>b</a>",
        ] {
            let _ = words_of(html);
        }
        assert_eq!(words_of("<a title='>'>b</a>"), "b");
    }
}
