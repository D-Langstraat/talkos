//! Music and films by name, from asking to playing. The files are empty: only
//! what they are called counts, and no player runs.

use super::*;

/// Files, and a computer with a player for them.
fn with_media(files: &[&str]) -> Setup {
    let setup = setup(&[]);
    add(&setup, files);
    setup.write(".apps.tsv", "Player=AudioVideo\n");
    std::fs::create_dir_all(setup.home.join(".apps")).unwrap();
    setup.write(".apps/player.desktop", "[Desktop Entry]\nExec=player %U\n");
    setup.write(".player", "player");
    setup.write(".codecs", "installed");
    let mut setup = setup;
    setup.restart();
    setup.assistant.patience = Duration::from_millis(50);
    setup
}

fn add(setup: &Setup, files: &[&str]) {
    for file in files {
        let path = setup.home.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
}

fn started(setup: &Setup) -> Vec<String> {
    let all = setup.pretended();
    let home = format!("{}/", setup.home.display());
    all.iter()
        .filter(|c| c.starts_with(": > ") || c.contains("gio open") || c.starts_with("sudo"))
        .map(|c| c.replace(&home, "~/"))
        .collect()
}

const SHOW: &[&str] = &[
    "Videos/Harbor Lights/Season 2/S02E01 - The Lost Kite.mkv",
    "Videos/Harbor Lights/Season 2/S02E02 - Who's Got the Oars.mkv",
    "Videos/Harbor Lights/Season 2/S02E03 - Fog.mkv",
];
const ALBUM: &[&str] = &[
    "Music/The Tin Cups/Low Tide/02 - Lanterns.mp3",
    "Music/The Tin Cups/Low Tide/01 - Paper Boats.mp3",
];

#[test]
fn an_episode_plays_by_its_title() {
    let mut setup = with_media(SHOW);
    setup.write(
        ".now-playing",
        "Playing file:///x/S02E02%20-%20Who%27s%20Got%20the%20Oars.mkv\n",
    );
    let reply = setup.say("play whos got the oars");
    assert_eq!(
        reply.text,
        "Playing Harbor Lights, season 2, episode 2: Who's Got the Oars."
    );
    assert!(
        started(&setup)[0].contains("Oars.mkv"),
        "{:?}",
        started(&setup)
    );
    // And then goes on from there.
    setup.write(".now-playing", "");
    let reply = setup.say("play harbor lights");
    assert_eq!(
        reply.text,
        "Harbor Lights, season 2, episode 3: Fog is open in Player. Press play there if it doesn't start."
    );
    let reply = setup.say("play the previous episode");
    assert!(reply.text.contains("Oars"), "{}", reply.text);
    let reply = setup.say("play the first episode of harbor lights");
    assert!(reply.text.contains("Kite"), "{}", reply.text);
}

#[test]
fn a_show_that_wasnt_begun_is_asked_about() {
    let mut setup = with_media(SHOW);
    let reply = setup.say("i want to watch harbor lights");
    assert_eq!(
        reply.text,
        "3 episodes of Harbor Lights are here. Which one?"
    );
    let reply = setup.say("2");
    assert!(reply.text.contains("episode 2"), "{}", reply.text);
}

#[test]
fn an_album_plays_whole_and_in_its_order() {
    let mut setup = with_media(ALBUM);
    let reply = setup.say("play the album low tide");
    assert!(reply.text.starts_with("Low Tide is open"), "{}", reply.text);
    let command = &started(&setup)[0];
    assert!(
        command.find("Paper Boats") < command.find("Lanterns"),
        "{command}"
    );
    let reply = setup.say("put on lanterns");
    assert!(reply.text.contains("Lanterns"), "{}", reply.text);
}

#[test]
fn a_name_on_an_album_is_known_and_no_more_than_that() {
    let mut s = with_media(ALBUM);
    let reply = s.say("where are the tin cups from?");
    assert!(
        reply
            .text
            .starts_with("The Tin Cups is in your music: the album Low Tide")
            && reply.text.contains("all I know"),
        "{reply:?}"
    );
    let reply = s.say("what song is this?");
    assert!(!reply.text.is_empty(), "{reply:?}");
}

#[test]
fn a_drive_is_only_looked_at_after_a_yes() {
    let mut setup = with_media(&["../drives/Blue Stick/Harbor Lights/S01E01 Fog.mkv"]);
    let reply = setup.say("play fog");
    assert!(
        reply.asks && reply.text.contains("\"Blue Stick\""),
        "{}",
        reply.text
    );
    assert!(started(&setup).is_empty());
    let reply = setup.say("yes");
    assert!(reply.text.contains("episode 1: Fog"), "{}", reply.text);
    // It is kept, and can be taken back.
    let reply = setup.say("play fog");
    assert!(!reply.asks, "{}", reply.text);
    assert!(
        setup
            .say("don't look for movies on the blue stick any more")
            .ok
    );
    assert!(setup.say("play fog").asks);
}

#[test]
fn several_places_are_one_question_and_an_install_disc_is_none() {
    let mut setup = with_media(&[
        "../drives/Some Linux 9/.disk/info",
        "../drives/Some Linux 9/casper/vmlinuz",
        "../drives/Setup/sources/install.wim",
        "../drives/hgfs/share/Harbor Lights/S01E01 Fog.mkv",
        "../drives/Blue Stick/notes.txt",
    ]);
    let reply = setup.say("play fog");
    assert!(
        reply.asks
            && reply
                .text
                .contains("look in the shared folder and \"Blue Stick\" too")
            && reply.text.contains("Your files stay where they are"),
        "{}",
        reply.text
    );
    let reply = setup.say("yes");
    assert!(reply.text.contains("episode 1: Fog"), "{}", reply.text);
    assert!(!setup.say("play lanterns").text.contains("Linux"));
}

#[test]
fn a_place_can_be_named() {
    let mut setup = with_media(&["../drives/Blue Stick/Harbor Lights/S01E01 Fog.mkv"]);
    let reply = setup.say("my movies are on the blue stick");
    assert_eq!(
        reply.text,
        "Okay, I look in \"Blue Stick\" too. There is 1 episode."
    );
    assert!(setup.say("play fog").ok);
    // Pulled out, it is missed and nothing breaks.
    std::fs::remove_dir_all(setup.home.join("../drives/Blue Stick")).unwrap();
    let reply = setup.say("play fog");
    assert!(
        reply.text.contains("I can't reach \"Blue Stick\""),
        "{}",
        reply.text
    );
}

#[test]
fn what_is_missing_to_play_is_offered_and_then_it_plays() {
    let mut setup = with_media(&["Videos/The Long Ferry (1998).mp4"]);
    setup.write(".codecs", "");
    let reply = setup.say("play the long ferry");
    assert!(
        reply.asks && reply.text.contains("can't open yet"),
        "{}",
        reply.text
    );
    let reply = setup.say("yes");
    let ran = started(&setup);
    assert!(
        ran[0].contains("apt-get install -y gstreamer1.0-libav"),
        "{ran:?}"
    );
    // Still missing in here, so it asks again instead of claiming anything.
    assert!(reply.asks, "{}", reply.text);
    setup.say("no");
    setup.write(".player", "");
    let reply = setup.say("play the long ferry");
    assert!(
        reply.asks && reply.text.contains("no program that plays films"),
        "{}",
        reply.text
    );
}

#[test]
fn pointers_to_a_cd_are_no_music() {
    let mut setup = with_media(&["Music/Old CD/Track01.cda", "Music/Old CD/Track02.cda"]);
    let reply = setup.say("play old cd");
    assert!(
        reply.text.starts_with("There's no music in \"Old CD\"."),
        "{}",
        reply.text
    );
    assert!(!reply.ok);
}

#[test]
fn files_with_numbers_only_are_said_to_be_so() {
    let mut setup = with_media(&[
        "Videos/Harbor Lights/s01e01.mkv",
        "Videos/Harbor Lights/s01e02.mkv",
    ]);
    let reply = setup.say("play the lost kite");
    assert!(
        reply
            .text
            .contains("2 episodes of Harbor Lights are here, but their files only have numbers"),
        "{}",
        reply.text
    );
    let reply = setup.say("play harbor lights episode 2");
    assert!(reply.text.contains("episode 2"), "{}", reply.text);
}

#[test]
fn a_share_of_the_virtual_machine_is_connected_with_one_yes() {
    let mut setup = with_media(&[]);
    setup.write(".shares", "share\n");
    let reply = setup.say("play the lost kite");
    assert!(
        reply.asks && reply.text.contains("isn't connected"),
        "{}",
        reply.text
    );
    setup.say("yes");
    assert!(started(&setup)
        .iter()
        .any(|c| c.contains("vmhgfs-fuse .host:/ /mnt/hgfs")));
}

#[test]
fn a_game_is_opened_and_talk_stays_talk() {
    let mut setup = with_media(ALBUM);
    setup.write(".apps.tsv", "Player=AudioVideo\nMines=Game\n");
    setup.restart();
    setup.assistant.patience = Duration::from_millis(50);
    assert!(setup.say("play mines").text.contains("Mines"));
    for said in ["listen to me", "watch out for the dog", "continue"] {
        let reply = setup.say(said);
        assert!(
            !reply.text.contains("music and films"),
            "{said}: {}",
            reply.text
        );
    }
    assert_eq!(setup.say("what can you play?").text, "There are 2 songs.");
}

/// Files that only have numbers, as many do.
const NUMBERED: &[&str] = &[
    "Videos/Harbor Lights/Season 2/Harbor.Lights.S02E01.720p.mkv",
    "Videos/Harbor Lights/Season 2/Harbor.Lights.S02E02.720p.mkv",
    "Videos/Harbor Lights/Season 2/Harbor.Lights.S02E03.720p.mkv",
];

/// A pretend TVmaze that knows two shows of that name.
fn the_list(answers: bool) -> talkos_core::testing::FakeServer {
    talkos_core::testing::FakeServer::with(move |_, asked| {
        if !answers {
            return (503, String::new());
        }
        let body = if asked.line.contains("/search/shows") {
            r#"[{"score":1.2,"show":{"id":8,"name":"Harbor Lights"}},
                {"score":1.1,"show":{"id":9,"name":"Harbor Lights"}},
                {"score":0.4,"show":{"id":10,"name":"Harbor Nights"}}]"#
        } else if asked.line.contains("/shows/8/") {
            r#"[{"season":1,"number":1,"name":"Another Harbor"}]"#
        } else {
            r#"[{"season":1,"number":1,"name":"Low Water"},
                {"season":2,"number":1,"name":"The Lost Kite"},
                {"season":2,"number":2,"name":"Who's Got the Oars?"},
                {"season":2,"number":null,"name":"Behind the Scenes"},
                {"season":2,"number":3,"name":"Fog"},
                {"season":3,"number":1,"name":"Anchors Away"}]"#
        };
        (200, body.to_string())
    })
}

#[test]
fn titles_come_from_a_list_after_one_yes() {
    let server = the_list(true);
    let mut setup = with_media(NUMBERED);
    setup.assistant.episodes_come_from(&server.url());
    let reply = setup.say("play whos got the oars");
    assert!(
        reply.asks
            && reply.text.contains("3 episodes of Harbor Lights are here")
            && reply.text.contains("TVmaze")
            && reply.text.contains("name of the show"),
        "{}",
        reply.text
    );
    assert!(server.requests().is_empty());
    let reply = setup.say("yes");
    assert!(
        reply.text.contains("episode 2: Who's Got the Oars"),
        "{}",
        reply.text
    );
    assert!(started(&setup).last().unwrap().contains("S02E02"));
    // Nothing but the name went out, and what was asked for didn't.
    let sent = server.requests();
    assert_eq!(sent.len(), 3);
    assert!(sent.iter().all(|r| !r.line.to_lowercase().contains("oars")));
    assert!(sent[0].line.contains("q=Harbor+Lights") || sent[0].line.contains("q=Harbor%20Lights"));
    // From now on without the internet, also after a restart.
    setup.restart();
    setup.assistant.patience = Duration::from_millis(50);
    let reply = setup.say("play the lost kite");
    assert!(reply.ok && !reply.asks, "{}", reply.text);
    assert!(started(&setup).last().unwrap().contains("S02E01"));
    assert_eq!(server.requests().len(), 3);
    // In the list, and not among the files.
    let reply = setup.say("play anchors away");
    assert_eq!(
        reply.text,
        "That's season 3 episode 1 of Harbor Lights, and I don't see that one here."
    );
}

#[test]
fn without_the_list_a_number_is_learned() {
    let mut setup = with_media(NUMBERED);
    assert!(setup.say("play whos got the oars").asks);
    let reply = setup.say("no");
    assert!(
        reply.asks && reply.text.contains("Which number is it?"),
        "{}",
        reply.text
    );
    let reply = setup.say("episode 9");
    assert!(reply.text.contains("no number 9"), "{}", reply.text);
    let reply = setup.say("2");
    assert!(
        reply.text.contains("season 2, episode 2") && reply.text.contains("I know"),
        "{}",
        reply.text
    );
    setup.say("play whos got the oars");
    assert_eq!(
        started(&setup)
            .iter()
            .filter(|c| c.contains("S02E02"))
            .count(),
        2
    );
    let ways = setup.say("show me how I say things");
    assert!(
        ways.details.unwrap_or_default().contains("the oars"),
        "{}",
        ways.text
    );
    // It was the wrong one after all.
    let reply = setup.say("that's not whos got the oars");
    assert!(reply.asks, "{}", reply.text);
    setup.say("3");
    setup.say("play whos got the oars");
    assert!(started(&setup).last().unwrap().contains("S02E03"));
    setup.say("forget how I say things");
    assert!(setup.say("play whos got the oars").asks);
}

#[test]
fn no_internet_still_plays_by_number() {
    let mut setup = with_media(NUMBERED);
    setup.say("play whos got the oars");
    let reply = setup.say("yes");
    assert!(
        reply.text.contains("can't reach TVmaze") && reply.text.contains("Which number is it?"),
        "{}",
        reply.text
    );
    assert!(setup.say("the 2nd").text.contains("episode 2"));
    // An answer that is another request is one.
    setup.say("play fog on the water");
    setup.say("no");
    assert!(setup.say("what's 2 + 2").text.contains('4'));
}

#[test]
fn a_private_chat_keeps_no_list() {
    let server = the_list(true);
    let mut setup = with_media(NUMBERED);
    setup.assistant.episodes_come_from(&server.url());
    setup.say("private chat");
    setup.say("play whos got the oars");
    let reply = setup.say("yes");
    assert!(reply.text.contains("Who's Got the Oars"), "{}", reply.text);
    assert!(!setup.home.join("../data/media.json").exists());
}

/// A music player that goes on without a window.
fn heard(setup: &Setup, state: &str) {
    setup.write(
        ".players",
        &format!(
            "player\trhythmbox\n{state}\nsong\tFog\tThe Kites\tLow Wind\n\
             ({{'CanQuit': <true>, 'DesktopEntry': <'player'>, 'Identity': <'Rhythmbox'>}},)\n"
        ),
    );
}

#[test]
fn a_player_without_a_window_is_closed_and_says_where_it_plays() {
    let mut s = with_media(SHOW);
    for ask in ["what's playing?", "where is the music coming from?"] {
        heard(&s, "Playing");
        let reply = s.say(ask);
        assert_eq!(
            reply.text, "Fog by The Kites, from Low Wind. It plays in Rhythmbox.",
            "{ask}"
        );
    }
    for ask in [
        "close player",
        "close the player",
        "quit the music player",
        "close the music",
        "exit the player",
        "close rhythmbox",
        "shut down the music app",
    ] {
        heard(&s, "Playing");
        let reply = s.say(ask);
        assert!(
            reply.ok && reply.text.starts_with("Closed"),
            "{ask}: {reply:?}"
        );
        assert!(reply.text.contains("Rhythmbox"), "{ask}: {reply:?}");
        let ran = s.pretended();
        assert!(ran.last().unwrap().ends_with("MediaPlayer2.Quit"), "{ask}");
    }
    // It wants to know something first.
    heard(&s, "Playing");
    s.write(".stays", "");
    let reply = s.say("close the player");
    assert!(!reply.ok && reply.text.contains("still there"), "{reply:?}");
}

#[test]
fn the_player_comes_back_with_its_window() {
    let mut s = with_media(SHOW);
    heard(&s, "Paused");
    *s.runner.windows.lock().unwrap() =
        "([(uint64 7, 'Firefox', 'News', ''), (9, 'Rhythmbox', 'Music', 'hidden')],)".into();
    for ask in [
        "show the player",
        "show me the music player",
        "open the player",
    ] {
        let reply = s.say(ask);
        assert_eq!(reply.text, "Here's Rhythmbox.", "{ask}");
        assert!(s.pretended().last().unwrap().ends_with(" 9 show"), "{ask}");
    }
    // Without a window it is asked for one, and then started again. Nothing
    // is claimed as long as none is there.
    *s.runner.windows.lock().unwrap() = "([(uint64 7, 'Firefox', 'News', '')],)".into();
    let from = s.pretended().len();
    let reply = s.say("show the player");
    let ran = s.pretended()[from..].join("\n");
    assert!(
        ran.contains("MediaPlayer2.Raise") && ran.contains("app-talkos-player"),
        "{ran}"
    );
    assert!(!reply.ok && !reply.text.starts_with("Here's"), "{reply:?}");
}

#[test]
fn a_page_that_plays_is_paused_and_the_browser_stays() {
    let mut s = with_media(SHOW);
    s.write(
        ".players",
        "player\tfirefox.instance_1\nPlaying\nsong\tFog\t\t\n\
         ({'CanQuit': <false>, 'DesktopEntry': <'firefox'>, 'Identity': <'Firefox'>},)\n",
    );
    let reply = s.say("close the music player");
    assert!(reply.text.contains("paused it there"), "{reply:?}");
    let ran = s.pretended().join("\n");
    assert!(
        ran.contains("playerctl -p firefox.instance_1 pause") && !ran.contains("Quit"),
        "{ran}"
    );
}

#[test]
fn the_words_of_a_button_do_what_it_did_later_on() {
    let mut s = with_media(SHOW);
    heard(&s, "Playing");
    let reply = s.say("what's playing?");
    let label = &reply.choices.last().unwrap().label.clone();
    assert_eq!(label, "Show the player");
    s.say("pause the music");
    s.say("what time is it?");
    *s.runner.windows.lock().unwrap() = "([(9, 'Rhythmbox', 'Music', '')],)".into();
    assert_eq!(s.say(label).text, "Here's Rhythmbox.");

    // One that is no sentence of its own.
    heard(&s, "Playing");
    s.say("where is the music coming from?");
    s.say("what time is it?");
    let from = s.pretended().len();
    s.say("Next song");
    assert!(s.pretended()[from..].iter().any(|c| c == "playerctl next"));
}

#[test]
fn a_program_without_a_window_is_quit_after_a_yes() {
    let mut s = with_media(SHOW);
    s.write(
        ".apps/kites.desktop",
        "[Desktop Entry]\nName=Kites\nExec=kites\n",
    );
    s.write(".apps.tsv", "Player=AudioVideo\nKites=Network\n");
    s.restart();
    // Not running, so there is nothing to quit.
    assert!(!s.say("close kites").asks);
    s.write(".runs", "kites");
    let reply = s.say("close kites");
    assert!(reply.asks && reply.text.contains("still runs"), "{reply:?}");
    let before = s.pretended().len();
    s.say("no");
    assert_eq!(s.pretended().len(), before);
    s.say("close kites");
    s.say("yes");
    assert!(s
        .pretended()
        .join("\n")
        .contains("pkill -u \"$(id -u)\" -x kites"));
}

#[test]
fn what_he_thinks_on_is_looked_up() {
    let mut s = with_media(SHOW);
    s.write(".cards", "vm=vmware\ncard=vmwgfx\tVMware SVGA II Adapter\n");
    let reply = s.say("do you use my graphics card?");
    assert!(reply.text.contains("on your processor"), "{reply:?}");
    assert!(reply.text.contains("virtual machine"), "{reply:?}");
    assert!(s.say("do i have a gpu?").text.starts_with("No, "));
    let reply = s.say("what model do you use?");
    assert!(
        reply
            .text
            .contains("runs on this computer, on your processor."),
        "{reply:?}"
    );
    // No model is loaded in a test, so nobody can say.
    s.write(
        ".cards",
        "card=nvidia\tNVIDIA Corporation AD104 [GeForce RTX 4070] (rev a1)\n",
    );
    let reply = s.say("do i have a graphics card?");
    assert!(reply.text.starts_with("Yes, "), "{reply:?}");
    assert!(
        reply.text.contains("can't tell") && reply.text.contains("RTX 4070"),
        "{reply:?}"
    );
    assert!(!s.say("what model do you use?").text.contains("if there is"));
}

#[test]
fn a_rare_kind_of_file_plays_in_the_usual_player() {
    let mut s = with_media(&["Videos/The Long Ferry (1998).mp4"]);
    s.write(".kind", "video/vnd.avi");
    let reply = s.say("play the long ferry");
    assert!(!reply.text.contains("no program"), "{reply:?}");
    assert!(!started(&s).is_empty(), "{reply:?}");
}
