// ============================================================================
// File: talkos-core/src/core/assistant/runs_on.rs
// Module: Runs On (graphics card or processor)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells what the model thinks on: the graphics card, the processor, or both.
//
//   - Nobody has to guess: Ollama says how much of a loaded model is on a
//     card, and the system says which cards there are.
//   - Honest: what can not be known right now is said to be unknown. For
//     example, a model that is not loaded does not show whether it uses the
//     card.
//   - How it fits: the engine calls understand() and what_i_run_on(). slow.rs
//     uses the same answer for its reasons.
// ============================================================================

use super::brain::Task;
use super::engine::Assistant;
use super::get_model::{loaded_models, Loaded};
use super::reply::Reply;
use crate::core::settings::AiMode;
use crate::t;

/// Cards with their drivers, as "card=nvidia<tab>AD104 [GeForce RTX 4070]".
///
/// The first line prints "vm=..." when this is a virtual machine.
const LOOK: &str = r#"# what can draw and think
v=$(systemd-detect-virt --vm 2>/dev/null); [ -n "$v" ] && [ "$v" != none ] && echo "vm=$v"
for c in /sys/class/drm/card[0-9]*/device; do
  [ -e "$c/driver" ] || continue
  d=$(readlink "$c/driver"); p=$(readlink -f "$c")
  n=$(lspci -s "${p##*/}" 2>/dev/null | sed 's/^[^:]*:[^:]*: //')
  printf 'card=%s\t%s\n' "${d##*/}" "$n"
done | sort -u"#;

/// Drivers of screens that nothing but the processor draws.
const STAND_INS: &[&str] = &[
    "ast",
    "bochs-drm",
    "cirrus",
    "hyperv_drm",
    "qxl",
    "simple-framebuffer",
    "vboxvideo",
    "virtio-pci",
    "virtio_gpu",
    "vmwgfx",
];

// ============================================================================
// Internal Helpers
// ============================================================================

/// The graphics cards of this computer.
#[derive(Debug, Default, PartialEq)]
struct Cards {
    /// The names of real ones, as short as they still say something.
    real: Vec<String>,
    /// True inside a virtual machine.
    is_virtual: bool,
}

impl Cards {
    /// Reads what the command LOOK printed.
    fn read(printed: &str) -> Self {
        let mut found = Self::default();
        for line in printed.lines() {
            if line.starts_with("vm=") {
                found.is_virtual = true;
            }
            let Some((driver, name)) = line
                .strip_prefix("card=")
                .and_then(|rest| rest.split_once('\t'))
            else {
                continue;
            };
            if !STAND_INS.contains(&driver) {
                found.real.push(short_name(driver, name));
            }
        }
        // False sorts before true, so names with "intel" move to the end.
        // Intel's own graphics stand beside the card that does the work.
        found
            .real
            .sort_by_key(|name| name.to_lowercase().contains("intel"));
        found
    }
}

/// "NVIDIA GeForce RTX 4070", out of "NVIDIA Corporation AD104 [GeForce RTX
/// 4070] (rev a1)".
///
/// `driver` tells the maker when the name does not. The result can be empty
/// when neither says anything.
fn short_name(driver: &str, name: &str) -> String {
    let low = name.to_lowercase();
    let maker = match driver {
        _ if low.contains("nvidia") => "NVIDIA",
        _ if low.contains("amd") || low.contains("ati ") => "AMD",
        _ if low.contains("intel") => "Intel",
        "nvidia" | "nouveau" => "NVIDIA",
        "amdgpu" | "radeon" => "AMD",
        "i915" | "xe" => "Intel",
        _ => "",
    };
    let model = name
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or("", |(model, _)| model);
    // "[AMD/ATI]" is the maker again.
    let model = match model.contains("AMD") {
        true => "",
        false => model,
    };
    [maker, model]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where the model does its work.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RunsOn {
    Card(String),
    /// The model doesn't fit on the card, so this many percent of it do.
    Split(String, u64),
    /// There is a card, and the processor does it anyway.
    CardUnused(String),
    Processor {
        is_virtual: bool,
    },
    /// Only a loaded model shows whether it uses the card.
    CantTell(String),
}

/// Decides where the model runs. `loaded` is what Ollama says about it, or None
/// when it is not loaded.
fn tell(cards: &Cards, loaded: Option<&Loaded>) -> RunsOn {
    let first = || {
        let name = cards.real.first().filter(|name| !name.is_empty());
        name.cloned()
            .unwrap_or_else(|| t!("runs_on.a_card").to_string())
    };
    match loaded {
        // Without a card, some versions of Ollama call the plain memory that
        // they use a card's.
        Some(one) if one.size_vram > 0 && one.size > 0 && !cards.real.is_empty() => {
            // Rounding leaves a few bytes behind.
            // In percent. "99.." means 99 and everything above.
            match one.size_vram * 100 / one.size {
                99.. => RunsOn::Card(first()),
                part => RunsOn::Split(first(), part.max(1)),
            }
        }
        Some(_) if !cards.real.is_empty() => RunsOn::CardUnused(first()),
        None if !cards.real.is_empty() => RunsOn::CantTell(first()),
        _ => RunsOn::Processor {
            is_virtual: cards.is_virtual,
        },
    }
}

impl RunsOn {
    /// The state in a sentence, with `model` as the name.
    fn in_words(&self, model: &str) -> String {
        match self {
            Self::Card(card) => t!("runs_on.card", model = model, card = card),
            Self::Split(card, part) => {
                t!("runs_on.split", model = model, card = card, part = part)
            }
            Self::CardUnused(card) => t!("runs_on.unused", model = model, card = card),
            Self::Processor { is_virtual: true } => t!("runs_on.stand_in", model = model),
            Self::Processor { is_virtual: false } => t!("runs_on.processor", model = model),
            Self::CantTell(card) => t!("runs_on.cant_tell", model = model, card = card),
        }
    }

    /// The processor does all of it, for certain.
    ///
    /// Also when there is a card that is not used.
    pub(super) fn is_the_processor(&self) -> bool {
        matches!(self, Self::Processor { .. } | Self::CardUnused(_))
    }

    /// Whether this computer has a real graphics card.
    fn is_there_a_card(&self) -> bool {
        !matches!(self, Self::Processor { .. })
    }
}

// ============================================================================
// Public API
// ============================================================================

/// What somebody asks about the graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "Do you use my graphics card?"
    DoYouUseIt,
    /// "Do I have a graphics card?"
    IsThereOne,
}

/// Finds out whether `text` asks one of the two questions. None when it is
/// about something else, or wants something done.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    // All the names for a card become one word, so the lists below stay short.
    let low = low
        .replace("graphics card", "gpu")
        .replace("graphics processor", "gpu");
    let low = low
        .replace("video card", "gpu")
        .replace("graphic card", "gpu");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let card = has(&["cuda", "gpu", "gpus", "vram"]);
    if !card && !has(&["cpu", "processor"]) || words.len() > 14 {
        return None;
    }
    // Something to do, or a thing with a driver, isn't a question about this.
    if has(&[
        "driver",
        "drivers",
        "enable",
        "how",
        "hot",
        "install",
        "price",
        "buy",
        "temperature",
        "update",
        "usage",
        "much",
        "many",
        "game",
        "games",
    ]) {
        return None;
    }
    let him = has(&[
        "ai", "brain", "model", "ollama", "paco", "talkos", "you", "your", "qwen",
    ]);
    let works = has(&[
        "calculate",
        "need",
        "on",
        "run",
        "running",
        "runs",
        "think",
        "thinking",
        "thinks",
        "use",
        "used",
        "uses",
        "using",
        "work",
        "working",
        "works",
    ]);
    // "Can you see if I have one" asks about the card.
    let theirs = has(&["have", "got", "there", "is"]) && has(&["i", "my", "there", "this", "we"]);
    // `him` and `works` together ask about the model. `theirs` asks about the
    // computer. When both fit, words like "have" decide.
    match (him && works, card && theirs) {
        (true, false) => Some(Wish::DoYouUseIt),
        (true, true) if !has(&["have", "got", "there"]) => Some(Wish::DoYouUseIt),
        (_, true) => Some(Wish::IsThereOne),
        _ => None,
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Looks, and starts nothing.
    ///
    /// `model` is its name in Ollama. One that is only loaded for something
    /// else does not count.
    pub(super) fn runs_on(&self, model: &str) -> RunsOn {
        let cards = Cards::read(&self.look_up(LOOK).stdout);
        let loaded = loaded_models(&self.settings.local.endpoint);
        let ours = loaded
            .iter()
            // Ollama adds ":latest" to a name without a version.
            .find(|one| one.name == model || one.name.strip_suffix(":latest") == Some(model));
        tell(&cards, ours)
    }

    /// The whole answer to "do you use my graphics card?".
    ///
    /// In cloud mode it says that the cloud thinks.
    pub(super) fn what_i_run_on(&self, wish: Wish) -> Reply {
        let model = self.brain.model_for(Task::Chat).to_string();
        let state = self.runs_on(&model);
        let mut text = match (wish, state.is_there_a_card()) {
            (Wish::DoYouUseIt, _) => String::new(),
            (Wish::IsThereOne, true) => t!("runs_on.yes").to_string(),
            (Wish::IsThereOne, false) => t!("runs_on.no").to_string(),
        };
        if !text.is_empty() {
            text.push(' ');
        }
        match self.settings.ai.mode {
            AiMode::Cloud => text.push_str(t!("slow.the_cloud_thinks")),
            _ => text.push_str(&state.in_words(&model)),
        }
        Reply::say(text)
    }

    /// The answer about the model says where it runs, as it is right now.
    ///
    /// `answer` comes back unchanged when it does not speak of that, or when it
    /// can not be known now.
    pub(super) fn with_where_it_runs(&self, answer: String) -> String {
        let plain = t!("live.ollama_runs_it");
        if !answer.contains(plain) || self.settings.ai.mode == AiMode::Cloud {
            return answer;
        }
        let state = self.runs_on(self.brain.model_for(Task::Chat));
        let words = match &state {
            RunsOn::Card(card) => t!("live.on_the_card", card = card),
            RunsOn::Split(card, part) => t!("live.partly_on_the_card", card = card, part = part),
            RunsOn::CantTell(_) => return answer,
            _ => t!("live.on_the_processor").to_string(),
        };
        answer.replace(plain, &words)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const NVIDIA: &str =
        "card=i915\tIntel Corporation Raptor Lake-S GT1 [UHD Graphics 770] (rev 04)\n\
         card=nvidia\tNVIDIA Corporation AD104 [GeForce RTX 4070] (rev a1)\n";
    const AMD: &str =
        "card=amdgpu\tAdvanced Micro Devices, Inc. [AMD/ATI] Navi 32 [Radeon RX 7800 XT] (rev c8)\n";

    /// A loaded model of `size` bytes, with so many of them on the card.
    fn loaded(size: u64, on_card: u64) -> Loaded {
        Loaded {
            name: "tiny:1b".into(),
            size,
            size_vram: on_card,
        }
    }

    /// Proves the state for each kind of computer, with and without a loaded
    /// model.
    #[test]
    fn each_state_is_told_as_it_is() {
        let none = "vm=vmware\ncard=vmwgfx\tVMware SVGA II Adapter\n";
        for (cards, model, state) in [
            // None at all, with and without a loaded model.
            ("", None, RunsOn::Processor { is_virtual: false }),
            (
                "card=simple-framebuffer\t\n",
                Some(loaded(100, 0)),
                RunsOn::Processor { is_virtual: false },
            ),
            // What a virtual machine shows is no card.
            (
                none,
                Some(loaded(100, 0)),
                RunsOn::Processor { is_virtual: true },
            ),
            (none, None, RunsOn::Processor { is_virtual: true }),
            (
                none,
                Some(loaded(3576, 2776)),
                RunsOn::Processor { is_virtual: true },
            ),
            // Used, all of it.
            (
                NVIDIA,
                Some(loaded(1000, 1000)),
                RunsOn::Card("NVIDIA GeForce RTX 4070".into()),
            ),
            // The model isn't whole on it.
            (
                AMD,
                Some(loaded(1000, 625)),
                RunsOn::Split("AMD Radeon RX 7800 XT".into(), 62),
            ),
            // There, and not used.
            (
                AMD,
                Some(loaded(1000, 0)),
                RunsOn::CardUnused("AMD Radeon RX 7800 XT".into()),
            ),
            (
                NVIDIA,
                None,
                RunsOn::CantTell("NVIDIA GeForce RTX 4070".into()),
            ),
        ] {
            assert_eq!(tell(&Cards::read(cards), model.as_ref()), state, "{cards}");
        }
        // One that was handed to a virtual machine is a real one.
        let handed = Cards::read(&format!("vm=kvm\ncard=virtio-pci\tRed Hat\n{AMD}"));
        assert_eq!(handed.real, ["AMD Radeon RX 7800 XT"]);
    }

    /// Proves that every sentence names the model and none has a word like
    /// "maybe".
    #[test]
    fn nothing_is_said_as_a_guess() {
        let card = || "AMD Radeon".to_string();
        for state in [
            RunsOn::Card(card()),
            RunsOn::Split(card(), 40),
            RunsOn::CardUnused(card()),
            RunsOn::Processor { is_virtual: true },
            RunsOn::Processor { is_virtual: false },
            RunsOn::CantTell(card()),
        ] {
            let said = state.in_words("tiny:1b").to_lowercase();
            assert!(said.contains("tiny:1b"), "{said}");
            for guess in ["if there is", "maybe", "usually", "probably", "might"] {
                assert!(!said.contains(guess), "{said}");
            }
        }
    }

    /// Proves which sentences ask about the card, and which are about something
    /// else.
    #[test]
    fn asked_in_many_ways() {
        for said in [
            "do you use my gpu?",
            "are you running on the graphics card or the cpu",
            "does the model use my video card",
            "is ollama using the gpu",
            "why don't you use my graphics card",
            "do you think on the processor?",
        ] {
            assert_eq!(understand(said), Some(Wish::DoYouUseIt), "{said}");
        }
        for said in [
            "do i have a gpu",
            "is there a graphics card in this computer",
            "what graphics card do i have?",
            "have i got a video card",
            "can you see if i have a graphics card",
        ] {
            assert_eq!(understand(said), Some(Wish::IsThereOne), "{said}");
        }
        for said in [
            "install my graphics card driver",
            "how hot is the cpu",
            "what processor does this computer have",
            "how much vram do i have",
            "why is the cpu so busy",
            "write a poem about a gpu",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }
}

// END OF FILE
