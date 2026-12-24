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
    assert!(
        reply.text.starts_with("Low Tide (2 songs) is open"),
        "{}",
        reply.text
    );
    let command = &started(&setup)[0];
    assert!(
        command.find("Paper Boats") < command.find("Lanterns"),
        "{command}"
    );
    let reply = setup.say("put on lanterns");
    assert!(reply.text.contains("Lanterns"), "{}", reply.text);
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
        reply.asks && reply.text.contains("can't open by itself"),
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
