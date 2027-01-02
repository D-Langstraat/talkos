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
    "b2sum",
    "basename",
    "bc",
    "bzcat",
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
    "factor",
    "false",
    "fc-list",
    "fgrep",
    "findmnt",
    "fmt",
    "fold",
    "free",
    "getconf",
    "getent",
    "grep",
    "groups",
    "hd",
    "head",
    "hexdump",
    "id",
    "join",
    "jq",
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
    "numfmt",
    "od",
    "paste",
    "pdffonts",
    "pdfinfo",
    "pgrep",
    "printenv",
    "ps",
    "pwd",
    "readlink",
    "realpath",
    "rev",
    "seq",
    "sha1sum",
    "sha224sum",
    "sha256sum",
    "sha384sum",
    "sha512sum",
    "sleep",
    "stat",
    "strings",
    "sum",
    "tac",
    "tail",
    "tr",
    "true",
    "tsort",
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
    "xzcat",
    "zcat",
    "zipgrep",
    "zipinfo",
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
    // It takes the options of the program that packs, and some of them write.
    Looks {
        names: &["zstdcat"],
        alone: "cqv",
        valued: "",
        long: &["quiet", "verbose", "stdout"],
        rest: Rest::Anything,
    },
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
        names: &["fuser"],
        alone: "acfmuv",
        valued: "n",
        long: &["all", "mount", "user", "verbose"],
        rest: Rest::Anything,
    },
    // These ask a service, so trying them as a look tells nothing.
    Looks {
        names: &["wpctl"],
        alone: "nkral",
        valued: "",
        long: &["nick", "name", "referenced", "associated"],
        rest: Rest::Only(|w| {
            w.first()
                .is_some_and(|w| ["status", "get-volume", "inspect"].contains(w))
        }),
    },
    Looks {
        names: &["pactl"],
        alone: "",
        valued: "f",
        long: &["format="],
        rest: Rest::Only(|w| {
            w.first()
                .is_some_and(|w| ["info", "list", "stat"].contains(w) || w.starts_with("get-"))
        }),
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
        names: &["iconv"],
        alone: "cls",
        valued: "ft",
        long: &["from-code=", "to-code=", "list", "silent", "verbose"],
        rest: Rest::Anything,
    },
    Looks {
        names: &["mediainfo"],
        alone: "f",
        valued: "",
        long: &["Full", "Output=", "Inform=", "Language="],
        // It gets files from the internet as well.
        rest: Rest::Only(|w| w.iter().all(|w| !w.contains("://"))),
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
        "[[" => double_brackets(&texts),
        "read" => sure && reads_a_line(&texts),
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
        // What comes after the verb is a name, whatever Bash makes of it.
        "gsettings" => args.first().is_some_and(|verb| !verb.expands) && gsettings(&texts),
        "gio" => sure && gio(&texts),
        "pdftotext" => pdf_text_goes(args) == Some(None),
        "pdfimages" => sure && pdfimages(&texts),
        "identify" => sure && identify(&texts),
        "exiftool" => sure && exiftool(&texts),
        "ffprobe" => sure && ffprobe(&texts),
        "tesseract" => sure && tesseract(&texts),
        "unzip" => sure && unzip(&texts),
        "7z" | "7za" | "7zr" | "7zz" => sure && seven_zip(&texts),
        "xxd" => sure && xxd(&texts),
        "dc" => sure && dc(&texts),
        "apt" | "apt-get" if super::package_work::only_tries(&texts) => sure,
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

/// Whether the answer of [`only_looks`] rests on having understood a program
/// that stands in this command, and not on something that can be told without.
pub fn is_read(name: &str, args: &[Word]) -> bool {
    match name {
        // Without these signs and this word awk has no way out at all.
        "awk" | "gawk" | "mawk" => args
            .iter()
            .any(|w| w.text.contains(['>', '|', '@']) || w.text.contains("system")),
        "sed" => {
            let texts: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
            script_of(&texts).is_none_or(|script| !script.lines().all(is_one_plain_step))
        }
        // It could be the option that sets a variable.
        "printf" => args.first().is_some_and(|w| w.expands),
        _ => false,
    }
}

/// One step of a sed script that can be read in one way only: lines that are
/// printed, left out or ended with, or one replacement.
fn is_one_plain_step(step: &str) -> bool {
    let step = step.trim();
    let step = step.trim_start_matches(|c: char| c.is_ascii_digit() || c == ',' || c == '$');
    let mut chars = step.chars();
    match (chars.next(), chars.next()) {
        (None, _) | (Some('p' | 'd' | 'q' | '='), None) => true,
        (Some('s'), Some(sign)) if "/|,#:!".contains(sign) => {
            let (mut signs, mut flags) = (0, String::new());
            while let Some(c) = chars.next() {
                match c {
                    // What stands behind it could be the sign, or nothing.
                    '\\' if chars.next().is_none_or(|c| c == sign) => return false,
                    '\\' => {}
                    c if c == sign => signs += 1,
                    c if signs == 2 => flags.push(c),
                    _ => {}
                }
            }
            signs == 2
                && flags
                    .chars()
                    .all(|c| "gpI".contains(c) || c.is_ascii_digit())
        }
        _ => false,
    }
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
    // Its files can be a way out as well: "/inet/tcp/0/example.com/80".
    let calls_out = |word: &&Word| word.text.contains("/inet");
    !program.expands && only_prints(&program.text) && !args.iter().any(|w| calls_out(&w))
}

/// The end of a text or a pattern in an awk program that began before `from`.
/// `None` where one awk could see another end than the next.
fn awk_ends(chars: &[char], from: usize, end: char) -> Option<usize> {
    let mut i = from;
    let mut in_brackets = false;
    while let Some(c) = chars.get(i) {
        let next = chars.get(i + 1);
        match c {
            '\\' => i += 1,
            '\n' => return None,
            '/' if in_brackets => return None,
            // `[[:digit:]]`
            '[' if in_brackets && next.is_some_and(|c| ":.=".contains(*c)) => {
                i += 2;
                while *chars.get(i)? != ']' {
                    i += 1;
                }
            }
            '[' if end == '/' && !in_brackets => {
                in_brackets = true;
                // A bracket that comes first is one of the letters.
                i += usize::from(next == Some(&'^'));
                i += usize::from(chars.get(i + 1) == Some(&']'));
            }
            ']' => in_brackets = false,
            c if *c == end && !in_brackets => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether an awk program does nothing but compute and print. `>` compares,
/// unless it stands behind a `print`, and `||` is no pipe. What can't be told
/// apart for sure, like a division from a pattern, is not known to be fine.
fn only_prints(program: &str) -> bool {
    const REACHES: &[&str] = &["system", "getline", "close", "fflush", "ARGV", "ARGC"];
    // A name, and still no value that could be divided.
    const LEADS_ON: &[&str] = &["print", "printf", "return", "in", "case", "do", "else"];
    let chars: Vec<char> = program.chars().collect();
    let is_of_a_name = |c: char| c.is_alphanumeric() || c == '_';
    let (mut i, mut deep, mut prints) = (0, 0, false);
    // The last sign that wasn't a space. 'v' stands for a value.
    let mut before = '\n';
    while let Some(&c) = chars.get(i) {
        let next = chars.get(i + 1).copied().unwrap_or('\0');
        i += 1;
        match c {
            ' ' | '\t' | '\r' => continue,
            '#' => {
                i += chars[i..].iter().take_while(|c| **c != '\n').count();
                continue;
            }
            // Two halves of a line could be one word.
            '\\' | '@' | '`' => return false,
            '"' => match awk_ends(&chars, i, '"') {
                Some(end) => (i, before) = (end, 'v'),
                None => return false,
            },
            '/' if "v)]".contains(before) => before = '/',
            // `a++ / 2` looks like the beginning of a pattern too.
            '/' if "+-*%^<>k".contains(before) => return false,
            '/' => match awk_ends(&chars, i, '/') {
                Some(end) => (i, before) = (end, 'v'),
                None => return false,
            },
            '|' if next != '|' => return false,
            '>' if next == '>' || prints && deep == 0 => return false,
            // After these the line goes on in the next one.
            '\n' if ",&|".contains(before) => continue,
            c if is_of_a_name(c) || c == '$' => {
                let word = chars[i - 1..].iter().take_while(|c| is_of_a_name(**c));
                let word: String = word.collect();
                i += word.chars().count().saturating_sub(1);
                if REACHES.contains(&word.as_str()) {
                    return false;
                }
                if word.starts_with("print") {
                    (prints, deep) = (true, 0);
                }
                before = match LEADS_ON.contains(&word.as_str()) {
                    true => 'k',
                    false => 'v',
                };
            }
            c => {
                match c {
                    '|' => i += 1,
                    '(' => deep += 1,
                    ')' => deep -= 1,
                    ';' | '{' | '}' | '\n' => prints = false,
                    _ => {}
                }
                before = c;
            }
        }
    }
    true
}

/// Options that only choose what is printed, and a script that only prints.
fn sed(texts: &[&str]) -> bool {
    script_of(texts).is_some_and(|script| prints_only(&script))
}

/// The script that sed is given, all parts of it. `None` when there is an
/// option that does more than choose what is printed.
fn script_of(texts: &[&str]) -> Option<String> {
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
            long if long.starts_with("--") => {
                let part = long.strip_prefix("--expression=")?;
                given = true;
                add(part);
            }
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
                        _ => return None,
                    }
                }
            }
            other => rest.push(other),
        }
    }
    if !given {
        match rest.first() {
            Some(first) => add(first),
            None => return Some(script),
        }
    }
    Some(script)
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

/// The options of a program that has whole words after one dash: which stand
/// alone, and which take the next word. What is left, or `None` for an option
/// that isn't known.
fn one_dash<'t>(texts: &[&'t str], alone: &[&str], valued: &[&str]) -> Option<Vec<&'t str>> {
    let mut rest = Vec::new();
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        if valued.contains(text) {
            texts.next()?;
        } else if !text.starts_with('-') || *text == "-" {
            rest.push(*text);
        } else if !alone.contains(text) {
            return None;
        }
    }
    Some(rest)
}

/// A file that is here, and no address, no `ephemeral:x.jpg` and no `@list`.
fn is_a_file_here(text: &str) -> bool {
    let first = text.split('/').next().unwrap_or_default();
    !first.contains(':') && !text.contains("://") && !text.starts_with(['@', '|'])
}

/// `[[ $a == b* ]]`. With `-eq` and the like Bash works out what is in the
/// words, and runs what stands in their brackets, so there only numbers will do.
fn double_brackets(texts: &[&str]) -> bool {
    const COUNTS: &[&str] = &["-eq", "-ne", "-lt", "-le", "-gt", "-ge"];
    let is_number = |text: &&str| {
        let digits = text.strip_prefix('-').unwrap_or(text);
        ["$#", "$?"].contains(text)
            || !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    };
    let around = |at: usize| {
        let before = at.checked_sub(1).and_then(|at| texts.get(at));
        before.is_some_and(is_number) && texts.get(at + 1).is_some_and(is_number)
    };
    let fine = |(at, text): (usize, &&str)| match *text {
        "-v" | "-R" => false,
        text => !COUNTS.contains(&text) || around(at),
    };
    texts.last() == Some(&"]]") && texts.iter().enumerate().all(fine)
}

/// `while read -r name; do`. Bash itself and what it starts go by names like
/// PATH, so only small letters.
fn reads_a_line(texts: &[&str]) -> bool {
    let is_name = |text: &&str| {
        text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    let looks = Looks {
        names: &["read"],
        alone: "rse",
        valued: "dnNtpiu",
        long: &[],
        rest: Rest::Anything,
    };
    // `-a list` names one as well.
    let texts: Vec<&str> = texts
        .iter()
        .filter(|t| !["-a", "-ra"].contains(t))
        .copied()
        .collect();
    looks
        .without_options(&texts)
        .is_some_and(|names| names.iter().all(is_name))
}

fn gsettings(texts: &[&str]) -> bool {
    const VERBS: &[&str] = &[
        "get",
        "list-schemas",
        "list-keys",
        "list-recursively",
        "range",
        "describe",
        "list-relocatable-schemas",
        "list-children",
        "writable",
    ];
    texts.first().is_some_and(|verb| VERBS.contains(verb))
}

/// Files on this computer. An address would be asked for over there.
fn gio(texts: &[&str]) -> bool {
    // With a second name it sets which program opens these.
    if let ["mime", kind] = texts {
        return !kind.starts_with('-');
    }
    const HERE: &[&str] = &["trash:", "recent:", "computer:", "file:"];
    let here = |text: &&str| !text.contains(":/") || HERE.iter().any(|h| text.starts_with(h));
    texts
        .first()
        .is_some_and(|v| ["info", "list", "cat", "tree"].contains(v))
        && texts.iter().all(here)
}

/// Where the text of a PDF goes: `Some(None)` when it is only printed, and the
/// file otherwise. `None` when that can't be told.
pub fn pdf_text_goes(args: &[Word]) -> Option<Option<Word>> {
    const ALONE: &[&str] = &[
        "-layout",
        "-raw",
        "-nodiag",
        "-htmlmeta",
        "-tsv",
        "-bbox",
        "-bbox-layout",
        "-cropbox",
        "-nopgbrk",
        "-q",
        "-v",
        "-h",
    ];
    const VALUED: &[&str] = &[
        "-f",
        "-l",
        "-r",
        "-x",
        "-y",
        "-W",
        "-H",
        "-fixed",
        "-colspacing",
        "-enc",
        "-eol",
        "-opw",
        "-upw",
    ];
    let texts: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    // "-" is where it goes, or where it comes from.
    let rest = one_dash(&texts, ALONE, VALUED)?;
    let word = |text: &str| args.iter().rev().find(|w| w.text == text);
    match rest[..] {
        [] => Some(None),
        [_, "-"] => Some(None),
        [one] => {
            let from = word(one)?;
            let bare = one
                .strip_suffix(".pdf")
                .or_else(|| one.strip_suffix(".PDF"));
            let bare = bare.unwrap_or(one);
            let ending = if texts.contains(&"-htmlmeta") {
                ".html"
            } else {
                ".txt"
            };
            let is_named = !from.expands
                || one.starts_with("~/") && !one.contains(['$', '*', '?', '[', '{', '`']);
            is_named.then(|| {
                Some(Word {
                    text: [bare, ending].concat(),
                    expands: from.expands,
                })
            })
        }
        [from, to] => {
            let glob = could_be_an_option(word(from)?);
            word(to).filter(|_| !glob).cloned().map(Some)
        }
        _ => None,
    }
}

/// Without `-list` it writes every picture to a file.
fn pdfimages(texts: &[&str]) -> bool {
    let rest = one_dash(texts, &["-list", "-p", "-q"], &["-f", "-l", "-opw", "-upw"]);
    texts.first() == Some(&"-list") && rest.is_some_and(|rest| rest.len() == 1)
}

/// `identify -format '%f %wx%h\n' a.jpg`
fn identify(texts: &[&str]) -> bool {
    let alone = [
        "-verbose",
        "-ping",
        "-quiet",
        "-regard-warnings",
        "-version",
        "-unique",
    ];
    let valued = ["-format", "-units", "-precision", "-list", "-density"];
    one_dash(texts, &alone, &valued).is_some_and(|rest| rest.iter().all(|t| is_a_file_here(t)))
}

/// Any word after a dash is a tag that it shows, unless it is one of its
/// options. With a `=` or a `<` behind it, it is written. Programs of its own
/// can stand after `-if` and `-p`.
fn exiftool(texts: &[&str]) -> bool {
    const ALONE: &[&str] = &[
        "-a", "-b", "-D", "-e", "-E", "-f", "-F", "-g", "-g1", "-G", "-G0", "-G1", "-h", "-H",
        "-j", "-json", "-l", "-L", "-m", "-n", "-q", "-r", "-s", "-s1", "-s2", "-s3", "-S",
        "-sort", "-struct", "-t", "-T", "-u", "-U", "-v", "-X", "-z", "-csv", "-all", "-ee",
        "-fast", "-list",
    ];
    const VALUED: &[&str] = &[
        "-c",
        "-d",
        "-ext",
        "-i",
        "-x",
        "-lang",
        "-coordFormat",
        "-dateFormat",
    ];
    const NO_TAG: &[&str] = &[
        "addtagsfromfile",
        "api",
        "argfile",
        "binary",
        "charset",
        "common_args",
        "config",
        "csvdelim",
        "delete_original",
        "diff",
        "echo",
        "efile",
        "execute",
        "fileorder",
        "geosync",
        "geotag",
        "geotime",
        "globaltimeshift",
        "htmldump",
        "if",
        "out",
        "overwrite_original",
        "overwrite_original_in_place",
        "password",
        "pause",
        "php",
        "plot",
        "preserve",
        "printconv",
        "printformat",
        "progress",
        "restore_original",
        "srcfile",
        "stay_open",
        "tagout",
        "tagoutext",
        "tagsfromfile",
        "textout",
        "use",
        "userparam",
        "wext",
    ];
    let is_a_tag = |text: &str| {
        let name = text[1..].trim_end_matches('#');
        let low = name.to_lowercase();
        name.len() > 2
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_:*?-".contains(c))
            && !NO_TAG.iter().any(|no| low == *no)
            && !["execute", "efile", "echo", "if"].iter().any(|no| {
                low.strip_prefix(no)
                    .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
            })
    };
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        if VALUED.contains(text) {
            if texts.next().is_none() {
                return false;
            }
            continue;
        }
        let fine = match text.starts_with('-') {
            true => ALONE.contains(text) || is_a_tag(text),
            false => is_a_file_here(text),
        };
        if !fine {
            return false;
        }
    }
    true
}

/// It can also write its result to a file, and get what it looks at from the
/// internet.
fn ffprobe(texts: &[&str]) -> bool {
    let alone = [
        "-hide_banner",
        "-show_format",
        "-show_streams",
        "-show_chapters",
        "-show_programs",
        "-show_error",
        "-show_packets",
        "-show_frames",
        "-count_frames",
        "-count_packets",
        "-pretty",
        "-sexagesimal",
        "-unit",
        "-prefix",
        "-version",
    ];
    let valued = [
        "-v",
        "-loglevel",
        "-show_entries",
        "-of",
        "-print_format",
        "-select_streams",
    ];
    let texts: Vec<&str> = texts.iter().filter(|t| **t != "-i").copied().collect();
    one_dash(&texts, &alone, &valued)
        .is_some_and(|rest| rest.len() <= 1 && rest.iter().all(|t| is_a_file_here(t)))
}

/// `tesseract scan.png stdout -l deu`. Anything else in the second place is
/// the file that it writes.
fn tesseract(texts: &[&str]) -> bool {
    const PRINTS: &[&str] = &["tsv", "hocr", "txt", "alto", "quiet", "digits"];
    let valued = ["-l", "--psm", "--oem", "--dpi"];
    match one_dash(texts, &[], &valued).as_deref() {
        Some([from, "stdout" | "-", how @ ..]) => {
            is_a_file_here(from) && how.iter().all(|how| PRINTS.contains(how))
        }
        _ => ["--list-langs", "--version"]
            .iter()
            .any(|only| texts == [*only]),
    }
}

/// `unzip -l`, `-p`, `-t` and `-Z`. Without one of them it unpacks.
fn unzip(texts: &[&str]) -> bool {
    let Some((first, rest)) = texts.split_first() else {
        return true;
    };
    // The list of zipinfo, with its options after it.
    if first.starts_with("-Z") {
        return true;
    }
    let mut letters = first.strip_prefix('-').unwrap_or_default().to_string();
    let options = rest.iter().take_while(|t| t.starts_with('-'));
    letters.extend(options.clone().flat_map(|t| t[1..].chars()));
    let after = &rest[options.count()..];
    first.starts_with('-')
        && letters.contains(['l', 'p', 't', 'v', 'z', 'c'])
        && letters.chars().all(|c| "lptvzcqCUa".contains(c))
        && !after.iter().any(|t| t.starts_with('-') && *t != "-x")
}

/// `7z l a.7z`
fn seven_zip(texts: &[&str]) -> bool {
    texts
        .first()
        .is_some_and(|verb| ["l", "t", "i"].contains(verb))
        && texts[1..].iter().all(|t| {
            !t.starts_with(['-', '@'])
                || ["-slt", "-ba", "-y", "--"].contains(t)
                || t.starts_with("-p")
        })
}

/// It reads one letter of each option, and the rest of the word is its value.
/// A second name is the file that it writes.
fn xxd(texts: &[&str]) -> bool {
    let mut names = 0;
    let mut texts = texts.iter();
    while let Some(text) = texts.next() {
        let Some(option) = text
            .strip_prefix('-')
            .filter(|o| !o.is_empty() && names == 0)
        else {
            names += 1;
            continue;
        };
        let (letter, value) = option.split_at(option.chars().next().map_or(1, char::len_utf8));
        match letter {
            "a" | "b" | "C" | "e" | "E" | "h" | "i" | "p" | "u" | "v" | "d" => {}
            "c" | "g" | "l" | "o" | "s" | "n" if value.is_empty() => {
                if texts.next().is_none() {
                    return false;
                }
            }
            "c" | "g" | "l" | "o" | "s" if value.starts_with(|c: char| c.is_ascii_digit()) => {}
            _ => return false,
        }
    }
    names <= 1
}

/// `dc -e '2 3 + p'`. A `!` runs what comes after it, and with a `?` it asks
/// for a line to run.
fn dc(texts: &[&str]) -> bool {
    let mut texts = texts.iter();
    let mut given = false;
    while let Some(text) = texts.next() {
        let program = match *text {
            "-e" | "--expression" => texts.next().copied().unwrap_or("!"),
            text => match text.strip_prefix("--expression=") {
                Some(program) => program,
                None => return false,
            },
        };
        if program.contains(['!', '?']) {
            return false;
        }
        given = true;
    }
    given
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

    use crate::core::exec::safety::{assess, Risk};

    #[test]
    fn looking_needs_no_question() {
        for command in [
            "pdftotext -layout 'boat papers.pdf' - | head -30",
            "for f in *.pdf; do pdftotext \"$f\" - 2>/dev/null | grep -q mast && echo \"$f\"; done",
            "find . -name '*.pdf' -print0 | while IFS= read -r -d '' f; do pdftotext \"$f\" -; done",
            "while IFS=, read -r name price; do echo \"$name\"; done < boats.csv",
            "pdfinfo a.pdf; pdffonts a.pdf; pdfimages -list a.pdf",
            "identify -format '%f %wx%h\\n' ~/Pictures/boat.jpg 'a b.png'",
            "exiftool -DateTimeOriginal -GPS:all -s3 boat.jpg",
            "exiftool -r -ext jpg -d '%Y' Pictures",
            "cmp a b; comm a b; join a b; nl a; fold a; fmt a; tac a; rev a",
            "last -n 5; lastlog; who; w",
            "fuser -v notes.txt; fuser -vm /media/stick; fuser -n tcp 80",
            "unzip -l boats.zip; unzip -p boats.zip list.txt; unzip -Z1 boats.zip; zipinfo boats.zip",
            "tar -tzf boats.tar.gz; 7z l boats.7z",
            "ffprobe -v error -show_entries format=duration -of csv=p=0 -i film.mp4; mediainfo film.mp4",
            "xxd -l 64 -g 1 a.bin; xxd -c16 a.bin; od -c a; hexdump -C a; strings a",
            "iconv -f latin1 -t utf8 old.txt",
            "cut -d, -f4 a.csv | paste -sd+ | bc; seq 3 | numfmt --to=iec; factor 12; jq .a a.json",
            "dc -e '2 3 + p'; dc <<< '2 3 + p'",
            "tesseract scan.png stdout -l deu --psm 6 | head",
            "apt-get -s autoremove | tail -3; apt-get --dry-run -y install vlc; apt -s upgrade",
            "[[ $name == *.txt ]] && echo yes; [[ $# -gt 2 ]]; test -e a",
            "sha224sum a; b2sum a",
            "gio info -a 'standard::*' a.txt; gio list ~/Music; gio tree trash:///",
            "wpctl get-volume @DEFAULT_AUDIO_SINK@; wpctl status | sed -n '/Audio/,/Video/p'",
            "pactl get-default-sink; pactl list short sinks",
            "which eog feh; gio mime image/jpeg",
            "LC_ALL=C TZ=Europe/Oslo date -d 1951-06-14 +%A",
            "for k in speed accel-profile; do gsettings get org.gnome.desktop.peripherals.mouse $k; done",
            "gsettings get org.gnome.desktop.interface \"$key\"",
        ] {
            let rating = assess(command);
            assert_eq!(rating.risk, Risk::ReadOnly, "{command}: {rating:?}");
        }
    }

    #[test]
    fn the_same_programs_can_also_do_something() {
        for command in [
            "fuser -k notes.txt",
            "fuser -vki /media/stick",
            "fuser -TERM notes.txt",
            "pdftotext a.pdf",
            "pdftotext a.pdf notes.txt",
            "pdftotext \"$f\" \"$o\"",
            "pdftotext *.pdf",
            "pdftotext -frob a.pdf -",
            "pdfimages a.pdf page",
            "pdfimages -png a.pdf -list",
            "identify ephemeral:boat.jpg",
            "identify msl:boat.xml",
            "identify https://example.com/a.png",
            "identify *.jpg",
            "exiftool -Comment=hi a.jpg",
            "exiftool '-FileName<DateTimeOriginal' a.jpg",
            "exiftool -all= a.jpg",
            "exiftool -o b.jpg a.jpg",
            "exiftool -w txt a.jpg",
            "exiftool -if '$x' a.jpg",
            "exiftool -config x a.jpg",
            "exiftool -delete_original a.jpg",
            "exiftool -@ list",
            "exiftool -TagsFromFile b.jpg a.jpg",
            "unzip boats.zip",
            "unzip -o -l- boats.zip",
            "unzip -d there boats.zip",
            "7z x boats.7z",
            "7z d boats.7z a",
            "ffprobe -o out a.mp4",
            "ffprobe -report a.mp4",
            "ffprobe https://example.com/a.mp4",
            "mediainfo --LogFile=x a.mp4",
            "xxd a.bin out.hex",
            "xxd -ps a.bin out.hex",
            "xxd -r a.hex",
            "iconv -f latin1 -o new.txt old.txt",
            "iconv --outp=new.txt old.txt",
            "dc -e '!touch x'",
            "dc -e '?'",
            "echo '!touch x' | dc",
            "dc <<< '!touch x'",
            "dc script",
            "tesseract scan.png scan",
            "tesseract scan.png stdout -c tessedit_write_images=1",
            "tesseract http://example.com/a.png stdout",
            "apt-get -s=no autoremove",
            "apt-get -s -o Dir::Bin::dpkg=./x install vlc",
            "apt-get -s update",
            "apt-get -s autoremove; apt-get autoremove",
            "apt-get autoremove $s",
            "read PATH < a; ls",
            "read 'a[$(touch x)]' < b",
            "IFS=x ls",
            "IFS=, PATH=/tmp read -r a",
            "[[ $x -eq 1 ]]",
            "[[ x -eq 1 ]]",
            "[[ -v 'a[$(touch x)]' ]]",
            "gio trash a",
            "gio copy a b",
            "gio mime image/png a.desktop",
            "wpctl set-volume @DEFAULT_AUDIO_SINK@ 1",
            "wpctl set-mute 40 1",
            "pactl set-sink-mute 0 1",
            "pactl load-module x",
            "dconf reset -f /org/gnome/",
            "awk '{ print | \"sh\" }' a",
            "awk '{ print | \"sort -o a\" }' a",
            "gio cat https://example.com/?q=1",
            "gsettings \"$verb\" org.gnome.desktop.interface clock-format",
            "gsettings --schemadir x get a b",
            "gsettings reset-recursively org.gnome.desktop.interface",
            "xdg-mime default a.desktop text/html",
            "snap remove vlc",
            "journalctl --rotate",
            "systemctl stop cups",
        ] {
            let rating = assess(command);
            assert!(rating.risk > Risk::ReadOnly, "{command}: {rating:?}");
        }
        // It says what it writes, so it can be undone like any other new file.
        let text = &assess("pdftotext -layout 'boat papers.pdf'");
        assert_eq!(
            text.reasons,
            ["it writes to boat papers.txt, replacing what's there"]
        );
        assert!(!text.unsure);
    }

    #[test]
    fn an_awk_program_that_only_prints() {
        for program in [
            "NR>1 && (NF!=4 || $4 !~ /^[0-9]+(\\.[0-9]+)?\\r?$/)",
            "{ s += $3 } END { print s / NR }",
            "$3 > 100 { print $1 }",
            "{ if ($2 >= 5 || $1 == \"a > b\") print $1; n++ }",
            "BEGIN { print (3 > 2) }",
            "/a|b/ { print \"x | y > z\" } # > file",
            "/[^/x]*y/ || 1",
            "{ print $1,\n $2 }\n$1 > 3",
            "function big(n) { return n > 5 } big($1)",
        ] {
            let fine = only_prints(program);
            // A slash in brackets ends the pattern for one awk and not the next.
            assert_eq!(fine, !program.contains("[^/"), "{program}");
        }
        for program in [
            "{ print > \"out\" }",
            "{ print $1, $2 >> \"out\" }",
            "{ printf \"%s\", $1 > $2 }",
            "{ print(1)(2) > \"out\" }",
            "{ print $1,\n $2 > \"out\" }",
            "{ print | \"sh\" }",
            "{ print |& \"sh\" }",
            "BEGIN { system(\"touch x\") }",
            "BEGIN { \"date\" | getline d }",
            "{ close(\"x\") }",
            "@include \"x\"",
            "/[/]/ { print > \"out\" } /x/",
            "a++ / 2 > 1 { print > \"out\" } b / 1",
            "BEGIN { sys\\\ntem(\"x\") }",
            "BEGIN { ARGV[1] = \"/in\" \"et/tcp/0/example.com/80\"; ARGC = 2 }",
            "\"never closed",
        ] {
            assert!(!only_prints(program), "{program}");
        }
        assert_eq!(
            assess("awk 1 /inet/tcp/0/example.com/80").risk,
            Risk::Modify
        );
        assert_eq!(assess("gawk -i inplace 1 a.txt").risk, Risk::Modify);
    }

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
