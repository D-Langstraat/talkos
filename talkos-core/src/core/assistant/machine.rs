//! What this computer can say about itself without a model having to find out
//! how to ask.
//!
//! A small model knows that `lscpu` exists and forgets where Ubuntu keeps the
//! date it was installed. So these are the usual places, and a question gets
//! the few that it is about, read at that moment. The model answers from them,
//! or goes on looking when they don't have it. All of them only read, and a
//! test holds them to that.

use super::engine::Assistant;

struct Place {
    /// What it shows, said to the model.
    title: &'static str,
    /// Words in a question that it may answer.
    words: &'static str,
    command: &'static str,
}

const PLACES: &[Place] = &[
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
        title: "Graphics and screen",
        words: "graphics gpu video card driver nvidia amd intel screen resolution monitor display \
                hardware specs",
        command: "lspci -k 2>/dev/null | grep -iA3 -E 'vga|3d|display'; \
                  grep -H . /sys/class/drm/*/modes 2>/dev/null | sort -u -t: -k1,1 | head -n 4",
    },
    Place {
        title: "Disks",
        words: "disk disks drive drives ssd hdd partition partitions encrypted encryption luks space \
                storage mounted filesystem hardware",
        command: "lsblk -o NAME,SIZE,TYPE,FSTYPE,MOUNTPOINTS -e 7; df -h --output=target,size,avail,pcent / /home",
    },
    Place {
        title: "Programs installed or removed last, newest at the end",
        words: "install installed installs last latest recent recently program programs package \
                packages app software removed added new",
        command: "grep -hE '^(Start-Date|Commandline|Install|Remove)' /var/log/apt/history.log 2>/dev/null \
                  | cut -c1-160 | tail -n 12",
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
        title: "Accounts of people on this computer",
        words: "user users account accounts who else people person login admin administrator sudo \
                rights allowed",
        command: "getent passwd | grep -E '^[^:]+:[^:]*:[1-5][0-9]{3}:' | cut -d: -f1,5; getent group sudo; id -un",
    },
    Place {
        title: "Logged in lately",
        words: "logged last login who used",
        command: "last -n 6 2>/dev/null | head -n 6; who",
    },
    Place {
        title: "Network",
        words: "ip address network wifi wlan cable ethernet internet connected connection router \
                gateway dns online mac",
        command: "ip -brief address; ip route show default; \
                  nmcli -t -f NAME,TYPE,DEVICE connection show --active 2>/dev/null",
    },
    Place {
        title: "Listening for connections",
        words: "port ports listening open server servers ssh sshd service services exposed",
        command: "ss -tlnH | awk '{print $4}' | sort -u | head -n 20; systemctl is-active ssh 2>/dev/null",
    },
    Place {
        title: "Firewall",
        words: "firewall ufw protected secure security safe blocked",
        command: "grep -H ENABLED /etc/ufw/ufw.conf; systemctl is-active ufw 2>/dev/null",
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
        command: "xdg-settings get default-web-browser 2>/dev/null; xdg-mime query default text/plain; \
                  xdg-mime query default application/pdf",
    },
    Place {
        title: "Shell, language and time zone",
        words: "shell bash zsh language locale time timezone zone clock keyboard layout",
        command: "echo $SHELL; echo $LANG; cat /etc/timezone 2>/dev/null; readlink /etc/localtime; \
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
        command: "du -xh --max-depth=2 ~ 2>/dev/null | sort -rh | head -n 10",
    },
    Place {
        title: "Versions",
        words: "python python3 node java git gcc rust perl version versions",
        command: "for p in python3 perl git node gcc java rustc; do command -v $p; done",
    },
];

/// More than this only slows a small model down.
const MOST: usize = 4;
const LINES: usize = 16;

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
    let mut found: Vec<(f32, &Place)> = PLACES
        .iter()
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

fn has(place: &Place, word: &str) -> bool {
    place.words.split_whitespace().any(|w| w == word)
}

impl Assistant {
    /// What the usual places say about a question, with each command as it
    /// ran. Empty when none of them is about it.
    pub(super) fn known_here(&self, question: &str) -> Vec<(String, String)> {
        places_for(question)
            .into_iter()
            .filter_map(|place| {
                let out = self.look_up(place.command).stdout;
                let shown: Vec<&str> = out
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(LINES)
                    .collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::safety::{assess, Risk};

    #[test]
    fn they_only_read() {
        for place in PLACES {
            let rating = assess(place.command);
            assert!(
                rating.risk == Risk::ReadOnly && !rating.leaves && !rating.sudo,
                "{}: {rating:?}",
                place.title
            );
        }
    }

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
            ("is the disk encrypted", "Disks"),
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
    }
}
