//! A setting in words: what it does, as whoever made it says it, and its
//! value without the marks of the program.

use std::fs;
use std::path::Path;

/// Where the desktop keeps what its settings do.
pub const TOLD_IN: &str = "/usr/share/glib-2.0/schemas";

/// "org/gnome/desktop/session/idle-delay": "Time before session is considered
/// idle".
pub fn what_it_does(name: &str, told_in: &Path) -> Option<String> {
    let (group, key) = name.rsplit_once('/')?;
    let place = ["path=\"/", group, "/\""].concat();
    let key = ["<key name=\"", key, "\""].concat();
    let files = fs::read_dir(told_in).ok()?.flatten();
    files
        .map(|file| file.path())
        .filter(|path| path.to_string_lossy().ends_with(".gschema.xml"))
        .find_map(|path| {
            let text = fs::read_to_string(path).ok()?;
            let schema = &text[text.find(&place)?..];
            let schema = &schema[..schema.find("</schema>").unwrap_or(schema.len())];
            let one = &schema[schema.find(&key)?..];
            let one = &one[..one.find("</key>").unwrap_or(one.len())];
            let (_, told) = one.split_once("<summary")?;
            let (_, told) = told.split_once('>')?;
            let (told, _) = told.split_once("</summary>")?;
            let told = told.split_whitespace().collect::<Vec<_>>().join(" ");
            let plain = told
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            (!plain.is_empty()).then_some(plain)
        })
}

/// `uint32 900` is 900, and `'dark'` is dark.
pub fn plain(value: &str) -> &str {
    let value = value.trim();
    let bare = match value.split_once(' ') {
        Some((kind, rest)) if ["uint32", "int64", "uint64", "byte"].contains(&kind) => rest,
        _ => value,
    };
    let inside = bare.strip_prefix('\'').and_then(|v| v.strip_suffix('\''));
    match inside {
        Some(text) if !text.contains('\'') => text,
        _ => bare,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_said_the_way_its_maker_does() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join("a.gschema.xml"),
            "<schemalist><schema id=\"org.x\" path=\"/org/x/\">\n\
             <key name=\"other\" type=\"b\"><summary>No</summary></key>\n\
             <key name=\"idle\" type=\"u\">\n<default>300</default>\n\
             <summary>Time before\n the screen &amp; more rest</summary></key></schema>\n\
             <schema id=\"org.y\" path=\"/org/y/\"><key name=\"only-here\" type=\"b\">\
             <summary>Yes</summary></key></schema></schemalist>",
        )
        .unwrap();
        let does = |name: &str| what_it_does(name, folder.path());
        let idle = does("org/x/idle");
        assert_eq!(idle.as_deref(), Some("Time before the screen & more rest"));
        assert_eq!(does("org/x/only-here"), None);
        assert_eq!(does("org/y/only-here").as_deref(), Some("Yes"));
    }

    #[test]
    fn values_without_marks() {
        for (value, says) in [
            ("uint32 900", "900"),
            ("'dark'", "dark"),
            ("true", "true"),
            ("['a', 'b']", "['a', 'b']"),
        ] {
            assert_eq!(plain(value), says);
        }
    }
}
