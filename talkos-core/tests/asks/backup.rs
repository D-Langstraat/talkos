// ============================================================================
// File: talkos-core/tests/asks/backup.rs
// Module: asks::backup
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The cloud can stop answering at any moment: no internet, no money left, a
// limit. These tests play that and look at what the person gets.
//
// - What was done before stays done and isn't done twice, because the model
//   here gets each step with what came of it.
// - The true reason is said once, and not under every answer.
// - It only ever goes from the cloud to here.
// ============================================================================

use super::at_the_tools::bash;
use super::*;

/// The cloud answers, and a model with tools waits on this computer.
fn both() -> Setup {
    let mut s = setup(&[]);
    s.has_tools();
    s.say("use the cloud");
    s
}

/// What each of the two says from now on, in that order.
fn they_say(s: &Setup, cloud: &[&str], here: &[&str]) {
    let all = |says: &[&str]| says.iter().map(|one| one.to_string()).collect();
    s.model.asked.lock().unwrap().clear();
    s.cloud.got.lock().unwrap().clear();
    *s.cloud.answers.lock().unwrap() = all(cloud);
    *s.model.answers.lock().unwrap() = all(here);
}

/// Half of a job is done when the money runs out.
#[test]
fn a_job_goes_on_here_and_nothing_is_done_twice() {
    let mut s = both();
    let (first, second) = (
        bash("mkdir ~/Documents/Kiln && echo done with the first"),
        bash("mkdir ~/Documents/Glaze"),
    );
    they_say(
        &s,
        &[&first, RUNS_OUT],
        &[&second, "Both folders are there."],
    );
    let reply = s.say("make a folder kiln in documents and then one called glaze");
    assert!(reply.ok, "{reply:?}");
    for name in ["Kiln", "Glaze"] {
        assert!(s.home.join("Documents").join(name).is_dir(), "{name}");
    }
    assert_eq!(reply.source, Source::Local("small".into()));
    assert!(reply.text.contains("no money left"), "{reply:?}");
    assert!(reply.text.ends_with("Both folders are there."), "{reply:?}");
    let asked = s.model.asked.lock().unwrap().join("\n");
    assert!(asked.contains("done with the first"), "{asked}");
    assert!(!asked.contains("Glaze is there"), "{asked}");

    // The reason was said, and an empty account isn't tried at each question.
    they_say(&s, &[RUNS_OUT], &["Clay and water."]);
    let reply = s.say("what is slip made of");
    assert_eq!(reply.text, "Clay and water.", "{reply:?}");
    assert!(s.cloud.got.lock().unwrap().is_empty());

    // They put money on it and say so: it's asked at once.
    they_say(&s, &["Clay with a lot of water."], &["No."]);
    s.order("use the cloud");
    let reply = s.say("what is slip made of again");
    assert_eq!(reply.source, Source::Cloud("big".into()), "{reply:?}");
}

/// A key that doesn't fit is no line that is down, and it's said as what it is.
#[test]
fn the_reason_is_the_true_one() {
    for (trouble, says) in [
        (Trouble::WrongKey, "doesn't accept the key"),
        (Trouble::NoBalance, "no money left"),
        (Trouble::NotAllowed, "isn't allowed"),
        (Trouble::Other("slow down".into()), "limit"),
    ] {
        let mut s = both();
        they_say(&s, &[], &["Warm the pot first."]);
        *s.cloud.trouble.lock().unwrap() = Some(trouble);
        let reply = s.say("how do i keep tea warm");
        assert!(reply.text.contains(says), "{reply:?}");
        assert!(reply.text.contains("Warm the pot first."), "{reply:?}");
    }
}

/// With nobody here who could go on he says so, and how to change that.
#[test]
fn without_one_here_he_says_what_would_help() {
    let mut s = setup(&[]);
    s.say("use the cloud");
    they_say(&s, &[RUNS_OUT], &[]);
    let reply = s.say("how do i keep tea warm");
    assert!(!reply.ok && reply.text.contains("money"), "{reply:?}");
    assert_eq!(reply.choices[0].say, "get a model", "{reply:?}");
}

/// Whoever wants only the cloud says so, and gets it back the same way.
#[test]
fn it_can_be_turned_off() {
    let mut s = both();
    s.order("don't let my local AI take over");
    they_say(&s, &[RUNS_OUT, RUNS_OUT], &["Warm the pot first."]);
    let reply = s.say("how do i keep tea warm");
    assert!(!reply.ok && reply.text.contains("money"), "{reply:?}");
    assert!(s.model.asked.lock().unwrap().is_empty());
    s.order("let my local AI take over when the cloud can't");
    let reply = s.say("how do i keep tea warm");
    assert!(reply.text.contains("Warm the pot first."), "{reply:?}");
}

// END OF FILE
