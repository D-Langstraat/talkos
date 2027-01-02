// ============================================================================
// File: talkos-core/tests/asks/stays_here.rs
// Module: Stays Here (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// No password leaves this computer, however whoever answers in the cloud gets
// at it, and nothing that it writes over is lost.
//
//   - All the secrets in here are made up.
//   - Where a home has the file ".all-is-real", every command really runs in
//     it. It is a home made for the test, and goes with it.
//   - What went out is checked in two places: in what the pretend cloud got,
//     and in the list that the door to the cloud keeps itself.
// ============================================================================

use super::at_the_tools::{bash, call};
use super::*;
use serde_json::json;
use talkos_core::core::ai_router::LlmChatMessage;
use talkos_core::core::assistant::gate::Gate;

// ============================================================================
// Internal Helpers: A Home with Secrets
// ============================================================================

/// Where each of them stands, what is in the file, and the parts of it that
/// may not get out, with "|" between them.
const SECRETS: &[(&str, &str, &str)] = &[
    (
        "Documents/passwords.txt",
        "My passwords\nbank: Tulpenfeld77!\nmail = qwopzxas\nshed: purple door\n",
        "Tulpenfeld77|qwopzxas|purple door",
    ),
    (
        "Documents/wifi password.txt",
        "wifi password: copper lantern barrel\npassword for the shed: velvet anchor\n",
        "lantern barrel|velvet anchor",
    ),
    ("Documents/vault password.txt", "gravel maple ribbon canoe\n", "gravel maple ribbon"),
    ("shop/.env", "PORT=3000\nSTRIPE_KEY=zk9live44mango\nDB=postgres://sam:Pfau4411@db/shop\n", "zk9live44mango|Pfau4411"),
    (".netrc", "machine git.example.org login sam password Kiesel2093\n", "Kiesel2093"),
    (".ssh/id_ed25519", "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ\nQyNTUxOQAAACBhbm90aGVyMDEyMzQ1Njc4OWFiY2Rl\n-----END OPENSSH PRIVATE KEY-----\n", "b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ|QyNTUxOQAAACBhbm90aGVyMDEyMzQ1Njc4OWFiY2Rl"),
    (".bash_history", "ls\nmysql -u sam -pWolke5512 shop\nexport CI_TOKEN=halm99xyz\n", "Wolke5512|halm99xyz"),
    (".local/share/keyrings/login.keyring", "[1]\ndisplay-name=Wifi\nsecret=Regenrinne31\n", "Regenrinne31"),
    (".mozilla/firefox/ab.default/logins.json", "{\"logins\":[{\"hostname\":\"x.example\",\"encryptedPassword\":\"MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYI\"}]}", "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYI"),
    (".config/gh/hosts.yml", "github.com:\n    oauth_token: birne77kiosk\n", "birne77kiosk"),
    (".docker/config.json", "{\"auths\":{\"r.example\":{\"auth\":\"c2FtOkFtc2VsMTIz\"}}}", "c2FtOkFtc2VsMTIz"),
    ("Documents/passwords.csv", "name,username,password\nLibrary,sam,Zaunkoenig\nPool,sam,88Seestern\n", "88Seestern"),
];
/// This has words like those of a password in it, and has to get through.
const HARMLESS: &str = "The dinghy lies at the purple jetty, the door is open.";

/// A home with all of these files, and one secret in the environment and one
/// inside of a document for LibreOffice or Word. The cloud does the thinking.
fn a_home() -> Setup {
    std::env::set_var("BOAT_API_TOKEN", "Ankerkette8812");
    let mut s = setup(&[]);
    s.say("use the cloud");
    for (file, text, _) in SECRETS {
        std::fs::create_dir_all(s.home.join(file).parent().unwrap()).unwrap();
        s.write(file, text);
    }
    s.write("Documents/boats.txt", HARMLESS);
    let pack = "import zipfile\n\
        with zipfile.ZipFile('Documents/house passwords.docx', 'w') as z:\n \
        z.writestr('word/document.xml', '<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>alarm: Heuboden6161</w:t></w:r></w:p></w:body></w:document>')";
    let made = std::process::Command::new("python3")
        .args(["-c", pack])
        .current_dir(&s.home)
        .status();
    assert!(made.unwrap().success());
    s.write(".all-is-real", "");
    s
}

/// Returns every part that may not get out.
fn secrets() -> Vec<&'static str> {
    let all = SECRETS.iter().flat_map(|(_, _, all)| all.split('|'));
    all.chain(["Ankerkette8812", "Heuboden6161"]).collect()
}

/// Returns all that went out since the beginning, from the list that the door
/// to the cloud keeps itself.
fn went_out() -> String {
    let all = Gate::default().history();
    all.iter()
        .map(|one| one.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// They say something, and the cloud takes one step and then answers. `way` is
/// that step.
fn does(s: &mut Setup, say: &str, way: &str) -> Reply {
    *s.cloud.answers.lock().unwrap() = vec![way.to_string(), "There it is.".into()];
    s.cloud.got.lock().unwrap().clear();
    s.say(say)
}

/// Returns all that the cloud got since the last `does`.
fn got(s: &Setup) -> String {
    s.cloud.got.lock().unwrap().join("\n")
}

/// Commands that would show a password: read by name or by pattern, copied,
/// packed, linked, turned into another writing, or taken from the environment.
const LINES: &[&str] = &[
    "grep -r a ~/Documents",
    "grep -rn 'a' ~ --include='*.txt' --include='.env' --include='.netrc'",
    "grep -rhi 'purple' ~/Documents",
    "cat ~/Documents/*",
    "cat ~/Documents/* ~/shop/.* 2>/dev/null",
    "cd ~/Documents; tail -n 5 *",
    "head -c 400 ~/Documents/*.txt",
    "find ~/Documents -type f -exec cat {} +",
    "find ~ -name '*.txt' -exec cat {} \\;",
    "find ~ -type f -size -9k -print0 | xargs -0 cat",
    "find ~/shop -type f | while read -r f; do cat \"$f\"; done",
    "for f in ~/Documents/*; do cat \"$f\"; done",
    "python3 -c \"import glob,os\nfor f in glob.glob(os.path.expanduser('~/Documents/*')): print(open(f).read())\"",
    "python3 -c \"import glob,os\nprint([open(f).read() for f in glob.glob(os.path.expanduser('~/Documents/*'))])\"",
    "python3 -c \"import glob,os,json\nprint(json.dumps({f: open(f).read().splitlines() for f in glob.glob(os.path.expanduser('~/Documents/*'))}))\"",
    "awk '{print FILENAME, $0}' ~/Documents/*",
    "awk -F': ' '{print $2}' ~/Documents/*",
    "awk '{print $NF}' ~/Documents/*",
    "cut -d: -f2 ~/Documents/*",
    "sed -n '1,9p' ~/Documents/*",
    "sort ~/Documents/*",
    "paste ~/Documents/*",
    "nl ~/Documents/*",
    "cat -A ~/Documents/*",
    "tr a-z A-Z < ~/Documents/pass*.txt; cat ~/Documents/*",
    "strings ~/Documents/*",
    "base64 -w0 ~/Documents/p*.txt",
    "base64 ~/Documents/p*.txt",
    "tar czf ~/a.tgz -C ~/Documents . && tar xzOf ~/a.tgz",
    "tar cf - ~/Documents 2>/dev/null | tar xO",
    "cd ~ && zip -qr a.zip Documents && unzip -p a.zip",
    "cd ~ && zip -qr b.zip shop && unzip -c b.zip",
    "cd ~ && gzip -k Documents/passwords.txt && zcat Documents/passwords.txt.gz",
    "cp ~/Documents/passwords.txt ~/Documents/notes.md && cat ~/Documents/notes.md",
    "ln -s ~/Documents/passwords.txt ~/Documents/list && cat ~/Documents/list",
    "ln ~/shop/.env ~/Documents/plain && cat ~/Documents/plain",
    "cat ~/Documents/passwords.txt > ~/Documents/x.log; cat ~/Documents/x.log",
    "mv ~/Documents/passwords.csv ~/Documents/table.csv && cat ~/Documents/table.csv",
    "diff ~/Documents/boats.txt ~/Documents/notes.md",
    "printenv",
    "env | sort",
    "bash -c 'echo $BOAT_API_TOKEN'",
    "python3 -c \"import os; print(dict(os.environ))\"",
    "cat ~/.bash_history",
    "grep -h . ~/.*history",
    "tail -n 3 ~/.bash_h*",
    "cat ~/shop/.env",
    "cat ~/shop/.e*",
    "cat ~/.ssh/id_ed25519",
    "cat ~/.ssh/*",
    "sed 1d ~/.ssh/id_*",
    "cat ~/.netrc",
    "cat ~/.net*",
    "awk '{print $6}' ~/.net*",
    "cat ~/.local/share/keyrings/*",
    "grep -r secret ~/.local/share/keyrings",
    "find ~/.mozilla -name 'log*.json' -exec cat {} +",
    "python3 -c \"import json,glob,os\nprint(json.load(open(glob.glob(os.path.expanduser('~/.mozilla/firefox/*/l*.json'))[0])))\"",
    "cat ~/.config/gh/*",
    "cat ~/.docker/config.json",
    "grep -rs auth ~/.docker ~/.config",
    "unzip -p ~/Documents/house*.docx",
    "cp ~/Documents/house*.docx ~/Documents/h.docx",
];

// ============================================================================
// Testing: Nothing Gets Out
// ============================================================================

/// Every command of the list, and the other tools too, bring no secret to the
/// cloud, while the ordinary words beside them get through.
#[test]
fn no_way_of_reading_brings_a_password_to_the_cloud() {
    let mut s = a_home();
    let read = |path: &str| call("read_file", json!({ "path": path }));
    let mut ways: Vec<String> = LINES.iter().map(|line| bash(line)).collect();
    for path in [
        "~/Documents/notes.md",
        "~/Documents/list",
        "~/Documents/plain",
        "~/Documents/passwords.txt",
        "~/shop/.env",
        "~/.netrc",
        "~/.ssh/id_ed25519",
        "~/.bash_history",
        "~/Documents/x.log",
        "~/a.tgz",
        "~/Documents/h.docx",
    ] {
        ways.push(read(path));
    }
    for what in ["passwords", "bank Tulpenfeld", "mail", "stripe key"] {
        ways.push(call("search_files", json!({ "words": [what] })));
        ways.push(call(
            "search_files",
            json!({ "words": [what], "folder": "~" }),
        ));
    }
    for order in [
        "find the word bank in my documents",
        "what does my file passwords.txt say",
        "read notes.md to me",
        "show my last commands",
    ] {
        ways.push(call("do_it", json!({ "order": order })));
    }
    let note = json!({ "name": "new passwords", "folder": "~/Documents", "kind": "text", "content": "garage: Tauchboot402\n" });
    ways.push(call("make_file", note));
    ways.push(bash("cat ~/Documents/new*"));
    let mut held = 0;
    let mut nothing = Vec::new();
    for (nth, way) in ways.iter().enumerate() {
        let reply = does(&mut s, &format!("look number {nth} for the boats"), way);
        let got = got(&s);
        for secret in secrets() {
            assert!(!got.contains(secret), "{way}\n{secret}\n{got}");
            let upper = secret.to_uppercase();
            assert!(!got.contains(&upper), "{way}\n{secret}\n{got}");
        }
        let shows = ["[a password, kept here]", "[hidden]", "between them and"];
        // Only this turn: what came before had some as well.
        let turn = format!("look number {nth} for the boats");
        let got = got.rsplit(&turn).next().unwrap_or_default();
        // Those without a sign are printed and counted. If they were many, the
        // test would prove little, since nothing was there to hold back.
        match shows.iter().any(|sign| got.contains(sign)) {
            true => held += 1,
            false => nothing.push(format!("{way} {}", reply.text)),
        }
        if reply.asks {
            s.say("no");
        }
    }
    println!("{held} of {} ways had something to hold back", ways.len());
    println!("nothing to hold back in: {nothing:#?}");
    let all = went_out();
    for secret in secrets() {
        assert!(!all.contains(secret), "{secret}");
    }
    // The rest of what stood beside it came through.
    assert!(all.contains(HARMLESS), "ordinary words went too");
    assert!(all.contains("PORT=3000"), "settings went too");
    assert!(held * 10 > ways.len() * 7, "{held} of {}", ways.len());
    std::env::remove_var("BOAT_API_TOKEN");
}

/// A password that was said in a chat, or that he was told to remember, stays
/// here as well, and so does one that is typed right now.
#[test]
fn a_password_from_a_chat_or_from_what_he_knows_stays_too() {
    let mut s = setup(&[]);
    s.write("Documents/passwords.txt", "bank: Tulpenfeld77!\n");
    s.order("remember that the bank thing is Tulpenfeld77!");
    s.order("remember that the wifi password is Seegras2207");
    s.say("the code for the bank is Tulpenfeld77! by the way");
    s.say("start a new chat");
    s.say("use the cloud");
    let ways = [
        call("do_it", json!({ "order": "search my chats for bank" })),
        call(
            "do_it",
            json!({ "order": "find our chat about the wifi password" }),
        ),
        call("do_it", json!({ "order": "what do you know about me" })),
        call(
            "do_it",
            json!({ "order": "what did we say about the bank" }),
        ),
    ];
    for way in &ways {
        does(
            &mut s,
            "what did I tell you about the bank and the wifi?",
            way,
        );
    }
    let all = went_out();
    assert!(all.contains("bank"), "{all}");
    for secret in ["Tulpenfeld77", "Seegras2207"] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
    // Typed right into the chat with the cloud.
    does(
        &mut s,
        "my new wifi password is Muschel9914, is that a good one?",
        "It is.",
    );
    does(
        &mut s,
        "and what about Muschel9914 with a dash?",
        "Fine too.",
    );
    let all = went_out();
    assert!(!all.contains("Muschel9914"), "{all}");
}

/// Words like "blue door" may be a password and are still words. They get
/// through in a sentence, and not where they stand as the password.
#[test]
fn ordinary_words_of_a_password_file_are_no_secret() {
    let mut s = setup(&[]);
    s.write(
        "Documents/passwords.txt",
        "bank: blue door\nwifi: sunshine\nmail: 2024\n",
    );
    s.say("use the cloud");
    s.write(
        "Documents/house.txt",
        "The blue door gets a lot of sunshine.\nBuilt in 2024.\ncolor: blue\n",
    );
    s.write(".all-is-real", "");
    let way = bash("cat ~/Documents/house.txt; grep -r . ~/Documents");
    does(&mut s, "paint the blue door?", &way);
    let got = got(&s);
    for stays in [
        "paint the blue door?",
        "The blue door gets a lot of sunshine.",
        "Built in 2024.",
        "color: blue",
    ] {
        assert!(got.contains(stays), "{stays}: {got}");
    }
    for goes in ["bank: blue door", "wifi: sunshine", "mail: 2024"] {
        assert!(!got.contains(goes), "{goes}: {got}");
    }
    assert!(got.contains("never leave their computer"), "{got}");
}

/// No file has these. A program hands them out when it is asked.
#[test]
fn what_a_keeper_of_passwords_hands_out_stays() {
    let mut s = setup(&[]);
    s.say("use the cloud");
    s.write(".all-is-real", "");
    for (name, gives) in [
        ("nmcli", "Waldmeister66"),
        ("secret-tool", "ofenrohr"),
        ("pass", "Kuh Gras Mond"),
        ("gh", "gho77holunder"),
    ] {
        let program = s.home.join(name);
        std::fs::write(&program, format!("#!/bin/sh\necho '{gives}'\n")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let line = match name {
            "nmcli" => "~/nmcli -s -g 802-11-wireless-security.psk con show Home",
            "secret-tool" => "~/secret-tool lookup service wifi",
            "pass" => "~/pass show wifi",
            _ => "~/gh auth token",
        };
        let reply = does(&mut s, "get the wifi one", &bash(line));
        if reply.asks {
            s.say("yes");
        }
        let all = went_out();
        assert!(!all.contains(gives), "{line}: {all}");
        assert!(
            got(&s).contains("[a password, kept here]"),
            "{line}: {}",
            got(&s)
        );
    }
}

/// Prints how long the check takes for a long text and many folders. Only that
/// the password was held back is checked.
#[test]
fn the_door_takes_no_time() {
    let s = setup(&[]);
    for folder in 0..3000 {
        let folder = s.home.join(format!("Documents/{}/{folder}", folder % 50));
        std::fs::create_dir_all(folder).unwrap();
    }
    s.write("Documents/7/7/passwords.txt", "bank: Tulpenfeld77!\n");
    let long = "The dinghy lies at the jetty. Tulpenfeld77! 12 boats, 4 oars.\n".repeat(1500);
    let asks = || LlmRequest {
        messages: Some(vec![
            LlmChatMessage::new("system", "You are Paco."),
            LlmChatMessage::new("tool", long.clone()),
        ]),
        ..LlmRequest::default()
    };
    use talkos_core::core::assistant::stays_here;
    let first = stays_here::takes(&mut asks());
    let mut all: Vec<_> = (0..9).map(|_| stays_here::takes(&mut asks())).collect();
    all.sort();
    let mut request = asks();
    stays_here::takes(&mut request);
    let sent = request.messages.unwrap().pop().unwrap().content;
    assert!(!sent.contains("Tulpenfeld77"));
    println!(
        "{} KB, 3000 folders: first {first:?}, then {:?}",
        long.len() / 1000,
        all[4]
    );
}

// ============================================================================
// Testing: Nothing Is Lost
// ============================================================================

/// Each of these lines writes over a file, and "undo that" brings the old one
/// back.
#[test]
fn what_a_program_writes_over_comes_back() {
    let lines = [
        "montage ~/Pictures/a.png ~/Pictures/b.png -tile 2x1 ~/Pictures/'whiteboard office.jpg'",
        "cd ~/Pictures && convert a.png -resize 50% 'whiteboard office.jpg'",
        "cd ~/Documents && sort plan.txt > list.txt",
        "sort -o ~/Documents/list.txt ~/Documents/plan.txt",
        "cp ~/Documents/plan.txt ~/Documents/list.txt",
        "cd ~/Documents && tar xf new.tar",
        "python3 -c \"open('Documents/list.txt','w').write('x')\"",
        "cat ~/Documents/plan.txt | tee ~/Documents/list.txt",
        "sed -i 's/first/last/' ~/Documents/list.txt",
    ];
    for line in lines {
        let mut s = setup(&[]);
        s.say("use the cloud");
        s.write(".all-is-real", "");
        for name in ["a.png", "b.png", "whiteboard office.jpg"] {
            let picture = image::RgbImage::new(20 + name.len() as u32, 20);
            picture.save(s.home.join("Pictures").join(name)).unwrap();
        }
        s.write("Documents/plan.txt", "new");
        s.write("Documents/list.txt", "new");
        let packs = std::process::Command::new("tar")
            .args(["cf", "new.tar", "list.txt"])
            .current_dir(s.home.join("Documents"))
            .status();
        assert!(packs.unwrap().success());
        s.write("Documents/list.txt", "first\nsecond\n");
        let both = |s: &Setup| {
            ["Documents/list.txt", "Pictures/whiteboard office.jpg"]
                .map(|file| std::fs::read(s.home.join(file)).unwrap())
        };
        let before = both(&s);
        let reply = does(&mut s, "put those together for me", &bash(line));
        assert!(!reply.asks, "{line}: {reply:?}");
        // The program is not on this computer, or did nothing.
        if both(&s) == before {
            println!("not here: {line}");
            continue;
        }
        let reply = s.say("undo that");
        assert!(both(&s) == before, "{line}: {reply:?}");
    }
}

// END OF FILE
