//! What a package manager is told to do. The verb alone doesn't say it:
//! `apt install vlc-` takes a program away, and so does `dpkg -rG vlc`.

/// Options of apt with a value behind them.
const VALUED: &[&str] = &[
    "-o",
    "--option",
    "-c",
    "--config-file",
    "-t",
    "--target-release",
];

/// `apt-get -s autoremove`: it only says what it would do. Any other option
/// could take that back, or run something all the same.
pub fn only_tries(words: &[&str]) -> bool {
    const TRIES: &[&str] = &[
        "-s",
        "--simulate",
        "--dry-run",
        "--just-print",
        "--recon",
        "--no-act",
    ];
    const BESIDE: &[&str] = &[
        "--yes",
        "--purge",
        "--autoremove",
        "--no-install-recommends",
        "--with-new-pkgs",
        "--verbose-versions",
        "--show-upgraded",
        "--ignore-hold",
        "--quiet",
    ];
    // These hold to it. An update doesn't.
    const VERBS: &[&str] = &[
        "install",
        "reinstall",
        "remove",
        "purge",
        "autoremove",
        "autopurge",
        "upgrade",
        "dist-upgrade",
        "full-upgrade",
    ];
    let short = |w: &str| {
        let letters = w.strip_prefix('-').filter(|w| !w.is_empty());
        letters.is_some_and(|letters| letters.chars().all(|c| "sqyVu".contains(c)))
    };
    let tries = |w: &&&str| TRIES.contains(w) || short(w) && w.contains('s');
    let known = |w: &&str| TRIES.contains(w) || BESIDE.contains(w) || short(w);
    let mut names = words.iter().filter(|w| !w.starts_with('-'));
    words.iter().any(|w| tries(&w))
        && words.iter().filter(|w| w.starts_with('-')).all(known)
        && names.next().is_some_and(|verb| VERBS.contains(verb))
}

/// Whether something that is installed can go by this.
pub fn removes(tool: &str, words: &[&str]) -> bool {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // With "=": the same option written in one word.
    let option = |any: &[&str]| {
        words.iter().any(|w| {
            let name = w.split_once('=').map_or(*w, |(name, _)| name);
            any.contains(&name)
        })
    };
    match tool {
        "apt" | "apt-get" if only_tries(words) => false,
        "apt" | "apt-get" | "aptitude" => {
            let names = names(words);
            let verb = names.first().copied().unwrap_or_default();
            let marked = names
                .iter()
                .skip(1)
                .any(|name| name.ends_with('-') || tool == "aptitude" && name.ends_with('_'));
            let unsettled = ["satisfy", "dselect-upgrade", "dist-upgrade", "full-upgrade"];
            has(&["remove", "purge", "autoremove", "auto-remove", "autopurge"])
                || option(&[
                    "--purge",
                    "--autoremove",
                    "--auto-remove",
                    "--allow-remove-essential",
                    "--force-yes",
                    "--remove",
                ])
                // Those take away whatever is in the way.
                || unsettled.contains(&verb)
                || words.iter().any(|w| w.to_lowercase().contains("remove-essential"))
                || marked
        }
        "dpkg" => {
            option(&["--remove", "--purge", "--clear-selections"])
                || words.iter().any(|w| {
                    let short = w.strip_prefix('-').filter(|w| !w.starts_with('-'));
                    // What follows -D is a number, and after -i and the like
                    // another action isn't taken any more.
                    short.is_some_and(|letters| letters.contains(['r', 'P']))
                })
        }
        "snap" => has(&["remove"]),
        "flatpak" => has(&["uninstall", "remove"]),
        "pip" | "pip3" | "pipx" | "gem" | "cargo" | "uv" => has(&["uninstall", "uninstall-all"]),
        "npm" | "pnpm" | "yarn" => {
            let verb = words.iter().find(|w| !w.starts_with('-'));
            let gone = ["uninstall", "remove", "rm", "un", "r", "unlink", "prune"];
            verb.is_some_and(|verb| gone.contains(verb))
        }
        _ => false,
    }
}

/// The words that are no options and no values of options.
fn names<'a>(words: &[&'a str]) -> Vec<&'a str> {
    let mut all = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if VALUED.contains(word) {
            words.next();
        } else if !word.starts_with('-') {
            all.push(*word);
        }
    }
    all
}

/// The plain name of a program from the usual place, and nothing else: no
/// file, no version, no other place, no pattern, and nothing that takes it
/// away. "g++" is a name.
pub fn is_a_name(word: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    word.starts_with(|c: char| c.is_ascii_alphanumeric())
        && word.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '+')
        && word.chars().all(plain)
        && !word.ends_with(".deb")
        && !word.ends_with(".snap")
}

/// What a command would install. Empty when it installs nothing.
pub fn installs(command: &str) -> Vec<String> {
    const TOOLS: &[&str] = &[
        "apt", "apt-get", "aptitude", "snap", "flatpak", "pip", "pip3", "pipx", "npm", "cargo",
        "gem",
    ];
    let Ok(script) = super::lexer::parse(command) else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for one in &script.commands {
        for words in super::unwrap::all_inside(&one.words).unwrap_or_default() {
            let Some((tool, rest)) = words.split_first() else {
                continue;
            };
            if !TOOLS.contains(&super::unwrap::name_of(tool)) {
                continue;
            }
            let rest: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
            if only_tries(&rest) {
                continue;
            }
            let names = names(&rest);
            if let Some(at) = names
                .iter()
                .position(|w| ["install", "i", "add"].contains(w))
            {
                all.extend(names[at + 1..].iter().map(|name| name.to_string()));
            }
        }
    }
    all
}

/// Whether somebody who says this wants something new on the computer: they say
/// so, or they name it.
pub fn asked_for(names: &[String], said: &str) -> bool {
    const WAYS: &[&str] = &[
        "install",
        "installs",
        "installed",
        "installing",
        "reinstall",
        "download",
        "get",
        "add",
        "setup",
        "set",
        "update",
        "upgrade",
        "need",
        "missing",
    ];
    let said = said.to_lowercase();
    let plain = |c: char| !c.is_alphanumeric() && !"+-".contains(c);
    let words: Vec<&str> = said.split(plain).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| WAYS.contains(w))
        || names
            .iter()
            .any(|name| words.contains(&name.to_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use crate::core::exec::always::covered_for_good;
    use crate::core::exec::safety::{assess, Risk};

    /// Written before the rules. "gone": something may go, so it is said and
    /// asked with care. "asks": never covered by "installing programs".
    /// "covered": plainly that.
    #[test]
    fn a_yes_to_installing_never_takes_something_away() {
        let mut wrong = Vec::new();
        for line in include_str!("../../../tests/package_commands.tsv").lines() {
            let (is, command) = line.split_once('\t').unwrap();
            let careful = assess(command).risk == Risk::Destructive;
            let covered = covered_for_good(command);
            let now = match (careful, covered) {
                (true, false) => "gone",
                (false, false) => "asks",
                (false, true) => "covered",
                (true, true) => "careful, and covered",
            };
            // More care than needed is no mistake.
            if now != is && !(is == "asks" && now == "gone") {
                wrong.push(format!("{command}: {now}, not {is}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
