// ============================================================================
// File: talkos-overlay/src/fences.rs
// Module: Fences (code in an answer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Takes an answer with code in it apart: the words stay words, and what is
// meant to be copied or run gets a box of its own.
//
//   - The marks are those of Markdown: three backticks before and after the
//     code, maybe with the name of a language behind the first ones.
//   - Limit: nothing else of Markdown is read here.
// ============================================================================

/// One part of an answer, either words or code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part<'a> {
    pub text: &'a str,
    pub code: bool,
    /// Commands for this computer, with nothing left to fill in.
    pub runs: bool,
}

/// The languages that say that something can be run in a terminal.
const SHELL: &[&str] = &["bash", "sh", "shell", "zsh", "console", "terminal"];

/// Returns the parts of `answer` in their order. Empty ones are left out.
pub fn parts(answer: &str) -> Vec<Part<'_>> {
    let mut all = Vec::new();
    let words = |text| Part {
        text,
        code: false,
        runs: false,
    };
    let mut rest = answer;
    while let Some((before, after)) = rest.split_once("```") {
        // Still being written, or only three ticks.
        let Some((code, next)) = after.split_once("```") else {
            break;
        };
        let (language, code) = code.split_once('\n').unwrap_or(("", code));
        let code = code.trim_matches('\n').trim_end();
        all.push(words(before.trim()));
        // Something like `<name>` has to be filled in by a person first, so it
        // can not be run as it is.
        let example = code
            .split_whitespace()
            .any(|w| w.starts_with('<') && w.ends_with('>') || w.contains("/path/to"));
        all.push(Part {
            text: code,
            code: true,
            runs: SHELL.contains(&language.trim().to_lowercase().as_str()) && !example,
        });
        rest = next;
    }
    all.push(words(rest.trim()));
    all.retain(|part| !part.text.is_empty());
    all
}

/// Returns what to run, without the sign in front that some write there.
///
/// One line gets the sign "$ " in any case, because Paco knows by it that the
/// line is a command. Several lines stay without.
pub fn commands(code: &str) -> String {
    let lines: Vec<&str> = code
        .lines()
        .map(|line| line.strip_prefix("$ ").unwrap_or(line))
        .collect();
    match lines.as_slice() {
        // The sign makes it plain that this is Bash.
        [one] => format!("$ {one}"),
        many => many.join("\n"),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Code comes out of the words around it, only a whole command can be run,
    /// and what is still being written stays words.
    #[test]
    fn code_is_told_from_words() {
        let answer = "Look at it first:\n```bash\nls -la ~/Downloads\n```\nThen tell me more.";
        let all = parts(answer);
        assert_eq!(all.len(), 3);
        assert_eq!(all[1].text, "ls -la ~/Downloads");
        assert!(all[1].runs && !all[0].code && !all[2].code);
        assert_eq!(commands(all[1].text), "$ ls -la ~/Downloads");
        // Something is left to fill in, or it is no command.
        assert!(!parts("```bash\nmv <file> ~/x\n```")[0].runs);
        assert!(!parts("```python\nprint(1)\n```")[0].runs);
        // Not finished yet.
        assert_eq!(parts("Here:\n```bash\nls").len(), 1);
        assert_eq!(parts("Hello.").len(), 1);
    }
}

// END OF FILE
