// ============================================================================
// File: talkos-core/src/core/day_by_day/words.rs
// Module: Day by Day: Words
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says a setting in words: what it does, as whoever made it says it, its
// value when nobody set it, and its value without the marks of the program.
//
//   - Source: the schema files of the desktop. These are XML files in which
//     every program describes its settings.
//   - Why no XML library: only two small pieces of each file are needed, and
//     the files have one fixed form. So the text is searched directly.
//   - Limit: the descriptions are in English, as they are in those files.
// ============================================================================

use std::fs;
use std::path::Path;

/// The folder in which the desktop keeps what its settings do.
pub const TOLD_IN: &str = "/usr/share/glib-2.0/schemas";

/// Returns the one line that describes a setting, or None if there is none.
///
/// `name` is the full name. For "org/gnome/desktop/session/idle-delay" the
/// answer is "Time before session is considered idle". `told_in` is the
/// folder with the schema files, usually TOLD_IN.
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
            // First the group is cut out of the file, then the one setting out
            // of the group. Otherwise a setting of the same name in another
            // group could answer.
            let schema = &text[text.find(&place)?..];
            let schema = &schema[..schema.find("</schema>").unwrap_or(schema.len())];
            let one = &schema[schema.find(&key)?..];
            let one = &one[..one.find("</key>").unwrap_or(one.len())];
            let (_, told) = one.split_once("<summary")?;
            let (_, told) = told.split_once('>')?;
            let (told, _) = told.split_once("</summary>")?;
            let told = told.split_whitespace().collect::<Vec<_>>().join(" ");
            // "&amp;" has to come last. Otherwise "&amp;lt;" would become "<".
            let plain = told
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            (!plain.is_empty()).then_some(plain)
        })
}

/// Returns what a setting is when nobody set it, or None if it isn't known.
///
/// Ubuntu has a word of its own for some, and that one counts. `name` and
/// `told_in` are the same as for `what_it_does`.
pub fn default_of(name: &str, told_in: &Path) -> Option<String> {
    let (group, key) = name.rsplit_once('/')?;
    let schema = group.replace('/', ".");
    let read = |ending: &str| -> Vec<String> {
        let files = fs::read_dir(told_in).into_iter().flatten().flatten();
        let mut paths: Vec<_> = files
            .map(|file| file.path())
            .filter(|path| path.to_string_lossy().ends_with(ending))
            .collect();
        // The files are read by name, and a later one counts more. That is how
        // the desktop does it too.
        paths.sort();
        paths
            .iter()
            .filter_map(|path| fs::read_to_string(path).ok())
            .collect()
    };
    let start = [key, "="].concat();
    let mut own = None;
    for text in read(".gschema.override") {
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if let Some(of) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                // A group can be meant for one kind of desktop only, with
                // ":ubuntu" behind its name.
                inside = of == schema || of.strip_suffix(":ubuntu") == Some(&schema);
            } else if let Some(value) = line.strip_prefix(&start).filter(|_| inside) {
                own = Some(value.trim().to_string());
            }
        }
    }
    let place = ["path=\"/", group, "/\""].concat();
    let key = ["<key name=\"", key, "\""].concat();
    own.or_else(|| {
        read(".gschema.xml").iter().find_map(|text| {
            let one = &text[text.find(&place)?..];
            let one = &one[..one.find("</schema>").unwrap_or(one.len())];
            let one = &one[one.find(&key)?..];
            let one = &one[..one.find("</key>").unwrap_or(one.len())];
            let (_, told) = one.split_once("<default")?;
            let (_, told) = told.split_once('>')?;
            let (told, _) = told.split_once("</default>")?;
            let told = told.trim().trim_start_matches("<![CDATA[");
            let told = told.trim_end_matches("]]>").trim();
            let plain = told.replace("&quot;", "\"").replace("&apos;", "'");
            Some(plain.replace("&lt;", "<").replace("&gt;", ">"))
        })
    })
}

/// Returns a value the way a person would write it: `uint32 900` is 900, and
/// `'dark'` is dark. A list stays as it is.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that the description is found, and only in the right group.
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

    /// Checks that the default comes from the schema, or from Ubuntu when it
    /// has its own.
    #[test]
    fn what_nobody_set_is_known_as_well() {
        let folder = tempfile::tempdir().unwrap();
        let write =
            |name: &str, text: &str| std::fs::write(folder.path().join(name), text).unwrap();
        write(
            "a.gschema.xml",
            "<schemalist><schema id=\"org.x\" path=\"/org/x/\">\
             <key name=\"idle\" type=\"u\"><default>300</default></key>\
             <key name=\"theme\" type=\"s\"><default l10n=\"x\">'Adwaita'</default></key>\
             </schema></schemalist>",
        );
        write(
            "10_ubuntu.gschema.override",
            "[org.x:ubuntu]\ntheme='Yaru'\n",
        );
        let is = |name: &str| default_of(name, folder.path());
        assert_eq!(is("org/x/idle").as_deref(), Some("300"));
        assert_eq!(is("org/x/theme").as_deref(), Some("'Yaru'"));
        assert_eq!(is("org/x/nothing"), None);
    }

    /// Checks that types and quotes go away, and that a list stays whole.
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

// END OF FILE
