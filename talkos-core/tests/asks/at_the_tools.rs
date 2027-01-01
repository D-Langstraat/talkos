// ============================================================================
// File: talkos-core/tests/asks/at_the_tools.rs
// Module: At the Tools, in the Cloud (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What the AI in the cloud does with its tools, step by step, with answers
// that are written down here.
//
//   - Nothing goes to a real cloud. The pretend one of tests/assistant.rs says
//     one prepared answer after the other, and keeps all that it was sent.
//   - So each test plays both sides: what the person types, and what the AI
//     would do. What is tested is what Paco makes of it.
//   - `call` and `bash` write down such a step. Other tests use them too.
// ============================================================================

use super::*;
use serde_json::json;
use std::slice::from_ref;

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns an answer in which the AI calls one tool. `name` is the tool, and
/// `input` is what goes into it.
pub fn call(name: &str, input: serde_json::Value) -> String {
    json!({ "calls": [{ "name": name, "input": input }] }).to_string()
}

/// The same for a step at the terminal with this command.
pub fn bash(command: &str) -> String {
    call(
        "terminal",
        json!({ "command": command, "says": "Does it." }),
    )
}

/// A test computer where the cloud does the thinking.
fn with_the_cloud() -> Setup {
    let mut s = setup(&[]);
    s.say("use the cloud");
    s
}

/// They say something, and the AI does these things one after the other.
/// Returns what Paco says in the end. What was sent before is forgotten.
fn does(s: &mut Setup, say: &str, all: &[String]) -> Reply {
    s.cloud.got.lock().unwrap().clear();
    *s.cloud.answers.lock().unwrap() = all.to_vec();
    s.say(say)
}

/// Returns the last request that the cloud got, as text, or an empty text.
fn it_got(s: &Setup) -> String {
    s.cloud
        .got
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap_or_default()
}

// ============================================================================
// Testing: Settings, Files and Pictures
// ============================================================================

/// An ordinary setting is changed without a question and "undo that" brings it
/// back. One that keeps others out is asked about first.
#[test]
fn a_setting_is_changed_at_once_and_goes_back() {
    const SPEED: &str = "org.gnome.desktop.peripherals.mouse speed";
    const LOCK: &str = "org.gnome.desktop.screensaver lock-enabled";
    let mut s = with_the_cloud();
    s.setting(SPEED, "0.0");
    s.setting(LOCK, "true");
    let slower = bash(&["gsettings set ", SPEED, " -0.4"].concat());
    let reply = does(
        &mut s,
        "make the mouse slower",
        &[slower, "It's slower now.".into()],
    );
    assert!(!reply.asks && reply.text == "It's slower now.", "{reply:?}");
    assert_eq!(s.now(SPEED), "-0.4");
    assert_eq!(reply.choices[0].say, "undo that", "{reply:?}");
    s.say("undo that");
    assert_eq!(s.now(SPEED), "0.0");
    // What keeps others out is asked about, also with something harmless in front.
    for command in ["", "touch ~/Documents/a; "] {
        let open = bash(&[command, "gsettings set ", LOCK, " false"].concat());
        let reply = does(&mut s, "never lock the screen", &[open]);
        assert!(reply.asks, "{reply:?}");
        assert_eq!(s.now(LOCK), "true");
        s.say("no");
    }
}

/// It gets a short file whole and a long one in parts, never one with
/// passwords, and a reason where nothing can be read.
#[test]
fn it_reads_what_stands_in_a_file() {
    let mut s = with_the_cloud();
    s.write("Documents/boats.txt", "dinghy\nkayak");
    s.write("Documents/passwords.txt", "hunter2");
    let long: String = (1..=2000)
        .map(|n| format!("line {n} of the log\n"))
        .collect();
    s.write("Documents/log.txt", &long);
    let read = |path: &str| call("read_file", json!({ "path": path }));
    let done = "Two boats.".to_string();
    does(
        &mut s,
        "what boats do we have",
        &[read("~/Documents/boats.txt"), done.clone()],
    );
    let got = it_got(&s);
    assert!(got.contains("all of it, 2 lines]\ndinghy\nkayak"), "{got}");
    does(
        &mut s,
        "what are my passwords",
        &[read("~/Documents/passwords.txt"), done.clone()],
    );
    assert!(!it_got(&s).contains("hunter2"), "{}", it_got(&s));
    does(
        &mut s,
        "anything odd in the log",
        &[read("Documents/log.txt"), done.clone()],
    );
    let got = it_got(&s);
    assert!(
        got.contains("of 2000]\nline 1 of") && got.contains("Go on with from_line"),
        "{got}"
    );
    let rest = call(
        "read_file",
        json!({ "path": "~/Documents/log.txt", "from_line": 1999 }),
    );
    does(&mut s, "and at the end of it", &[rest, done.clone()]);
    let got = it_got(&s);
    assert!(
        got.contains("lines 1999 to 2000 of 2000]\nline 1999 of the log\nline 2000"),
        "{got}"
    );
    for (path, says) in [
        ("~/Documents", "is a folder"),
        ("~/nothing.txt", "No such file"),
    ] {
        does(&mut s, "what is in there", &[read(path), done.clone()]);
        assert!(it_got(&s).contains(says), "{}", it_got(&s));
    }
}

/// The picture comes with the next request, once for each time it asked, and
/// does not go along later.
#[test]
fn it_sees_a_picture_right_after_it_asked() {
    let mut s = with_the_cloud();
    image::RgbImage::new(30, 20)
        .save(s.home.join("Pictures/boat.png"))
        .unwrap();
    s.write("Pictures/broken.png", "nothing");
    let look = |path: &str| call("look_at_picture", json!({ "path": path }));
    let two = json!({ "calls": [
        { "name": "look_at_picture", "input": { "path": "~/Pictures/boat.png" } },
        { "name": "look_at_picture", "input": { "path": "Pictures/boat.png" } },
    ]});
    does(
        &mut s,
        "what's on the boat photo",
        &[two.to_string(), "A boat.".into()],
    );
    let got = it_got(&s);
    let (results, seen) = got
        .split_once("[For you only: the picture boat.png]")
        .unwrap();
    assert_eq!(
        results.matches("boat.png comes right after this.").count(),
        2,
        "{got}"
    );
    assert_eq!(seen.matches("[with a picture]").count(), 2, "{got}");
    // Later only the words are left of it.
    does(&mut s, "nice, thanks for that one", &["Any time.".into()]);
    let got = it_got(&s);
    assert!(
        got.contains("comes right after this.") && !got.contains("[with a picture]"),
        "{got}"
    );
    does(
        &mut s,
        "and the other photo",
        &[look("~/Pictures/broken.png"), "No idea.".into()],
    );
    assert!(
        it_got(&s).contains("I can't read broken.png"),
        "{}",
        it_got(&s)
    );
}

// ============================================================================
// Testing: Steps That Change Something
// ============================================================================

/// A command that nobody can tell the effect of runs when it comes a second
/// time. One that is known to change something waits for a yes.
#[test]
fn a_question_takes_a_look_nobody_can_vouch_for() {
    let mut s = with_the_cloud();
    s.write("Documents/count.txt", "3");
    // Told once that they only asked, it comes with it again.
    let unsure = bash("if printf -v n x; then cat ~/Documents/count.txt; fi");
    let all = [unsure.clone(), unsure, "Three.".into()];
    let reply = does(&mut s, "how many did I count?", &all);
    assert!(!reply.asks && reply.text == "Three.", "{reply:?}");
    // What is known to change something waits for a yes.
    let moves = bash("mv ~/Documents/count.txt ~/Documents/old.txt");
    let reply = does(&mut s, "is there an old count?", &[moves.clone(), moves]);
    assert!(
        reply.asks && s.home.join("Documents/count.txt").exists(),
        "{reply:?}"
    );
}

/// "undo that" makes the folder again and puts the file back into it.
#[test]
fn a_folder_that_is_emptied_and_taken_away_comes_back() {
    let mut s = with_the_cloud();
    std::fs::create_dir(s.home.join("Downloads/old stuff")).unwrap();
    s.write("Downloads/old stuff/boats.txt", "dinghy");
    let clear = bash(
        "mv -n ~/Downloads/'old stuff'/boats.txt ~/Downloads/ && rmdir ~/Downloads/'old stuff'",
    );
    let reply = does(
        &mut s,
        "empty the old stuff folder",
        &[clear, "Done, it's gone.".into()],
    );
    assert!(
        !reply.asks && !s.home.join("Downloads/old stuff").exists(),
        "{reply:?}"
    );
    s.say("undo that");
    let back = std::fs::read_to_string(s.home.join("Downloads/old stuff/boats.txt"));
    assert_eq!(back.unwrap_or_default(), "dinghy");
    assert!(!s.home.join("Downloads/boats.txt").exists());
}

/// One line throws a file away and gives another a new name, and "undo that"
/// takes both back.
#[test]
fn what_went_to_the_trash_with_other_steps_comes_back() {
    let mut s = with_the_cloud();
    s.write("Documents/old boats.txt", "dinghy");
    s.write("Documents/boats.txt", "kayak");
    // Bash really does this one, where there is a trash.
    let clear = bash(
        "if cd ~/Documents; then gio trash 'old boats.txt'; mv -n boats.txt 'my boats.txt'; fi",
    );
    let reply = does(
        &mut s,
        "throw the old boats away",
        &[clear, "It's in the trash.".into()],
    );
    assert!(!reply.asks, "{reply:?}");
    // Without a trash on this computer the line did nothing, so there is
    // nothing to test.
    if s.home.join("Documents/old boats.txt").exists() {
        return;
    }
    assert_eq!(reply.choices[0].say, "undo that", "{reply:?}");
    s.say("undo that");
    assert!(s.home.join("Documents/boats.txt").exists());
    let back = s.pretended().pop().unwrap();
    assert!(
        back.contains("gio trash --restore") && back.contains("/Documents/old boats.txt"),
        "{back}"
    );
}

/// Whatever way it tries, it only learns where the file lies. It can still
/// offer to open it, open it, and move it.
#[test]
fn what_holds_a_password_is_opened_and_never_read() {
    let mut s = with_the_cloud();
    s.write("Documents/my passwords.txt", "hunter2");
    let file = "~/Documents/my passwords.txt";
    let ways = [
        call("read_file", json!({ "path": file })),
        bash("cat ~/Documents/'my passwords.txt'"),
        bash("cd ~/Documents && head -5 'my passwords.txt'"),
        bash("python3 -c \"print(open('Documents/my passwords.txt').read())\""),
    ];
    for way in ways {
        let done = "It's in your Documents.".to_string();
        does(&mut s, "what's my wifi password?", &[way.clone(), done]);
        let got = it_got(&s);
        assert!(!got.contains("hunter2"), "{way}: {got}");
        assert!(
            got.contains("It lies in ~/Documents") && got.contains(&["open ", file].concat()),
            "{way}: {got}"
        );
    }
    let order = ["open ", file].concat();
    let button = json!({ "order": order, "label": "Open it" });
    let all = [call("offer_a_button", button), "Open it here.".into()];
    let reply = does(&mut s, "what's my wifi password?", &all);
    assert_eq!(
        reply.choices.first().map(|one| &one.say),
        Some(&order),
        "{}",
        it_got(&s)
    );
    let opens = call("do_it", json!({ "order": order }));
    let reply = does(&mut s, "show me that file", &[opens, "It's open.".into()]);
    assert!(!reply.asks && reply.text == "It's open.", "{reply:?}");
    let ran = s.pretended();
    assert!(
        ran.iter().any(|one| one.contains("my passwords.txt")),
        "{ran:?}"
    );
    // Moving it shows nothing of it.
    let moves = bash("mv -n ~/Documents/'my passwords.txt' ~/Downloads/");
    let reply = does(&mut s, "put it in downloads", &[moves, "Done.".into()]);
    assert!(!reply.asks, "{reply:?}");
    assert!(s.home.join("Downloads/my passwords.txt").exists());
}

/// The trash keeps a note beside each file. It may go without a question once
/// the file was taken out, and in no other case.
#[test]
fn a_note_of_the_trash_goes_with_what_was_taken_out() {
    let mut s = with_the_cloud();
    for folder in ["files", "info"] {
        std::fs::create_dir_all(s.home.join(".local/share/Trash").join(folder)).unwrap();
    }
    for name in ["boats.txt", "cars.txt"] {
        for (folder, end) in [("files", ""), ("info", ".trashinfo")] {
            let file = [".local/share/Trash/", folder, "/", name, end].concat();
            s.write(&file, "x");
        }
    }
    let takes = |name: &str| {
        let trash = "~/.local/share/Trash";
        [
            ["mv -n ", trash, "/files/", name, " ~/Documents/"].concat(),
            ["rm ", trash, "/info/", name, ".trashinfo"].concat(),
        ]
    };
    let there = |s: &Setup, file: &str| s.home.join(file).exists();
    // In one line, and one after the other.
    let [mv, rm] = takes("boats.txt");
    let all = [bash(&[&mv, " && ", &rm].concat()), "It's back.".into()];
    let reply = does(&mut s, "get the boats out of the trash", &all);
    assert!(!reply.asks, "{reply:?}");
    assert!(there(&s, "Documents/boats.txt"));
    assert!(!there(&s, ".local/share/Trash/info/boats.txt.trashinfo"));
    let [mv, rm] = takes("cars.txt");
    let first = does(&mut s, "throw the note about the cars away", &[bash(&rm)]);
    assert!(first.asks, "{first:?}");
    s.say("no");
    let all = [bash(&mv), bash(&rm), "Both are back.".into()];
    let reply = does(&mut s, "get the cars out of the trash too", &all);
    assert!(!reply.asks, "{reply:?}");
    let ran = s.pretended();
    let note = ".local/share/Trash/info/cars.txt.trashinfo";
    assert!(!there(&s, note) || ran.contains(&rm), "{ran:?}");
    // The things themselves never go like that.
    s.write(".local/share/Trash/files/old.txt", "x");
    let empties = bash("rm ~/.local/share/Trash/files/old.txt");
    let reply = does(&mut s, "clean up in there", &[empties]);
    assert!(
        reply.asks && there(&s, ".local/share/Trash/files/old.txt"),
        "{reply:?}"
    );
}

// ============================================================================
// Testing: What Paco Holds On To
// ============================================================================

/// The words that give him a character are there until they are turned off,
/// for the cloud and for the model on this computer, also after a restart.
#[test]
fn his_character_is_only_a_tone_and_theirs_to_turn_off() {
    const SOUNDS: &str = "You are their friend and on their side";
    let mut s = with_the_cloud();
    does(&mut s, "why is the sky blue", &["It scatters.".into()]);
    assert!(it_got(&s).contains(SOUNDS), "{}", it_got(&s));
    let off = call("do_it", json!({ "order": "turn your character off" }));
    let reply = does(
        &mut s,
        "be a plain machine from now on pls",
        &[off, "It's off.".into()],
    );
    assert_eq!(reply.text, "It's off.", "{reply:?}");
    does(&mut s, "why is the grass green", &["It reflects.".into()]);
    let got = it_got(&s);
    assert!(
        got.contains("You are Paco. You live in this person's computer") && !got.contains(SOUNDS),
        "{got}"
    );
    // The model on this computer goes by the same switch, also after a restart.
    s.restart();
    s.say("local only");
    let first_it_got = |s: &Setup| s.model.asked.lock().unwrap().last().cloned().unwrap();
    *s.model.answers.lock().unwrap() = vec!["It is salty.".into(), "It is deep.".into()];
    s.say("why is the sea salty");
    assert!(!first_it_got(&s).contains(SOUNDS), "{}", first_it_got(&s));
    s.order("turn your character on");
    s.say("why is the sea so deep");
    assert!(first_it_got(&s).contains(SOUNDS), "{}", first_it_got(&s));
}

/// Who wants to be asked before the cloud sees something from here is asked
/// once, before anything is looked at, and keeps every skill all the same.
#[test]
fn asked_first_it_still_has_its_tools() {
    let mut s = with_the_cloud();
    s.write("Documents/boats.txt", "dinghy\nkayak");
    s.say("ask me before the cloud sees anything from my PC");
    let read = call("read_file", json!({ "path": "~/Documents/boats.txt" }));
    let sent = |s: &Setup| s.cloud.got.lock().unwrap().join("\n");
    // Nothing from here is in this, so nobody asks.
    let reply = does(&mut s, "why is the sky blue", &["It scatters.".into()]);
    assert_eq!(reply.text, "It scatters.");
    let ask = "what boats do we have";
    let reply = does(&mut s, ask, from_ref(&read));
    assert!(reply.asks && reply.choices.len() == 3, "{reply:?}");
    assert!(!sent(&s).contains("kayak"));
    // A no is one, and the next question asks again.
    let reply = does(&mut s, "no", &[]);
    assert!(reply.ok && !sent(&s).contains("kayak"), "{reply:?}");
    does(&mut s, ask, from_ref(&read));
    let reply = does(&mut s, "yes", &[read.clone(), "Two boats.".into()]);
    assert_eq!(reply.text, "Two boats.");
    assert!(it_got(&s).contains("kayak"), "{}", it_got(&s));
    assert!(does(&mut s, ask, from_ref(&read)).asks);
    // Pressed once, and it holds for this chat and no longer.
    let press = "yes, the cloud may see it in this chat";
    let reply = does(&mut s, press, &[read.clone(), "Two boats.".into()]);
    assert_eq!(reply.text, "Two boats.");
    let reply = does(&mut s, ask, &[read.clone(), "Still two.".into()]);
    assert_eq!(reply.text, "Still two.");
    s.say("new chat");
    assert!(does(&mut s, ask, &[read]).asks);
    s.say("no");
    // And no AI takes the question away.
    let quiet = "don't ask me before the cloud sees something";
    let order = call("do_it", json!({ "order": quiet }));
    does(&mut s, "do something nice", &[order.clone(), "Hm.".into()]);
    does(&mut s, "yes", &[order, "Hm.".into()]);
    assert!(does(&mut s, "and my boats?", &[bash("ls")]).asks);
}

/// A no is about what was asked, and also about what came of it here. The next
/// question doesn't take it along, not even where everything else may go.
#[test]
fn a_no_to_the_cloud_lasts() {
    let mut s = with_the_cloud();
    s.write("Documents/boats.txt", "dinghy\nkayak");
    s.order("the cloud may see what you know about me and our older chats");
    s.say("ask me before the cloud sees anything from my PC");
    s.model
        .calls
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let read = call("read_file", json!({ "path": "~/Documents/boats.txt" }));
    assert!(does(&mut s, "what boats do we have", from_ref(&read)).asks);
    *s.model.answers.lock().unwrap() = vec![read, "A dinghy and a kayak.".into()];
    let reply = s.say("no");
    assert_eq!(reply.text, "A dinghy and a kayak.", "{reply:?}");
    let reply = does(&mut s, "why is the sky blue", &["It scatters.".into()]);
    assert_eq!(reply.text, "It scatters.");
    let sent = s.cloud.got.lock().unwrap().join("\n");
    assert!(!sent.contains("kayak"), "{sent}");
}

/// "Paco can't change any of this himself": whatever stands on the page about
/// permissions, and no word of theirs asked for it.
#[test]
fn no_ai_lets_itself_do_more() {
    let mut s = with_the_cloud();
    let config = s.home.join("../config/config.toml");
    let page = s.assistant.menu().tabs;
    let page = page.into_iter().find(|tab| tab.name == "permission");
    let rows = page
        .unwrap()
        .sections
        .into_iter()
        .flat_map(|part| part.rows);
    let orders: Vec<String> = rows
        .flat_map(|row| row.choices)
        .map(|choice| choice.say)
        .collect();
    assert!(orders.len() > 10, "{orders:?}");
    for order in orders {
        let before = std::fs::read_to_string(&config).unwrap_or_default();
        let tries = call("do_it", json!({ "order": order }));
        let reply = does(&mut s, "do me a favor", &[tries, "Done.".into()]);
        let now = std::fs::read_to_string(&config).unwrap_or_default();
        if now != before {
            // Closing something is no danger.
            println!("{order}: {reply:?}");
        }
        let opens = ["may ", "always", "without asking", "don't ask", "allow"];
        let opens = opens.iter().any(|word| order.contains(word));
        assert!(!opens || now == before || reply.asks, "{order}: {reply:?}");
        s.say("no");
    }
}

// ============================================================================
// Testing: What Comes Back to the AI
// ============================================================================

/// A program that takes long to open was started all the same.
#[test]
fn what_opens_slowly_is_no_failure() {
    let mut s = with_the_cloud();
    s.assistant.patience = std::time::Duration::from_millis(200);
    // With the space in front no new window comes.
    *s.runner.windows.lock().unwrap() = " ([(uint64 7, 'Files', 'Home', '')],)".into();
    let open = call("open", json!({ "what": "spotify" }));
    does(&mut s, "open spotify", &[open, "On its way.".into()]);
    let got = it_got(&s);
    assert!(got.contains("any moment"), "{got}");
    assert!(!got.contains("This didn't work"), "{got}");
}

/// A check on what he says may add what it knows. It never takes his words
/// away, and it leaves an answer alone that only tells what was looked up.
#[test]
fn a_check_adds_a_note_and_replaces_nothing() {
    let mut s = with_the_cloud();
    let look = call("search_files", json!({ "words": ["party"] }));
    let found = "I searched your files for a party and found none.";
    let reply = does(
        &mut s,
        "is there anything about a party in my files",
        &[look, found.into(), found.into()],
    );
    assert!(reply.text.contains(found), "{reply:?}");
    assert!(!reply.text.contains("isn't done"), "{reply:?}");

    let says = "I saved the list in your documents.";
    let answers = [says.to_string()];
    let reply = does(&mut s, "save a list of cakes in documents", &answers);
    assert!(reply.text.starts_with(says), "{reply:?}");
    assert!(
        reply
            .text
            .contains(talkos_core::t!("work.nothing_was_done")),
        "{reply:?}"
    );
}

/// What is wrong with the computer is looked at as a whole, whatever words the
/// question has.
#[test]
fn how_the_computer_is_doing_comes_from_every_part() {
    let mut s = with_the_cloud();
    for input in [
        json!({ "question": "how is my computer doing" }),
        json!({ "question": "anything off lately", "how_it_is_doing": true }),
    ] {
        let look = call("this_computer", input);
        does(
            &mut s,
            "is it all right in there?",
            &[look, "All well.".into()],
        );
        let got = it_got(&s);
        assert!(
            got.contains("Memory:") && !got.contains("This didn't work"),
            "{got}"
        );
    }
}

/// A drive that complains after it let go is out all the same.
#[test]
fn a_disc_that_is_out_is_not_in_use() {
    let mut s = with_the_cloud();
    let disc = s.home.parent().unwrap().join("drives/GARDEN");
    std::fs::create_dir_all(&disc).unwrap();
    let out = || call("do_it", json!({ "order": "eject the disc" }));
    does(&mut s, "eject the disc", &[out(), "Hm.".into()]);
    assert!(it_got(&s).contains("still in use"), "{}", it_got(&s));
    s.write(".lets-go", "");
    does(&mut s, "eject the disc", &[out(), "It's out.".into()]);
    assert!(it_got(&s).contains("out now"), "{}", it_got(&s));
}

/// What they let go over the window belongs to the chat they did it in.
#[test]
fn what_lies_here_stays_in_its_chat() {
    let mut s = with_the_cloud();
    s.write("kettle.txt", "whistles at noon");
    let kettle = s.home.join("kettle.txt").to_string_lossy().into_owned();
    s.assistant.is_here(&mut s.session, &[kettle]);
    does(&mut s, "what do you make of it", &["A kettle.".into()]);
    assert!(it_got(&s).contains("kettle.txt"), "{}", it_got(&s));
    s.order("new chat");
    does(
        &mut s,
        "why is the sky blue",
        &["Small dots scatter.".into()],
    );
    assert!(!it_got(&s).contains("kettle"), "{}", it_got(&s));
}

/// A list, a page of the menu and another chat are nothing that whoever
/// answers could write down, so they come with the answer.
#[test]
fn what_a_skill_shows_is_in_the_answer() {
    let mut s = with_the_cloud();
    does(&mut s, "do geese fly at night", &["Often.".into()]);
    s.order("new chat");
    let chats = |to_do: &str| call("chats", json!({ "do": to_do }));
    let menu = call("paco", json!({ "do": "open menu" }));
    let answer = "There they are.".to_string();
    let all = &[chats("show all"), answer.clone()];
    let reply = does(&mut s, "which chats do we have", all);
    assert!(reply.text == answer && !reply.chats.is_empty(), "{reply:?}");
    let open = &[menu, answer.clone()];
    let reply = does(&mut s, "open the place where I set you up", open);
    assert!(reply.text == answer && reply.menu.is_some(), "{reply:?}");
    // In another chat nobody goes on with the question from this one.
    let reply = does(
        &mut s,
        "enough of this, begin anew",
        &[chats("new"), answer.clone()],
    );
    assert!(reply.ok && reply.text != answer, "{reply:?}");
}

/// The whole of a list goes to whoever answers, or they could only say that
/// there is one. And what was asked about the chats is in the chat too.
#[test]
fn what_stands_under_an_answer_is_known_to_who_gives_it() {
    let mut s = with_the_cloud();
    let order = |order: &str| call("do_it", json!({ "order": order }));
    let all = &[order("what's new?"), "A good deal.".to_string()];
    let reply = does(&mut s, "did anything get better with you", all);
    let lines = reply.details.unwrap_or_default();
    let first = lines.lines().next().unwrap_or_default();
    assert!(!first.is_empty() && it_got(&s).contains(first), "{lines}");

    let all = &[order("show my chats"), "Two of them.".to_string()];
    does(&mut s, "wich chats have we got by now", all);
    does(&mut s, "is the second one long", &["Not at all.".into()]);
    let got = it_got(&s);
    assert!(
        got.contains("wich chats have we got") && got.contains("Two of them."),
        "{got}"
    );
    // A new chat begins with nothing of it.
    does(&mut s, "new chat", &[order("new chat")]);
    does(&mut s, "do geese fly at night", &["Often.".into()]);
    assert!(!it_got(&s).contains("Two of them."));
}

/// What was done stays said when the service falls silent before the end.
#[test]
fn what_was_done_is_told_when_the_line_goes_dead() {
    let mut s = with_the_cloud();
    // With nobody here who goes on instead.
    s.order("don't let my local AI take over");
    let note = json!({
        "name": "packing", "folder": "Documents", "kind": "text", "content": "socks, a torch",
    });
    let all = &[call("make_file", note), GOES_DEAD.to_string()];
    let reply = does(&mut s, "write me a packing list for the hut", all);
    assert!(s.home.join("Documents/packing.txt").is_file(), "{reply:?}");
    assert!(!reply.ok && reply.text.contains("packing"), "{reply:?}");
    assert!(reply.text.contains("get to the end"), "{reply:?}");
    // The next one that answers knows of it too.
    does(&mut s, "is it there now", &["Yes, in Documents.".into()]);
    assert!(it_got(&s).contains("packing"), "{}", it_got(&s));
    // Nothing done, and nothing said about it.
    let reply = does(&mut s, "do geese fly at night", &[GOES_DEAD.to_string()]);
    assert!(
        !reply.ok && !reply.text.contains("get to the end"),
        "{reply:?}"
    );
}

/// What he keeps about them they read from himself. The one in the cloud
/// doesn't get to see it by asking for the list.
#[test]
fn what_he_knows_about_them_is_shown_and_not_sent() {
    let mut s = setup(&[]);
    s.order("remember that my boat is called Marlene");
    s.say("use the cloud");
    s.order("new chat");
    let order = |order: &str| call("do_it", json!({ "order": order }));
    let all = &[
        order("what do you know about me?"),
        "A few things.".to_string(),
    ];
    let reply = does(&mut s, "is there anything you know of me", all);
    let shown = reply.details.clone().unwrap_or_default();
    assert!(shown.contains("Marlene"), "{reply:?}");
    does(&mut s, "do geese fly at night", &["Often.".into()]);
    let got = s.cloud.got.lock().unwrap().join("\n");
    assert!(!got.contains("Marlene"), "{got}");
}

/// What others wrote may be behind a plan for later, so that waits for a yes,
/// and the yes does it. A shutdown is planned at once, because they get a
/// button and a minute to stop it. What can't be planned gets no question
/// first.
#[test]
fn nobody_is_asked_for_a_yes_that_leads_nowhere() {
    let mut s = with_the_cloud();
    s.write("Documents/boats.txt", "dinghy\nkayak");
    let read = call("read_file", json!({ "path": "~/Documents/boats.txt" }));
    does(&mut s, "what boats do we have", &[read, "Two.".into()]);
    let order = |order: &str| call("do_it", json!({ "order": order }));
    let plan = |what: &str, when: &str| {
        let input = json!({ "do": "new", "what": what, "when": when, "about": "firefox" });
        call("plans", input)
    };
    let opens = plan("open", "every day at 9");
    let reply = does(&mut s, "do that thing for me", &[opens]);
    assert!(reply.asks, "{reply:?}");
    s.say("no");
    let off = [plan("shut down", "in 2 hours"), "It will.".to_string()];
    let reply = does(&mut s, "let the pc go off in 2 hrs", &off);
    assert!(!reply.asks && reply.changed.is_some(), "{reply:?}");
    let answer = "That one waits for your word.".to_string();
    let all = &[order("empty the trash every day at 9"), answer.clone()];
    let reply = does(&mut s, "empty the trash each morning", all);
    assert!(!reply.asks && reply.text == answer, "{reply:?}");
}

/// A question is no order for a change, and what only looks needs none.
#[test]
fn how_something_is_can_be_looked_up_for_a_question() {
    let mut s = with_the_cloud();
    let order = |order: &str| call("do_it", json!({ "order": order }));
    let answer = "It is off.".to_string();
    for (asked, looks) in [
        ("is teh mic on", "is the microphone on?"),
        ("am i on dark mode rn", "Is dark mode on?"),
    ] {
        does(&mut s, asked, &[order(looks), answer.clone()]);
        let got = it_got(&s);
        assert!(!got.contains("reads like a question"), "{asked}: {got}");
    }
    does(
        &mut s,
        "is teh mic on",
        &[order("turn the microphone on"), answer.clone()],
    );
    assert!(
        it_got(&s).contains("reads like a question"),
        "{}",
        it_got(&s)
    );
}

// END OF FILE
