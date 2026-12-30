// ============================================================================
// File: talkos-core/src/core/assistant/machine.rs
// Module: Machine Facts (what this computer says about itself)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What this computer can say about itself without a model having to find out
// how to ask.
//
// A small model knows that `lscpu` exists and forgets where Ubuntu keeps the
// date it was installed. So these are the usual places, and a question gets
// the few that it is about, read at that moment. The model answers from
// them, or goes on looking when they don't have it.
//
//   - All of the commands only read. Keep it that way when you add one.
//   - Limit: the words of the places are English, and so a question has to
//     be too.
// ============================================================================

use super::engine::Assistant;
use crate::core::exec::situation::Place as Runs;
use crate::t;

/// This title is also used in `only_a_stand_in`, so it has a name.
const GRAPHICS: &str = "Graphics and screen";

/// One place to look at, and the questions it is good for.
struct Place {
    /// What it shows, said to the model.
    title: &'static str,
    /// Words in a question that it may answer.
    words: &'static str,
    /// The shell command that prints it.
    command: &'static str,
}

/// The command that asks the desktop part of TalkOS what is on the screen. It
/// needs the key that this part leaves for the user's own programs.
const ON_THE_SCREEN: &str = "key=\"$(cat \"$XDG_RUNTIME_DIR/talkos-desktop-key\")\" && \
     gdbus call --session --timeout 5 --dest org.talkos.Desktop \
     --object-path /org/talkos/Desktop --method org.talkos.Desktop.State \"$key\"";

/// All places. A word may be in several of them.
const PLACES: &[Place] = &[
    Place {
        title: "On the screen now: the desktops (workspaces) and which one we are on, the screens, the open windows",
        words: "desktops workspace workspaces spaces windows monitor monitors screens focused",
        command: ON_THE_SCREEN,
    },
    Place {
        title: "The dock (task bar): its side, whether it always shows, and what is pinned to it",
        words: "dock taskbar pinned hides",
        command: "echo \"side: $(gsettings get org.gnome.shell.extensions.dash-to-dock dock-position)\"; \
                  echo \"always there: $(gsettings get org.gnome.shell.extensions.dash-to-dock dock-fixed)\"; \
                  echo \"pinned: $(gsettings get org.gnome.shell favorite-apps)\"",
    },
    Place {
        title: "How the desktop is set now",
        words: "dark mode night accent notifications bluetooth volume loud muted sound",
        command: "echo \"dark or light: $(gsettings get org.gnome.desktop.interface color-scheme)\"; \
                  echo \"accent color: $(gsettings get org.gnome.desktop.interface accent-color)\"; \
                  echo \"night light: $(gsettings get org.gnome.settings-daemon.plugins.color night-light-enabled)\"; \
                  echo \"notifications shown: $(gsettings get org.gnome.desktop.notifications show-banners)\"; \
                  rfkill -o TYPE,SOFT -n 2>/dev/null | sed 's/unblocked/on/; s/blocked/off/'; \
                  wpctl get-volume @DEFAULT_AUDIO_SINK@ 2>/dev/null",
    },
    Place {
        title: "On the desktop, in the Downloads folder and in the trash",
        words: "icons downloads trash",
        command: "for d in DESKTOP DOWNLOAD; do f=$(xdg-user-dir $d); \
                  echo \"$f: $(ls \"$f\" 2>/dev/null | wc -l) things\"; done; \
                  ls \"$(xdg-user-dir DESKTOP)\" 2>/dev/null | head -n 12; \
                  echo \"trash: $(ls ~/.local/share/Trash/files 2>/dev/null | wc -l) things\"",
    },
    Place {
        title: "When this system was installed (the birth of its main folder)",
        words: "installed install installation setup age old new since birthday first os ubuntu system",
        command: "stat -c '%w' / | cut -d. -f1",
    },
    Place {
        title: "System",
        words: "os ubuntu linux version release kernel system distro distribution lts upgrade \
                architecture bit 64",
        command: "grep PRETTY_NAME /etc/os-release; uname -srm",
    },
    Place {
        title: "Name of this computer",
        words: "name called hostname host computer's",
        command: "hostname",
    },
    Place {
        title: "Running since",
        words: "running uptime long boot booted reboot rebooted restart restarted started turned on up",
        command: "uptime -s; uptime -p",
    },
    Place {
        title: "Processor",
        words: "cpu processor core cores thread threads ghz chip hardware specs spec machine computer \
                fast intel amd",
        command: "lscpu | grep -E '^(Model name|CPU\\(s\\)|Core|Thread|Socket|Hypervisor)'",
    },
    Place {
        title: "Memory",
        words: "ram memory swap gigabytes hardware specs spec",
        command: "free -h",
    },
    Place {
        title: "Busiest programs right now, by processor and then by memory",
        words: "busy busiest uses using use programs processes memory ram cpu most heavy",
        command: "ps -eo comm,%cpu,%mem --sort=-%cpu | head -n 5; ps -eo comm,%cpu,%mem --sort=-%mem | head -n 5",
    },
    Place {
        title: GRAPHICS,
        words: "graphics gpu video card driver nvidia amd intel screen resolution monitor display \
                hardware specs",
        command: "lspci -k -d ::0300 2>/dev/null; lspci -k -d ::0302 2>/dev/null; lspci -k -d ::0380 2>/dev/null; \
                  grep -H . /sys/class/drm/*/modes 2>/dev/null | sort -u -t: -k1,1 | head -n 4; \
                  xrandr --current 2>/dev/null | grep '[*]'",
    },
    Place {
        title: "Encryption of the disk",
        words: "encrypted encryption encrypt luks",
        command: "lsblk -no TYPE | grep -q crypt && echo 'The disk is encrypted' || echo 'No disk in use here is encrypted'",
    },
    Place {
        title: "Disks",
        words: "disk disks drive drives ssd hdd partition partitions space \
                storage mounted filesystem hardware",
        command: "lsblk -o NAME,SIZE,TYPE,FSTYPE,MOUNTPOINTS -e 7; df -h --output=target,size,avail,pcent / /home",
    },
    Place {
        title: "Programs installed or removed last, newest first, each with its date under it",
        words: "install installed installs last latest recent recently program programs package \
                packages app software removed added new",
        command: "tac /var/log/apt/history.log 2>/dev/null \
                  | grep -E '^(Start-Date|Commandline|Install|Remove)' | cut -c1-110 | head -n 9",
    },
    Place {
        title: "How many packages are installed",
        words: "many packages package programs count number",
        command: "dpkg -l | grep -c '^ii'; snap list 2>/dev/null | tail -n +2 | wc -l | sed 's/$/ snaps/'",
    },
    Place {
        title: "Last updates",
        words: "update updates updated upgrade upgraded upgrades patches current",
        command: "grep -hB2 -A1 -iE 'upgrade' /var/log/apt/history.log 2>/dev/null | grep -E 'Start-Date|Commandline' | tail -n 4; \
                  stat -c 'package lists refreshed %y' /var/lib/apt/lists 2>/dev/null | cut -d. -f1",
    },
    Place {
        title: "Starts when you log in",
        words: "start starts startup autostart login log automatically boot launch opens begins",
        command: "ls ~/.config/autostart /etc/xdg/autostart 2>/dev/null; \
                  systemctl --user list-unit-files --state=enabled --no-legend 2>/dev/null | head -n 12",
    },
    Place {
        title: "Accounts of people on this computer, and your own groups",
        words: "user users account accounts who else people person login admin administrator sudo \
                rights allowed",
        command: "id -Gn | grep -qw sudo && echo 'You are an administrator' || echo 'You are not an administrator'; \
                  getent passwd | grep -E '^[^:]+:[^:]*:[1-5][0-9]{3}:' | cut -d: -f1,5; getent group sudo; id -un; id -Gn",
    },
    Place {
        title: "Logged in lately",
        words: "logged last login who used",
        command: "last -n 6 2>/dev/null | head -n 6; who; \
                  journalctl -q --no-pager -t systemd-logind -g 'New session' -n 6 2>/dev/null",
    },
    Place {
        title: "Network",
        words: "ip address network wifi wlan cable ethernet internet connected connection router \
                gateway dns nameserver online mac",
        command: "ip -brief address; ip route show default; \
                  grep -hs ^nameserver /run/systemd/resolve/resolv.conf /etc/resolv.conf; \
                  nmcli -t -f NAME,TYPE,DEVICE connection show --active 2>/dev/null",
    },
    Place {
        title: "Listening for connections",
        words: "port ports listening server servers ssh sshd service services exposed",
        command: "ss -tlnH | awk '{print $4}' | sort -u | head -n 20; ss -tlnH | grep -q ':22 ' \
                  && echo 'the ssh server is running' || echo 'no ssh server is running'",
    },
    Place {
        title: "Firewall",
        words: "firewall ufw protected secure security safe blocked",
        command: "grep -Hs ENABLED /etc/ufw/ufw.conf || echo 'ufw, the usual firewall, is not installed'",
    },
    Place {
        title: "Went wrong lately",
        words: "crash crashed crashes error errors failed wrong problem problems broken broke",
        command: "systemctl --failed --no-legend 2>/dev/null | head -n 8; ls -t /var/crash 2>/dev/null | head -n 5; \
                  journalctl -p 3 -b --no-pager -q 2>/dev/null | tail -n 6 | cut -c1-160",
    },
    Place {
        title: "Usual programs",
        words: "default browser mail editor usual opens",
        command: "echo \"Opens links: $(xdg-settings get default-web-browser 2>/dev/null | grep . || echo 'no browser is set')\"; xdg-mime query default text/plain; \
                  xdg-mime query default application/pdf",
    },
    Place {
        title: "Shell, language and time zone",
        words: "shell bash zsh language locale time timezone zone clock keyboard layout",
        command: "echo $SHELL; echo $LANG; cat /etc/timezone 2>/dev/null; readlink /etc/localtime; grep -s XKBLAYOUT /etc/default/keyboard; \
                  gsettings get org.gnome.desktop.input-sources sources 2>/dev/null",
    },
    Place {
        title: "Temperature, in thousandths of a degree Celsius",
        words: "hot temperature warm cool cooling heat fan degrees",
        command: "grep -H . /sys/class/thermal/thermal_zone*/type /sys/class/thermal/thermal_zone*/temp 2>/dev/null",
    },
    Place {
        title: "Battery",
        words: "battery charge charged charging laptop power plugged",
        command: "grep -H . /sys/class/power_supply/*/capacity /sys/class/power_supply/*/status 2>/dev/null",
    },
    Place {
        title: "Plugged in",
        words: "usb plugged device devices connected printer keyboard mouse webcam camera stick",
        command: "lsusb 2>/dev/null | cut -d' ' -f7- | sort -u",
    },
    Place {
        title: "Made by",
        words: "virtual vm machine vmware model brand manufacturer bios laptop computer hardware real",
        command: "cat /sys/class/dmi/id/sys_vendor /sys/class/dmi/id/product_name /sys/class/dmi/id/bios_date 2>/dev/null",
    },
    Place {
        title: "Changed in the home folder today",
        words: "changed today edited worked modified recent recently saved files",
        command: "find ~ -maxdepth 4 -type f -mtime -1 -not -path '*/.*' 2>/dev/null | head -n 15",
    },
    Place {
        title: "Biggest in the home folder",
        words: "biggest largest big space full taking folder folders",
        command: "du -xh --max-depth=2 ~ 2>/dev/null | sort -rh | sed 1d | head -n 10",
    },
    Place {
        title: "Versions",
        words: "python python3 node java git gcc rust perl version versions",
        command: "python3 --version; perl --version | grep -o 'v5[.0-9]*'; git --version; node --version; gcc --version | head -n 1; java --version; rustc --version",
    },
];

// ============================================================================
// Internal Helpers: Finding the Right Place
// ============================================================================

/// What stands for a place that was looked at and is empty.
pub(super) const NOTHING: &str = "nothing found";

/// At most so many places are read. More only slows a small model down.
const MOST: usize = 4;
/// At most so many lines of each place are passed on.
const LINES: usize = 16;

/// Returns the places that a question is about, the best one first and MOST of
/// them at most. The list is empty when no word fits.
fn places_for(question: &str) -> Vec<&'static Place> {
    let low = question.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    // A word that many places share says little about which one is meant.
    let weight = |word: &str| {
        let shared = PLACES.iter().filter(|p| has(p, word)).count();
        if shared == 0 {
            0.0
        } else {
            1.0 / shared as f32
        }
    };
    // "On" stands in any sentence, and so does "up". They add to a place, and
    // never find one.
    const SMALL: &[&str] = &["on", "up"];
    let mut found: Vec<(f32, &Place)> = PLACES
        .iter()
        .filter(|place| words.iter().any(|w| has(place, w) && !SMALL.contains(w)))
        .map(|place| {
            let score = words
                .iter()
                .filter(|w| has(place, w))
                .map(|w| weight(w))
                .sum();
            (score, place)
        })
        .filter(|(score, _): &(f32, _)| *score > 0.0)
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(MOST).map(|(_, p)| p).collect()
}

/// Returns the words of a question that say what it is about, without an "s"
/// at the end.
fn subjects(question: &str) -> Vec<String> {
    const NOT_IT: &str = "how many much what which when where who why the are is was does did has \
                          have had can could there here this that these those you your mine our \
                          any all some now right currently number count amount total tell show \
                          list give and for with from its it's not see know get got";
    let low = question.to_lowercase();
    let words = low.split(|c: char| !c.is_alphanumeric() && c != '\'');
    words
        .filter(|w| w.len() > 2 && !NOT_IT.split_whitespace().any(|n| n == *w))
        .map(|w| w.trim_end_matches('s').to_string())
        .collect()
}

/// Whether something that was read is about what was asked, and not only the
/// nearest thing at hand. `read` is a title, a colon and what was printed. If
/// the title is one of the places, its words count too.
pub(super) fn is_about(read: &str, question: &str) -> bool {
    let title = read.split_once(":\n").map_or("", |(title, _)| title);
    let known = PLACES.iter().find(|place| place.title == title);
    let also = known.map_or("", |place| place.words);
    let text = format!("{also} {read}").to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    subjects(question)
        .iter()
        .any(|about| words.iter().any(|w| w.trim_end_matches('s') == about))
}

/// Whether this is one of the words of the place.
fn has(place: &Place, word: &str) -> bool {
    place.words.split_whitespace().any(|w| w == word)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the sentence that hardware in a virtual machine is only a share
    /// of the real one or a stand-in. Nobody can see from inside what is
    /// behind it, so this is said with any answer about it.
    ///
    /// `known` is what was read for the question, and `says` the answer. The
    /// result is None on a real computer, when the answer says it already, or
    /// when it is not about such hardware.
    pub(super) fn only_a_stand_in(
        &self,
        question: &str,
        known: &[String],
        says: &str,
    ) -> Option<String> {
        let maker = match (self.parts.situation)().place {
            Runs::VirtualMachine(maker) => maker,
            _ => return None,
        };
        if says.to_lowercase().contains("virtual") {
            return None;
        }
        // Read by the way, and about something else.
        let first = known.first().filter(|read| is_about(read, question));
        let read = first.and_then(|k| k.split_once(":\n"));
        let title = match read {
            Some((title, _)) => title,
            None if !known.is_empty() => return None,
            None => places_for(question).first()?.title,
        };
        Some(match title {
            GRAPHICS => t!("machine.a_pretend_card", maker = maker),
            "Processor" | "Memory" | "Disks" => t!("machine.a_share", maker = maker),
            _ => return None,
        })
    }

    /// Reads the usual places for a question. Returns each command as it ran,
    /// with the title and what was printed. Empty when no place is about it.
    ///
    /// `first` is the title of a place that is known to be right. It goes
    /// first, and then only one other is read.
    pub(super) fn known_here(&self, question: &str, first: Option<&str>) -> Vec<(String, String)> {
        let sure = PLACES.iter().find(|p| Some(p.title) == first);
        let by_words = places_for(question).into_iter();
        // With the right place in hand, much more would only distract.
        let others = if sure.is_some() { 1 } else { MOST };
        let others = by_words.filter(|p| Some(p.title) != first).take(others);
        sure.into_iter()
            .chain(others)
            .filter_map(|place| {
                let out = self.look_up(place.command).stdout;
                let shown: Vec<&str> = out
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(LINES)
                    .collect();
                // Nothing there is an answer as well, in the right place.
                let shown = match shown.as_slice() {
                    [] if Some(place.title) == first => vec![NOTHING],
                    _ => shown,
                };
                (!shown.is_empty()).then(|| {
                    (
                        place.command.to_string(),
                        format!("{}:\n{}", place.title, shown.join("\n")),
                    )
                })
            })
            .collect()
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The command here is the one that the rest of TalkOS uses for the
    /// desktop.
    #[test]
    fn the_desktop_is_asked_the_same_way() {
        assert_eq!(ON_THE_SCREEN, super::super::so_now::state_command());
    }

    /// Everyday questions have the right place among the first three, and
    /// questions about other things have none.
    #[test]
    fn questions_find_their_place() {
        for (question, title) in [
            ("when did i install this os?", "When this system"),
            ("how old is this installation", "When this system"),
            ("what kernel am i running", "System"),
            ("is my firewall on?", "Firewall"),
            ("which programs start when i log in", "Starts when"),
            ("what did i install last", "Programs installed"),
            ("what's my ip address", "Network"),
            ("is the disk encrypted", "Encryption"),
            ("who else can log in to this computer", "Accounts"),
            ("am i on wifi or cable", "Network"),
        ] {
            let found: Vec<&str> = places_for(question).iter().map(|p| p.title).collect();
            assert!(
                found.iter().take(3).any(|t| t.starts_with(title)),
                "{question}: {found:?}"
            );
        }
        assert!(places_for("why is the sky blue").is_empty());
        assert!(places_for("what is the purpose of a file on a digital desktop").is_empty());
    }
}

// END OF FILE
