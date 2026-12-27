//! The window that asks where to save something. The desktop has one for all
//! programs, and asked directly, its button says "Save" and not "OK".

use std::collections::HashMap;
use std::path::PathBuf;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";

/// Where they want it, or `None` when they closed the window. An error means
/// that this desktop has no such window.
pub fn to_save(title: &str, button: &str, name: &str) -> zbus::Result<Option<PathBuf>> {
    let bus = Connection::session()?;
    let us = bus.unique_name().map(|name| name.to_string());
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
    if code != 0 {
        return Ok(None);
    }
    let uris = results.get("uris").cloned();
    let uris: Vec<String> = uris
        .and_then(|uris| uris.try_into().ok())
        .unwrap_or_default();
    Ok(uris.first().and_then(|uri| path_of(uri)))
}

/// "file:///home/ana/My%20picture.jpg"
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

#[cfg(test)]
mod tests {
    use super::*;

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
