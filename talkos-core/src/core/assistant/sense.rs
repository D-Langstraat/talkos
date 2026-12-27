//! The sense of a request, from its words and not from its wording.
//!
//! For one wish there are as many sentences as there are people. Listing them
//! only helps whoever was listened to. So this reads what each word stands
//! for: a thing (the sound, the letters, a file that is there) or a way (less,
//! more, off). "Cut the noise", "it's way too loud" and "speakers down a bit
//! please" are all less sound, and none of them is written down here.
//!
//! What comes out is a request that I know, and it goes the same way as if it
//! had been typed. So whatever needs a yes still asks for it.

use crate::t;
use std::path::PathBuf;

use Mark::*;
use Thing::*;
use Way::*;

/// What a request may be about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thing {
    Sound,
    Music,
    Screen,
    Letters,
    /// The colours of all windows.
    Look,
    Warmth,
    Wifi,
    Bluetooth,
    Messages,
    Clock,
    Dock,
    TopBar,
    Trash,
    Downloads,
    Disk,
    Computer,
    Programs,
    Weather,
    Folder,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Less,
    More,
    Off,
    On,
    Dark,
    Light,
    Bottom,
    Top,
    Left,
    Right,
}

/// What each word, or a few that belong together, stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    A(Thing),
    Go(Way),
    /// How something is: "loud" is much sound. As a wish it is meant, and as
    /// a complaint it is what should end.
    Is(Thing, Way),
    /// How big something is, whatever it is.
    Size(Way),
    /// "Too", "so", "hurts": what follows, or came before, should end.
    Complaint,
    /// In the way: a complaint about whatever is named, and about messages
    /// when nothing is.
    Bothers,
    Away,
    /// "Make", "want": what follows is wished for.
    Wish,
    Not,
    /// Nobody but me.
    Others,
    Use,
    Open,
    Find,
    Delete,
    Make,
    Add,
    Close,
    /// These need more than a thing and a way.
    Another,
    Lock,
    Sleep,
    Restart,
    LogOut,
    Shut,
    Finished,
    Undo,
    Before,
    Picture,
    Catch,
    Newest,
    Renew,
    Fills,
    Left,
    Well,
    Tidy,
    Pause,
    Next,
    Signal,
    /// "Which", "what": wants to know.
    Which,
    /// What something with a name is: "the file", "a game".
    Kind,
    /// "By default", "every", "when I log in": that is about more than now.
    Lasting,
    /// Says nothing by itself.
    Filler,
    Unknown,
}

/// Words of plain English and what they stand for on a computer. A word is
/// here because of what it means, never because someone's sentence had it.
#[rustfmt::skip]
const WORDS: &[(Mark, &str)] = &[
    (A(Sound), "sound|sounds|volume|audio|noise|speaker|speakers|loudspeaker|loudspeakers|loudness"),
    (Is(Sound, More), "loud|noisy|blaring|deafening|blasting|screaming|shouting|booming"),
    (Is(Sound, Less), "quiet|soft|faint"),
    (Go(Less), "less|lower|down|reduce|decrease|turn down|tone down|bring down|decreased|reduced|lessen|weaker|shrink|minus"),
    (Go(More), "more|raise|up|increase|turn up|crank|boost|higher|bump up|stronger|enlarge|magnify|grow|plus|increased"),
    (Is(Music, On), "play|resume"),
    (A(Music), "music|song|songs|tune|tunes|track|playback|album|playlist"),
    (A(Screen), "screen|display|monitor|brightness|backlight|glare"),
    (Is(Screen, More), "bright|blinding|dazzling|glaring|shining|shines|shine|glowing"),
    (Is(Screen, Less), "dim|dims|dimmed"),
    (A(Letters), "text|texts|words|letter|letters|font|fonts|writing|lettering|characters|print"),
    (Size(More), "big|large|huge|giant"),
    (Size(Less), "small|tiny|little|mini|minuscule"),
    (A(Look), "windows|window|everything|theme|mode|colors|colours|color|colour|look|scheme|style|background|backgrounds|appearance|interface"),
    (Go(Dark), "dark|black"),
    (Go(Light), "light|white|day mode"),
    (A(Warmth), "night light|nightlight|blue light|warm|warmer|orange|amber|yellowish|reddish|sunset|candlelight|night shift|evening colors|evening colours"),
    (A(Bluetooth), "wireless headphones|wireless headset|wireless devices|wireless device|wireless mouse|wireless keyboard|wireless speaker|wireless speakers"),
    (A(Wifi), "wifi|wi fi|wireless|wlan|internet|online|wireless network"),
    (A(Bluetooth), "bluetooth|headphones|headphone|headset|earphones|earbuds|earbud|buds|airpods"),
    (A(Messages), "notification|notifications|message|messages|msg|msgs|alerts|popup|popups|pop up|pop ups|pop|popping|banner|banners|disturb|disturbed|disturbance|disturbances|disturbing|interrupt|interrupted|interruptions|interruption|pings|dings"),
    (A(Clock), "clock"),
    (A(Dock), "dock|taskbar|task bar|launcher|app bar|icon bar|icons|program icons|row of icons|bar with the icons"),
    (A(TopBar), "top bar|menu bar|top panel"),
    (A(Trash), "trash|bin|recycle bin|wastebasket|waste basket|garbage|rubbish|trash can|trashcan|wastebin"),
    (A(Trash), "thrown away|threw away|threw out|thrown out|deleted things|deleted files|deleted stuff"),
    (A(Downloads), "downloads|download folder|downloads folder|downloaded things|downloaded files|downloaded stuff|downloaded"),
    (A(Disk), "disk|disc|drive|hard drive|hard disk|storage|space|room|memory card"),
    (A(Computer), "computer|machine|laptop|pc|system|desktop computer|os|notebook|yourself"),
    (A(Programs), "programs|program|apps|applications|software|packages"),
    (A(Weather), "weather|forecast"),
    (A(Folder), "folder|directory"),
    (A(List), "list|shopping list|grocery list|groceries list|shopping"),
    (Go(Off), "off|disable|kill|deactivate|stop|end|mute|silence|silent|hide|hidden|vanish|disappear|disappears|gone|get rid of|drop|quit|cut|cease|switch off|turn off|shut off|shut up|disconnect|remove|suppress"),
    (Go(On), "on|enable|activate|switch on|turn on|unmute|show|start|connect|back on|bring back|reconnect|allow|visible"),
    (Go(Bottom), "bottom|below|underneath|lower edge|lower side|bottom edge|lower end"),
    (Go(Top), "top|upper edge|upper side|top edge"),
    (Go(Way::Left), "left|left side|left edge"),
    (Go(Right), "right side|right edge|right hand side"),
    (Complaint, "too|so|way too|much too|hurt|hurts|hurting|burn|burning|burns|hate|annoying|annoys|awful|unbearable|cannot stand|sick of|tired of"),
    (Bothers, "bother|bothers|bothering|bothered|disturbs|distracts|distracting|distracted"),
    (Away, "away|leave|leaving|step out|step away|stepping away|until i am back|until i return|come back|coming back|be right back|am gone|absence|afk"),
    (Wish, "make|want|wants|need|set|switch|turn|get|have|give|put|like|should|let|change|be|go|convert|reset|move|align|keep"),
    (Not, "not|no|never|nothing|none|cannot|do not|without"),
    (Others, "nobody|no one|noone|anyone|anybody|others|other people|somebody|someone|strangers|people|anyone else|nobody else|no one else"),
    (Use, "use|uses|using|touch|touches|access|get in|see my|look at my|snoop|snooping|mess with|open my"),
    (Open, "open|load|launch|run|grab|view|see|look at|look into|look in|read|edit|bring up|pull up|fire up|get me|take me to|go to|work on|check out|access|enter|visit|browse|display|continue|navigate|navigate to"),
    (Find, "where|find|locate|search|search for|look for|looking for|lost|track down|whereabouts|cannot find|hunt|seek|went to|go missing|misplaced|dig up"),
    (Delete, "can go|may go|should go|is over|not needed|no longer needed|do not need|does not need|no use|is no good|useless|delete|erase|discard|bin|toss|throw away|throw out|trash|get rid of|scrap|dump|ditch|remove|destroy"),
    (Make, "create|new|make|build|set up|start"),
    (Add, "add|put|include|insert|attach|pin|stick|write|jot|note|append|need|buy|get"),
    (Close, "close|quit|exit|shut|end|kill|stop"),
    (Another, "move|copy|rename|send|mail|email|compare|convert|print|zip|share|install|uninstall|explain|translate|write|resize|upload|sort|merge"),
    (Lock, "lock|locked|block"),
    (Sleep, "sleep|nap|suspend|hibernate|standby|stand by"),
    (Restart, "restart|reboot|start again|start over"),
    (LogOut, "log out|logout|sign out|log off|sign off"),
    (Shut, "shut down|shutdown|power down|power off|switch off|turn off|turn itself off|shut off|goes off|go off"),
    (Finished, "done for today|finished for today|done for the day|finished for the day|end of the day|call it a day|calling it a day|done for tonight|done working|finished working|end the day|end day"),
    (Undo, "undo|revert|rewind|roll back|reverse|take that back|take it back|undid|change it back|put it back|go back|step back|restore"),
    (Before, "as it was|how it was|like it was|like before|as before|the way it was|was before|were before|things were|they were|used to be|before that|last change|last thing|last move|last action|last step|previous state|that was wrong|was a mistake"),
    (Picture, "picture|photo|image|snapshot|snap|shot|photograph|pic"),
    (Catch, "capture|screenshot|screen shot|screen grab|screengrab|print screen|printscreen|screencap|snip"),
    (Newest, "newest|latest|up to date|current|new versions|newer|most recent"),
    (Renew, "update|updates|upgrade|upgrades|updated|upgraded|refresh|patch"),
    (Fills, "fills|filling|fill|taking up|takes up|take up|eating|eats|eat up|eating up|uses up|using up|full|usage|hogging|hogs|biggest"),
    (Mark::Left, "left|free|remaining|enough|available"),
    (Well, "ok|okay|all right|alright|fine|healthy|health|well|doing|feeling|status|shape|working right|working properly|sick|ill|condition"),
    (Tidy, "tidy|tidy up|clean|clean up|sort|sort out|organize|organise|order|mess|messy|straighten|straighten up|declutter|arrange|chaos"),
    (Pause, "pause|stop|halt|hold"),
    (Next, "next|skip|another"),
    (Signal, "timer|alarm|remind|reminder|tell me|ring|signal|beep|let me know|warn|warn me|call me|wake|wake me|alert|alert me|buzz|ping me|notify|notify me|give me a shout|countdown|count down"),
    (Which, "what|which|what is|what is in|how much|how is|how are|whether|is it|is there"),
    (Kind, "file|files|document|documents|doc|table|sheet|spreadsheet|recipe|game|games|photos|pictures|photo|picture|pic|pics|video|movie|called|named|saved|tool|version|copy"),
    (Lasting, "default|automatically|automatic|every|startup|start up|login|log in|always|usually|schedule|at night|at noon|tomorrow"),
    (Filler, "at all|once more|one more time|a|an|the|my|your|me|i|you|it|its|that|this|these|those|is|are|am|was|and|or|but|of|to|in|for|with|at|from|as|by|can|could|would|will|please|just|now|here|there|then|some|all|bit|a bit|little bit|a little|paco|hey|hi|hello|thanks|thank|kindly|right|right now|again|also|very|really|quite|time|do|does|did|if|because|since|when|while|we|our|us|them|they|he|she|him|her|his|so that|up on|good|dear|sir|friend|maybe|perhaps|today|tonight|way|thing|things|stuff|one|any|em|got|gotta|gonna|going|been|has|had|were|able|possible|help|show me|yes|well then|well|oh|okay so|um|uh|you know|i mean|kind of|sort of|only|even|still|already|longer|anymore|any more|completely|entire|entirely|whole|instead|mine|ones|them all|eyes|eye|moment|minute|while i|out|into|over|across|along|around|about|quickly|quick|fast|asap|everywhere|say|each|both|nah|nope|preferences|prefs|file|files|take|bring|hit|flip|pull|push|couple|few|menu|menus|bunch|last|old|yeah|yep|yup|actually|basically|honestly|literally|absolutely|totally|total|seriously|truly|simply|greatly|think|guess|feel|believe|hope|wonder|whatsoever|coming|getting|anyway|though|although|however|ask|asking|mind|second|sec|bro|mate|dude|man|lol|omg|pls|plz|thx|ugh|hmm|umm|uhh|er|erm|know|much|wish|used|settings|setting|level|connection|own|goes|come|came|looks|cheers|love|lovely|ma'am|darling|yo|fam|pal|buddy|guys|tell|whatever|wait|sure|try|may|must|exactly|specifically|currently|real|kinda|sorta|gotcha|having|driving|than|especially|other|others'|lot|lots|somewhere|something|anything|somehow"),
];

/// Better than any thing alone: the comparing form says what is wished for.
#[rustfmt::skip]
const COMPARED: &[(&str, Mark)] = &[
    ("louder", Is(Sound, More)), ("quieter", Is(Sound, Less)), ("softer", Is(Sound, Less)),
    ("brighter", Is(Screen, More)), ("dimmer", Is(Screen, Less)), ("darker", Is(Screen, Less)),
    ("bigger", Size(More)), ("larger", Size(More)), ("smaller", Size(Less)), ("tinier", Size(Less)),
];

/// What someone has, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Own {
    App(String),
    File(PathBuf),
    Folder(PathBuf),
}

impl Own {
    fn name(&self) -> String {
        match self {
            Own::App(name) => name.to_lowercase(),
            Own::File(path) => path.file_stem().map_or(String::new(), lower),
            Own::Folder(path) => path.file_name().map_or(String::new(), lower),
        }
    }
}

fn lower(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().to_lowercase()
}

/// What was understood, as a request that I know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sense {
    pub request: String,
    /// Enough of the sentence speaks for it to just do it.
    pub sure: bool,
}

struct Said {
    /// In lower case, as it is looked up.
    low: Vec<String>,
    /// As it was typed, for names.
    typed: Vec<String>,
    marks: Vec<(Mark, usize, usize)>,
    /// Where one thought ends and another begins.
    breaks: Vec<usize>,
}

const LONGEST: usize = 45;

/// What stands before the name of something: "the program Maps".
const NAMING: &[&str] = &[
    "called",
    "named",
    "program",
    "app",
    "application",
    "folder",
    "file",
    "document",
    "game",
];

/// The likeliest request behind these words.
pub(super) fn of(
    text: &str,
    own: &dyn Fn(&str) -> Vec<Own>,
    cities: &dyn Fn(&str) -> bool,
) -> Option<Sense> {
    let said = Said::read(text)?;
    if said.asks_about_it() {
        return said.question(cities);
    }
    if said.is_no_wish() {
        return None;
    }
    // "The folder named Letters" says that it is a name.
    if NAMING.iter().any(|w| said.word(w)) {
        if let Some(sense) = said.with_a_name(own, true) {
            return Some(sense);
        }
    }
    said.known(cities)
        .or_else(|| said.with_a_name(own, false))
        .or_else(|| said.a_site())
        .or_else(|| said.new_folder())
        .or_else(|| said.for_the_list())
}

/// A word that carries a meaning, and one that nothing here stands for.
pub(super) fn says_something_else(word: &str) -> bool {
    // Half of something known, like the "clean" in "clean up".
    let half = |low: &str| {
        let mut phrases = WORDS.iter().flat_map(|(_, words)| words.split('|'));
        phrases.any(|phrase| phrase.contains(' ') && phrase.split(' ').any(|part| part == low))
    };
    Said::read(word)
        .is_some_and(|said| said.unplaced(&[]) > 0 && !said.low.iter().any(|low| half(low)))
}

/// Words that want something else than to have this opened: "add", "remove",
/// "at the top left", "every morning". Where a thought of its own names it and
/// says nothing against it, the rest of the sentence is about something else.
pub(super) fn against_opening(text: &str, name: &str) -> Vec<String> {
    left_over(text, name, true)
}

/// `strictly` counts words that nobody here knows too, when nothing in the
/// sentence asks to have it open.
fn left_over(text: &str, name: &str, strictly: bool) -> Vec<String> {
    let Some(said) = Said::read(text) else {
        return Vec::new();
    };
    let own: Vec<String> = plain_words(name).into_iter().map(|w| w.0).collect();
    let of_the_name = |at: usize| own.contains(&said.low[at]);
    let goes_along = |mark: &Mark, word: &str| match mark {
        Open | Filler | Unknown | Kind | Find | Which | Well | Use | Undo | Newest | Next
        | Others | Complaint | Bothers | Away | Before | Fills => true,
        Go(On) => word != "on",
        A(thing) => !matches!(thing, Clock | Dock | TopBar | Weather | Messages | List),
        Is(Music, On) => true,
        Wish => ![
            "make", "put", "set", "change", "convert", "reset", "move", "align", "keep",
        ]
        .contains(&word),
        _ => false,
    };
    let mut wrong: Vec<String> = Vec::new();
    let mut start = 0;
    for end in &said.breaks {
        let of_it = |at: usize| (start..*end).contains(&at);
        let (mut against, mut unknown) = (Vec::new(), Vec::new());
        for at in start..*end {
            let word = said.low[at].as_str();
            let mut marks = said
                .marks
                .iter()
                .filter(|(_, from, to)| (*from..*to).contains(&at));
            let number = word.chars().all(|c| c.is_ascii_digit());
            let says_nothing = marks.clone().all(|(mark, ..)| *mark == Unknown);
            let fits = says_nothing
                || marks.any(|(mark, from, to)| goes_along(mark, &said.low[*from..*to].join(" ")));
            if of_the_name(at) {
                continue;
            }
            if number || !fits {
                against.push(word.to_string());
            } else if says_nothing {
                unknown.push(word.to_string());
            }
        }
        let opens = said
            .marks
            .iter()
            .any(|(mark, at, _)| matches!(mark, Open | Find | Use | Wish) && of_it(*at));
        // "Settings menu shorter": nothing in it asks to see it, and I don't
        // know what the rest wants.
        if !opens && strictly {
            against.append(&mut unknown);
        }
        // "Light on dark, like a terminal" is what it should look like. "I'd
        // like a terminal" is a wish.
        let compared = (start..*end).filter(|at| of_the_name(*at)).any(|at| {
            let from = at.saturating_sub(3).max(start);
            let like = (from..at).rev().find(|i| said.low[*i] == "like");
            like.is_some_and(|like| {
                let before = like.checked_sub(1).map(|i| said.low[i].as_str());
                !matches!(
                    before,
                    Some("i" | "i'd" | "id" | "would" | "we" | "we'd" | "you")
                )
            })
        });
        if compared {
            against.push("like".to_string());
        }
        let named = (start..*end).any(of_the_name);
        if against.is_empty() && (opens || named) {
            return Vec::new();
        }
        wrong.extend(against);
        start = *end;
    }
    wrong
}

/// A guess that only opens what they want something else with. It may still be
/// asked about when there is only a word that I don't know.
pub(super) fn opens_instead(text: &str, request: &str) -> bool {
    let name = request.strip_prefix("open ");
    name.is_some_and(|name| !left_over(text, name, false).is_empty())
}

/// What people talk about along with each subject. Words that belong to what a
/// request is about say nothing against it: "readable" with letters, "cozy"
/// with a warm screen. The same words with another subject do.
#[rustfmt::skip]
const GOES_WITH: &[(&[Thing], &str)] = &[
    (&[Sound, Music], "speaker|speakers|music|ear|ears|hear|hearing|listen|listening|output|room|blast|blasts|sleeping|neighbors|neighbours|baby|headache|level|decibels|knob|notch|racket|din|crazy|peace|calm|silently|tone|play|playing|plays|coming|comes|bass|quieter|louder|loudly|quietly|video|movie|radio|voice|voices|hush|shush|boom|echo|beat|beats|band|artist|singer|next|previous|skip"),
    (&[Screen], "eyes|eyesight|vision|glow|glows|night|evening|sun|sunlight|outside|harsh|intense|strong|stronger|headache|shine|lamp|level|output|reading|sight|glasses|tired|strain|straining|lit|panel|lcd|darker|brighter|dimmer|lighter|lighting|contrast|sleeping"),
    (&[Letters], "size|sizes|sized|read|reads|reading|readable|legible|eyes|eyesight|glasses|squint|squinting|bigger|smaller|larger|sight|see|clearly|easily|written|type|typing|zoom|scale|old|blurry|page|pages|width|height|fine|vision|headline"),
    (&[Look], "back|used|bright|night|day|evening|glaring|harsh|prefer|tone|skin|reset|return|switch|shade|clean|classic|old|normal|before|eyes|application|application's|modern|gray|grey"),
    (&[Warmth], "evening|evenings|night|nights|glow|glows|glowing|cozy|cosy|vibes|vibe|soft|softer|relax|relaxing|calm|sleep|bed|bedtime|tone|tones|tint|temperature|harsh|shift|feel|feels|sundown|dusk|sun|candle|fire|fireplace|lamp|red|yellow|gold|golden|eyes|turns|comfy|soothing|blue"),
    (&[Wifi], "connection|connections|connected|connect|network|networks|net|web|router|signal|local|offline|needed|cable|airplane|flight|link|linked|surf|surfing|browse|browsing|data|modem|hotspot"),
    (&[Bluetooth], "pair|pairs|paired|pairing|link|linked|connect|connects|connected|connection|connecting|device|devices|gadget|gadgets|cable|cables|wire|wires|instantly|find|finds|radio|listen|audio|music|mouse|keyboard|speaker|controller|phone|automatically|auto"),
    (&[Messages], "focus|focused|concentrate|concentrating|work|working|appear|appears|appearing|show|showing|shows|quiet|silence|silent|peace|alone|bug|bugs|bugging|annoy|break|meeting|meetings|call|study|studying|while|wait|come|comes|coming|flash|flashing|corner|screen|hour|hours|busy|leave|appearing"),
    (&[Clock], "hour|hours|minute|minutes|tells|telling|show|shows|showing|widget|numbers|digits|seconds|date|corner|watch|stare|staring|ticking|see|look|looking|display|displayed|desktop"),
    (&[Dock], "row|line|edge|side|strip|bar|place|position|sit|sits|lower|upper|under|align|aligned|move|moved|shortcut|shortcuts|pinned|strip|panel|floating|border|buttons|symbols|pictures|where"),
    (&[Trash], "items|item|list|log|history|last|recent|recently|gone|lost|old|inside|contents|contains|tossed|deleted|removed|thrown|dumped|discarded|threw|toss|see|happened|empty"),
    (&[Downloads], "mess|messy|chaos|chaotic|disorder|organize|organise|organized|sort|sorted|sorting|arrange|arranged|order|ordered|group|groups|grouped|type|types|kind|kinds|neat|tidy|clean|cluttered|clutter|pile|piles|files|folders|place"),
    (&[Disk, Computer], "full|taking|takes|taken|uses|usage|used|use|details|report|breakdown|biggest|largest|folders|files|free|gigabytes|gigs|gb|occupied|occupies|occupying|fills|filling|filled|hog|hogging|eats|eating|most|everything|hard|inside|box|left|room"),
    (&[Computer], "running|runs|work|works|working|smooth|smoothly|errors|error|healthy|health|status|state|condition|glitch|glitches|properly|fine|functioning|happening|problem|problems|trouble|issue|issues|shape|check|checking|worried|wrong|else|prevent|leave|step|stepping|password|secure|safe|safely|protect|break|away|private|alone|power|powered|day|end|done|night|evening|finished|energy|button"),
    (&[Programs], "version|versions|latest|newest|newer|new|install|installed|outdated|old|fresh|current|date|everything|system|patch|patches|patched|release|releases|download|application|application's|refresh|running|upgrade|upgrades|upgraded|security"),
    (&[Folder], "new|name|names|store|stored|storing|save|saved|keep|kept|keeping|organize|place|create|created|empty|put|inside|collect|directory|files|file|documents|pictures"),
    (&[List], "shop|store|buy|buying|purchase|need|needed|needs|market|supermarket|groceries|grocery|low|running|remember|forget|next|items|item|write|written|out|ran|missing|pick"),
];

/// The words that belong to what a request is about.
pub(super) fn belongs(word: &str, request: &str) -> bool {
    let word = word.to_lowercase();
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let Some(asked) = Said::read(request) else {
        return false;
    };
    let mut things: Vec<Thing> = asked.marks.iter().filter_map(|m| thing_of(&m.0)).collect();
    let said = |words: &[Mark]| words.iter().any(|mark| asked.has(*mark));
    if asked.word("typo") || asked.word("typos") {
        const SLIPS: &str = "fix|fixes|fixing|correct|correcting|repair|mend|mistake|mistakes|spelling|slip|slips|command|commands";
        return SLIPS.split('|').any(|w| w == word);
    }
    if said(&[Mark::Undo]) {
        const UNDO: &str = "last|action|previous|state|before|back|how|move|mistake|mistakes|wrong|step|change|changes|changed|did|happened|earlier|prior|reverse|revert|return|specific|original|error";
        return UNDO.split('|').any(|w| w == word);
    }
    if said(&[Mark::Catch, Mark::Picture]) {
        things.push(Screen);
        const PICTURE: &str = "current|currently|view|exactly|see|grab|send|later|shot|capture|image|photo|save|now|show|displayed|visible|copy|moment";
        if PICTURE.split('|').any(|w| w == word) {
            return true;
        }
    }
    if said(&[
        Mark::Lock,
        Mark::Shut,
        Mark::Sleep,
        Mark::Restart,
        Mark::LogOut,
    ]) {
        things.push(Computer);
    }
    GOES_WITH
        .iter()
        .filter(|(about, _)| about.iter().any(|thing| things.contains(thing)))
        .any(|(_, words)| words.split('|').any(|w| w == word))
}

/// Whether a request touches what somebody keeps: files, folders and lists. A
/// guess is never enough for that, however sure it looks, so it is asked first.
pub(super) fn writes(request: &str) -> bool {
    let first = request.split(' ').next().unwrap_or_default();
    [
        "add", "delete", "make", "move", "rename", "remove", "tidy", "put",
    ]
    .contains(&first)
        && super::icons::understand(request).is_none()
        && !["make the ", "make everything ", "put the "]
            .iter()
            .any(|setting| request.starts_with(setting))
}

/// "Give me a list of films", "list the planets": a wish to be told
/// something, and nothing to put on a list of theirs.
pub(super) fn wants_to_be_told(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let puts = words
        .iter()
        .any(|w| ["add", "put", "place", "onto"].contains(w));
    let lists_them = words
        .iter()
        .find(|w| !["please", "can", "could", "you", "now", "hey", "ok", "paco"].contains(w))
        .is_some_and(|w| *w == "list");
    let of = words.windows(2).any(|w| {
        ["list", "lists", "lst", "listing"].contains(&w[0])
            && ["of", "with", "about", "for", "on"].contains(&w[1])
    });
    let new_one = words
        .windows(2)
        .any(|w| ["a", "some", "any", "another"].contains(&w[0]) && w[1].starts_with("list"));
    !puts && (lists_them || of || new_one)
}

/// "It's" is "it is", "wikipédia" is "wikipedia".
fn plain_words(text: &str) -> Vec<(String, String, bool)> {
    let mut words = Vec::new();
    for typed in text.split_whitespace() {
        let ends = typed.ends_with([',', '.', ';', ':', '!', '?', ')']);
        let core = typed.trim_matches(|c: char| !c.is_alphanumeric());
        if core.is_empty() {
            if let Some((_, _, end)) = words.last_mut() {
                *end = true;
            }
            continue;
        }
        let low: String = core
            .to_lowercase()
            .replace('\u{2019}', "'")
            .chars()
            .map(without_accent)
            .collect();
        let long = match low.as_str() {
            "can't" | "cant" | "cannot" => "cannot".to_string(),
            "won't" | "wont" => "will not".into(),
            "im" => "i am".into(),
            "its" => "it is".into(),
            "whats" => "what is".into(),
            "wheres" => "where is".into(),
            "thats" => "that is".into(),
            "dont" => "do not".into(),
            "twenty" => "20".into(),
            "thirty" => "30".into(),
            "forty" => "40".into(),
            "fifty" => "50".into(),
            "sixty" => "60".into(),
            "fifteen" => "15".into(),
            "ten" => "10".into(),
            "five" => "5".into(),
            "pls" | "plz" => "please".into(),
            "wanna" => "want to".into(),
            "u" => "you".into(),
            _ => low
                .replace("n't", " not")
                .replace("'s", " is")
                .replace("'re", " are")
                .replace("'m", " am")
                .replace("'ll", " will")
                .replace("'ve", " have")
                .replace("'d", " would")
                .replace(['-', '/'], " "),
        };
        let parts: Vec<&str> = long.split_whitespace().collect();
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let own = if parts.len() == 1 { core } else { part };
            words.push((part.to_string(), own.to_string(), last && ends));
        }
    }
    words
}

fn without_accent(c: char) -> char {
    match c {
        '\u{e0}'..='\u{e5}' => 'a',
        '\u{e8}'..='\u{eb}' => 'e',
        '\u{ec}'..='\u{ef}' => 'i',
        '\u{f2}'..='\u{f6}' | '\u{f8}' => 'o',
        '\u{f9}'..='\u{fc}' => 'u',
        '\u{e7}' => 'c',
        '\u{f1}' => 'n',
        _ => c,
    }
}

impl Said {
    fn read(text: &str) -> Option<Self> {
        let words = plain_words(text);
        if words.is_empty() || words.len() > LONGEST || text.contains('\n') {
            return None;
        }
        let low: Vec<String> = words.iter().map(|w| w.0.clone()).collect();
        let typed = words.iter().map(|w| w.1.clone()).collect();
        let mut breaks: Vec<usize> = (0..words.len())
            .filter(|i| words[*i].2)
            .map(|i| i + 1)
            .collect();
        for (i, word) in low.iter().enumerate() {
            if [
                "and", "because", "but", "since", "cause", "cos", "then", "so",
            ]
            .contains(&word.as_str())
                && i > 0
                || gives_a_reason(&low, i)
            {
                breaks.push(i);
            }
        }
        breaks.push(words.len());
        breaks.sort_unstable();
        breaks.dedup();
        let mut marks = Vec::new();
        let mut at = 0;
        while at < low.len() {
            // The longest that is known: "turn down" before "turn".
            let known = (1..=4.min(low.len() - at)).rev().find_map(|length| {
                let these = low[at..at + length].join(" ");
                let all = meanings(&these);
                (!all.is_empty()).then_some((length, all))
            });
            // "On this machine" switches nothing on.
            let place = ["on", "off"].contains(&low[at].as_str())
                && low.get(at + 1).is_some_and(|next| {
                    ["this", "that", "the", "my", "your", "a"].contains(&next.as_str())
                });
            // "Too bright" complains. "So it doesn't" goes on.
            let next = low.get(at + 1).map(|w| meanings(w)).unwrap_or_default();
            let leads = ["so", "too"].contains(&low[at].as_str())
                && !next
                    .iter()
                    .any(|m| matches!(m, Is(..) | Size(_) | Go(Dark | Light) | Fills));
            match known {
                Some((1, _)) if place || leads => {
                    marks.push((Filler, at, at + 1));
                    at += 1;
                }
                Some((length, all)) => {
                    marks.extend(all.into_iter().map(|mark| (mark, at, at + length)));
                    at += length;
                }
                None => {
                    marks.push((Unknown, at, at + 1));
                    at += 1;
                }
            }
        }
        // "The little ears" are ears, and nothing has to get smaller.
        let of_something_else = |(mark, at, to): (Mark, usize, usize)| {
            matches!(mark, Size(_))
                && at > 0
                && ["the", "my", "a", "these", "those", "some"].contains(&low[at - 1].as_str())
                && compared(&low[at]).is_none()
                && marks.iter().any(|(m, i, _)| *i == to && *m == Unknown)
        };
        // "Be quiet, so I can read my words" wants nothing of the words.
        let only_why = |(mark, at, _): (Mark, usize, usize)| {
            let clause = breaks.iter().rfind(|start| **start <= at);
            matches!(mark, A(_)) && clause.is_some_and(|start| gives_a_reason(&low, *start))
        };
        let marks = marks
            .iter()
            .map(|mark| match of_something_else(*mark) || only_why(*mark) {
                true => (Filler, mark.1, mark.2),
                false => *mark,
            })
            .collect();
        Some(Self {
            low,
            typed,
            marks,
            breaks,
        })
    }

    fn has(&self, mark: Mark) -> bool {
        self.marks.iter().any(|(m, _, _)| *m == mark)
    }

    fn at(&self, mark: Mark) -> Option<usize> {
        self.marks.iter().find(|(m, _, _)| *m == mark).map(|m| m.1)
    }

    fn word(&self, word: &str) -> bool {
        self.low.iter().any(|w| w == word)
    }

    fn starts(&self, start: &str) -> bool {
        self.low.join(" ").starts_with(start)
    }

    /// Wants to know something about it, and not to have it done.
    fn asks_about_it(&self) -> bool {
        let wish = ["way to", "possible to", "can you", "could you", "able to"];
        let all = self.low.join(" ");
        let first = self.low[0].as_str();
        let asks = [
            "why", "who", "when", "how", "what", "which", "is", "are", "was", "does", "did", "do",
            "has", "tell",
        ];
        asks.contains(&first)
            && !self.starts("do not")
            && !wish.iter().any(|w| all.contains(w))
            // "What do you see right now, take a picture."
            && !self.has(Catch)
    }

    /// How much of the sentence is known words, of those that say something.
    fn mostly_known(&self) -> f32 {
        let (mut known, mut unknown) = (0, 0);
        let mut last = usize::MAX;
        for (mark, at, _) in &self.marks {
            if *at == last {
                continue;
            }
            last = *at;
            match mark {
                Unknown => unknown += 1,
                Filler => {}
                _ => known += 1,
            }
        }
        known as f32 / (known + unknown).max(1) as f32
    }

    /// Something that only gets looked up, or that is asked about first.
    fn harmless(&self, request: impl Into<String>) -> Option<Sense> {
        Some(Sense {
            request: request.into(),
            sure: true,
        })
    }

    fn sense(&self, request: impl Into<String>) -> Option<Sense> {
        let known = self.mostly_known();
        (known >= 0.3).then(|| Sense {
            request: request.into(),
            sure: known >= 0.5 || known >= 0.4 && self.unplaced(&[]) <= 2,
        })
    }

    fn question(&self, cities: &dyn Fn(&str) -> bool) -> Option<Sense> {
        if let Some(city) = self.city(cities) {
            return self.harmless(format!("what time is it in {city}"));
        }
        if self.starts("why")
            || self.starts("how do")
            || self.starts("how can")
            || self.starts("how to")
        {
            return None;
        }
        if self.has(A(Trash)) && !self.word("empty") {
            return self.harmless("what is in the trash");
        }
        if self.has(Fills) && (self.has(A(Disk)) || self.has(A(Computer))) {
            return self.harmless(t!("sense.whats_taking_up_space"));
        }
        if self.has(A(Disk)) && self.has(Mark::Left) {
            return self.harmless("how much disk space is left");
        }
        if self.has(A(Computer)) && self.has(Well) {
            return self.harmless("how is my computer doing");
        }
        None
    }

    /// "Tokyo" in "hour in Tokyo now".
    fn city(&self, cities: &dyn Fn(&str) -> bool) -> Option<String> {
        if !["time", "clock", "hour", "late", "oclock"]
            .iter()
            .any(|w| self.word(w))
        {
            return None;
        }
        (1..=3).rev().find_map(|length| {
            (0..(self.low.len() + 1).saturating_sub(length)).find_map(|at| {
                let name = self.low[at..at + length].join(" ");
                cities(&name).then_some(name)
            })
        })
    }

    /// Each thing with the way it should go. A wish beats a complaint, and
    /// two that contradict each other are none.
    fn wishes(&self) -> Vec<(Option<Thing>, Way)> {
        let (mut wished, mut implied) = (Vec::new(), Vec::new());
        let mut from = 0;
        let mut told: Vec<Thing> = Vec::new();
        for (mark, _, _) in &self.marks {
            if let Some(thing) = thing_of(mark).filter(|t| !general(*t) && !told.contains(t)) {
                told.push(thing);
            }
        }
        let only = (told.len() == 1).then(|| told[0]);
        for to in &self.breaks {
            let part: Vec<Mark> = self
                .marks
                .iter()
                .filter(|(_, at, _)| (from..*to).contains(at))
                .map(|m| m.0)
                .collect();
            let words = &self.low[from..*to];
            from = *to;
            let named: Vec<Thing> = part.iter().filter_map(thing_of).collect();
            // "The computer should stop using it": of the two, the wireless.
            let telling = named.iter().copied().find(|thing| !general(*thing));
            let thing = telling.or(only).or(named.first().copied());
            let complains = part.contains(&Complaint) || part.contains(&Bothers);
            let wants = part.contains(&Wish) || part.contains(&Make) || part.contains(&Open);
            let states = !wants
                && words
                    .iter()
                    .any(|w| ["is", "are", "gets", "looks"].contains(&w.as_str()));
            let not = part.contains(&Not);
            // "Turn it down, loud as hell": what is wished for was said, and
            // how it is comes on its own.
            let beside = !wants
                && self
                    .marks
                    .iter()
                    .any(|(m, _, _)| matches!(m, Go(Less | More | Off)));
            // "Less bright", "remove the white", "kill the dark".
            let taken_away = |i: usize| {
                part[..i]
                    .iter()
                    .rev()
                    .take(3)
                    .any(|m| matches!(m, Go(Less | Off) | Delete))
            };
            for (i, mark) in part.iter().enumerate() {
                let compared = COMPARED.iter().any(|(_, m)| m == mark)
                    && words.iter().any(|w| compared(w).is_some());
                // "Dark mode, kill the white" says twice what it should be.
                let both =
                    matches!(mark, Go(Dark | Light)) && self.has(Go(Dark)) && self.has(Go(Light));
                let flipped = (complains || states || beside && !both) && !compared;
                let (of, way) = match mark {
                    // "Show me a sound" turns nothing on. A clock can be shown.
                    Go(On)
                        if words.contains(&"show".to_string())
                            && thing.is_some_and(|t| ![Clock, Dock, TopBar].contains(&t))
                            && !["on", "back", "enable", "unmute"]
                                .iter()
                                .any(|w| words.contains(&w.to_string())) =>
                    {
                        continue
                    }
                    Go(way) => (thing, *way),
                    // "The screen should be quiet" is about no sound.
                    Is(Sound, _) if named.contains(&Screen) && !named.contains(&Sound) => continue,
                    Is(of, way) => (Some(*of), *way),
                    Size(way) => (thing, *way),
                    // Not needed is off, for what can be switched.
                    Delete if thing.is_some_and(can_be_off) && !part.contains(&Go(Off)) => {
                        (thing, Off)
                    }
                    _ => continue,
                };
                let is_quality = matches!(mark, Is(..) | Size(_)) || matches!(way, Dark | Light);
                let way = if is_quality && flipped {
                    opposite(way)
                } else {
                    way
                };
                // "No white", "not so loud", but not in "no, louder".
                let negated = not && part[..i].iter().rev().take(3).any(|m| *m == Not);
                // "So it does not connect."
                let not_on = way == On && part[..i].iter().rev().take(2).any(|m| *m == Not);
                let way = if not_on { Off } else { way };
                let against = is_quality && (negated || taken_away(i) || less_of(&part, i));
                let way = if against && !flipped {
                    opposite(way)
                } else {
                    way
                };
                let list = if is_quality && flipped {
                    &mut implied
                } else {
                    &mut wished
                };
                if !list.contains(&(of, way)) {
                    list.push((of, way));
                }
            }
            // "No sound", "nothing should pop up".
            // Near it: "no sound", "no messages". Not "the wireless, without me".
            let near = |thing: Thing| {
                let at = |mark: Mark| part.iter().position(|m| *m == mark);
                match (at(Not), at(A(thing))) {
                    (Some(not), Some(thing)) => not.abs_diff(thing) <= 4,
                    (_, named) => named.is_none(),
                }
            };
            if let Some(thing) = thing.filter(|thing| not && near(*thing)) {
                let nothing_else = !part
                    .iter()
                    .any(|m| matches!(m, Is(..) | Size(_) | Go(Dark | Light | More | Less)));
                if nothing_else && !wished.contains(&(Some(thing), Off)) {
                    wished.retain(|w| *w != (Some(thing), On));
                    wished.push((Some(thing), Off));
                }
            }
        }
        wished.extend(implied);
        wished
    }

    fn known(&self, cities: &dyn Fn(&str) -> bool) -> Option<Sense> {
        let has = |thing| self.has(A(thing));
        let switched = self
            .marks
            .iter()
            .any(|(m, _, _)| thing_of(m).is_some_and(can_be_off));
        if let Some(city) = self.city(cities) {
            return self.harmless(format!("what time is it in {city}"));
        }
        if let Some(wait) = self.how_long() {
            return self.sense(format!("set a timer for {wait}"));
        }
        if self.has(Catch) || self.has(Picture) && has(Screen) && !self.has(Find) {
            return self.sense("take a screenshot");
        }
        if self.has(Finished) {
            return self.harmless("shut down the computer");
        }
        if self.has(LogOut) {
            return self.sense("log out");
        }
        if !switched
            && (self.has(Undo)
                && (self.has(Before) || self.low.len() <= 4 || self.mostly_known() > 0.7)
                || self.has(Before) && !has(Trash))
        {
            return self.sense("undo that");
        }
        if self.has(Renew) && !has(Downloads)
            || self.has(Newest) && has(Programs)
            || self.has(Newest) && (self.word("versions") || self.word("version"))
        {
            return self.sense("update everything");
        }
        if self.is_another_job() && !has(Dock) && !has(Downloads) {
            return None;
        }
        if has(Downloads) && self.has(Tidy) {
            return self.sense("tidy up my downloads");
        }
        if has(Trash) && !self.has(Not) && !self.has(Lasting) {
            let empties = ["empty", "clear", "clean"].iter().any(|w| self.word(w));
            let looks =
                self.has(Open) || self.has(Go(On)) || self.has(Which) || self.low.len() <= 3;
            if empties {
                return self.sense("empty the trash");
            }
            if looks {
                return self.harmless("what is in the trash");
            }
        }
        if (has(Disk) || has(Computer)) && self.has(Fills) && !switched {
            return self.harmless(t!("sense.whats_taking_up_space"));
        }
        if has(Computer) && self.has(Well) && !switched {
            return self.harmless("how is my computer doing");
        }
        let machine = has(Computer) || has(Screen) || self.has(Away) || self.low.len() <= 4;
        if self.has(Lock) && machine
            || self.has(Others) && (self.has(Use) || self.has(Lock)) && !has(Wifi)
        {
            return self.sense("lock the screen");
        }
        let of_the_machine = self.unplaced(&[]) == 0
            && !self
                .marks
                .iter()
                .any(|(m, _, _)| matches!(m, A(t) if *t != Computer));
        if (has(Computer) || of_the_machine) && !switched {
            let small = [
                (Restart, "restart the computer"),
                (Shut, "shut down the computer"),
                (Sleep, "put the computer to sleep"),
            ];
            if let Some((_, request)) = small.iter().find(|(mark, _)| self.has(*mark)) {
                return self.sense(*request);
            }
        }
        let off = ["turn", "switch", "shut", "power", "goes", "go"]
            .iter()
            .any(|w| self.word(w))
            && (self.word("off") || self.word("down"));
        if has(Computer)
            && off
            && self.unplaced(&[]) <= 2
            && !has(Sound)
            && !has(Wifi)
            && !has(Bluetooth)
        {
            return self.harmless("shut down the computer");
        }
        self.by_wish()
    }

    /// From the things and their ways.
    fn by_wish(&self) -> Option<Sense> {
        let has = |thing| self.has(A(thing));
        let wishes = self.wishes();
        let ways = |of: &[Thing]| -> Vec<Way> {
            let mut all: Vec<Way> = Vec::new();
            for (thing, way) in &wishes {
                let about = match thing {
                    Some(thing) => of.contains(thing),
                    None => of.iter().any(|thing| has(*thing)),
                };
                if about && !all.contains(way) {
                    all.push(*way);
                }
            }
            all
        };
        let one = |ways: &[Way], of: &[(Way, &str)]| -> Option<Sense> {
            // The first that fits, unless its opposite was wished as well.
            let (way, request) = ways
                .iter()
                .find_map(|way| of.iter().find(|(w, _)| w == way))?;
            let both = ways.contains(&opposite(*way)) && opposite(*way) != *way;
            let mut sense = self.sense(*request)?;
            sense.sure &= !both;
            Some(sense)
        };
        if has(Warmth) {
            let ways = ways(&[Warmth, Screen, Look]);
            let off = ways.contains(&Off) && !ways.contains(&On);
            return self.sense(if off {
                "turn off night light"
            } else {
                "turn on night light"
            });
        }
        if has(Bluetooth) {
            // Pairing takes more than having it on.
            let first = self.low.iter().find(|w| !is_filler(w));
            if first.is_some_and(|w| ["pair", "pairing", "link"].contains(&w.as_str())) {
                return None;
            }
            let off = ways(&[Bluetooth]).contains(&Off);
            return self.sense(if off {
                "turn bluetooth off"
            } else {
                "turn bluetooth on"
            });
        }
        let nothing_named = !self.marks.iter().any(|(m, _, _)| thing_of(m).is_some());
        // "Don't bother me with this" names nothing that could be switched, so
        // it isn't one for the whole computer.
        let points = ["this", "that", "it", "again", "these", "those"]
            .iter()
            .any(|w| self.word(w));
        if has(Messages) || self.has(Bothers) && nothing_named && !points {
            // Those of one app only are another matter.
            if self.word("from") && self.unplaced(&[]) > 0 {
                return None;
            }
            let ways = ways(&[Messages]);
            let phrase = self.low.join(" ");
            // It has a "not" in its name, so only what is said besides counts.
            let itself = phrase.find("do not disturb").map(|at| &phrase[..at]);
            let ends = |before: &str| {
                let off = ["off", "disable", "stop", "end", "leave", "quit", "without"];
                before.split(' ').any(|word| off.contains(&word))
            };
            let quiet = self.has(Pause) || self.has(Not) || ways.contains(&Off);
            let back = match itself {
                Some(before) => ends(before) || phrase.ends_with(" off"),
                None => !quiet && ways.contains(&On),
            };
            if back {
                return self.sense("turn off do not disturb");
            }
            return quiet
                .then(|| self.sense("turn on do not disturb"))
                .flatten();
        }
        if has(Wifi) {
            return one(
                &ways(&[Wifi]),
                &[(Off, "turn wifi off"), (On, "turn wifi on")],
            );
        }
        if has(Music) || self.has(Is(Music, On)) {
            let loud = ways(&[Sound, Music]);
            if let Some(sense) = one(
                &loud,
                &[(Less, "turn the volume down"), (More, "turn the volume up")],
            ) {
                return Some(sense);
            }
            if self.has(Next) {
                return self.sense("next song");
            }
            if self.has(Pause) || loud.contains(&Off) {
                return self.sense("pause the music");
            }
            let starts = self.has(Is(Music, On)) || self.word("start") || self.word("on");
            return (has(Music) && starts)
                .then(|| self.sense("play music"))
                .flatten();
        }
        if has(Clock) || self.has_the_time_on_screen() {
            return one(
                &self.all_ways(&wishes),
                &[(Off, "hide the clock"), (On, "show the clock")],
            );
        }
        if has(Dock) {
            return one(
                &self.all_ways(&wishes),
                &[
                    (Bottom, "put the dock at the bottom"),
                    (Way::Left, "put the dock on the left"),
                    (Right, "put the dock on the right"),
                    (Off, "hide the dock"),
                    (On, "show the dock"),
                ],
            );
        }
        let sizes: Vec<Way> = self.sizes(&wishes);
        if has(Letters) || self.cannot_read() {
            let wanted = match sizes.is_empty() && self.cannot_read() {
                true => vec![More],
                false => sizes.clone(),
            };
            if let Some(sense) = one(
                &wanted,
                &[
                    (More, "make the text bigger"),
                    (Less, "make the text smaller"),
                ],
            ) {
                return Some(sense);
            }
        }
        // The sound before the screen: "loud" can only be the one.
        let sound = ways(&[Sound]);
        let own_word = |thing: Thing| {
            // "Louder" alone is about the sound. "My mic louder" isn't.
            self.unplaced(&[]) == 0 && wishes.iter().any(|(of, _)| *of == Some(thing))
        };
        if has(Sound) || own_word(Sound) {
            let sound = match self.word("volume") && sound.contains(&Off) && self.word("cut") {
                true => vec![Less],
                false => sound,
            };
            return one(
                &sound,
                &[
                    (Less, "turn the volume down"),
                    (More, "turn the volume up"),
                    (Off, "mute the sound"),
                    (On, "unmute the sound"),
                ],
            );
        }
        let colors: Vec<Way> = self
            .all_ways(&wishes)
            .into_iter()
            .filter(|w| matches!(w, Dark | Light))
            .collect();
        if has(Look) && !colors.is_empty() {
            return one(
                &colors,
                &[
                    (Dark, "make everything dark"),
                    (Light, "make everything light"),
                ],
            );
        }
        if has(Screen) || own_word(Screen) {
            let mut ways = ways(&[Screen]);
            ways.extend(colors.iter().map(|w| if *w == Dark { Less } else { More }));
            // What hurts the eyes is too bright.
            if ways.is_empty() && self.has(Complaint) || self.word("glare") {
                ways = vec![Less];
            }
            if !sizes.is_empty() && self.marks.iter().any(|(m, _, _)| matches!(m, Size(_))) {
                return one(
                    &sizes,
                    &[
                        (More, "i want the screen bigger"),
                        (Less, "i want the screen smaller"),
                    ],
                );
            }
            return one(
                &ways,
                &[(Less, "dim the screen"), (More, "make the screen brighter")],
            );
        }
        None
    }

    fn all_ways(&self, wishes: &[(Option<Thing>, Way)]) -> Vec<Way> {
        wishes.iter().map(|(_, way)| *way).collect()
    }

    fn sizes(&self, wishes: &[(Option<Thing>, Way)]) -> Vec<Way> {
        self.all_ways(wishes)
            .into_iter()
            .filter(|w| matches!(w, More | Less))
            .collect()
    }

    /// "The time" is the clock when it is something to see.
    fn has_the_time_on_screen(&self) -> bool {
        (self.word("time") || self.word("hour") || self.word("hours"))
            && (self.has(A(Screen)) || self.word("see") || self.word("display"))
            && (self.has(Not) || self.has(Go(Off)))
    }

    fn cannot_read(&self) -> bool {
        (self.has(Not)) && (self.word("read")) && !self.word("file") && !self.word("document")
    }

    /// "20 minutes" when a signal is wanted for it.
    fn how_long(&self) -> Option<String> {
        let at = self.low.iter().position(|w| {
            w.parse::<u32>().is_ok()
                || w.trim_end_matches(char::is_alphabetic)
                    .parse::<u32>()
                    .is_ok()
        })?;
        let number: String = self.low[at]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        let unit = match self.low[at].len() > number.len() {
            true => self.low[at][number.len()..].to_string(),
            false => self.low.get(at + 1).cloned().unwrap_or_default(),
        };
        let unit = match unit.trim_end_matches('s') {
            "m" | "min" | "minute" => "minutes",
            "h" | "hr" | "hour" => "hours",
            "sec" | "second" => "seconds",
            _ => "",
        };
        let asked = self.has(Signal);
        let bare = unit.is_empty() && self.low.len() <= 4 && self.word("in");
        if !asked || unit.is_empty() && !bare {
            return None;
        }
        // Something to be reminded of is another request.
        if self.word("remind") && self.marks.iter().any(|(m, _, _)| *m == Unknown) {
            return None;
        }
        Some(format!(
            "{number} {}",
            if unit.is_empty() { "minutes" } else { unit }
        ))
    }

    /// A verb that needs more than a thing and a way, where a verb stands:
    /// "mail this", and not "the mail program".
    fn is_another_job(&self) -> bool {
        self.marks.iter().any(|(mark, at, _)| {
            *mark == Another
                && self
                    .marks
                    .iter()
                    .rfind(|(_, before, _)| before < at)
                    .is_none_or(|(_, before, _)| {
                        let word = self.low[*before].as_str();
                        ["to", "and", "please", "you", "just", "then", "not"].contains(&word)
                    })
        })
    }

    /// Words that say something and that I can't place.
    fn unplaced(&self, but: &[&str]) -> usize {
        self.marks
            .iter()
            .filter(|(mark, at, _)| *mark == Unknown && !but.contains(&self.low[*at].as_str()))
            .count()
    }

    /// Tells about someone, or about later and always, and wants nothing now.
    fn is_no_wish(&self) -> bool {
        let first = self.low[0].as_str();
        ["she", "he", "they", "we"].contains(&first) || self.word("why") || self.word("reason")
    }

    /// "Wikipedia on the screen please."
    fn a_site(&self) -> Option<Sense> {
        if self.is_another_job() || self.has(Close) || self.has(Find) {
            return None;
        }
        let site = self
            .low
            .iter()
            .find(|word| super::browser::well_known(word).is_some())?;
        // "Add my google account" isn't about the page.
        if self.unplaced(&[site.as_str()]) > 0 && !self.has(Open) {
            return None;
        }
        self.harmless(format!("open {site} in the browser"))
    }

    /// Whether a word says what to do with it.
    fn says_what(&self) -> bool {
        self.has(Open) || self.has(Find) || self.has(Delete) || self.has(Go(On))
    }

    /// "Called Letters".
    fn is_called(&self, name: &str) -> bool {
        self.low
            .windows(2)
            .any(|w| ["called", "named"].contains(&w[0].as_str()) && w[1] == name)
    }

    /// Something that is there was named.
    fn with_a_name(&self, own: &dyn Fn(&str) -> Vec<Own>, outright: bool) -> Option<Sense> {
        // "When I log in", "by default": another matter than opening it now.
        if self.has(Lasting) {
            return None;
        }
        let said = self.low.join(" ");
        let mut found: Vec<(usize, Own)> = own(&said)
            .into_iter()
            .filter_map(|thing| {
                let name = thing.name();
                let words: Vec<(String, String, bool)> =
                    plain_words(&name.replace(['_', '.', '(', ')'], " "));
                let words: Vec<&str> = words.iter().map(|w| w.0.as_str()).collect();
                let in_it = |w: &&str| self.low.iter().any(|l| l == w);
                // "Solitaire" for Aisleriot Solitaire, by the word that tells.
                if let Own::App(_) = thing {
                    let telling = |w: &&str| w.len() > 3 && meanings(w).is_empty();
                    let hits = words.iter().filter(|w| telling(w) && in_it(w)).count();
                    return (hits > 0).then_some((hits, thing));
                }
                let all = !words.is_empty() && words.iter().all(in_it);
                // One everyday word is hardly a name.
                let telling = words.len() > 1
                    || words
                        .first()
                        .is_some_and(|w| w.len() > 2 && meanings(w).is_empty())
                    || matches!(thing, Own::Folder(_)) && self.has(A(Folder))
                    || words.first().is_some_and(|w| self.is_called(w));
                (all && telling).then_some((words.len(), thing))
            })
            .collect();
        found.sort_by_key(|(length, _)| std::cmp::Reverse(*length));
        let longest = found.first()?.0;
        found.retain(|(length, _)| *length == longest);
        if self.has(A(Folder))
            && found
                .iter()
                .any(|(_, thing)| matches!(thing, Own::Folder(_)))
        {
            found.retain(|(_, thing)| matches!(thing, Own::Folder(_)));
        }
        let (_, thing) = (found.len() == 1).then(|| found.remove(0))?;
        let name = match &thing {
            Own::App(name) => name.clone(),
            Own::File(path) | Own::Folder(path) => path.file_name()?.to_string_lossy().into_owned(),
        };
        let folder = if matches!(thing, Own::Folder(_)) {
            " folder"
        } else {
            ""
        };
        let is_app = matches!(thing, Own::App(_));
        let words: Vec<(String, String, bool)> =
            plain_words(&thing.name().replace(['_', '.', '(', ')'], " "));
        let words: Vec<&str> = words.iter().map(|w| w.0.as_str()).collect();
        let unplaced = self.unplaced(&words);
        // Something goes into that folder, or comes out of it.
        let first = self.low.iter().position(|w| words.contains(&w.as_str()))?;
        let moves = matches!(thing, Own::Folder(_))
            && self.low[..first]
                .iter()
                .rev()
                .take(3)
                .any(|w| ["in", "into", "to", "from", "inside"].contains(&w.as_str()))
            && (unplaced > 0 || self.has(Add) && !self.has(Open));
        if self.is_another_job() || moves {
            return None;
        }
        // "The one called ..." leaves no doubt about which.
        let by_name = self.low[..first]
            .iter()
            .rev()
            .take(2)
            .any(|w| NAMING.contains(&w.as_str()));
        if outright && !by_name {
            return None;
        }
        let said_what = by_name && !self.has(Not) || self.says_what();
        let known = Sense {
            request: String::new(),
            sure: unplaced == 0
                || said_what
                    && unplaced
                        <= if by_name && (is_app || self.says_what()) {
                            8
                        } else {
                            2
                        },
        };
        // "Turn off notifications from firefox" is about something of it.
        let of_it = |mark: &Mark| matches!(mark, A(t) if ![Programs, Computer, Screen].contains(t));
        if is_app && !self.has(Open) && self.marks.iter().any(|(m, _, _)| of_it(m)) {
            return None;
        }
        if is_app {
            let closes = self.has(Close) && !self.has(Open);
            let request = format!("{} {name}", if closes { "close" } else { "open" });
            return Some(Sense { request, ..known });
        }
        if (self.has(Delete) || self.has(Close)) && !self.word("where") {
            return Some(Sense {
                request: format!("delete {name}"),
                ..known
            });
        }
        let not_there =
            self.has(Not) && (self.word("know") || self.word("remember") || self.word("see"));
        if self.has(Find) || self.word("where") || not_there {
            let stem = PathBuf::from(&name)
                .file_stem()?
                .to_string_lossy()
                .into_owned();
            return Some(Sense {
                request: format!("where is {stem}"),
                ..known
            });
        }
        let request = match folder.is_empty() {
            true => format!("open {name}"),
            false => format!("open the {name}{folder}"),
        };
        Some(Sense { request, ..known })
    }

    /// "New mixes folder", "I need a folder for the garden".
    fn new_folder(&self) -> Option<Sense> {
        let at = self.at(A(Folder))?;
        let made = self.has(Make) || self.has(Wish);
        // "Put a.txt in the taxes folder" makes none.
        let inside = self.low[..at]
            .iter()
            .rev()
            .take(4)
            .any(|w| ["in", "into", "from", "inside"].contains(&w.as_str()));
        if inside
            || self.has(A(List))
            || !made
            || self.has(Delete)
            || self.has(Find)
            || self.is_another_job()
        {
            return None;
        }
        let after = |start: usize| {
            let end = self
                .breaks
                .iter()
                .find(|b| **b > start)
                .copied()
                .unwrap_or(self.low.len());
            super::names::only_the_name(&self.typed[start..end].join(" "))
        };
        for word in ["called", "named", "titled", "name", "call"] {
            // "Every folder name that sounds funny" gives none.
            let gives = |i: usize| word != "name" || i == 0 || self.low[i - 1] != "folder";
            if let Some(i) = self
                .low
                .iter()
                .position(|w| w == word)
                .filter(|i| gives(*i))
            {
                let mut start = i + 1;
                while self.low.get(start).is_some_and(|w| {
                    ["it", "is", "should", "be", "that", "will", "the", "them"]
                        .contains(&w.as_str())
                }) {
                    start += 1;
                }
                let name = after(start);
                return (!name.is_empty()).then(|| Sense {
                    request: format!("make a folder called {name}"),
                    sure: true,
                });
            }
        }
        // What stands right before "folder", or after "folder for".
        let unknown = |i: usize| self.marks.iter().any(|(m, s, _)| *s == i && *m == Unknown);
        let mut start = at;
        while start > 0 && unknown(start - 1) {
            start -= 1;
        }
        let name = match start < at {
            true => self.typed[start..at].join(" "),
            false => {
                let mut next = at + 1;
                while self
                    .low
                    .get(next)
                    .is_some_and(|w| ["for", "the", "my", "all", "a"].contains(&w.as_str()))
                {
                    next += 1;
                }
                let mut end = next;
                while end < self.low.len() && unknown(end) {
                    end += 1;
                }
                self.typed[next..end].join(" ")
            }
        };
        (!name.is_empty()).then(|| Sense {
            request: format!("make a folder called {name}"),
            sure: self.has(Make),
        })
    }

    /// "Put guitar strings on the list."
    fn for_the_list(&self) -> Option<Sense> {
        let (_, list, after) = *self.marks.iter().find(|(m, _, _)| *m == A(List))?;
        // One of theirs: "the list", "my groceries list". "A list of" asks to
        // be told something.
        let theirs = self.low[list..after].iter().any(|w| w != "list")
            || self.low[..list]
                .last()
                .is_some_and(|w| ["my", "the", "our", "that", "this"].contains(&w.as_str()));
        let of = self.low.get(after).is_some_and(|w| w == "of");
        let needs = ["need", "buy", "out", "ran", "missing", "want"]
            .iter()
            .any(|w| self.word(w));
        if !theirs || of || !(self.has(Add) || self.word("put") || needs) || self.has(Delete) {
            return None;
        }
        // "The stamps, for I need them": what it's for is no part of it.
        let why = (0..self.low.len()).find(|i| gives_a_reason(&self.low, *i));
        let ends = why.unwrap_or(self.low.len());
        let from = self
            .marks
            .iter()
            .filter(|(m, at, _)| *m == Add && *at < ends)
            .map(|m| m.2)
            .min()
            .unwrap_or(0);
        const AROUND: &[&str] = &[
            "to", "on", "in", "onto", "into", "my", "the", "a", "some", "please", "need", "also",
            "that", "is", "are", "should", "be", "want", "you", "me", "for", "i", "have", "it",
            "with", "of", "this", "and", "down", "we",
        ];
        let take = |range: std::ops::Range<usize>| -> String {
            let mut words: Vec<usize> = range.collect();
            while words
                .first()
                .is_some_and(|i| AROUND.contains(&self.low[*i].as_str()))
            {
                words.remove(0);
            }
            while words
                .last()
                .is_some_and(|i| AROUND.contains(&self.low[*i].as_str()))
            {
                words.pop();
            }
            words
                .iter()
                .map(|i| self.typed[*i].as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut item = if from < list {
            take(from..list)
        } else {
            String::new()
        };
        if item.is_empty() {
            let end = self
                .marks
                .iter()
                .find(|(m, _, _)| *m == A(List))
                .map(|m| m.2)?;
            // "Add my list to the documents folder": the list itself goes there.
            let goes = ["to", "into", "in", "onto", "at", "from"];
            if self
                .low
                .get(end)
                .is_some_and(|w| goes.contains(&w.as_str()))
            {
                return None;
            }
            let stop = self
                .breaks
                .iter()
                .find(|b| **b > end)
                .copied()
                .unwrap_or(self.low.len());
            let stop = stop.min(ends);
            item = take(end.min(stop)..stop);
        }
        // What asks or orders is nothing to buy.
        const ASKS: &[&str] = &[
            "give", "show", "tell", "make", "write", "create", "list", "get", "find", "see",
            "read", "want", "need", "can", "could", "would", "will", "what", "which", "who", "how",
            "please", "send", "look", "help", "print", "add", "put", "place", "buy", "let", "know",
            "think",
        ];
        let low = item.to_lowercase();
        let mut words: Vec<&str> = low.split(' ').collect();
        while words.first().is_some_and(|w| ASKS.contains(w)) {
            words.remove(0);
        }
        let asks = words.is_empty()
            || words.iter().any(|w| ASKS.contains(w))
            || !super::names::reads_like_a_name(&words.join(" "));
        let kept: Vec<&str> = item
            .split(' ')
            .skip(low.split(' ').count() - words.len())
            .collect();
        (!asks && words.len() <= 5).then(|| Sense {
            request: format!("add {} to my shopping list", kept.join(" ")),
            sure: self.has(Add) || self.word("put"),
        })
    }
}

fn thing_of(mark: &Mark) -> Option<Thing> {
    match mark {
        A(thing) => Some(*thing),
        _ => None,
    }
}

/// "So I can read", "for I need them": why it is wanted, and not what.
fn gives_a_reason(low: &[String], at: usize) -> bool {
    let is = |i: usize, any: &[&str]| low.get(i).is_some_and(|w| any.contains(&w.as_str()));
    const SOMEONE: &[&str] = &["i", "we", "he", "she", "they", "it", "there"];
    let after = low.len().saturating_sub(at + 1);
    match low.get(at).map(String::as_str) {
        Some("for") => is(at + 1, SOMEONE) && after > 1,
        Some("so") => is(at + 1, SOMEONE) && is(at + 2, &["can", "could", "may", "might"]),
        _ => false,
    }
}

/// Named along with nearly everything.
fn general(thing: Thing) -> bool {
    matches!(
        thing,
        Computer | Programs | Disk | Look | Screen | Folder | List
    )
}

fn can_be_off(thing: Thing) -> bool {
    matches!(
        thing,
        Sound | Wifi | Bluetooth | Messages | Clock | Dock | TopBar | Warmth
    )
}

/// "Shine less": the quality comes first.
fn less_of(part: &[Mark], i: usize) -> bool {
    part[i + 1..].iter().take(3).any(|m| *m == Go(Less))
}

/// Whether this stands for something here, and so is hardly someone's name.
pub(super) fn is_known(word: &str) -> bool {
    let all = meanings(&word.to_lowercase());
    all.iter().any(|mark| *mark != Filler)
}

/// A word for showing or for taking away, whichever one they use.
pub(super) fn shows_or_hides(word: &str) -> Option<bool> {
    let all = meanings(word);
    let shows = all.iter().any(|m| matches!(m, Add | Open | Make));
    let hides = all.contains(&Delete);
    (shows != hides).then_some(shows)
}

/// Says nothing by itself: "the", "please".
pub(super) fn is_filler(word: &str) -> bool {
    word.is_empty() || meanings(word) == [Filler]
}

fn meanings(words: &str) -> Vec<Mark> {
    if let Some(mark) = compared(words) {
        return vec![mark];
    }
    WORDS
        .iter()
        .filter(|(_, all)| all.split('|').any(|w| w == words))
        .map(|(mark, _)| *mark)
        .collect()
}

fn compared(word: &str) -> Option<Mark> {
    COMPARED
        .iter()
        .find(|(w, _)| *w == word)
        .map(|(_, mark)| *mark)
}

fn opposite(way: Way) -> Way {
    match way {
        Less => More,
        More => Less,
        Off => On,
        On => Off,
        Dark => Light,
        Light => Dark,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name in a sentence is no reason to open what has it.
    #[test]
    fn a_name_alone_opens_nothing() {
        for (said, name, opens) in [
            ("open my music folder", "Music", true),
            ("music folder please", "Music", true),
            ("i need the calculator", "Calculator", true),
            ("get me firefox so i can read the news", "Firefox", true),
            (
                "close the notes and open the calculator",
                "Calculator",
                true,
            ),
            ("switch to firefox", "Firefox", true),
            ("show the music folder", "Music", true),
            ("add a star to the music folder", "Music", false),
            ("remove the sidebar from files", "Files", false),
            ("make the calculator bigger", "Calculator", false),
            ("the date at the top right of firefox", "Firefox", false),
            ("move firefox to 3", "Firefox", false),
            ("sort the music folder by year", "Music", false),
            ("open firefox every morning", "Firefox", false),
            ("settings menu shorter please", "Settings", false),
            ("light letters, like a terminal", "Terminal", false),
            (
                "big keys everywhere, like the old calculator",
                "Calculator",
                false,
            ),
            ("i'd like a calculator", "Calculator", true),
            ("we would like the calculator please", "Calculator", true),
        ] {
            let against = against_opening(said, name);
            assert_eq!(against.is_empty(), opens, "{said}: {against:?}");
        }
    }

    fn read(text: &str) -> Option<(String, bool)> {
        let own = |_: &str| {
            vec![
                Own::App("Firefox".into()),
                Own::App("Aisleriot Solitaire".into()),
                Own::File("/home/me/Documents/tax letter.odt".into()),
                Own::Folder("/home/me/Pictures/Boats".into()),
            ]
        };
        of(text, &own, &|name| name == "lisbon").map(|s| (s.request, s.sure))
    }

    /// To look at one sentence: SAY="..." cargo test looks_at_one -- --nocapture
    #[test]
    fn why_it_is_wanted_is_not_what_is_wanted() {
        let of = |text: &str| {
            of(text, &|_: &str| Vec::new(), &|_: &str| false).map(|sense| sense.request)
        };
        for said in [
            "put the small ears on so I can hear my music",
            "the screen should be quiet for a while, so I can read my words",
        ] {
            assert_eq!(of(said), None, "{said}");
        }
        assert_eq!(
            of("add some eggs to the list, for I need them to bake a cake").as_deref(),
            Some("add eggs to my shopping list")
        );
        assert_eq!(
            of("make the text small").as_deref(),
            of("make the text smaller").as_deref()
        );
    }

    #[test]
    fn looks_at_one() {
        for text in std::env::var("SAY")
            .unwrap_or_default()
            .split('|')
            .filter(|t| !t.is_empty())
        {
            let said = Said::read(text).unwrap();
            println!(
                "{text}\n  {:?}\n  {:?}\n  {:?}",
                read(text),
                said.wishes(),
                said.marks
            );
        }
    }
}
