//! What only looks.
//!
//! For each program here it is known which of its options do nothing but look.
//! Anything else asks: an option that isn't on its list, one that is cut short
//! (`--outp`), and a word that Bash fills in where it could turn into an
//! option. So a new way to write a file with an old program asks as well,
//! without anybody having thought of it.

use super::lexer::Word;

/// None of their options writes a file, starts a program or changes anything.
const EVERY_WAY: &[&str] = &[
    ":",
    "arch",
    "basename",
    "cal",
    "cat",
    "cd",
    "cksum",
    "cmp",
    "column",
    "comm",
    "cut",
    "df",
    "diff",
    "dirname",
    "du",
    "echo",
    "egrep",
    "expr",
    "false",
    "fc-list",
    "fgrep",
    "findmnt",
    "fold",
    "free",
    "getconf",
    "getent",
    "grep",
    "groups",
    "head",
    "id",
    "join",
    "last",
    "locale",
    "ls",
    "lsb_release",
    "lsblk",
    "lscpu",
    "lsmod",
    "md5sum",
    "mountpoint",
    "netstat",
    "nl",
    "nproc",
    "paste",
    "pgrep",
    "printenv",
    "ps",
    "pwd",
    "readlink",
    "realpath",
    "rev",
    "seq",
    "sha1sum",
    "sha256sum",
    "sha512sum",
    "sleep",
    "stat",
    "strings",
    "tac",
    "tail",
    "tr",
    "true",
    "type",
    "uname",
    "uptime",
    "users",
    "vmstat",
    "w",
    "wc",
    "whereis",
    "which",
    "who",
    "whoami",
];

/// The options of one program that only look.
struct Looks {
    names: &'static [&'static str],
    /// Letters that stand alone, and letters that take a value.
    alone: &'static str,
    valued: &'static str,
    /// Whole words after `--`. With a `=` at the end it needs a value, with a
    /// `?` it may have one.
    long: &'static [&'static str],
    rest: Rest,
}

/// What may stand there besides options.
enum Rest {
    Anything,
    AtMost(usize),
    /// Only words like these, in this order as far as they go.
    Only(fn(&[&str]) -> bool),
}

const LOOKS: &[Looks] = &[
    Looks {
        names: &["date"],
        alone: "uR",
        valued: "dfr",
        long: &[
            "utc",
            "universal",
            "rfc-email",
            "iso-8601?",
            "rfc-3339=",
            "date=",
            "file=",
            "reference=",
            "debug",
        ],
        // Without a plus it sets the clock.
        rest: Rest::Only(|w| w.len() <= 1 && w.iter().all(|w| w.starts_with('+'))),
    },
    Looks {
        names: &["file"],
        alone: "bikLhNnrsvzZl0Ed",
        valued: "fFmeP",
        long: &[
            "brief",
            "mime",
            "mime-type",
            "mime-encoding",
            "dereference",
            "no-dereference",
            "keep-going",
            "uncompress",
            "raw",
            "print0",
            "extension",
            "separator=",
            "files-from=",
            "exclude=",
            "special-files",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["hostname"],
        alone: "fsdiIAy",
        valued: "",
        long: &[
            "fqdn",
            "long",
            "short",
            "domain",
            "ip-address",
            "all-ip-addresses",
            "all-fqdns",
        ],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["lastlog"],
        alone: "",
        valued: "utb",
        long: &["user=", "time=", "before="],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["lspci"],
        alone: "vknxtDbmP",
        valued: "sd",
        long: &[],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["lsusb"],
        alone: "vt",
        valued: "sdD",
        long: &["verbose", "tree"],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["lsof"],
        alone: "abClnNoOPRtUVwX",
        valued: "ucdpigF",
        long: &[],
        rest: Rest::Anything,
    },
    Looks {
        names: &["sensors"],
        alone: "fAuj",
        valued: "",
        long: &["fahrenheit", "no-adapter"],
        rest: Rest::Anything,
    },
    Looks {
        names: &["systemd-analyze"],
        alone: "",
        valued: "",
        long: &["user", "system", "no-pager", "global"],
        rest: Rest::Only(|w| {
            w.first().is_none_or(|w| {
                [
                    "time",
                    "blame",
                    "critical-chain",
                    "calendar",
                    "timespan",
                    "timestamp",
                ]
                .contains(w)
            })
        }),
    },
    Looks {
        names: &["journalctl"],
        alone: "xefarqmkbn0123456789",
        valued: "uopStUgTc",
        long: &[
            "follow",
            "no-pager",
            "lines?",
            "unit=",
            "user-unit=",
            "since=",
            "until=",
            "priority=",
            "output=",
            "grep=",
            "reverse",
            "boot?",
            "list-boots",
            "disk-usage",
            "dmesg",
            "system",
            "user",
            "quiet",
            "catalog",
            "all",
            "full",
            "no-full",
            "utc",
            "pager-end",
            "identifier=",
            "no-hostname",
            "no-tail",
            "output-fields=",
            "fields",
            "field=",
            "case-sensitive?",
            "facility=",
            "merge",
            "header",
            "verify",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["rg"],
        alone: "inNlLcvwxosSuFUPHIhpqa.0",
        valued: "ABCegfmtTjMrEd",
        long: &[
            "ignore-case",
            "line-number",
            "no-line-number",
            "files",
            "files-with-matches",
            "files-without-match",
            "count",
            "count-matches",
            "invert-match",
            "word-regexp",
            "line-regexp",
            "only-matching",
            "hidden",
            "no-ignore",
            "no-ignore-vcs",
            "glob=",
            "iglob=",
            "type=",
            "type-not=",
            "max-count=",
            "max-depth=",
            "context=",
            "after-context=",
            "before-context=",
            "regexp=",
            "file=",
            "smart-case",
            "case-sensitive",
            "fixed-strings",
            "multiline",
            "multiline-dotall",
            "pcre2",
            "heading",
            "no-heading",
            "with-filename",
            "no-filename",
            "color=",
            "colors=",
            "json",
            "sort=",
            "sortr=",
            "trim",
            "stats",
            "vimgrep",
            "replace=",
            "max-columns=",
            "follow",
            "no-messages",
            "binary",
            "text",
            "pretty",
            "type-list",
            "null",
            "unrestricted",
            "passthru",
            "column",
            "no-column",
            "threads=",
            "encoding=",
            "quiet",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["sort"],
        alone: "bdfghiMnrRVcCmsuz",
        valued: "ktS",
        long: &[
            "ignore-leading-blanks",
            "dictionary-order",
            "ignore-case",
            "general-numeric-sort",
            "human-numeric-sort",
            "month-sort",
            "numeric-sort",
            "random-sort",
            "reverse",
            "version-sort",
            "check?",
            "merge",
            "stable",
            "unique",
            "zero-terminated",
            "key=",
            "field-separator=",
            "buffer-size=",
            "parallel=",
            "batch-size=",
            "debug",
            "sort=",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["uniq"],
        alone: "cdDuiz",
        valued: "fsw",
        long: &[
            "count",
            "repeated",
            "all-repeated?",
            "group?",
            "skip-fields=",
            "ignore-case",
            "skip-chars=",
            "unique",
            "zero-terminated",
            "check-chars=",
        ],
        rest: Rest::AtMost(1),
    },
    Looks {
        names: &["tree"],
        alone: "adfixlpsughDFqNQrtUvcSnCAJX",
        valued: "LPIHT",
        long: &[
            "noreport",
            "gitignore",
            "dirsfirst",
            "filesfirst",
            "prune",
            "du",
            "si",
            "inodes",
            "device",
            "matchdirs",
            "ignore-case",
            "metafirst",
            "filelimit=",
            "timefmt=",
            "sort=",
            "charset=",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["ss"],
        alone: "tulnpawxsemior460HOTibZzE",
        valued: "fA",
        long: &[
            "tcp",
            "udp",
            "listening",
            "numeric",
            "processes",
            "all",
            "unix",
            "summary",
            "extended",
            "memory",
            "info",
            "ipv4",
            "ipv6",
            "resolve",
            "no-header",
            "oneline",
            "options",
            "raw",
            "family=",
            "query=",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["dmesg"],
        alone: "THkuLxtedPSJrw",
        valued: "lf",
        long: &[
            "human",
            "ctime",
            "kernel",
            "userspace",
            "level=",
            "facility=",
            "decode",
            "nopager",
            "follow",
            "color?",
            "reltime",
            "notime",
            "time-format=",
            "raw",
            "show-delta",
            "since=",
            "until=",
            "json",
            "syslog",
            "force-prefix",
        ],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["sysctl"],
        alone: "aAnNeb",
        valued: "r",
        long: &[
            "all",
            "names",
            "values",
            "ignore",
            "binary",
            "pattern=",
            "deprecated",
        ],
        rest: Rest::Only(|w| w.iter().all(|w| !w.contains('=') && w.contains('.'))),
    },
    Looks {
        names: &["upower"],
        alone: "ed",
        valued: "i",
        long: &["enumerate", "dump", "show-info="],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["ping"],
        alone: "nqvD46",
        valued: "cwWis",
        long: &[],
        rest: Rest::AtMost(1),
    },
    Looks {
        names: &["hostnamectl", "timedatectl", "localectl", "resolvectl"],
        alone: "aj",
        valued: "p",
        long: &[
            "no-pager",
            "json=",
            "pretty",
            "static",
            "transient",
            "all",
            "property=",
            "value",
        ],
        rest: Rest::Only(|w| {
            w.len() <= 1
                && w.iter().all(|w| {
                    [
                        "status",
                        "show",
                        "statistics",
                        "timesync-status",
                        "show-timesync",
                    ]
                    .contains(w)
                        || w.starts_with("list-")
                })
        }),
    },
    Looks {
        names: &["loginctl"],
        alone: "al",
        valued: "pno",
        long: &[
            "no-pager",
            "no-legend",
            "all",
            "full",
            "value",
            "property=",
            "output=",
            "lines=",
        ],
        rest: Rest::Only(|w| {
            w.first().is_none_or(|w| {
                w.starts_with("list-") || w.starts_with("show-") || w.ends_with("-status")
            })
        }),
    },
    Looks {
        names: &["systemctl"],
        alone: "laq",
        valued: "ntpo",
        long: &[
            "user",
            "system",
            "no-pager",
            "full",
            "lines=",
            "all",
            "type=",
            "state=",
            "property=",
            "failed",
            "quiet",
            "plain",
            "no-legend",
            "output=",
            "value",
            "legend=",
            "reverse",
            "after",
            "before",
            "with-dependencies",
        ],
        rest: Rest::Only(|w| {
            w.first().is_none_or(|w| {
                [
                    "status",
                    "show",
                    "cat",
                    "is-active",
                    "is-enabled",
                    "is-failed",
                    "is-system-running",
                ]
                .contains(w)
                    || w.starts_with("list-")
            })
        }),
    },
    Looks {
        names: &["xrandr"],
        alone: "q",
        valued: "",
        long: &[
            "current",
            "query",
            "verbose",
            "listmonitors",
            "listactivemonitors",
            "listproviders",
        ],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["mount", "swapon"],
        alone: "ls",
        valued: "",
        long: &["show?", "summary", "noheadings", "bytes", "raw"],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["crontab"],
        alone: "l",
        valued: "",
        long: &[],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["apt-mark"],
        alone: "",
        valued: "",
        long: &[],
        rest: Rest::Only(|w| w.first().is_some_and(|w| w.starts_with("show"))),
    },
    Looks {
        names: &["ufw"],
        alone: "",
        valued: "",
        long: &[],
        rest: Rest::Only(|w| matches!(w, ["status"] | ["status", "verbose" | "numbered"])),
    },
    Looks {
        names: &["gnome-extensions", "ollama"],
        alone: "dv",
        valued: "",
        long: &[
            "enabled",
            "disabled",
            "user",
            "system",
            "details",
            "modelfile",
            "license",
            "parameters",
            "template",
            "verbose",
        ],
        rest: Rest::Only(|w| {
            w.first()
                .is_some_and(|w| ["list", "info", "show", "ps"].contains(w))
        }),
    },
    Looks {
        names: &["xdg-settings"],
        alone: "",
        valued: "",
        long: &["list"],
        rest: Rest::Only(|w| w.first().is_none_or(|w| ["get", "check"].contains(w))),
    },
    Looks {
        names: &["xdg-mime"],
        alone: "",
        valued: "",
        long: &[],
        rest: Rest::Only(|w| w.first() == Some(&"query")),
    },
    Looks {
        names: &["update-alternatives"],
        alone: "",
        valued: "",
        long: &["display=", "list=", "query=", "get-selections"],
        rest: Rest::AtMost(0),
    },
    Looks {
        names: &["gsettings"],
        alone: "",
        valued: "",
        long: &[],
        rest: Rest::Only(|w| {
            w.first().is_some_and(|w| {
                [
                    "get",
                    "list-schemas",
                    "list-keys",
                    "list-recursively",
                    "range",
                    "describe",
                    "list-relocatable-schemas",
                    "list-children",
                    "writable",
                ]
                .contains(w)
            })
        }),
    },
    Looks {
        names: &["dconf"],
        alone: "",
        valued: "",
        long: &[],
        rest: Rest::Only(|w| {
            w.first()
                .is_some_and(|w| ["read", "list", "dump", "watch"].contains(w))
        }),
    },
    Looks {
        names: &["apt"],
        alone: "an",
        valued: "",
        long: &[
            "installed",
            "upgradable",
            "upgradeable",
            "all-versions",
            "names-only",
            "full",
        ],
        rest: Rest::Only(|w| {
            w.first()
                .is_none_or(|w| ["list", "search", "show", "policy"].contains(w))
        }),
    },
    Looks {
        names: &["apt-cache"],
        alone: "anqi",
        valued: "",
        long: &[
            "all-versions",
            "names-only",
            "full",
            "installed",
            "important",
            "recurse",
        ],
        rest: Rest::Only(|w| {
            w.first().is_none_or(|w| {
                [
                    "search", "show", "showpkg", "showsrc", "policy", "depends", "rdepends",
                    "pkgnames", "madison", "stats",
                ]
                .contains(w)
            })
        }),
    },
    Looks {
        names: &["dpkg"],
        alone: "lLsSp",
        valued: "",
        long: &[
            "list",
            "listfiles",
            "status",
            "search",
            "print-avail",
            "get-selections",
            "print-architecture",
            "print-foreign-architectures",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["dpkg-query"],
        alone: "WlsLSp",
        valued: "f",
        long: &[
            "show",
            "list",
            "status",
            "listfiles",
            "search",
            "print-avail",
            "showformat=",
        ],
        rest: Rest::Anything,
    },
    Looks {
        names: &["snap"],
        alone: "",
        valued: "",
        long: &["all", "verbose", "color=", "unicode="],
        rest: Rest::Only(|w| {
            w.first().is_none_or(|w| {
                [
                    "list",
                    "find",
                    "search",
                    "info",
                    "changes",
                    "change",
                    "tasks",
                    "version",
                    "connections",
                    "services",
                    "warnings",
                ]
                .contains(w)
            })
        }),
    },
    Looks {
        names: &["flatpak"],
        alone: "ad",
        valued: "",
        long: &[
            "app",
            "runtime",
            "user",
            "system",
            "all",
            "columns=",
            "show-details",
        ],
        rest: Rest::Only(|w| {
            w.first()
                .is_none_or(|w| ["list", "info", "search", "remotes", "history"].contains(w))
        }),
    },
    Looks {
        names: &["docker", "podman"],
        alone: "aqslft",
        valued: "n",
        long: &[
            "all",
            "quiet",
            "size",
            "latest",
            "last=",
            "filter=",
            "format=",
            "no-trunc",
            "follow",
            "since=",
            "until=",
            "tail=",
            "timestamps",
            "type=",
            "digests",
        ],
        rest: Rest::Only(|w| {
            w.first()
                .is_some_and(|w| ["ps", "images", "logs", "inspect", "version", "info"].contains(w))
        }),
    },
];

/// Whether Bash could turn this word into something else than it looks like,
/// an option among them.
fn could_be_an_option(word: &Word) -> bool {
    if !word.expands {
        return false;
    }
    let known = ["$HOME", "${HOME}", "$USER", "${USER}"];
    let left = known
        .iter()
        .fold(word.text.clone(), |text, name| text.replace(name, "x"));
    left.contains(['$', '`']) || left.starts_with(['*', '?', '[', '{'])
}

/// Whether this command does nothing but look, in every part. `None` when the
/// program isn't known here at all.
pub fn only_looks(name: &str, args: &[Word]) -> Option<bool> {
    let texts: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    if EVERY_WAY.contains(&name) {
        return Some(true);
    }
    let sure = !args.iter().any(could_be_an_option);
    Some(match name {
        // Any word may be a variable here. With `-v` it is read as a name, and
        // Bash works out what is in its brackets.
        "[" | "test" => !texts.iter().any(|t| ["-v", "-R"].contains(t)),
        "printf" => !texts.first().is_some_and(|t| t.starts_with("-v")),
        // "{}" is the name it found, and nothing for Bash.
        "find" => {
            let odd = |w: &&Word| w.text != "{}" && could_be_an_option(w);
            !args.iter().any(|w| odd(&w)) && find(&texts)
        }
        "sed" => sure && sed(&texts),
        "awk" | "gawk" | "mawk" => sure && awk(args),
        "tar" => sure && tar(&texts),
        "git" => sure && git(&texts),
        "ip" => sure && ip(&texts),
        "nmcli" => sure && nmcli(&texts),
        "lshw" => sure && lshw(&texts),
        _ => {
            let looks = LOOKS.iter().find(|one| one.names.contains(&name))?;
            sure && looks.fits(&texts)
        }
    })
}

impl Looks {
    fn fits(&self, texts: &[&str]) -> bool {
        let Some(rest) = self.without_options(texts) else {
            return false;
        };
        match self.rest {
            Rest::Anything => true,
            Rest::AtMost(count) => rest.len() <= count,
            Rest::Only(fits) => fits(&rest),
        }
    }

    /// What is left without the options. `None` when one of them isn't known.
    fn without_options<'t>(&self, texts: &[&'t str]) -> Option<Vec<&'t str>> {
        let mut rest = Vec::new();
        let mut texts = texts.iter();
        while let Some(text) = texts.next() {
            if *text == "--" {
                rest.extend(texts);
                break;
            }
            if let Some(long) = text.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, _)) => (name, true),
                    None => (long, false),
                };
                let known = self
                    .long
                    .iter()
                    .find(|l| l.trim_end_matches(['=', '?']) == name)?;
                match known.chars().last() {
                    Some('=') if !value => {
                        texts.next()?;
                    }
                    Some('=' | '?') => {}
                    _ if value => return None,
                    _ => {}
                }
                continue;
            }
            if text.len() > 1 && text.starts_with('-') {
                for (at, letter) in text.char_indices().skip(1) {
                    if self.valued.contains(letter) {
                        if at + letter.len_utf8() == text.len() {
                            texts.next()?;
                        }
                        break;
                    }
                    if !self.alone.contains(letter) {
                        return None;
                    }
                }
                continue;
            }
            rest.push(*text);
        }
        Some(rest)
    }
}

/// The tests and the ways to print, without what deletes, writes or starts
/// something. `-exec` is judged by what it starts, by whoever asks here.
fn find(texts: &[&str]) -> bool {
    const ALONE: &[&str] = &[
        "-H",
        "-L",
        "-P",
        "-print",
        "-print0",
        "-ls",
        "-prune",
        "-quit",
        "-not",
        "-a",
        "-and",
        "-o",
        "-or",
        "-empty",
        "-depth",
        "-d",
        "-xdev",
        "-mount",
        "-follow",
        "-readable",
        "-writable",
        "-executable",
        "-nouser",
        "-nogroup",
        "-true",
        "-false",
        "-noleaf",
        "-daystart",
        "-warn",
        "-nowarn",
        "-ignore_readdir_race",
        "!",
        "(",
        ")",
        ",",
    ];
    const VALUED: &[&str] = &[
        "-name",
        "-iname",
        "-path",
        "-ipath",
        "-wholename",
        "-iwholename",
        "-lname",
        "-ilname",
        "-regex",
        "-iregex",
        "-regextype",
        "-type",
        "-xtype",
        "-size",
        "-mtime",
        "-atime",
        "-ctime",
        "-mmin",
        "-amin",
        "-cmin",
        "-newer",
        "-anewer",
        "-cnewer",
        "-perm",
        "-user",
        "-group",
        "-uid",
        "-gid",
        "-maxdepth",
        "-mindepth",
        "-printf",
        "-samefile",
        "-links",
        "-inum",
        "-fstype",
        "-used",
        "-D",
    ];
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        if ["-exec", "-execdir", "-ok", "-okdir"].contains(text) {
            // Judged on its own.
            let mut before = "";
            for inner in texts.by_ref() {
                if *inner == ";" || *inner == "+" && before == "{}" {
                    break;
                }
                before = inner;
            }
            continue;
        }
        if VALUED.contains(text) || text.starts_with("-newer") {
            texts.next();
            continue;
        }
        if text.starts_with('-') && !ALONE.contains(text) && !text.starts_with("-O") {
            return false;
        }
    }
    true
}

/// `lshw -class network -short`
fn lshw(texts: &[&str]) -> bool {
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        match *text {
            "-short" | "-businfo" | "-html" | "-xml" | "-json" | "-numeric" | "-quiet"
            | "-sanitize" | "-notime" => {}
            "-class" | "-C" | "-c" => {
                texts.next();
            }
            _ => return false,
        }
    }
    true
}

/// Every name can be cut short: `ip a a` adds an address. So only whole ones.
fn ip(texts: &[&str]) -> bool {
    const FLAGS: &[&str] = &[
        "-4",
        "-6",
        "-s",
        "-d",
        "-j",
        "-p",
        "-o",
        "-h",
        "-br",
        "-brief",
        "-c",
        "-color",
        "-color=auto",
        "-color=always",
        "-color=never",
        "-details",
        "-statistics",
        "-stats",
        "-json",
        "-pretty",
        "-oneline",
        "-human",
        "-human-readable",
        "-V",
    ];
    const ABOUT: &[&str] = &[
        "address",
        "addr",
        "a",
        "link",
        "l",
        "route",
        "r",
        "neighbor",
        "neighbour",
        "neigh",
        "n",
        "rule",
        "ru",
        "maddress",
        "maddr",
    ];
    let flags = texts.iter().take_while(|t| t.starts_with('-')).count();
    if !texts[..flags].iter().all(|t| FLAGS.contains(t)) {
        return false;
    }
    match &texts[flags..] {
        [] => true,
        [about] => ABOUT.contains(about),
        [about, verb, rest @ ..] => {
            let looks = ["show", "list", "ls", "lst"].contains(verb)
                || *verb == "get" && ["route", "r"].contains(about);
            ABOUT.contains(about) && looks && !rest.iter().any(|t| t.starts_with('-'))
        }
    }
}

/// Every name can be cut short here as well.
fn nmcli(texts: &[&str]) -> bool {
    let mut texts = texts;
    loop {
        texts = match texts {
            ["-t" | "--terse" | "-p" | "--pretty", rest @ ..] => rest,
            ["-f" | "--fields" | "-g" | "--get-values" | "-c" | "--colors" | "-m" | "--mode"
            | "-e" | "--escape", _, rest @ ..] => rest,
            [glued, rest @ ..] if glued.starts_with("--fields=") => rest,
            _ => break,
        };
    }
    match texts {
        [] => true,
        ["general" | "g"] | ["general" | "g", "status" | "permissions"] => true,
        ["networking" | "n"] | ["networking" | "n", "connectivity"] => true,
        ["networking" | "n", "connectivity", "check"] => true,
        ["radio" | "r"] | ["radio" | "r", "all" | "wifi" | "wwan"] => true,
        ["connection" | "con" | "conn" | "c"] | ["device" | "dev" | "d"] => true,
        ["connection" | "con" | "conn" | "c", "show", rest @ ..] => {
            rest.iter().all(|t| !t.starts_with('-') || *t == "--active")
        }
        ["device" | "dev" | "d", "status"] => true,
        ["device" | "dev" | "d", "show", rest @ ..] => {
            rest.len() <= 1 && rest.iter().all(|t| !t.starts_with('-'))
        }
        ["device" | "dev" | "d", "wifi"] => true,
        ["device" | "dev" | "d", "wifi", "list", rest @ ..] => {
            let known = ["ifname", "bssid", "--rescan"];
            rest.chunks(2)
                .all(|two| two.len() == 2 && known.contains(&two[0]))
        }
        _ => false,
    }
}

/// Only listing, from a file that is here.
fn tar(texts: &[&str]) -> bool {
    let (mut lists, mut here) = (false, true);
    let mut first = true;
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        if let Some(long) = text.strip_prefix("--") {
            let (name, value) = long.split_once('=').unwrap_or((long, ""));
            match name {
                "list" => lists = true,
                "file" => {
                    let file = match value {
                        "" => texts.next().copied().unwrap_or_default(),
                        value => value,
                    };
                    here &= !file.contains(':');
                }
                "verbose" | "gzip" | "bzip2" | "xz" | "zstd" | "wildcards" | "no-wildcards"
                | "full-time" | "numeric-owner" | "totals" | "utc" => {}
                "exclude" if !value.is_empty() => {}
                _ => return false,
            }
        } else if text.starts_with('-') && text.len() > 1 || first {
            let bundle = text.trim_start_matches('-');
            for (at, letter) in bundle.char_indices() {
                match letter {
                    't' => lists = true,
                    'v' | 'z' | 'j' | 'J' => {}
                    'f' | 'C' => {
                        let glued = &bundle[at + 1..];
                        let old = !text.starts_with('-');
                        let value = match glued {
                            _ if old => texts.next().copied().unwrap_or_default(),
                            "" => texts.next().copied().unwrap_or_default(),
                            glued => glued,
                        };
                        here &= letter != 'f' || !value.contains(':');
                        if !old {
                            break;
                        }
                    }
                    _ => return false,
                }
            }
        }
        first = false;
    }
    lists && here
}

/// Numbers, texts and patterns, and nothing that reaches out of the program.
fn awk(args: &[Word]) -> bool {
    let mut words = args.iter().peekable();
    while let Some(word) = words.peek() {
        let text = word.text.as_str();
        if !text.starts_with('-') || text == "-" {
            break;
        }
        words.next();
        match text {
            "--" => break,
            "-F" | "-v" => {
                words.next();
            }
            _ if text.starts_with("-F") || text.starts_with("-v") => {}
            _ => return false,
        }
    }
    let Some(program) = words.next() else {
        return true;
    };
    let text = &program.text;
    let reaches = ["system", "getline", ">", "|", "@", "\\\n", "\\\r"];
    !program.expands && !reaches.iter().any(|sign| text.contains(sign))
}

/// Options that only choose what is printed, and a script that only prints.
fn sed(texts: &[&str]) -> bool {
    let mut script = String::new();
    let mut given = false;
    let mut rest: Vec<&str> = Vec::new();
    let mut add = |part: &str| {
        script.push_str(part);
        script.push('\n');
    };
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        match *text {
            "--" => {
                rest.extend(texts);
                break;
            }
            "--quiet" | "--silent" | "--regexp-extended" | "--unbuffered" | "--null-data"
            | "--separate" | "--posix" | "--sandbox" => {}
            "--expression" => {
                given = true;
                add(texts.next().copied().unwrap_or_default());
            }
            long if long.starts_with("--") => match long.strip_prefix("--expression=") {
                Some(part) => {
                    given = true;
                    add(part);
                }
                None => return false,
            },
            short if short.len() > 1 && short.starts_with('-') => {
                for (at, letter) in short.char_indices().skip(1) {
                    match letter {
                        'n' | 'E' | 'r' | 'u' | 'z' | 's' => {}
                        'e' => {
                            given = true;
                            match &short[at + 1..] {
                                "" => add(texts.next().copied().unwrap_or_default()),
                                glued => add(glued),
                            }
                            break;
                        }
                        _ => return false,
                    }
                }
            }
            other => rest.push(other),
        }
    }
    if !given {
        match rest.first() {
            Some(first) => add(first),
            None => return true,
        }
    }
    prints_only(&script)
}

/// Reads a sed script the way sed does, as far as that goes. `false` for all
/// that writes (`w`), runs (`e`), or isn't understood.
fn prints_only(script: &str) -> bool {
    let chars: Vec<char> = script.chars().collect();
    let mut at = 0;
    // To the next such character that has no backslash before it.
    let until = |mut at: usize, end: char| -> Option<usize> {
        while let Some(c) = chars.get(at) {
            match c {
                '\\' => at += 2,
                c if *c == end => return Some(at + 1),
                _ => at += 1,
            }
        }
        None
    };
    while let Some(c) = chars.get(at) {
        match c {
            c if c.is_whitespace() || ";{}!,$~+".contains(*c) || c.is_ascii_digit() => at += 1,
            '#' => {
                while chars.get(at).is_some_and(|c| *c != '\n') {
                    at += 1;
                }
            }
            '/' | '\\' => {
                let (from, end) = match (c, chars.get(at + 1)) {
                    ('/', _) => (at + 1, '/'),
                    (_, Some(end)) => (at + 2, *end),
                    _ => return false,
                };
                let Some(after) = until(from, end) else {
                    return false;
                };
                at = after;
                while chars.get(at).is_some_and(|c| "IM".contains(*c)) {
                    at += 1;
                }
            }
            's' | 'y' => {
                let Some(end) = chars.get(at + 1).filter(|c| !"\\\n".contains(**c)) else {
                    return false;
                };
                let Some(after) = until(at + 2, *end).and_then(|half| until(half, *end)) else {
                    return false;
                };
                at = after;
                while let Some(flag) = chars.get(at) {
                    match flag {
                        'g' | 'p' | 'i' | 'I' | 'm' | 'M' if *c == 's' => at += 1,
                        d if d.is_ascii_digit() && *c == 's' => at += 1,
                        ' ' | ';' | '}' | '\n' | '#' => break,
                        _ => return false,
                    }
                }
            }
            '=' | 'd' | 'D' | 'g' | 'G' | 'h' | 'H' | 'x' | 'n' | 'N' | 'p' | 'P' | 'l' | 'q'
            | 'Q' | 'z' => at += 1,
            // The rest of the line is a text, a label or a file to read.
            'a' | 'i' | 'c' | 'r' | 'b' | 't' | 'T' | ':' => {
                while chars.get(at).is_some_and(|c| *c != '\n') {
                    // A label ends here, and commands follow.
                    if "bt:T".contains(*c) && chars[at] == ';' {
                        break;
                    }
                    at += 1;
                }
            }
            _ => return false,
        }
    }
    true
}

fn git(texts: &[&str]) -> bool {
    let Some((sub, rest)) = texts.split_first() else {
        return true;
    };
    // Only what chooses what is shown and how.
    let shows = |text: &&&str| {
        const WHOLE: &[&str] = &[
            "--",
            "--oneline",
            "--stat",
            "--shortstat",
            "--numstat",
            "--name-only",
            "--name-status",
            "--graph",
            "--decorate",
            "--all",
            "--cached",
            "--staged",
            "--color",
            "--no-color",
            "--patch",
            "--no-patch",
            "--short",
            "--long",
            "--branch",
            "--porcelain",
            "--ignored",
            "--untracked-files",
            "--reverse",
            "--first-parent",
            "--merges",
            "--no-merges",
            "--follow",
            "--pretty",
            "--abbrev",
            "--abbrev-commit",
            "--no-abbrev-commit",
            "--word-diff",
            "--check",
            "--summary",
            "--raw",
            "--full-index",
            "--minimal",
            "--ignore-all-space",
            "--ignore-space-change",
            "--ignore-blank-lines",
            "--find-renames",
            "--no-renames",
            "--exit-code",
            "--quiet",
            "--relative",
            "--no-ext-diff",
            "--no-textconv",
            "--tags",
            "--branches",
            "--remotes",
            "--left-right",
            "--cherry",
            "--cherry-pick",
            "--boundary",
            "--topo-order",
            "--date-order",
            "--verbose",
            "--show-toplevel",
            "--is-inside-work-tree",
            "--git-dir",
            "--abbrev-ref",
            "--verify",
            "--symbolic-full-name",
            "--others",
            "--exclude-standard",
            "--modified",
            "--deleted",
            "--always",
            "--dirty",
            "--no-index",
            "--root",
            "--cc",
        ];
        const VALUED: &[&str] = &[
            "--since=",
            "--until=",
            "--after=",
            "--before=",
            "--author=",
            "--committer=",
            "--grep=",
            "--max-count=",
            "--skip=",
            "--pretty=",
            "--format=",
            "--date=",
            "--abbrev=",
            "--decorate=",
            "--color=",
            "--stat=",
            "--unified=",
            "--diff-filter=",
            "--word-diff=",
            "--porcelain=",
            "--untracked-files=",
            "--ignored=",
            "--match=",
            "--find-renames=",
            "--diff-algorithm=",
            "--short=",
        ];
        !text.starts_with('-')
            || WHOLE.contains(text)
            || VALUED.iter().any(|v| text.starts_with(v))
            || !text.starts_with("--") && {
                let first = text[1..].chars().next().unwrap_or(' ');
                // `-S'text'`, `-L1,5:file`, `-n5`, `-20`
                "SGLUMCnu".contains(first)
                    || text[1..]
                        .chars()
                        .all(|c| "psbiwzvtrqacdme0123456789".contains(c))
            }
    };
    let flags = |allowed: &[&str]| {
        rest.iter().all(|t| {
            allowed.contains(t)
                || ["--sort=", "--format=", "--column=", "--color="]
                    .iter()
                    .any(|v| t.starts_with(v))
        })
    };
    match *sub {
        "--version" | "version" => rest.is_empty(),
        "status" | "log" | "diff" | "show" | "blame" | "shortlog" | "describe" | "rev-parse"
        | "ls-files" | "ls-tree" | "cat-file" => rest.iter().all(|t| shows(&t)),
        "reflog" => {
            let plain = rest
                .first()
                .is_none_or(|t| t.starts_with('-') || *t == "show");
            plain && rest.iter().all(|t| shows(&t))
        }
        "branch" => flags(&[
            "-a",
            "-r",
            "-v",
            "-vv",
            "-l",
            "--list",
            "--all",
            "--remotes",
            "--verbose",
            "--show-current",
            "--merged",
            "--no-merged",
            "--no-color",
            "--no-column",
            "--column",
        ]),
        "tag" => flags(&[
            "-l",
            "--list",
            "--merged",
            "--no-merged",
            "--column",
            "--no-column",
        ]),
        "remote" => {
            flags(&["-v", "--verbose"])
                || matches!(rest, ["get-url", name] if !name.starts_with('-'))
        }
        "stash" => rest == ["list"],
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sed_script_that_only_prints() {
        for script in [
            "10,20p",
            "$p",
            "s/a/b/g",
            "s#/home#~#",
            "s/a\\/w/b/2p",
            "/start/,/end/p",
            "\\|a|d",
            "1d;$d",
            "/x/{s/a/b/;p}",
            "$!N;s/\\n/ /",
            ":a;s/x/y/;ta",
            "y/abc/xyz/",
        ] {
            assert!(prints_only(script), "{script}");
        }
        for script in [
            "w x",
            "1w x",
            "s/a/b/w x",
            "s/a/b/gw /tmp/p",
            "s/a/b/e",
            "e",
            "1e ls",
            "W x",
        ] {
            assert!(!prints_only(script), "{script}");
        }
    }
}
