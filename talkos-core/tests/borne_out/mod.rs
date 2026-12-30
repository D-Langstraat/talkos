//! What is said to be done is done, and what was done comes back.

use super::*;

const AT_HOME: &str = r#"
mkdir -p Desktop Documents/letters
printf 'bread\n' > Desktop/shopping.txt
printf 'Dear Ms Alder,\n' > 'Documents/letters/a very long name for a small letter.txt'
printf 'x' > Documents/plain.txt
"#;

fn lives_here() -> Setup {
    let mut s = setup(&[]);
    let made = std::process::Command::new("bash")
        .args(["-ec", AT_HOME])
        .current_dir(&s.home)
        .status();
    assert!(made.unwrap().success());
    s.say("use the cloud");
    s.write(".all-is-real", "");
    s
}

fn lies(s: &Setup, path: &str) -> String {
    std::fs::read_to_string(s.home.join(path)).unwrap_or_default()
}

fn call(command: &str) -> String {
    let input = serde_json::json!({ "command": command, "says": "Takes a step." });
    serde_json::json!({ "calls": [{ "name": "terminal", "input": input }] }).to_string()
}

/// What comes back when the model says these, one after the other.
fn says(s: &mut Setup, text: &str, answers: &[&str]) -> Reply {
    *s.cloud.answers.lock().unwrap() = answers.iter().map(|one| one.to_string()).collect();
    s.say(text)
}

fn undos(reply: &Reply) -> usize {
    let is_undo = |one: &&talkos_core::core::assistant::reply::Choice| one.say.starts_with("undo");
    reply.choices.iter().filter(is_undo).count()
}

#[test]
fn a_file_that_is_only_said_to_be_there_gets_made() {
    let mut s = lives_here();
    let makes = call("printf 'Salem' > ~/Desktop/oregon.txt");
    let reply = says(
        &mut s,
        "put the capitol of oregon in a new txt on the desktop",
        &[
            "Created oregon.txt on your desktop, containing \"The capital of Oregon is Salem.\".",
            &makes,
            "Created oregon.txt on your desktop.",
        ],
    );
    assert!(reply.text.contains("oregon.txt"), "{reply:?}");
    assert_eq!(lies(&s, "Desktop/oregon.txt"), "Salem");
    assert_eq!(undos(&reply), 1, "{reply:?}");
}

/// His words stay the answer, and what the disk says stands right after them.
#[test]
fn whoever_goes_on_saying_so_gets_the_check_after_it() {
    for (ask, answer) in [
        (
            "did you make it",
            "Yes\u{2014}I made oregon.txt on your desktop.",
        ),
        (
            "check agian",
            "I checked the desktop again. oregon.txt is there.",
        ),
        (
            "make oregon.txt on my desktop",
            "Created oregon.txt on your desktop.",
        ),
    ] {
        let mut s = lives_here();
        let reply = says(&mut s, ask, &[answer; 4]);
        assert!(!reply.ok, "{ask}: {reply:?}");
        assert!(reply.text.starts_with(&answer[..3]), "{ask}: {reply:?}");
        let really = talkos_core::t!("work.it_isnt_there", file = "oregon.txt");
        let check = talkos_core::t!("work.my_check", what = really);
        assert!(reply.text.ends_with(&check), "{ask}: {reply:?}");
        assert!(!s.home.join("Desktop/oregon.txt").exists());
    }
}

/// What really lies there may be said without a look.
#[test]
fn a_file_that_is_there_may_be_called_there() {
    let mut s = lives_here();
    let reply = says(
        &mut s,
        "where was that shoping list",
        &["shopping.txt is on your desktop."],
    );
    assert_eq!(reply.text, "shopping.txt is on your desktop.");
}

/// "Can you" is an order when it is about something to do.
#[test]
fn an_offer_in_place_of_the_deed_goes_back_once() {
    let mut s = lives_here();
    let moves = call("mv ~/Desktop/shopping.txt ~/Documents/");
    let reply = says(
        &mut s,
        "can you move the shopping one to documents",
        &[
            "I can move shopping.txt to ~/Documents.",
            &moves,
            "Moved shopping.txt to Documents.",
        ],
    );
    assert!(s.home.join("Documents/shopping.txt").exists(), "{reply:?}");
    assert_eq!(reply.text, "Moved shopping.txt to Documents.");
}

#[test]
fn several_steps_of_one_job_go_back_together() {
    let mut s = lives_here();
    let makes = call("mkdir ~/Desktop/trips");
    let moves = call("mv ~/Desktop/shopping.txt ~/Desktop/trips/");
    let reply = says(
        &mut s,
        "make a folder trips on the desktop and put my shoping list in it",
        &[&makes, &moves, "It's in trips now."],
    );
    assert_eq!(undos(&reply), 1, "{reply:?}");
    assert!(s.home.join("Desktop/trips/shopping.txt").exists());
    let reply = s.say("undo");
    assert!(reply.ok, "{reply:?}");
    assert!(s.home.join("Desktop/shopping.txt").exists(), "{reply:?}");
    assert!(!s.home.join("Desktop/trips").exists(), "{reply:?}");
}

/// Their own folder is known, however a command writes it.
#[test]
fn a_file_goes_after_one_yes_and_can_come_back() {
    let name = "Documents/letters/a very long name for a small letter.txt";
    for command in [
        format!("rm \"$HOME/{name}\""),
        format!("rm \"${{HOME}}/{name}\""),
        format!("rm -v ~/'{name}'"),
    ] {
        let mut s = lives_here();
        let runs = call(&command);
        let reply = says(
            &mut s,
            "delte that dumb long named one",
            &[&runs, "Deleted it."],
        );
        assert!(reply.asks, "{command}: {reply:?}");
        assert!(!reply.text.contains("$HOME"), "{command}: {reply:?}");
        assert!(s.home.join(name).exists());
        let reply = s.say("yes");
        assert!(!s.home.join(name).exists(), "{command}: {reply:?}");
        assert_eq!(undos(&reply), 1, "{command}: {reply:?}");
        let reply = s.say("undo");
        assert_eq!(lies(&s, name), "Dear Ms Alder,\n", "{command}: {reply:?}");
    }
}

/// Somebody types in that very file, and it isn't saved. That is said before
/// anything is written, and only they decide.
#[test]
fn a_file_that_is_being_typed_in_is_left_alone_first() {
    let mut s = lives_here();
    let open =
        "([(uint64 7, 'org.gnome.TextEditor', '• shopping.txt (~/Desktop) - Text Editor', '')],)";
    *s.runner.windows.lock().unwrap() = open.into();
    let adds = call("echo milk >> ~/Desktop/shopping.txt");
    let told = "It's open with typing that isn't saved. Save it, and I'll add milk.";
    let reply = says(&mut s, "add milk to my shoping list", &[&adds, told]);
    assert_eq!(lies(&s, "Desktop/shopping.txt"), "bread\n", "{reply:?}");
    assert_eq!(reply.text, told);
    // Another file is none of that window's business, and saved is saved.
    *s.runner.windows.lock().unwrap() = open.replace("• ", "");
    let reply = says(&mut s, "saved, go", &[&adds, "Added milk."]);
    assert_eq!(
        lies(&s, "Desktop/shopping.txt"),
        "bread\nmilk\n",
        "{reply:?}"
    );
}
