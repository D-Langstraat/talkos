//! Who looks up the addresses of sites, and whether that goes encrypted.
//!
//! Many people chose this on purpose, on the computer, on the router or for
//! work, and those setups are easy to break. So nothing here changes by
//! itself. It is brought up once, and only where everything shows that nobody
//! ever chose. A change is for the network that is on right now, it is tried
//! out before it is called done, and it can be taken back.

use crate::core::exec::situation::Place as Runs;
use crate::t;

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;

/// On the shelf once it was brought up.
const BROUGHT_UP: &str = "encrypted dns";
const AN_HOUR: u64 = 3600;

pub(super) const YES: &str = "encrypt my DNS";
pub(super) const NO: &str = "leave my DNS alone";
pub(super) const MORE: &str = "tell me more about encrypted DNS";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Provider {
    name: &'static str,
    /// Other words for it.
    called: &'static [&'static str],
    /// What its certificate says, so that nobody else can answer for it.
    proves: &'static str,
    at: [&'static str; 2],
    at_v6: [&'static str; 2],
}

const PROVIDERS: &[Provider] = &[
    Provider {
        name: "Cloudflare",
        called: &[
            "cloudflare",
            "cloudfare",
            "cloudflares",
            "1.1.1.1",
            "1.0.0.1",
        ],
        proves: "cloudflare-dns.com",
        at: ["1.1.1.1", "1.0.0.1"],
        at_v6: ["2606:4700:4700::1111", "2606:4700:4700::1001"],
    },
    Provider {
        name: "Quad9",
        called: &["quad9", "quad", "9.9.9.9"],
        proves: "dns.quad9.net",
        at: ["9.9.9.9", "149.112.112.112"],
        at_v6: ["2620:fe::fe", "2620:fe::9"],
    },
    Provider {
        name: "Google",
        called: &["google", "googles", "8.8.8.8", "8.8.4.4"],
        proves: "dns.google",
        at: ["8.8.8.8", "8.8.4.4"],
        at_v6: ["2001:4860:4860::8888", "2001:4860:4860::8844"],
    },
    Provider {
        name: "AdGuard",
        called: &["adguard"],
        proves: "dns.adguard-dns.com",
        at: ["94.140.14.14", "94.140.15.15"],
        at_v6: ["2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// `sure` when they were told what it replaces.
    Encrypt {
        with: &'static Provider,
        sure: bool,
    },
    /// Whatever the network says, like a new computer.
    Usual,
    Which,
    More,
    LeaveIt,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '.'))
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if !has(&["dns", "doh", "dot"]) || has(&["doh", "dot"]) && !has(&["dns"]) {
        return None;
    }
    // Something for the person who looks after a server or a cache.
    if words.len() > 16 || has(&["flush", "clear", "cache", "record", "records", "server's"]) {
        return None;
    }
    let with = PROVIDERS.iter().find(|p| has(p.called));
    let cloudflare = &PROVIDERS[0];
    let first = words.iter().find(|w| !CHATTER.contains(w)).copied();
    let private = has(&[
        "encrypt",
        "encrypted",
        "encrypting",
        "encryption",
        "secure",
        "private",
        "safer",
        "tls",
        "https",
        "doh",
        "dot",
    ]);
    if has(&["more", "explain", "mean", "means", "work", "works"])
        || low.contains("what is encrypted")
        || low.contains("what's encrypted")
        || low.contains("why would")
        || low.contains("why should")
    {
        return private.then_some(Wish::More);
    }
    if has(&["leave", "keep", "don't", "dont", "not"]) {
        return Some(Wish::LeaveIt);
    }
    let asks = [
        "what", "what's", "whats", "which", "who", "who's", "is", "are", "am", "do", "does",
    ];
    if first.is_some_and(|w| asks.contains(&w)) || low.starts_with("am i") {
        // "What is DNS" is about the word.
        let theirs = has(&[
            "my", "i", "we", "our", "using", "this", "computer", "set", "now",
        ]);
        return (theirs || private).then_some(Wish::Which);
    }
    let away = has(&[
        "normal",
        "usual",
        "default",
        "original",
        "automatic",
        "automatically",
        "router",
        "router's",
        "network",
        "network's",
        "provider's",
        "reset",
    ]);
    let stops = has(&[
        "stop",
        "off",
        "disable",
        "remove",
        "undo",
        "without",
        "unencrypted",
    ]);
    if with.is_none() && away || stops {
        return Some(Wish::Usual);
    }
    let sure = has(&["replace", "anyway"]);
    if let Some(with) = with {
        return Some(Wish::Encrypt { with, sure });
    }
    private.then_some(Wish::Encrypt {
        with: cloudflare,
        sure,
    })
}

/// What the computer says about it, each line as "name=value".
const LOOK: &str = r#"d=$(ip route show default 2>/dev/null | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -n 1)
u=$(nmcli -g GENERAL.CON-UUID device show "$d" 2>/dev/null)
echo "device=$d"; echo "connection=$u"
echo "resolver=$(systemctl is-active systemd-resolved)"
echo "file=$(readlink -f /etc/resolv.conf)"
echo "online=$(nmcli networking connectivity 2>/dev/null)"
echo "up=$(cut -d. -f1 /proc/uptime)"
echo "chosen=$(cat /etc/systemd/resolved.conf /etc/systemd/resolved.conf.d/*.conf /run/systemd/resolved.conf.d/*.conf 2>/dev/null | grep -cE '^ *(DNS|Domains|DNSOverTLS|DNSSEC) *=')"
echo "manager=$(cat /etc/NetworkManager/NetworkManager.conf /etc/NetworkManager/conf.d/*.conf 2>/dev/null | grep -cE '^ *(dns|rc-manager|servers) *=')"
echo "others=$(systemctl is-active dnsmasq unbound dnscrypt-proxy stubby named bind9 AdGuardHome pihole-FTL cloudflared tailscaled 2>/dev/null | grep -cx active)"
echo "managed=$(ls -d /etc/sssd/sssd.conf /etc/krb5.keytab /etc/opt/chrome/policies/managed /etc/firefox/policies/policies.json 2>/dev/null | wc -l)"
nmcli -t -f TYPE connection show --active 2>/dev/null | sed 's/^/kind=/'
[ -z "$u" ] || nmcli -t -f connection,ipv4,ipv6,802-1x,IP4,IP6 connection show "$u" 2>/dev/null | sed 's/:/=/'"#;

#[derive(Debug, Default)]
struct Found(Vec<(String, String)>);

/// Why it isn't plainly the way a new computer has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    /// On this computer, for this network.
    Here,
    /// By a program or a setting for the whole computer.
    ForAll,
    Vpn,
    Work,
    /// The router hands out something that somebody put there.
    Router,
}

impl Found {
    fn read(said: &str) -> Self {
        let lines = said.lines().filter_map(|line| line.split_once('='));
        Self(
            lines
                .map(|(name, value)| (name.trim().to_string(), value.trim().replace("\\:", ":")))
                .collect(),
        )
    }

    fn get(&self, name: &str) -> &str {
        let found = self.0.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, value)| value)
    }

    fn all<'a>(&'a self, start: &'a str) -> impl Iterator<Item = &'a str> {
        let named = self.0.iter().filter(move |(n, _)| n.starts_with(start));
        named.map(|(_, value)| value.as_str())
    }

    fn number(&self, name: &str) -> u64 {
        self.get(name).parse().unwrap_or(0)
    }

    fn can_be_changed(&self) -> bool {
        !self.get("connection").is_empty()
            && self.get("resolver") == "active"
            && self.get("file").starts_with("/run/systemd/resolve/")
    }

    fn encrypted(&self) -> bool {
        self.get("connection.dns-over-tls").starts_with('2')
    }

    fn provider(&self) -> Option<&'static Provider> {
        let set = self.get("ipv4.dns");
        PROVIDERS.iter().find(|p| set.contains(p.at[0]))
    }

    /// Who answers the lookups now.
    fn servers(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.all("IP4.DNS").chain(self.all("IP6.DNS")).collect();
        all.retain(|server| !server.is_empty());
        all
    }

    fn chosen(&self) -> Option<Chosen> {
        let unset = |name: &str| matches!(self.get(name), "" | "--" | "0" | "-1" | "no");
        let plain = |name: &str| unset(name) || self.get(name).starts_with("-1 ");
        let kinds: Vec<&str> = self.all("kind").collect();
        let known = [
            "802-3-ethernet",
            "802-11-wireless",
            "loopback",
            "bridge",
            "gsm",
        ];
        if kinds.iter().any(|kind| !known.contains(kind)) {
            return Some(Chosen::Vpn);
        }
        if self.number("managed") > 0 || !unset("802-1x.eap") {
            return Some(Chosen::Work);
        }
        let own = [
            "connection.dns-over-tls",
            "ipv4.dns",
            "ipv4.dns-search",
            "ipv4.dns-priority",
            "ipv4.ignore-auto-dns",
            "ipv6.dns",
            "ipv6.dns-search",
            "ipv6.dns-priority",
            "ipv6.ignore-auto-dns",
        ];
        if !own.iter().all(|name| plain(name)) {
            return Some(Chosen::Here);
        }
        if ["chosen", "manager", "others"]
            .iter()
            .any(|n| self.number(n) > 0)
        {
            return Some(Chosen::ForAll);
        }
        // A name for the home network is what routers come with. Any other one
        // is there for a reason. So is a public address: routers and providers
        // hand out their own.
        let usual = [
            "lan",
            "home",
            "local",
            "localdomain",
            "home.arpa",
            "fritz.box",
            "router",
        ];
        let domains = || self.all("IP4.DOMAIN").chain(self.all("IP6.DOMAIN"));
        let picked = |server: &&str| PROVIDERS.iter().any(|p| p.at.contains(server));
        if domains().any(|d| !d.is_empty() && !usual.contains(&d))
            || self.servers().iter().any(picked)
        {
            return Some(Chosen::Router);
        }
        None
    }

    /// The commands that put this network back to how it is now.
    fn way_back(&self) -> Vec<String> {
        let id = self.get("connection");
        let kept = |name: &str| match self.get(name) {
            "--" => String::new(),
            value => value.split(' ').next().unwrap_or("").to_string(),
        };
        let fields = [
            "ipv4.dns",
            "ipv4.ignore-auto-dns",
            "ipv6.dns",
            "ipv6.ignore-auto-dns",
            "connection.dns-over-tls",
        ];
        let set: Vec<String> = fields
            .iter()
            .map(|name| format!("{name} '{}'", kept(name)))
            .collect();
        vec![
            format!("nmcli connection modify {id} {}", set.join(" ")),
            self.apply(),
        ]
    }

    fn apply(&self) -> String {
        format!("nmcli device reapply '{}'", self.get("device"))
    }

    fn encrypt(&self, with: &Provider) -> Vec<String> {
        let id = self.get("connection");
        let named = |at: &[&str]| {
            let all: Vec<String> = at.iter().map(|a| format!("{a}#{}", with.proves)).collect();
            all.join(",")
        };
        let six = match self.get("IP6.GATEWAY") {
            "" | "--" => String::new(),
            _ => named(&with.at_v6),
        };
        vec![
            format!(
                "nmcli connection modify {id} ipv4.dns '{}' ipv4.ignore-auto-dns yes \
                 ipv6.dns '{six}' ipv6.ignore-auto-dns yes connection.dns-over-tls 2",
                named(&with.at)
            ),
            self.apply(),
        ]
    }
}

/// Really asks a server, and says whether that went encrypted.
const TRY: &str = "for i in 1 2 3; do resolvectl query --cache=no example.com 2>/dev/null | \
                   grep -q 'encrypted transport: yes' && exit 0; sleep 1; done; exit 1";

impl Assistant {
    fn lookups_now(&self) -> Found {
        Found::read(&self.look_up(LOOK).stdout)
    }

    /// For the hello, once ever: nobody chose anything about it, they have
    /// been online for a while, and nothing about this is unclear.
    pub(super) fn dns_nobody_chose(&self) -> Option<&'static str> {
        if self.was_offered(BROUGHT_UP) {
            return None;
        }
        // From inside of a virtual machine nobody can see what is around it.
        if matches!((self.parts.situation)().place, Runs::VirtualMachine(_)) {
            return None;
        }
        let found = self.lookups_now();
        let settled = found.number("up") >= AN_HOUR && found.get("online") == "full";
        if !settled || !found.can_be_changed() || found.chosen().is_some() {
            return None;
        }
        self.offers_once(BROUGHT_UP)
            .then(|| t!("dns.nobody_chose_it"))
    }

    pub(super) fn dns(&mut self, wish: Wish) -> Reply {
        match wish {
            Wish::LeaveIt => {
                self.offers_once(BROUGHT_UP);
                return Reply::say(t!("dns.it_stays"));
            }
            Wish::More => {
                return Reply::say(t!("dns.more")).choice(t!("dns.encrypt_it"), YES);
            }
            _ => {}
        }
        let found = self.lookups_now();
        if !found.can_be_changed() {
            return Reply::sorry(t!("dns.i_cant_from_here"));
        }
        match wish {
            Wish::Which => self.which_dns(&found),
            Wish::Usual => self.usual_dns(&found),
            Wish::Encrypt { with, sure } => self.encrypt_dns(&found, with, sure),
            Wish::LeaveIt | Wish::More => unreachable!(),
        }
    }

    fn which_dns(&self, found: &Found) -> Reply {
        if let Some(with) = found.provider().filter(|_| found.encrypted()) {
            return Reply::say(t!("dns.encrypted_through", who = with.name))
                .choice(t!("dns.back_to_usual"), "use the normal DNS");
        }
        let servers = found.servers().join(", ");
        let reply = match found.chosen() {
            None | Some(Chosen::Router) => t!("dns.the_network_chose", servers = servers),
            Some(why) => t!("dns.it_was_chosen", servers = servers, why = said(why),),
        };
        Reply::say(reply).choice(t!("dns.encrypt_it"), YES)
    }

    fn usual_dns(&mut self, found: &Found) -> Reply {
        if found.chosen() != Some(Chosen::Here) {
            return Reply::say(t!("dns.its_the_usual_already"));
        }
        let id = found.get("connection");
        let commands = [
            format!(
                "nmcli connection modify {id} ipv4.dns '' ipv4.ignore-auto-dns no \
                 ipv6.dns '' ipv6.ignore-auto-dns no connection.dns-over-tls default"
            ),
            found.apply(),
        ];
        if !commands.iter().all(|c| self.run_quietly(c).success()) {
            return Reply::sorry(t!("dns.i_couldnt_change_it"));
        }
        let says = t!("dns.the_network_chooses_again");
        self.remember_change(says, "DNS".into(), Vec::new(), found.way_back())
    }

    fn encrypt_dns(&mut self, found: &Found, with: &'static Provider, sure: bool) -> Reply {
        self.offers_once(BROUGHT_UP);
        if found.encrypted() && found.provider() == Some(with) {
            return Reply::say(t!("dns.encrypted_through", who = with.name));
        }
        // Something that I put there myself is nobody's purpose.
        let mine = found.encrypted() && found.provider().is_some();
        if let Some(why) = found.chosen().filter(|_| !sure && !mine) {
            let ask = t!("dns.somebody_chose", why = said(why), who = with.name);
            let say = format!("replace my DNS with {}", with.name);
            return Reply::ask_back(ask).choice(t!("dns.replace_it"), say);
        }
        let done = found
            .encrypt(with)
            .iter()
            .all(|command| self.run_quietly(command).success());
        if !done || !self.run_quietly(TRY).success() {
            for command in found.way_back() {
                self.run_quietly(&command);
            }
            return Reply::sorry(match done {
                true => t!("dns.this_network_lets_none_through", who = with.name),
                false => t!("dns.i_couldnt_change_it").to_string(),
            });
        }
        let says = t!("dns.is_encrypted_now", who = with.name);
        self.remember_change(&says, "DNS".into(), Vec::new(), found.way_back())
    }
}

/// Fits after "because".
fn said(why: Chosen) -> &'static str {
    match why {
        Chosen::Here => t!("dns.because_here"),
        Chosen::ForAll => t!("dns.because_for_all"),
        Chosen::Vpn => t!("dns.because_vpn"),
        Chosen::Work => t!("dns.because_work"),
        Chosen::Router => t!("dns.because_router"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: &str = "device=wlp2s0\nconnection=0f-1\nresolver=active\n\
        file=/run/systemd/resolve/stub-resolv.conf\nonline=full\nup=7200\nchosen=0\nmanager=0\n\
        others=0\nmanaged=0\nkind=802-11-wireless\nkind=loopback\n\
        connection.dns-over-tls=-1 (default)\nipv4.dns=\nipv4.dns-search=\nipv4.dns-priority=0\n\
        ipv4.ignore-auto-dns=no\nipv6.dns=\nipv6.dns-search=\nipv6.dns-priority=0\n\
        ipv6.ignore-auto-dns=no\nIP4.DNS[1]=192.168.1.1\nIP4.DOMAIN[1]=lan\nIP4.GATEWAY=192.168.1.1";

    #[test]
    fn only_a_computer_that_nobody_set_up_counts_as_untouched() {
        assert_eq!(Found::read(NEW).chosen(), None);
        for (was, is, why) in [
            ("ipv4.dns=\n", "ipv4.dns=10.0.0.5\n", Chosen::Here),
            ("kind=loopback", "kind=wireguard", Chosen::Vpn),
            ("kind=loopback", "kind=tun", Chosen::Vpn),
            ("managed=0", "managed=1", Chosen::Work),
            ("chosen=0", "chosen=1", Chosen::ForAll),
            ("others=0", "others=1", Chosen::ForAll),
            ("[1]=lan", "[1]=corp.example", Chosen::Router),
            ("DNS[1]=192.168.1.1", "DNS[1]=9.9.9.9", Chosen::Router),
            ("-1 (default)", "1 (opportunistic)", Chosen::Here),
            ("dns-priority=0", "dns-priority=-50", Chosen::Here),
        ] {
            let changed = NEW.replacen(was, is, 1);
            assert_ne!(changed, NEW, "{was}");
            assert_eq!(Found::read(&changed).chosen(), Some(why), "{is}");
        }
    }

    #[test]
    fn the_way_back_is_how_it_was() {
        let set = NEW
            .replacen("ipv4.dns=\n", "ipv4.dns=10.0.0.5,10.0.0.6\n", 1)
            .replacen("ipv4.ignore-auto-dns=no", "ipv4.ignore-auto-dns=yes", 1);
        let back = Found::read(&set).way_back();
        assert_eq!(
            back[0],
            "nmcli connection modify 0f-1 ipv4.dns '10.0.0.5,10.0.0.6' ipv4.ignore-auto-dns 'yes' \
             ipv6.dns '' ipv6.ignore-auto-dns 'no' connection.dns-over-tls '-1'"
        );
        assert_eq!(back[1], "nmcli device reapply 'wlp2s0'");
    }

    #[test]
    fn what_is_asked_about_it() {
        let encrypt = |at: usize| {
            Some(Wish::Encrypt {
                with: &PROVIDERS[at],
                sure: false,
            })
        };
        for (text, wish) in [
            (YES, encrypt(0)),
            (NO, Some(Wish::LeaveIt)),
            (MORE, Some(Wish::More)),
            ("use cloudflare for dns", encrypt(0)),
            ("switch my dns to quad9", encrypt(1)),
            ("make my dns private please", encrypt(0)),
            ("set the dns to 8.8.8.8", encrypt(2)),
            ("i want encrypted dns", encrypt(0)),
            ("what dns am i using", Some(Wish::Which)),
            ("is my dns encrypted?", Some(Wish::Which)),
            ("go back to the normal dns", Some(Wish::Usual)),
            ("stop using cloudflare dns", Some(Wish::Usual)),
            ("reset my dns", Some(Wish::Usual)),
            ("what is dns", None),
            ("flush the dns cache", None),
            ("open google", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
        let anyway = understand("replace my DNS with Cloudflare");
        assert!(matches!(anyway, Some(Wish::Encrypt { sure: true, .. })));
    }
}
