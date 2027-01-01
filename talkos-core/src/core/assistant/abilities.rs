//! What TalkOS can do, as told to the model.
//!
//! A model asked "can you delete a chat?" answers from what it learned about
//! other assistants, which can't. This is the list it goes by instead. Every
//! example in it is tried by a test, so an ability that is taken out of the
//! code has to leave here too.

use super::blanks::{
    BACKUPS, CHATS as THEIR_CHATS, LISTS, MUSIC, PACO, PHRASES, PLANS, PROGRAMS, UNDO, WEATHER,
    WINDOWS,
};
use super::from_pages::LOOK;
use super::old_talk::{REMEMBER, SEARCH};
use super::reply::Reply;
use super::with_tools::{
    CALCULATE, CHANGE_SETTING, DO_IT, OPEN, READ_FILE, SEARCH_FILES, TERMINAL, THIS_COMPUTER,
    UBUNTU_HELP,
};
use crate::core::lang;
use crate::t;

pub(super) struct Ability {
    group: &'static str,
    /// The tool that the AI takes for it. What has none of its own stays with
    /// DO_IT.
    tool: &'static str,
    /// Words of a question it may be about.
    words: &'static str,
    /// What to say for it. Works as it stands.
    pub say: &'static str,
}

/// One entry of the list. It needs a tool as well, so none can be forgotten.
const fn can(
    group: &'static str,
    tool: &'static str,
    words: &'static str,
    say: &'static str,
) -> Ability {
    Ability {
        group,
        tool,
        words,
        say,
    }
}

impl Ability {
    /// Follows "You can".
    pub fn what(&self) -> &'static str {
        lang::named("can", self.say)
    }
}

const EVERYDAY: &str = "Everyday";
const FILES: &str = "Files and folders";
const APPS: &str = "Apps and windows";
const LOOKS: &str = "Settings";
const MACHINE: &str = "This computer";
const TROUBLE: &str = "When something goes wrong";
const CHATS: &str = "Chats and memory";
const MYSELF: &str = "Myself";

const GROUPS: &[&str] = &[
    EVERYDAY, FILES, APPS, LOOKS, MACHINE, TROUBLE, CHATS, MYSELF,
];

const ABILITIES: &[Ability] = &[
    can(EVERYDAY, WEATHER, "weather rain temperature forecast umbrella outside cold warm", "what's the weather in denver"),
    can(EVERYDAY, LOOK, "look up web internet online wikipedia encyclopedia who what know", "look up the highest mountain of africa"),
    can(EVERYDAY, DO_IT, "picture pictures photo image jpg wallpaper get download find web free", "get me a picture of a grass field"),
    can(EVERYDAY, LOOK, "web page site website link url address article read summarize compare says", "what does https://example.com say"),
    can(EVERYDAY, CALCULATE, "calculate sum math plus percent convert miles kilometers calculator", "what is 18% of 240"),
    can(EVERYDAY, THIS_COMPUTER, "time date day clock today", "what time is it in tokyo"),
    can(EVERYDAY, CALCULATE, "days until long christmas", "how many days until christmas"),
    can(EVERYDAY, PLANS, "timer countdown minutes pasta eggs ring", "set a timer for 5 minutes"),
    can(EVERYDAY, DO_IT, "stopwatch time measure how long run", "start a stopwatch"),
    can(EVERYDAY, PLANS, "alarm wake morning ring", "wake me at 7"),
    can(EVERYDAY, PLANS, "remind reminder", "remind me at 5 pm to call the bank"),
    can(EVERYDAY, PLANS, "schedule every day daily time automatic automatically", "every day at 8 open firefox"),
    can(EVERYDAY, LISTS, "list lists shopping todo task tasks", "add bread to my shopping list"),
    can(EVERYDAY, LISTS, "new list start make create add called party trip things", "make a list called party"),
    can(EVERYDAY, LISTS, "todo to-do forget remember task tasks add", "don't let me forget to buy stamps"),
    can(EVERYDAY, LISTS, "todo to-do tasks have to do today left", "what do I have to do today"),
    can(EVERYDAY, DO_IT, "away idle later alone while gone free time", "tidy up my downloads when I'm away"),
    can(APPS, PLANS, "start open sign log in turn on computer morning automatically day work", "open my mail and firefox when I sign in"),
    can(APPS, PROGRAMS, "starts startup autostart itself automatically login", "what starts by itself"),
    can(MACHINE, DO_IT, "finish wrap up done night update shut down off restart then", "finish up and shut down"),
    can(MACHINE, THIS_COMPUTER, "send sends sending tracking tracks spying spy telemetry private data collect phone home firefox", "what does this computer send out about me"),
    can(MYSELF, DO_IT, "version update release notes changelog news", "what's new"),
    can(CHATS, SEARCH, "first last question asked said before word", "what did I ask you first"),
    can(MACHINE, DO_IT, "wifi wireless network password code share", "what's the wi-fi password"),
    can(MYSELF, PACO, "menu settings tab setting preferences options change your", "open your settings"),
    can(MYSELF, DO_IT, "learned learnt phrase phrases words wording talk speak say mean meaning taught teach", "what have you learned about how I talk"),
    can(MACHINE, DO_IT, "restart reboot boot bios uefi firmware setup screen start", "restart to the bios"),
    can(MACHINE, THIS_COMPUTER, "firmware bios uefi update hardware newest", "is my bios up to date"),
    can(MACHINE, THIS_COMPUTER, "camera webcam microphone mic using watching listening recording on now", "which app is using my camera or mic"),
    can(MACHINE, THIS_COMPUTER, "settings changed moved reset update chosen stay same back", "did anything change my settings"),
    can(MACHINE, DO_IT, "care look after maintain maintenance update updates automatic automatically housekeeping away", "take care of my computer when I'm away"),
    can(MYSELF, PACO, "talk less more chatty words sentence after change short", "talk less"),
    can(EVERYDAY, DO_IT, "pictures photos open right away viewer small answer chat setting", "always open the pictures you get"),
    can(MYSELF, PACO, "think thinking level high harder longer deeper smarter", "set thinking to high"),
    can(MYSELF, PACO, "think thinking level low quick quicker faster answers", "set thinking to low"),
    can(MYSELF, DO_IT, "keep what read reads window context history answer gb more less", "keep up to 5 GB of what you read"),
    can(MYSELF, DO_IT, "read more at once long page pages context length window size tokens", "read more at once"),
    can(LOOKS, WINDOWS, "desktop desktops workspace workspaces space new another extra make create add left right between", "make a new desktop to the left"),
    can(LOOKS, WINDOWS, "desktop desktops workspace workspaces list which open many overview", "list my desktops"),
    can(LOOKS, DO_IT, "empty spare extra desktop workspace ready end always keep", "keep an empty desktop ready"),
    can(LOOKS, WINDOWS, "rename name call desktop workspace close remove swap move", "rename this desktop to school"),
    can(APPS, WINDOWS, "open app on another desktop workspace 2 next beside side by side half", "open firefox on desktop 2"),
    can(LOOKS, CHANGE_SETTING, "desktop wallpaper background color plain solid one", "make the desktop dark blue"),
    can(LOOKS, CHANGE_SETTING, "screen resolution display monitor pixels dots 1920x1080 1280x800", "set the screen to 1280x800"),
    can(LOOKS, CHANGE_SETTING, "screen resolution display monitor back normal default reset", "put the screen back to normal"),
    can(MACHINE, BACKUPS, "snapshot snapshots restore point timeshift save state system picture before backup back up", "back up the system"),
    can(MACHINE, DO_IT, "updates automatic automatically itself install alone", "install the updates by yourself"),
    can(MACHINE, BACKUPS, "snapshots before every update restore point backup", "back up the system before every update"),
    can(FILES, BACKUPS, "backup back up everything external usb drive all my files", "back up my files"),
    can(FILES, BACKUPS, "backup last when old have", "when was my last backup"),
    can(FILES, BACKUPS, "backup restore bring back get file from external drive", "get letter.txt back from the backup"),
    can(MACHINE, BACKUPS, "go back undo update revert roll snapshot restore broke broken", "go back to before the update"),
    can(MACHINE, THIS_COMPUTER, "changed changes different new since happened update installed week", "what changed on this computer since yesterday"),
    can(MACHINE, THIS_COMPUTER, "was were setting settings then before back like date month week who changed", "what were my settings last month"),
    can(MACHINE, THIS_COMPUTER, "hot warm temperature heat degrees processor cpu", "how hot is my computer"),
    can(MACHINE, THIS_COMPUTER, "slow was earlier morning yesterday busy fan loud hot froze program processor", "why was my computer slow this morning"),
    can(MACHINE, THIS_COMPUTER, "core system files changes explain etc config changed", "explain the changes to my core files since last week"),
    can(MACHINE, CHANGE_SETTING, "sound audio output headphones speakers headset hdmi microphone input device", "play the sound through the headphones"),
    can(MACHINE, CHANGE_SETTING, "network wifi forget saved known remembered remove", "forget the network Blue Door"),
    can(MACHINE, CHANGE_SETTING, "vpn connect disconnect private network tunnel", "connect my VPN"),
    can(MACHINE, CHANGE_SETTING, "notifications alerts of one app", "no more notifications from firefox"),
    can(MACHINE, CHANGE_SETTING, "power mode saver saving performance balanced battery longer faster", "switch to power saver mode"),
    can(MACHINE, CHANGE_SETTING, "computer name rename call hostname", "call this computer Harbor"),
    can(MACHINE, CHANGE_SETTING, "time zone timezone clock city country travel set", "change the time zone to Lisbon"),
    can(MACHINE, CHANGE_SETTING, "clock time date internet network by itself automatic", "set the clock from the internet"),
    can(LOOKS, CHANGE_SETTING, "night light warm evening times from until sunset sunrise schedule", "run night light from 9 pm to 6 am"),
    can(MACHINE, CHANGE_SETTING, "firewall ufw protect block network ports", "turn the firewall on"),
    can(MACHINE, CHANGE_SETTING, "dns lookup lookups encrypted private provider cloudflare", "encrypt my DNS"),
    can(MYSELF, PROGRAMS, "update upgrade talkos newest version install installer deb file shared folder yourself", "update TalkOS from the shared folder"),
    can(APPS, PROGRAMS, "install deb installer file package downloads", "install the deb in my downloads"),
    can(MYSELF, DO_IT, "working busy doing now list plans", "what are you working on"),
    can(MYSELF, DO_IT, "gone away asleep did done alone while", "what did you do while I was gone"),
    can(EVERYDAY, PHRASES, "shortcut shortcuts type press send when words number macro", "when I type 1234, open my music"),
    can(EVERYDAY, PHRASES, "shortcuts list mine", "what are my shortcuts"),
    can(EVERYDAY, PHRASES, "hotkey hot key keys keyboard press combination super ctrl alt windows", "when I press Ctrl+Alt+M, play music"),
    can(EVERYDAY, PHRASES, "hotkey hot key keys keyboard shortcuts list which", "what are my hot keys?"),
    can(EVERYDAY, MUSIC, "play music song album movie film show episode watch listen", "play my music"),
    can(EVERYDAY, DO_IT, "music sound playing coming from which app player song", "where is the music coming from"),
    can(EVERYDAY, MUSIC, "close quit exit player music video window app", "close the music player"),
    can(MACHINE, THIS_COMPUTER, "graphics card gpu processor cpu model ai think run use", "do you use my graphics card"),
    can(EVERYDAY, MUSIC, "recommend suggest what should good song music movie film episode", "recommend a song"),
    can(EVERYDAY, MUSIC, "play random any some song music shuffle pick surprise collection", "play a random song"),
    can(EVERYDAY, PACO, "joke jokes joking serious funny humor personality character", "no jokes"),
    can(EVERYDAY, LOOK, "search web google internet look up online", "search the web for pancake recipes"),
    can(FILES, OPEN, "open file files folder folders website page site web directory", "open my downloads"),
    can(FILES, DO_IT, "eject usb stick drive unmount remove", "eject the usb stick"),
    can(FILES, SEARCH_FILES, "find search file files document documents photo photos lost where", "find my resume"),
    can(FILES, TERMINAL, "what in folder list files show", "what's in my documents folder"),
    can(FILES, READ_FILE, "read folder index inside files notes", "read my documents folder"),
    can(FILES, DO_IT, "read only folder folders private closed stay out never change permission", "stay out of my documents folder"),
    can(FILES, TERMINAL, "make create new folder folders file document", "make a folder called trips"),
    can(FILES, TERMINAL, "move copy rename delete file files folder", "rename notes.txt to ideas.txt"),
    can(FILES, DO_IT, "save as copy one click button folder desktop downloads file", "make the save button save to Downloads"),
    can(FILES, DO_IT, "tidy clean organize sort downloads", "tidy up my downloads"),
    can(FILES, TERMINAL, "deleted restore back recover trash", "what is in the trash"),
    can(FILES, DO_IT, "backup back up copy safe", "back up my documents"),
    can(APPS, OPEN, "open start launch app apps program programs", "open firefox"),
    can(APPS, WINDOWS, "close quit minimize switch window windows app arrange side", "close the calculator"),
    can(APPS, OPEN, "browser site website page web internet open go firefox chrome", "open wikipedia in the browser"),
    can(APPS, DO_IT, "work apps setup morning start", "for work I need firefox and the calculator"),
    can(APPS, DO_IT, "icon icons shortcut desktop home trash", "put a home icon on the desktop"),
    can(LOOKS, CHANGE_SETTING, "setting settings dark light volume brightness wifi bluetooth text size dock wallpaper mouse lock screen", "make everything dark"),
    can(LOOKS, CHANGE_SETTING, "screen bigger smaller scale zoom text size", "I want the screen bigger"),
    can(LOOKS, UNDO, "undo revert back mistake", "undo that"),
    can(LOOKS, CHANGE_SETTING, "clock time hide show off on away corner move", "hide the clock"),
    can(LOOKS, CHANGE_SETTING, "clock time bar color colour black green disappear", "make the clock green"),
    can(MACHINE, CHANGE_SETTING, "always log out restart shut down off without asking", "always log out without asking"),
    can(LOOKS, CHANGE_SETTING, "icon icons volume network power bell notifications beside time bar left right", "put the volume icon at the left end of the bar"),
    can(LOOKS, DO_IT, "more less room space desktop screen window smaller bigger share", "give me a little more desktop"),
    can(LOOKS, CHANGE_SETTING, "desktop bare empty clean usual dock taskbar bar clock icons hide show move pieces", "what can I change on the desktop?"),
    can(LOOKS, CHANGE_SETTING, "default browser mail pdf player opens start startup login program", "change my default browser"),
    can(MACHINE, THIS_COMPUTER, "running programs apps processes background now", "what's running"),
    can(MACHINE, THIS_COMPUTER, "computer doing health wrong slow memory battery busy", "how is my computer doing"),
    can(MACHINE, THIS_COMPUTER, "disk space full storage big", "what's taking up space?"),
    can(MACHINE, DO_IT, "free space room disk full storage clean clear", "free up some disk space"),
    can(MACHINE, PROGRAMS, "install program app package software download update updates", "install gimp"),
    can(MACHINE, UBUNTU_HELP, "command commands bash terminal run script sudo", "what does ls -la do"),
    can(MACHINE, TERMINAL, "terminal typed prefilled prompt command myself enter without running", "open the terminal with df -h typed in"),
    can(MACHINE, DO_IT, "command commands ran ask confirm show", "show me what you ran"),
    can(MACHINE, WINDOWS, "restart reboot shutdown shut down off lock sleep", "lock the screen"),
    can(TROUBLE, DO_IT, "error errors wrong failed broken explain log logs crash", "what went wrong?"),
    can(TROUBLE, DO_IT, "frustrated annoyed annoying mistakes got wrong misunderstood lately log", "what frustrated me lately"),
    can(TROUBLE, DO_IT, "fix repair error broken failed", "fix it"),
    can(TROUBLE, THIS_COMPUTER, "internet slow wifi network connection", "why is my internet slow"),
    can(TROUBLE, DO_IT, "look screen see window reading", "look at my screen"),
    can(CHATS, THEIR_CHATS, "show see chat chats conversation history earlier", "show our full chat"),
    can(CHATS, THEIR_CHATS, "list see all chat chats conversation conversations history", "show all chats"),
    can(CHATS, THEIR_CHATS, "start new fresh chat conversation", "start a new chat"),
    can(CHATS, THEIR_CHATS, "private incognito secret chat off record save saved", "private chat"),
    can(CHATS, THEIR_CHATS, "delete erase remove clear forget chat chats conversation history", "delete this chat"),
    can(CHATS, DO_IT, "copy clipboard paste answer command chat text", "copy that"),
    can(CHATS, SEARCH, "said talked remember told earlier chat chats last", "what did we say about the trip"),
    can(CHATS, DO_IT, "search searching find meaning index vectors hnsw working works proof", "is search by meaning working"),
    can(CHATS, THEIR_CHATS, "import bring chats chatgpt claude old", "import my old chats"),
    can(CHATS, REMEMBER, "remember know fact facts about me", "remember that the printer is upstairs"),
    can(CHATS, REMEMBER, "forget facts know about me delete memory", "forget everything about me"),
    can(CHATS, THEIR_CHATS, "store stored data privacy keep kept nuke", "what do you store?"),
    can(CHATS, THEIR_CHATS, "delete erase wipe all my data everything forget boxes", "delete my data"),
    can(CHATS, THEIR_CHATS, "export back up copy take my data with me new computer", "export my data"),
    can(MYSELF, DO_IT, "move snap window top bottom left right side bigger smaller resize drag", "snap to the right"),
    can(MYSELF, DO_IT, "three desktops own desktop full screen web apps beside middle left right mode", "take a desktop of your own"),
    can(MYSELF, DO_IT, "drop drag file taco stay here come", "when I drop something on the taco, stay here"),
    can(MYSELF, DO_IT, "x close menu settings corner button", "hide the x of the menu"),
    can(MYSELF, PACO, "bubble bubbles around messages answers words say take off put back", "take the bubble off your answers"),
    can(MYSELF, PACO, "bubble bubbles both back on again around show", "put the bubbles back"),
    can(MYSELF, DO_IT, "math formula formulas equation symbols signs words show write", "show math in words"),
    can(MYSELF, DO_IT, "statistics percentiles quartiles skewness count excel textbook", "count statistics like a textbook"),
    can(MYSELF, DO_IT, "bullet bullets points list lists sentences answers", "no bullet points"),
    can(MYSELF, DO_IT, "character personality tone voice sound plain neutral on off", "turn your character off"),
    can(MYSELF, DO_IT, "bring up bug bother speak himself matters quiet unasked notice", "only bring up what matters"),
    can(MYSELF, DO_IT, "typo typos spelling fix correct command without asking always", "fix my typos without asking"),
    can(MYSELF, DO_IT, "terminal watch see look always never", "always watch my terminal"),
    can(MYSELF, PACO, "show commands command always never hide", "always show the commands"),
    can(MYSELF, PACO, "look looks theme themes skin style night day contrast ember pine cake christmas birthday put on switch", "change your look to pine"),
    can(MYSELF, DO_IT, "bubble color colour text background highlight smart terminal look looks theme your own", "make your bubble dark blue"),
    can(MYSELF, PACO, "newest latest message messages order top bottom input", "put the newest messages at the bottom"),
    can(MYSELF, PACO, "player line bar music song playing chat window hide show bring back gone away", "hide the player line"),
    can(MYSELF, PACO, "player line bar music song playing chat window hide show bring back gone away", "show the player line"),
    can(EVERYDAY, MUSIC, "mute unmute player music song only quiet program", "mute only the player"),
    can(MYSELF, DO_IT, "key super windows open shortcut hotkey button", "what key opens you?"),
    can(MYSELF, PACO, "speak voice talk loud read quiet mute silent hear", "speak out loud"),
    can(MYSELF, PACO, "voice cloud local openai key speak talk", "use the cloud voice"),
    can(MYSELF, DO_IT, "private privacy settings data share", "how private are you?"),
    can(MYSELF, DO_IT, "key api openai cloud", "remove my openai key"),
    can(MYSELF, DO_IT, "key web search internet online tavily brave", "add a web search key"),
    can(MYSELF, DO_IT, "model download ollama smarter", "get a model"),
    can(MYSELF, PACO, "cloud local model online offline sent", "use the local model"),
    can(MYSELF, DO_IT, "code source yourself own logs change improve fix", "how does your code handle volume"),
    can(MYSELF, TERMINAL, "uuid unique id identifier", "make a uuid"),
];

/// One request for each ability.
pub(super) fn requests() -> impl Iterator<Item = &'static str> {
    ABILITIES.iter().map(|ability| ability.say)
}

/// Each group: what it is called here, for people, and what is in it.
pub(super) fn groups() -> Vec<(&'static str, &'static str, &'static str)> {
    GROUPS
        .iter()
        .map(|group| {
            let some = lang::named("skills", &format!("{group} in short"));
            (*group, lang::named("skills", group), some)
        })
        .collect()
}

/// What can be done in one group, and what to say for it.
pub(super) fn to_try(group: &str) -> impl Iterator<Item = (String, &'static str)> + '_ {
    let these = ABILITIES.iter().filter(move |a| a.group == group);
    these.map(to_show)
}

/// How one of them stands in a list: what it is, and what to say.
fn to_show(ability: &Ability) -> (String, &'static str) {
    let mut what = ability.what().to_string();
    if let Some(first) = what.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    (what, ability.say)
}

/// The tool that each of them is behind.
#[cfg(test)]
pub(super) fn tools() -> impl Iterator<Item = &'static str> {
    ABILITIES.iter().map(|ability| ability.tool)
}

/// What can be done with one tool, and what to say for it.
pub(super) fn behind(tool: &str) -> impl Iterator<Item = (String, &'static str)> + '_ {
    let these = ABILITIES.iter().filter(move |ability| ability.tool == tool);
    these.map(to_show)
}

/// "What skills do you have?" One line for each group, to press.
pub(super) fn skills() -> Reply {
    GROUPS.iter().fold(
        Reply::say(t!("abilities.these_are_my_skills_press_one")),
        |reply, group| {
            let some = lang::named("skills", &format!("{group} in short"));
            reply.choice(
                format!("{}: {some}", lang::named("skills", group)),
                format!("show your skills for {}", group.to_lowercase()),
            )
        },
    )
}

/// The skills in one group, each with something to say that works.
pub(super) fn in_group(group: &str) -> Reply {
    let these = ABILITIES.iter().filter(|a| a.group == group);
    these
        .fold(
            Reply::say(t!(
                "abilities.press_one_to_try_it",
                group = lang::named("skills", group)
            )),
            |reply, ability| {
                let mut what = ability.what().to_string();
                if let Some(first) = what.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                reply.choice(format!("{what}: \"{}\"", ability.say), ability.say)
            },
        )
        .choice(t!("abilities.all_groups"), "what skills do you have")
}

/// All of them, to read.
pub(super) fn all_skills() -> Reply {
    let mut lines = Vec::new();
    for group in GROUPS {
        lines.push(format!("\n{}", lang::named("skills", group)));
        let these = ABILITIES.iter().filter(|a| a.group == *group);
        lines.extend(these.map(|a| format!("{}: \"{}\"", a.what(), a.say)));
    }
    Reply::say(format!(
        "All my skills, each with what to say.\n{}",
        lines.join("\n")
    ))
}

/// "Show your skills for files": the group that is meant.
pub(super) fn group_in(text: &str) -> Option<&'static str> {
    let low = text.trim().to_lowercase();
    let about = [
        "show your skills for ",
        "show me your skills for ",
        "show your skills with ",
        "show me your skills with ",
        "what are your skills for ",
        "what are your skills with ",
        "what skills do you have for ",
        "what skills do you have with ",
        "what can you do with ",
    ]
    .iter()
    .find_map(|start| low.strip_prefix(start))?
    .trim_end_matches(['?', '.', '!'])
    .trim_start_matches("my ")
    .trim_start_matches("the ");
    let words: &[(&str, &str)] = &[
        ("everyday", EVERYDAY),
        ("everyday things", EVERYDAY),
        ("files", FILES),
        ("folders", FILES),
        ("apps", APPS),
        ("windows", APPS),
        ("settings", LOOKS),
        ("desktop", LOOKS),
        ("computer", MACHINE),
        ("errors", TROUBLE),
        ("chats", CHATS),
        ("memory", CHATS),
        ("yourself", MYSELF),
    ];
    GROUPS
        .iter()
        .copied()
        .find(|group| group.to_lowercase() == about)
        .or_else(|| words.iter().find(|(word, _)| *word == about).map(|w| w.1))
}

/// The few that a question may be about, best first.
pub(super) fn about(question: &str) -> Vec<&'static Ability> {
    let low = question.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // Words that are in nearly everything don't say what it is about.
    const EVERYWHERE: &[&str] = &[
        "turn", "on", "off", "in", "to", "do", "up", "my", "it", "is", "of", "open", "show", "set",
        "start", "stop", "now", "new", "day", "what", "have", "left", "all", "by", "same", "back",
        "last", "first", "look", "list", "away", "time",
    ];
    let mut found: Vec<(usize, &Ability)> = ABILITIES
        .iter()
        .map(|a| {
            let same = a.words.split_whitespace().filter(|w| words.contains(w));
            let (small, telling): (Vec<_>, Vec<_>) = same.partition(|w| EVERYWHERE.contains(w));
            let hits = small.len() + telling.len();
            (if telling.is_empty() { 0 } else { hits }, a)
        })
        .filter(|(hits, _)| *hits > 1)
        .collect();
    found.sort_by_key(|(hits, _)| std::cmp::Reverse(*hits));
    found.into_iter().take(3).map(|(_, a)| a).collect()
}

/// For the model: all of it in short.
pub(super) fn all_for_prompt() -> String {
    let all: Vec<String> = ABILITIES.iter().map(to_the_model).collect();
    format!(
        "What you can do on this computer: {}. Never deny one of these, and claim to do nothing \
         else on it. Talking is no part of that list: chat, explain, tell a joke or a story yourself.\n",
        all.join("; ")
    )
}

/// How to ask for what a question may be about.
pub(super) fn for_prompt(question: &str) -> String {
    about(question)
        .iter()
        .map(|ability| {
            format!(
                "To have you {}, they say: {}\n",
                to_the_model(ability),
                ability.say
            )
        })
        .collect()
}

/// The list is in Paco's own words, and a model is spoken to.
fn to_the_model(ability: &Ability) -> String {
    turned_around(lang::named_in_english("can", ability.say))
}

fn turned_around(text: &str) -> String {
    // Before one of these "you" is who does it, and otherwise who it's for.
    const DOES: &[&str] = &[
        "have", "own", "can", "chose", "changed", "allow", "allowed", "want", "were", "are",
        "said", "asked", "open", "use", "say", "sign", "log",
    ];
    let words: Vec<&str> = text.split(' ').collect();
    let after = |at: usize| words.get(at + 1).copied().unwrap_or_default();
    let turned = words.iter().enumerate().map(|(at, word)| match *word {
        "my" => "your",
        "I" => "you",
        "I'm" => "you're",
        "you're" => "they're",
        "you" if DOES.contains(&after(at)) => "they",
        "you" => "them",
        "your" => "their",
        "yours" => "theirs",
        word => word,
    });
    turned.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::engine::is_built_in;

    #[test]
    fn every_ability_is_real() {
        for ability in ABILITIES {
            assert!(
                is_built_in(ability.say)
                    || crate::core::assistant::shortcuts::understand(ability.say, &is_built_in)
                        .is_some(),
                "\"{}\" for \"{}\" means nothing",
                ability.say,
                ability.what()
            );
        }
    }

    /// Fails to compile when a new kind of request has no line here, and
    /// fails when what the line names is missing from the list.
    #[test]
    fn nothing_it_can_do_is_left_out() {
        use crate::core::assistant::everyday::Everyday as E;
        use crate::core::assistant::intent::Intent as I;
        fn of_intent(intent: &I) -> &'static str {
            match intent {
                I::Open(_) => "open apps",
                I::FindFiles(_) | I::SearchInFiles(_) => "find files by name",
                I::SearchChats(_) => "find what was said",
                I::System(_) | I::Change(_) | I::WhichSettings => "change the settings",
                I::ShowWindows | I::ToWindow(_) | I::Windows(_) => "close, switch",
                I::Scale(_) => "make everything on the screen",
                I::PutBack(_) | I::WhatYouChanged => "undo what I changed",
                I::Power(_) => "restart, shut down",
                I::Fact(_) | I::Installed => "say how this computer",
                I::Files(_) => "move, copy, rename",
                I::Command(_) | I::DescribeCommand(_) => "run commands",
                I::Recipe { .. } => "install and update",
                I::ExplainFailure | I::Explain(_) => "explain errors",
                I::FixFailure => "fix what went wrong",
                I::InspectSelf(_) | I::ImproveSelf(_) | I::UndoSelfChange => "read my own code",
                I::Learn(_) | I::WhatYouKnow | I::WhatFrustratedThem => "remember facts",
                I::ShowStores | I::Boxes(_) => "show what I store",
                I::WhatHeRead(_) => "keep what I read",
                I::Speak(_) => "speak answers",
                I::Typos(_) | I::Approve(..) | I::Ask(_) | I::ShowCommands(_) | I::WhatYouRan => {
                    "show the commands"
                }
                I::Forget(_) => "forget what I know",
                I::Voice(_) => "use a voice in the cloud",
                I::Key(_) => "keep or remove your key",
                I::SearchKey(_) => "search the whole web, with a key",
                I::SetMode(_) | I::AskCloud(_) | I::WhatWasSent => "answer with a model",
                I::ReadFolder(_) | I::ForgetFolder(_) => "read the folders",
                I::Calculate(_) => "do sums",
                I::Weather(_) => "tell the weather",
                I::Play(_) => "play music",
                I::TakeOut(_) => "take out a stick",
                I::Default(_) => "choose the program that opens",
                I::NewChat => "start a new chat",
                I::WatchTerminal(_) => "explain errors",
                // About the talking itself, or made of the others.
                I::Listen(_)
                | I::Help
                | I::AllSkills
                | I::SkillsIn(_)
                | I::RestartTalkos
                | I::Several(_) => "",
            }
        }
        fn of_everyday(ask: &E) -> &'static str {
            match ask {
                E::TimeIn(_) => "tell the time",
                E::DaysUntil(_) => "count the days",
                E::WhatIsInTheTrash | E::FromTheTrash(_) => "get deleted files",
                E::LastFile | E::WhatIDid(..) | E::HowMany(..) | E::FilesWith { .. } => {
                    "find files by name"
                }
                E::BackUp(_) => "back up",
                E::AddToList { .. } | E::OffTheList { .. } | E::ShowList(_) => "keep lists",
                E::Tidy(_) => "tidy up",
                E::HowPrivate => "say how private I'm set",
                E::MakeRoom(_) => "free up room on the disk",
                E::Updates | E::Upkeep(_) | E::Updating(_) | E::AppsHere | E::IsInstalled(_) => {
                    "install and update"
                }
                E::WhyIsItSlow => "find out why",
                E::MostMemory | E::Name(..) => "say how this computer",
                E::GetModel | E::RemoveModel | E::HowIsTheDownload | E::StopTheDownload => {
                    "get a language model"
                }
                E::WhatNeedsNoQuestion | E::AskAgain => "show the commands",
                E::WebSearch { .. } => "start a web search",
                E::Wallpaper(_) | E::OneColor(_) => "change the settings",
                E::NewEnding { .. } => "move, copy, rename",
                E::Uuid => "make a unique ID",
                E::Say(_) | E::Offer(..) | E::IsTheMicOn | E::WhereDoesMyDataGo | E::MyName => "",
            }
        }
        let listed = |start: &str| {
            assert!(
                ABILITIES.iter().any(|a| a.what().starts_with(start)),
                "\"{start}\" is missing from the skills"
            );
        };
        for ability in ABILITIES {
            if let Some(intent) = crate::core::assistant::understand::understand(ability.say) {
                listed(of_intent(&intent));
            }
            if let Some(ask) = crate::core::assistant::everyday::understand(ability.say) {
                listed(of_everyday(&ask));
            }
        }
        // Every skill has a file of its own.
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/core/skills/builtin");
        for file in std::fs::read_dir(folder).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            listed(match name.trim_end_matches(".rs") {
                "system_weather" => "tell the weather",
                "system_calc" => "do sums",
                "system_time" => "tell the time",
                "sys_info" => "say how this computer",
                "open_app" => "open apps",
                "system_list_dir" => "show what is in a folder",
                "uuid" => "make a unique ID",
                "system_memory_dump" => "show what I store",
                // It repeats what it hears, for testing.
                "echo" | "help" | "mod" => "",
                other => panic!("the skill {other} is missing here"),
            });
        }
    }

    #[test]
    fn the_first_ones_work() {
        let short = skills();
        assert_eq!(short.choices.len(), GROUPS.len());
        for (choice, group) in short.choices.iter().zip(GROUPS) {
            assert_eq!(group_in(&choice.say), Some(*group));
            assert!(is_built_in(&choice.say), "{}", choice.say);
            assert!(in_group(group).choices.len() > 2, "{group}");
        }
        assert!(all_skills().text.contains("weather"));
    }

    #[test]
    fn the_model_hears_who_is_who() {
        for (says, hears) in [
            ("remind you of something", "remind them of something"),
            (
                "say what I'm doing and what's on my list",
                "say what you're doing and what's on your list",
            ),
            ("undo what you changed", "undo what they changed"),
            ("remember facts about you", "remember facts about them"),
            (
                "move my own window while you're away",
                "move your own window while they're away",
            ),
        ] {
            assert_eq!(turned_around(says), hears);
        }
    }
}
