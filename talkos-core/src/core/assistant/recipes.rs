//! Common jobs at the command line, known by heart.
//!
//! Each recipe turns a plain request into a command that is shown before it
//! runs. They work without a model, and because a person wrote them they are
//! right every time.

use crate::core::exec::plan::{quote, Plan, Undo};
use crate::core::lang;
use crate::t;

/// A way to say something, with `{}` where the user's own words go.
struct Recipe {
    said: &'static [&'static str],
    summary: &'static str,
    command: &'static str,
    takes: Takes,
}

/// What the user's words may be.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Nothing,
    /// A package name, checked letter by letter.
    Package,
    Port,
    /// A file or folder, quoted.
    File,
}

/// The first two install and remove, and for_package() counts on that.
const RECIPES: &[Recipe] = &[
    Recipe {
        said: &[
            "install {}",
            "get me {} installed",
            "i need {} installed",
            "download and install {}",
        ],
        summary: "recipes.install",
        command: "sudo apt-get install -y {}",
        takes: Takes::Package,
    },
    Recipe {
        said: &[
            "uninstall {}",
            "remove the {} app",
            "remove the {} package",
            "remove the program {}",
        ],
        summary: "recipes.uninstall",
        command: "sudo apt-get remove -y {}",
        takes: Takes::Package,
    },
    Recipe {
        said: &[
            "is {} installed",
            "do i have {} installed",
            "what version of {} do i have",
        ],
        summary: "recipes.look_up",
        command: "dpkg -s {}",
        takes: Takes::Package,
    },
    Recipe {
        said: &[
            "what is using port {}",
            "what's using port {}",
            "what is running on port {}",
            "what's running on port {}",
            "who is using port {}",
            "what's on port {}",
            "check if port {} is in use",
            "is port {} in use",
            "is something using port {}",
        ],
        summary: "recipes.see_what_is_using_port",
        command: "ss -ltnp 'sport = :{}'",
        takes: Takes::Port,
    },
    Recipe {
        said: &[
            "what ports are open",
            "show open ports",
            "what is listening",
            "what's listening",
        ],
        summary: "recipes.see_which_programs_accept_connections",
        command: "ss -ltnp",
        takes: Takes::Nothing,
    },
    Recipe {
        said: &["unzip {}", "extract {}", "unpack {}", "open the zip {}"],
        summary: "recipes.unpack_here",
        command: "",
        takes: Takes::File,
    },
    Recipe {
        said: &[
            "zip {}",
            "compress {}",
            "make a zip of {}",
            "make a zip file of {}",
            "zip up {}",
        ],
        summary: "recipes.pack_into_one_file_next_to_it",
        // Python is always there, zip may not be. Nothing is written over.
        command: "test ! -e {}.zip && python3 -I -m zipfile -c {}.zip {}",
        takes: Takes::File,
    },
    Recipe {
        said: &["make {} executable", "make {} runnable", "let me run {}"],
        summary: "recipes.mark_as_a_program",
        command: "chmod +x {}",
        takes: Takes::File,
    },
    Recipe {
        said: &[
            "how many lines are in {}",
            "count the lines in {}",
            "how long is the file {}",
        ],
        summary: "recipes.count_the_lines_in",
        command: "wc -l {}",
        takes: Takes::File,
    },
    Recipe {
        said: &[
            "show system errors",
            "show me system errors",
            "what errors are in the system log",
            "check the system log",
            "show me the system log",
        ],
        summary: "recipes.read_the_newest_errors_in_the_system_log",
        command: "journalctl -p err -b -n 20 --no-pager",
        takes: Takes::Nothing,
    },
    Recipe {
        said: &[
            "what services failed",
            "are any services broken",
            "show failed services",
            "what services are failing",
        ],
        summary: "recipes.list_services_that_failed",
        command: "systemctl --failed --no-pager",
        takes: Takes::Nothing,
    },
    Recipe {
        said: &[
            "how long has this computer been on",
            "how long has my computer been on",
            "how long has it been running",
        ],
        summary: "recipes.see_how_long_the_computer_has_been_on",
        command: "uptime -p",
        takes: Takes::Nothing,
    },
    Recipe {
        said: &[
            "what drives do i have",
            "show my drives",
            "what disks are connected",
            "show connected drives",
            "is my usb drive connected",
        ],
        summary: "recipes.list_the_drives",
        command: "lsblk -o NAME,SIZE,TYPE,LABEL,MOUNTPOINTS",
        takes: Takes::Nothing,
    },
    Recipe {
        said: &[
            "what folder am i in",
            "where am i",
            "what directory am i in",
        ],
        summary: "recipes.show_the_current_folder",
        command: "pwd",
        takes: Takes::Nothing,
    },
];

/// What installs or removes one package: what it's called for them, and the
/// command. None when that can't be the name of one.
pub fn for_package(name: &str, removes: bool) -> Option<(String, String)> {
    let recipe = RECIPES.get(usize::from(removes))?;
    let name = checked(Takes::Package, name)?;
    let summary = lang::fill(recipe.summary, &[("name", name.clone())]);
    Some((summary, recipe.command.replace("{}", &name)))
}

/// The plan for a request, if it is one of the known ones. `words` is in
/// lower case for matching; names are taken from `typed`.
pub fn recipe(words: &[String], typed: &[String]) -> Option<Plan> {
    for recipe in RECIPES {
        for pattern in recipe.said {
            let Some(name) = fits(pattern, words, typed) else {
                continue;
            };
            let Some(name) = checked(recipe.takes, &name) else {
                continue;
            };
            let command = if recipe.command.is_empty() {
                unpack(&name)?
            } else {
                recipe.command.replace("{}", &name)
            };
            return Some(Plan::new(
                lang::fill(recipe.summary, &[("name", name.clone())]),
                vec![command],
            ));
        }
    }
    None
}

/// How to take back what a recipe did, for the ones that make a file.
pub fn undo_for(command: &str) -> Option<Undo> {
    let packed = command
        .strip_prefix("test ! -e ")?
        .split_once(" && python3 -I -m zipfile -c ")?
        .0;
    Some(Undo {
        done: t!("recipes.made", packed = packed),
        commands: vec![format!("gio trash {packed}")],
    })
}

/// What a command packs into one file.
pub fn packs(command: &str) -> Option<&str> {
    let (packed, rest) = command
        .strip_prefix("test ! -e ")?
        .split_once(" && python3 -I -m zipfile -c ")?;
    Some(rest.strip_prefix(packed)?.trim())
}

/// The file whose many parts a command would put right here, between what is
/// there already.
pub fn spills(command: &str) -> Option<String> {
    let script = crate::core::exec::lexer::parse(command).ok()?;
    let [one] = &script.commands[..] else {
        return None;
    };
    let words: Vec<&str> = one.words.iter().map(|word| word.text.as_str()).collect();
    match words[..] {
        ["python3", "-I", "-m", "zipfile", "-e", file, "."] => Some(file.to_string()),
        ["tar", "--force-local", "-xf", file] => Some(file.to_string()),
        _ => None,
    }
}

/// Match a pattern word by word; the gap takes one to four words.
fn fits(pattern: &str, words: &[String], typed: &[String]) -> Option<String> {
    let pattern: Vec<&str> = pattern.split(' ').collect();
    let Some(gap) = pattern.iter().position(|w| *w == "{}") else {
        return (pattern.len() == words.len() && pattern.iter().zip(words).all(|(p, w)| p == w))
            .then(String::new);
    };
    let after = pattern.len() - gap - 1;
    let filled = words.len().checked_sub(gap + after)?;
    // "my" may start a file's name, so only small words are dropped.
    let matches = pattern[..gap].iter().zip(words).all(|(p, w)| p == w)
        && pattern[gap + 1..]
            .iter()
            .zip(&words[words.len() - after..])
            .all(|(p, w)| p == w);
    let mut name = typed.get(gap..gap + filled)?;
    while let [first, rest @ ..] = name {
        if !rest.is_empty() && ["the", "file", "folder"].contains(&first.to_lowercase().as_str()) {
            name = rest;
        } else {
            break;
        }
    }
    (matches && (1..=4).contains(&name.len())).then(|| name.join(" "))
}

fn checked(takes: Takes, name: &str) -> Option<String> {
    match takes {
        Takes::Nothing => Some(String::new()),
        Takes::Package => {
            let name = name.to_lowercase();
            let fine = name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            fine.then_some(name)
        }
        Takes::Port => name.parse::<u16>().ok().map(|port| port.to_string()),
        // Leading dashes would be read as options.
        Takes::File => match home_folder(name) {
            Some(folder) => Some(folder),
            None => (!name.starts_with('-')).then(|| quote(name)),
        },
    }
}

/// "my Documents" is a folder everyone has.
fn home_folder(name: &str) -> Option<String> {
    let low = name.to_lowercase();
    let low = low.strip_prefix("my ").unwrap_or(&low);
    let low = low.strip_suffix(" folder").unwrap_or(low);
    [
        "Documents",
        "Downloads",
        "Pictures",
        "Music",
        "Videos",
        "Desktop",
    ]
    .iter()
    .find(|folder| folder.eq_ignore_ascii_case(low))
    .map(|folder| format!("~/{folder}"))
}

fn unpack(name: &str) -> Option<String> {
    let lower = name.trim_matches('\'').to_lowercase();
    if lower.ends_with(".zip") {
        // Python is always there on Ubuntu; unzip is not.
        Some(format!("python3 -I -m zipfile -e {name} ."))
    } else if [".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar.zst"]
        .iter()
        .any(|e| lower.ends_with(e))
    {
        Some(format!("tar --force-local -xf {name}"))
    } else if lower.ends_with(".gz") {
        Some(format!("gunzip -k {name}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_gets_packed_is_known() {
        let packs_it = |command| packs(command).map(str::to_string);
        let command = "test ! -e 'my cat'.zip && python3 -I -m zipfile -c 'my cat'.zip 'my cat'";
        assert_eq!(packs_it(command), Some("'my cat'".into()));
        assert_eq!(packs_it("wc -l notes.txt"), None);
    }
    use crate::core::exec::safety;

    fn command(text: &str) -> Option<String> {
        let typed: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        let words: Vec<String> = typed.iter().map(|w| w.to_lowercase()).collect();
        recipe(&words, &typed).map(|plan| plan.commands[0].clone())
    }

    #[test]
    fn known_jobs_become_exact_commands() {
        for (said, expected) in [
            ("install VLC", "sudo apt-get install -y vlc"),
            ("what's using port 8080", "ss -ltnp 'sport = :8080'"),
            (
                "unzip the file My Photos.zip",
                "python3 -I -m zipfile -e 'My Photos.zip' .",
            ),
            (
                "extract the backup.tar.gz",
                "tar --force-local -xf backup.tar.gz",
            ),
            (
                "make a zip of my Documents",
                "test ! -e ~/Documents.zip && python3 -I -m zipfile -c ~/Documents.zip ~/Documents",
            ),
            ("make run.sh executable", "chmod +x run.sh"),
            (
                "show my drives",
                "lsblk -o NAME,SIZE,TYPE,LABEL,MOUNTPOINTS",
            ),
        ] {
            assert_eq!(command(said).as_deref(), Some(expected), "{said}");
        }
    }

    #[test]
    fn hostile_or_odd_names_are_not_passed_on() {
        assert_eq!(command("install vlc;reboot"), None);
        assert_eq!(command("install -y"), None);
        assert_eq!(command("what's using port http"), None);
        assert_eq!(command("unzip notes.txt"), None);
        assert_eq!(
            command("make $(reboot) executable").as_deref(),
            Some("chmod +x '$(reboot)'")
        );
    }

    #[test]
    fn looking_runs_at_once_and_changing_asks() {
        let asks = |said: &str| safety::assess(&command(said).unwrap()).needs_confirmation();
        for look in [
            "show my drives",
            "what ports are open",
            "what services failed",
            "show system errors",
            "is vlc installed",
            "where am i",
        ] {
            assert!(!asks(look), "{look}");
        }
        for change in ["install vlc", "make run.sh executable", "unzip a.zip"] {
            assert!(asks(change), "{change}");
        }
    }
}
