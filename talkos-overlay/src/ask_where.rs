// ============================================================================
// File: talkos-overlay/src/ask_where.rs
// Module: Ask Where (window for saving)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Opens the window that asks where to save something.
//
//   - Why the portal: the desktop has one such window for all programs. Asked
//     directly, its button says "Save" and not "OK".
//   - How: over the session bus. The question is a call, and the answer comes
//     later as a signal.
//   - Limit: it waits until the person is done, so it must not be called on
//     the window's own thread.
// ============================================================================

use std::collections::HashMap;
use std::path::PathBuf;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// The name of the desktop's portal on the session bus.
const PORTAL: &str = "org.freedesktop.portal.Desktop";

/// Asks where to save a file, and returns the place, or `None` when they
/// closed the window.
///
/// `title` stands on top of the window, `button` on its button, and `name` is
/// the file name that is there to begin with. An error means that this desktop
/// has no such window.
pub fn to_save(title: &str, button: &str, name: &str) -> zbus::Result<Option<PathBuf>> {
    let bus = Connection::session()?;
    let us = bus.unique_name().map(|name| name.to_string());
    // The place of the answer is made of our own name on the bus, written the
    // way the portal does it: ":1.23" becomes "1_23".
    let us = us.unwrap_or_default().replace(['.', ':'], "_");
    let token = format!("talkos{}", std::process::id());
    // The answer comes as a signal to this place, and it has to be waited for
    // before the question is asked.
    let place = format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        us.trim_start_matches('_')
    );
    let answer = Proxy::new(&bus, PORTAL, place, "org.freedesktop.portal.Request")?;
    let mut answers = answer.receive_signal("Response")?;
    let portal = Proxy::new(
        &bus,
        PORTAL,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )?;
    let options: HashMap<&str, Value> = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("accept_label", Value::from(button)),
        ("current_name", Value::from(name)),
    ]);
    let _: OwnedObjectPath = portal.call("SaveFile", &("", title, options))?;
    let Some(said) = answers.next() else {
        return Ok(None);
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = said.body().deserialize()?;
    // 0 is yes. Everything else means that the window was closed in some way.
    if code != 0 {
        return Ok(None);
    }
    let uris = results.get("uris").cloned();
    let uris: Vec<String> = uris
        .and_then(|uris| uris.try_into().ok())
        .unwrap_or_default();
    Ok(uris.first().and_then(|uri| path_of(uri)))
}

/// Turns an address like "file:///home/ana/My%20picture.jpg" into a path.
///
/// `%20` and the like become the byte they stand for. A percent sign without a
/// number behind it stays. None if it is no file on this computer.
fn path_of(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let coded = uri.strip_prefix("file://")?.as_bytes();
    let mut path = Vec::with_capacity(coded.len());
    let mut at = 0;
    while at < coded.len() {
        let code = coded.get(at + 1..at + 3).filter(|_| coded[at] == b'%');
        let code = code.and_then(|two| std::str::from_utf8(two).ok());
        match code.and_then(|two| u8::from_str_radix(two, 16).ok()) {
            Some(byte) => {
                path.push(byte);
                at += 3;
            }
            None => {
                path.push(coded[at]);
                at += 1;
            }
        }
    }
    (path.first() == Some(&b'/')).then(|| PathBuf::from(std::ffi::OsString::from_vec(path)))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Spaces, accents and percent signs come out right, and other addresses
    /// give None.
    #[test]
    fn a_place_with_any_letters_comes_back_whole() {
        for (uri, path) in [
            (
                "file:///home/ana/My%20picture.jpg",
                Some("/home/ana/My picture.jpg"),
            ),
            (
                "file:///tmp/%C3%A9t%C3%A9%2525.png",
                Some("/tmp/été%25.png"),
            ),
            ("file:///tmp/100%", Some("/tmp/100%")),
            ("sftp://there/a", None),
            ("file://", None),
        ] {
            assert_eq!(path_of(uri), path.map(PathBuf::from), "{uri}");
        }
    }
}

// END OF FILE
