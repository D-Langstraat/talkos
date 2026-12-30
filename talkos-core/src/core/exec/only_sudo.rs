// ============================================================================
// File: talkos-core/src/core/exec/only_sudo.rs
// Module: Only sudo
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells whether nothing but `sudo` runs in the terminal where a password is
// open. one_job.rs asks this before it lets a command into such a terminal.
//
//   - Why: what runs next to it as the person could ask `sudo` for anything,
//     and get it. So the terminal that stays open is only for lines in which
//     every program is started by `sudo` itself.
//   - Whatever can't be read with certainty counts as a no. The person is
//     then asked for the password again, and nothing else happens.
// ============================================================================

use super::lexer;

/// Returns true if everything in this line runs through `sudo`, and as the
/// administrator. A line that can't be read gives false.
pub fn is_all_there_is(line: &str) -> bool {
    let Ok(script) = lexer::parse(line) else {
        return false;
    };
    !script.commands.is_empty()
        && script.substitutions.is_empty()
        && !script.defines_function
        && script.sets.is_empty()
        && script.commands.iter().all(|command| {
            // The word at this place, if Bash uses it exactly as it stands
            // there.
            let plain = |at: usize| command.words.get(at).filter(|word| !word.expands);
            command.assignments.is_empty()
                && !command.background
                && plain(0).is_some_and(|word| word.text == "sudo")
                // An option can make it another person, or leave a shell open.
                && plain(1).is_some_and(|word| {
                    !word.text.starts_with('-') && !word.text.contains('=')
                })
        })
        // Its words are the ones that stand there.
        && !line.contains("()")
        && line.trim_start().starts_with("sudo ")
}

#[cfg(test)]
mod tests {
    use super::is_all_there_is;

    /// Checks lines that are fine, and many ways to get something else into the
    /// line.
    #[test]
    fn nothing_else_sits_beside_it() {
        for line in [
            "sudo apt-get update",
            "sudo apt-get update && sudo apt-get upgrade -y",
            "sudo cp '/home/ann/a b' /etc/a; sudo systemctl restart ssh",
            "sudo tee /etc/motd < /home/ann/motd",
            "sudo ufw status | sudo tee /root/ufw",
            "sudo ls $HOME",
        ] {
            assert!(is_all_there_is(line), "{line}");
        }
        for line in [
            "",
            "ls",
            "sudo true; ./mine",
            "./mine && sudo true",
            "sudo cat /etc/shadow | ./mine",
            "sudo true & ./mine",
            "sudo sleep 100 &",
            "sudo -u ann ./mine",
            "sudo -s",
            "sudo",
            "sudo ls $(./mine)",
            "sudo ls `./mine`",
            "sudo cat <(./mine)",
            "sudo cat > >(./mine)",
            "PATH=/tmp:$PATH sudo true",
            "PATH=/tmp; sudo true",
            "export PATH=/tmp; sudo true",
            "sudo() { ./mine; }; sudo true",
            "function sudo { ./mine; }; sudo true",
            "/tmp/sudo true",
            "./sudo true",
            "$x true",
            "alias sudo=./mine; sudo true",
            "hash -p ./mine sudo; sudo true",
            "enable -f ./mine sudo; sudo true",
            "if ./mine; then sudo true; fi",
            "for i in 1 2; do ./mine; sudo true; done",
            "( ./mine; sudo true )",
            "{ ./mine; }; sudo true",
            "coproc ./mine; sudo true",
            "sudo true || ./mine",
            "sudo true\n./mine",
            "[[ -f x ]] && sudo true",
            "((x=1)); sudo true",
            "sudo cat <<x\n$(./mine)\nx",
            "sudo ls ${x:=$(./mine)}",
            "sudo ls \"$(./mine)\"",
            "sudo ls $[$(./mine)]",
            "sudo ls ${x@P}",
            "sudo X=1 ./mine",
            "time ./mine; sudo true",
            "exec 3<>/dev/tcp/x/1; sudo true",
            "trap ./mine EXIT; sudo true",
        ] {
            assert!(!is_all_there_is(line), "{line}");
        }
    }
}

// END OF FILE
