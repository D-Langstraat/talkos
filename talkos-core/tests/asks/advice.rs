// ============================================================================
// File: talkos-core/tests/asks/advice.rs
// Module: Advice (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Advice that fits the computer it is given on: an answer from the cloud
// comes to the person whole, and a long one is still known when the next line
// is about it.
//
//   - Both tests use answers that are written down here, so they need no
//     model and run with all the others.
//   - To run only these:
//     cargo test --test assistant advice
// ============================================================================

use super::*;

/// What a big model wrote as a whole comes to them whole. The checks are there
/// for a small one that says it moved a file and didn't.
#[test]
fn a_whole_answer_from_the_cloud_stays_whole() {
    let mut s = setup(&[]);
    s.say("use the cloud");
    let talks = [
        (
            "help me name a choir for retired sailors",
            "I'd start from the sea and not from the singing.\n\n- Low Tide: calm, and easy to \
             say.\n- The Bilge Rats: funny, if that's the job you love.\n- Second Watch: known to \
             every sailor.\n\nMy pick is Second Watch. Check online that nobody in town has it \
             yet. Which one sounds like you?",
        ),
        (
            "how do pressure cookers get so hot",
            "Water boils at a higher temperature when it can't get out.\n\nThe lid keeps the steam \
             in, so the pressure climbs. At about 120 degrees everything cooks faster. The valve \
             lets out what is too much. Letting it cool slowly keeps beans whole.\n\nI'd wait ten \
             minutes before you open it.",
        ),
    ];
    for (asks, says) in talks {
        *s.cloud.answers.lock().unwrap() = vec![says.into()];
        let reply = s.say(asks);
        assert_eq!(reply.text, says, "{asks}");
    }
    // A claim is still none that he may make: nothing moved a song, so our line
    // stands under it. Nobody sends it back to whoever wrote it.
    let says = "I've moved your songs to Music. That's done.";
    let then = "They are still where they were. Shall I move them to Music?";
    *s.cloud.answers.lock().unwrap() = vec![says.into(), then.into()];
    let reply = s.say("my songs are all over the place");
    let line = talkos_core::t!("work.nothing_was_done");
    assert_eq!(reply.text, [says, line].join("\n\n"), "{reply:?}");
}

/// "Shorter" after a long answer: what it is about goes along, here as well as
/// to the cloud.
///
/// It is long enough that it can not go along as a whole, so the beginning and
/// the subject of it have to be there.
#[test]
fn a_long_answer_is_still_known_with_the_next_line() {
    let long = "The keeper of the light walks up the stairs and counts them. ".repeat(60);
    let mut s = setup(&[]);
    for cloud in [false, true] {
        if cloud {
            s.say("use the cloud");
        }
        // A line that makes no order is read as talk.
        // More answers than are needed, so that the list can not run out.
        *s.model.answers.lock().unwrap() = vec![long.clone(); 9];
        *s.cloud.answers.lock().unwrap() = vec![long.clone(); 3];
        s.say("tell me about the woman who kept the lighthouse of Vuurland");
        for next in [
            "shorter",
            "and what did she do in the long winters when no ship came by",
        ] {
            s.say(next);
            let sent = match cloud {
                true => s.cloud.got.lock().unwrap().last().unwrap().clone(),
                false => s.model.asked.lock().unwrap().last().unwrap().clone(),
            };
            let knows = sent.contains("Vuurland") && sent.contains("counts them");
            assert!(knows, "cloud {cloud}, {next}: {sent}");
        }
    }
}

// END OF FILE
