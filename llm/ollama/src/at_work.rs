// ============================================================================
// File: llm/ollama/src/at_work.rs
// Module: at_work
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells a model that is slow from one that hangs.
//
// Before the first word of an answer, a model reads everything it was sent.
// On a small computer with a long chat that can take minutes, and nothing
// comes over the line in that time. A fixed limit would throw away an answer
// that was on its way, so the time that the processor spends on the model
// decides:
//
// - It uses the processor: it is at work, and the wait goes on.
// - It does nothing for a while: it hangs, and somebody has to hear that.
// ============================================================================

use std::time::Duration;

/// However busy it looks, nobody waits longer than this for one word.
pub const FAR_LIMIT: Duration = Duration::from_secs(45 * 60);

/// How long to look. Reading keeps at least one core busy the whole time, so a
/// second is plenty.
const A_LOOK: Duration = Duration::from_millis(1000);

/// Ticks of the processor in that time that count as work: a fifth of one
/// core. Linux counts 100 of them in a second. A server that only waits needs
/// one or two.
const AT_WORK: u64 = 20;

/// Whether one of the programs that run models here is busy right now.
pub fn is_at_work() -> bool {
    let before = ticks();
    std::thread::sleep(A_LOOK);
    // One that ended meanwhile can make it less.
    ticks().saturating_sub(before) >= AT_WORK
}

/// The time that all of them have used, in ticks.
fn ticks() -> u64 {
    let Ok(all) = std::fs::read_dir("/proc") else {
        return 0;
    };
    let stat = |entry: std::fs::DirEntry| std::fs::read_to_string(entry.path().join("stat")).ok();
    all.flatten()
        .filter_map(stat)
        .filter_map(|line| used_by_a_model(&line))
        .sum()
}

/// The ticks in one line of /proc/PID/stat, when it is about such a program.
/// The name stands in round brackets and can hold brackets and spaces itself,
/// so the last one counts.
fn used_by_a_model(line: &str) -> Option<u64> {
    let (before, after) = line.rsplit_once(')')?;
    let (_, name) = before.split_once('(')?;
    if !name.contains("llama") {
        return None;
    }
    // Behind the name: state, parent and so on. The 12th and the 13th are the
    // time in the program itself and in the kernel for it.
    let mut fields = after.split_whitespace().skip(11);
    let own: u64 = fields.next()?.parse().ok()?;
    let kernel: u64 = fields.next()?.parse().ok()?;
    Some(own + kernel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_time_of_models_counts() {
        let line = |name: &str| format!("41 ({name}) R 1 41 41 0 -1 4194304 9 0 0 0 250 30 0 0 20");
        assert_eq!(used_by_a_model(&line("ollama")), Some(280));
        assert_eq!(used_by_a_model(&line("llama-server")), Some(280));
        assert_eq!(used_by_a_model(&line("a) llama (b")), Some(280));
        assert_eq!(used_by_a_model(&line("firefox")), None);
        assert_eq!(used_by_a_model("41 (ollama) R 1"), None);
    }
}

// END OF FILE
