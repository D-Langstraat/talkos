//! A desktop with a memory: what TalkOS's part of the desktop does with its
//! spaces, for tests that want to see where everything ends up. It is there
//! when a test writes it into `.spaces`.

use super::*;
use serde_json::{json, Value};

const FILE: &str = ".spaces";

/// TalkOS on the first, Files on the second, and a third that someone made and
/// called School, with nothing on it.
pub fn three(home: &Path) {
    let start = json!({
        "here": 1,
        "spaces": [
            {"number": 1, "name": "", "kept": false},
            {"number": 2, "name": "", "kept": false},
            {"number": 3, "name": "School", "kept": true},
            {"number": 4, "name": "", "kept": false},
        ],
        "windows": [{"id": 7, "app": "Files", "desktop": 2}],
    });
    std::fs::write(home.join(FILE), start.to_string()).unwrap();
}

/// The desktops from left to right, as in "1*:TalkOS 2:Files 3 School".
pub fn seen(home: &Path) -> String {
    let now: Value =
        serde_json::from_str(&std::fs::read_to_string(home.join(FILE)).unwrap()).unwrap();
    let windows = now["windows"].as_array().unwrap();
    let all = now["spaces"].as_array().unwrap();
    let mut line = Vec::new();
    for (at, space) in all.iter().enumerate() {
        let number = space["number"].as_u64().unwrap();
        let mut on: Vec<&str> = windows
            .iter()
            .filter(|w| w["desktop"] == space["number"])
            .map(|w| w["app"].as_str().unwrap())
            .collect();
        on.sort_unstable();
        let here = now["here"] == space["number"];
        if at + 1 == all.len() && on.is_empty() && !here && space["kept"] == false {
            continue;
        }
        let star = if here { "*" } else { "" };
        let name = space["name"].as_str().unwrap();
        line.push(format!("{number}{star} {name}:{}", on.join("+")).replace(" :", ":"));
    }
    line.join(" ").trim_end_matches(':').to_string()
}

fn words(rest: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut one = String::new();
    let mut inside = false;
    let plain = rest.replace(r"'\''", "\u{1}");
    for c in plain.chars() {
        match c {
            '\'' => inside = !inside,
            ' ' if !inside => all.push(std::mem::take(&mut one)),
            c => one.push(c),
        }
    }
    all.push(one);
    let bare = |w: String| w.trim_matches('\u{1}').replace('\u{1}', "'");
    all.into_iter().map(bare).collect()
}

/// What the desktop answers, when a test has one of these.
pub fn answer(home: &Path, command: &str) -> Option<Outcome> {
    let file = home.join(FILE);
    let mut now: Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).unwrap();
    let opened = command.contains("gio ").then(|| {
        let app = [
            ("firefox", "Firefox"),
            ("spotify", "Spotify"),
            ("code_code", "VS Code"),
        ];
        let app = app.iter().find(|(id, _)| command.contains(id));
        app.map_or("Files", |(_, name)| name)
    });
    let out = match (opened, command.split_once("org.talkos.Desktop.")) {
        (Some(app), _) => {
            let id = 100 + now["windows"].as_array()?.len();
            let awaited = now.as_object_mut()?.remove("next");
            let to = awaited.unwrap_or(now["here"].clone());
            let new = json!({"id": id, "app": app, "desktop": to});
            now["windows"].as_array_mut()?.insert(0, new);
            String::new()
        }
        (None, Some((_, rest))) => {
            let (what, rest) = rest.split_once(" \"$key\"")?;
            called(&mut now, what, &words(rest.trim()))?
        }
        _ => return None,
    };
    tidy(&mut now);
    std::fs::write(&file, now.to_string()).unwrap();
    Some(Outcome {
        exit_code: Some(0),
        stdout: out,
        ..Outcome::default()
    })
}

fn is_empty(now: &Value, number: &Value) -> bool {
    let windows = now["windows"].as_array().unwrap();
    // TalkOS itself is on the first.
    *number != json!(1) && !windows.iter().any(|w| w["desktop"] == *number)
}

/// What the desktop does by itself: empty ones go, and one waits at the end.
fn tidy(now: &mut Value) {
    let all = now["spaces"].as_array().unwrap().clone();
    let last = all.len() - 1;
    let stays = |at: usize, space: &Value| {
        let used = space["kept"] == true
            || !is_empty(now, &space["number"])
            || space["number"] == now["here"];
        used || at == last
    };
    let mut kept: Vec<Value> = Vec::new();
    for (at, space) in all.iter().enumerate() {
        if stays(at, space) {
            kept.push(space.clone());
        }
    }
    let end = kept.last().unwrap().clone();
    if end["kept"] == true || !is_empty(now, &end["number"]) || kept.len() == 1 {
        let number = free(&kept);
        kept.push(json!({"number": number, "name": "", "kept": false}));
    }
    now["spaces"] = json!(kept);
}

fn free(all: &[Value]) -> u64 {
    (1..)
        .find(|n| !all.iter().any(|s| s["number"] == json!(n)))
        .unwrap()
}

fn called(now: &mut Value, what: &str, args: &[String]) -> Option<String> {
    let all = now["spaces"].as_array()?.clone();
    let at = |number: &str| {
        let number: u64 = number.parse().ok()?;
        all.iter().position(|s| s["number"] == json!(number))
    };
    let last = all.len() - 1;
    let spare = |at: usize| {
        at == last
            && all[at]["kept"] == false
            && is_empty(now, &all[at]["number"])
            && all[at]["number"] != now["here"]
    };
    let in_use = all.len() - usize::from(spare(last));
    let place = |said: &str| match said.split_once(' ') {
        Some(("before", n)) => at(n),
        Some((_, n)) => at(n).map(|at| at + 1),
        None if said == "start" => Some(0),
        None => Some(in_use),
    };
    let here = all.iter().position(|s| s["number"] == now["here"])?;
    let which = |said: &str| match said {
        "here" => Some(here),
        "next" => Some(here + 1).filter(|at| *at <= last),
        "previous" => here.checked_sub(1),
        "other" => Some(if here > 0 { here - 1 } else { 1 }),
        "new" => Some(last),
        n => at(n),
    };
    Some(match what {
        "State" => {
            let mut state = now.clone();
            state["desktops"] = json!(all.len());
            state["grows"] = json!(true);
            state["screens"] = json!([[1920, 1080]]);
            for (i, space) in state["spaces"].as_array_mut()?.iter_mut().enumerate() {
                space["spare"] = json!(spare(i));
                space["home"] = json!(space["number"] == json!(1));
            }
            format!("('{}',)\n", state.to_string().replace('\'', r"\'"))
        }
        "Windows" => {
            let line = |w: &Value| {
                let app = w["app"].as_str().unwrap();
                format!("(uint64 {}, '{app}', '{app}', '')", w["id"])
            };
            let lines: Vec<String> = now["windows"].as_array()?.iter().map(line).collect();
            match lines.is_empty() {
                true => "(@a(tsss) [],)\n".into(),
                false => format!("([{}],)\n", lines.join(", ")),
            }
        }
        "Workspace" => match which(&args[0]) {
            Some(to) => {
                now["here"] = all[to]["number"].clone();
                format!("(uint32 {},)\n", now["here"])
            }
            None => "(uint32 0,)\n".into(),
        },
        // The next window that opens belongs there.
        "Send" if args[0] == "0" => {
            let number: u64 = args[1].split(' ').next()?.parse().ok()?;
            now["next"] = json!(number);
            format!("(uint32 0, uint32 {number}, uint32 {})\n", now["here"])
        }
        "Send" => {
            let to = which(&args[1]).unwrap_or(last);
            let number = all[to]["number"].clone();
            let id: u64 = args[0].parse().ok()?;
            let windows = now["windows"].as_array_mut()?;
            let window = windows.iter_mut().find(|w| w["id"] == json!(id))?;
            let was = std::mem::replace(&mut window["desktop"], number.clone());
            format!("(uint32 {was}, uint32 {number}, uint32 {})\n", now["here"])
        }
        "Desktops" => {
            let number = change(now, &all, args, in_use, &at, &place).unwrap_or(0);
            format!("(uint32 {number},)\n")
        }
        "Act" => "(true,)\n".into(),
        _ => return None,
    })
}

fn change(
    now: &mut Value,
    all: &[Value],
    args: &[String],
    in_use: usize,
    at: &dyn Fn(&str) -> Option<usize>,
    place: &dyn Fn(&str) -> Option<usize>,
) -> Option<u64> {
    let mut new = all.to_vec();
    let (which, value) = (args[1].as_str(), args[2].as_str());
    let number = match args[0].as_str() {
        "make" => {
            let to = place(which)?;
            let number = free(&all[..in_use]);
            let made = json!({"number": number, "name": value, "kept": true});
            if in_use < all.len() {
                new.pop();
            }
            new.insert(to, made);
            if args[3] == "true" {
                now["here"] = json!(number);
            }
            number
        }
        "rename" => {
            new[at(which)?]["name"] = json!(value);
            new[at(which)?]["kept"] = json!(true);
            which.parse().ok()?
        }
        "close" => {
            let gone = at(which).filter(|at| *at < in_use && in_use > 1)?;
            let beside = all[if gone > 0 { gone - 1 } else { 1 }]["number"].clone();
            for window in now["windows"].as_array_mut()? {
                if window["desktop"] == all[gone]["number"] {
                    window["desktop"] = beside.clone();
                }
            }
            if now["here"] == all[gone]["number"] {
                now["here"] = beside;
            }
            new.remove(gone);
            which.parse().ok()?
        }
        "move" => {
            let (from, to) = (at(which)?, place(value)?);
            let one = new.remove(from);
            new.insert(if to > from { to - 1 } else { to }, one);
            which.parse().ok()?
        }
        "for" => {
            for one in &mut new {
                if one["role"] == json!(value) {
                    one["role"] = json!("");
                }
            }
            new[at(which)?]["role"] = json!(if value == "none" { "" } else { value });
            which.parse().ok()?
        }
        "swap" => {
            new.swap(at(which)?, at(value)?);
            which.parse().ok()?
        }
        _ => return None,
    };
    now["spaces"] = json!(new);
    Some(number)
}

fn after(said: &[&str]) -> (String, Vec<Reply>) {
    let mut s = setup(&[]);
    three(&s.home);
    let replies = said.iter().map(|text| s.say(text)).collect();
    (seen(&s.home), replies)
}

const START: &str = "1*: 2:Files 3 School";

#[test]
fn a_new_desktop_comes_where_it_was_asked_for() {
    assert_eq!(after(&[]).0, START);
    let (now, replies) = after(&["create a new desktop to the left"]);
    assert_eq!(now, "4: 1*: 2:Files 3 School");
    let text = &replies[0].text;
    assert_eq!(
        text,
        "Made one to the left, called Desktop 4. Rename it any time."
    );
    let (now, _) = after(&[
        "make a new desktop after desktop 1 called Garden",
        "undo that",
    ]);
    assert_eq!(now, START);
    let (now, _) = after(&["make a new desktop called Garden", "go there"]);
    assert_eq!(now, "1: 2:Files 3 School: 4* Garden");
    let (now, _) = after(&["add a desktop for taxes and take me there"]);
    assert_eq!(now, "1: 2:Files 3 School: 4* Taxes");
}

#[test]
fn a_desktop_gets_a_name_and_loses_it() {
    let (now, _) = after(&["rename desktop 2 to Garden"]);
    assert_eq!(now, "1*: 2 Garden:Files 3 School");
    let (now, _) = after(&["rename desktop 2", "Music"]);
    assert_eq!(now, "1*: 2 Music:Files 3 School");
    let (now, _) = after(&["make a new desktop", "call it Garden"]);
    assert_eq!(now, "1*: 2:Files 3 School: 4 Garden");
    let (now, _) = after(&["rename desktop 2 to Garden", "undo that"]);
    assert_eq!(now, START);
    let (now, replies) = after(&["rename desktop 2 to school"]);
    assert_eq!(now, START);
    assert!(!replies[0].ok);
}

#[test]
fn no_window_closes_with_its_desktop() {
    let (now, replies) = after(&["close desktop 2"]);
    assert_eq!(now, "1*:Files 3 School");
    assert_eq!(
        replies[0].text,
        "Closed Desktop 2. Its window is on desktop 1 now."
    );
    let (now, _) = after(&["close desktop 2", "undo that"]);
    assert_eq!(now, START);
    let (now, _) = after(&["close the empty desktops"]);
    assert_eq!(now, "1*: 2:Files");
}

#[test]
fn an_app_opens_on_the_desktop_they_named() {
    let (now, replies) = after(&["open firefox on desktop 2"]);
    assert_eq!(now, "1: 2*:Files+Firefox 3 School");
    assert_eq!(replies[0].text, "Firefox is on desktop 2.");
    let (now, _) = after(&["open firefox on the school desktop but stay here"]);
    assert_eq!(now, "1*: 2:Files 3 School:Firefox");
    let (now, _) = after(&["open files on the school desktop"]);
    assert_eq!(now, "1: 3* School:Files");
    let (now, _) = after(&["open firefox on a new desktop"]);
    assert_eq!(now, "1: 2:Files 3 School: 4*:Firefox");
    let (now, _) = after(&[
        "from now on stay here when you open something on another desktop",
        "open firefox on desktop 2",
    ]);
    assert_eq!(now, "1*: 2:Files+Firefox 3 School");
}

#[test]
fn the_list_shows_what_is_on_each() {
    let (now, replies) = after(&["list the desktops"]);
    assert_eq!(now, START);
    let lines: Vec<&str> = replies[0]
        .choices
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "Desktop 1: Smart Terminal, you're here",
            "Desktop 2: Files",
            "School (desktop 3): nothing open"
        ]
    );
    let (now, _) = after(&["swap desktop 1 and desktop 2"]);
    assert_eq!(now, "2:Files 1*: 3 School");
    let (now, _) = after(&["move the school desktop to the far left"]);
    assert_eq!(now, "3 School: 1*: 2:Files");
}

/// Right, not understood, something else than was asked for.
fn people(file: &str, tell: bool) -> [usize; 3] {
    let mut score = [0; 3];
    for (said, wish) in file.lines().filter_map(|line| line.split_once('\t')) {
        let said: Vec<&str> = said.split(" // ").collect();
        let (now, replies) = after(&said);
        let last = replies.last().unwrap();
        let (meant, answers) = match wish {
            "NOTHING" => (START.to_string(), None),
            wish => {
                let wish: Vec<&str> = wish.split(" // ").collect();
                let (meant, replies) = after(&wish);
                (meant, replies.last().map(|r| r.text.clone()))
            }
        };
        let same = |s: &str| s.to_lowercase();
        let verdict = match same(&now) == same(&meant) {
            true if meant != START => 0,
            true if answers.is_none_or(|text| text == last.text) => 0,
            true => 1,
            false if now == START => 1,
            false => 2,
        };
        score[verdict] += 1;
        if tell && verdict > 0 {
            let what = ["", "not known", "SOMETHING ELSE"][verdict];
            println!("{what} {}  =>  {now} | {}", said.join(" // "), last.text);
        }
    }
    let [right, unknown, other] = score;
    println!("desktops: {right} right, {unknown} not known, {other} something else");
    score
}

#[test]
fn people_and_their_desktops() {
    let [_, unknown, other] = people(include_str!("../people/desktops.tsv"), true);
    assert_eq!((unknown, other), (0, 0));
}

#[test]
fn strangers_and_their_desktops() {
    let [_, _, other] = people(include_str!("../people/desktops_unseen.tsv"), false);
    assert!(other <= 3, "{other}");
}

/// What each of the three is for, by asking, and back.
#[test]
fn the_three_change_places_by_asking() {
    let mut s = setup(&[]);
    three(&s.home);
    let reply = s.say("open web pages on desktop 2 from now on");
    let offers = reply
        .choices
        .iter()
        .any(|c| c.say == "take your own desktop");
    assert!(!reply.ok && offers, "{reply:?}");
    let start = json!({
        "here": 1,
        "own": true,
        "spaces": [
            {"number": 3, "name": "Web", "kept": true, "role": "web"},
            {"number": 1, "name": "TalkOS", "kept": true, "role": "paco"},
            {"number": 2, "name": "Desktop", "kept": true, "role": "work"},
        ],
        "windows": [{"id": 7, "app": "Files", "desktop": 2}],
    });
    std::fs::write(s.home.join(FILE), start.to_string()).unwrap();
    let role = |s: &Setup, role: &str| -> String {
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(s.home.join(FILE)).unwrap()).unwrap();
        let all = now["spaces"].as_array().unwrap();
        let one = all.iter().find(|space| space["role"] == json!(role));
        one.map_or("", |space| space["name"].as_str().unwrap())
            .to_string()
    };
    let numbers = |s: &Setup, role: &str| {
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(s.home.join(FILE)).unwrap()).unwrap();
        let all = now["spaces"].as_array().unwrap().clone();
        all.iter().position(|space| space["role"] == json!(role))
    };
    assert!(s.say("swap the web and my desktop").ok);
    assert_eq!(
        (numbers(&s, "work"), numbers(&s, "web")),
        (Some(0), Some(2))
    );
    s.say("undo that");
    assert_eq!(
        (numbers(&s, "web"), numbers(&s, "work")),
        (Some(0), Some(2))
    );
    // The web beside the other work, for who needs both at once.
    let apart = "org.talkos.desktop web-apart";
    s.setting(apart, "true");
    let reply = s.say("i want my browser on the same desktop as my files");
    assert!(reply.ok && s.now(apart) == "false", "{reply:?}");
    s.say("undo that");
    assert_eq!(s.now(apart), "true");
    s.say("web pages should always open on the usual desktop");
    assert_eq!(role(&s, "web"), "Desktop");
    s.say("undo that");
    assert_eq!(role(&s, "web"), "Web", "{:?}", s.pretended());
    let reply = s.say("i want my apps on desktop 3");
    assert!(reply.ok && reply.text.contains("Web"), "{reply:?}");
    assert_eq!(role(&s, "work"), "Web");
    // His name on it, and another one by asking.
    let reply = s.say("go to the talkos desktop");
    assert!(reply.ok, "{reply:?}");
    assert!(s.say("rename the talkos desktop to Home").ok);
    assert_eq!(role(&s, "paco"), "Home");
    // In whatever order they like them.
    let order = |s: &Setup| -> Vec<String> {
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(s.home.join(FILE)).unwrap()).unwrap();
        let all = now["spaces"].as_array().unwrap();
        let name = |space: &Value| space["name"].as_str().unwrap().to_string();
        all.iter()
            .map(name)
            .filter(|name| !name.is_empty())
            .collect()
    };
    assert!(s.say("put your desktop on the far left").ok);
    assert_eq!(order(&s), ["Home", "Web", "Desktop"]);
    assert!(
        s.say("move your desktop to the right of the web desktop")
            .ok
    );
    assert_eq!(order(&s), ["Web", "Home", "Desktop"]);
    assert!(s.say("swap your desktop with desktop 2").ok);
    assert_eq!(order(&s), ["Web", "Desktop", "Home"]);
}
