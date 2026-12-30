//! Names in a command that everybody knows are filled in before it is judged.
//!
//! `rm "$HOME/Documents/old.txt"` names one file as plainly as `rm
//! ~/Documents/old.txt` does. Left as it is, nobody could say which file goes,
//! so there would be no copy of it and no way back.

use std::path::Path;

/// The command with the home folder and the name of the person in place of
/// `$HOME`, `${HOME}`, `$USER` and `$LOGNAME`, where Bash would put them. What
/// Bash would leave alone stays: between single quotes, behind a backslash,
/// and in a text that is handed over with `<<`.
pub fn filled_in(command: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let user = home.rsplit('/').next().unwrap_or_default().to_string();
    let plain = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))
    };
    let sets_it = ["HOME=", "USER=", "LOGNAME="]
        .iter()
        .any(|name| command.contains(name));
    if !plain(&home) || !command.contains('$') || command.contains("<<") || sets_it {
        return command.to_string();
    }
    let known: [(&str, &str); 3] = [("HOME", &home), ("USER", &user), ("LOGNAME", &user)];
    let mut out = String::with_capacity(command.len() + 16);
    let mut rest = command;
    let (mut single, mut double) = (false, false);
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        match c {
            '\\' if !single => {
                out.push(c);
                let next = after.chars().next();
                out.extend(next);
                rest = &after[next.map_or(0, char::len_utf8)..];
                continue;
            }
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '$' if !single => {
                let name = known.iter().find_map(|(name, value)| {
                    let left = match after.strip_prefix('{') {
                        Some(inside) => inside.strip_prefix(name)?.strip_prefix('}')?,
                        None => after.strip_prefix(name).filter(|left| {
                            !left.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                        })?,
                    };
                    Some((*value, left))
                });
                if let Some((value, left)) = name {
                    out.push_str(value);
                    rest = left;
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
        rest = after;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_everybody_knows_is_filled_in() {
        let filled = |command: &str| filled_in(command, Path::new("/home/ines"));
        for (command, is) in [
            ("rm \"$HOME/a b.txt\"", "rm \"/home/ines/a b.txt\""),
            ("rm -- ${HOME}/a.txt", "rm -- /home/ines/a.txt"),
            ("ls $HOME", "ls /home/ines"),
            ("id $USER", "id ines"),
            // Bash leaves these alone, or knows better.
            ("echo '$HOME'", "echo '$HOME'"),
            ("echo \\$HOME", "echo \\$HOME"),
            ("echo $HOMES", "echo $HOMES"),
            ("rm \"$f\"", "rm \"$f\""),
            ("HOME=/tmp; rm $HOME/a", "HOME=/tmp; rm $HOME/a"),
            ("cat <<E > a\n$HOME\nE", "cat <<E > a\n$HOME\nE"),
            ("echo \"it's $HOME\"", "echo \"it's /home/ines\""),
        ] {
            assert_eq!(filled(command), is);
        }
        let odd = filled_in("rm $HOME/a", Path::new("/home/a b"));
        assert_eq!(odd, "rm $HOME/a", "Bash would part it there");
    }
}
