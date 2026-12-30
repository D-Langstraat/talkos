use super::*;

fn new_ones() -> (tempfile::TempDir, Ways) {
    let dir = tempfile::tempdir().unwrap();
    let ways = Ways::at(&dir.path().join("memory.db")).unwrap();
    (dir, ways)
}

fn new<'a>(said: &'a str, meant: &'a str) -> New<'a> {
    New {
        said,
        meant,
        words: tidy(said).split(' ').map(str::to_string).collect(),
        ..New::default()
    }
}

#[test]
fn the_same_words_are_found_and_nothing_else_is() {
    let (_dir, ways) = new_ones();
    let of_theirs = new("Snorfle the lamp, will you!", "dim the screen");
    ways.learn(&of_theirs, How::Yes, true).unwrap();
    let way = ways.exactly("snorfle the lamp will you").unwrap();
    assert_eq!((way.meant.as_str(), way.how), ("dim the screen", How::Yes));
    assert!(ways.exactly("snorfle the lamp").is_none());
    ways.used(way.id).unwrap();
    assert_eq!(ways.exactly("Snorfle the lamp will you?").unwrap().used, 1);
}

#[test]
fn a_new_meaning_takes_the_place_of_the_old_one_and_he_knows_why() {
    let (_dir, ways) = new_ones();
    let first = ways.learn(&new("snorfle", "open Firefox"), How::Done, true);
    assert_eq!(first.unwrap(), None);
    let then = ways.learn(&new("snorfle", "open Chromium"), How::Corrected, true);
    assert_eq!(then.unwrap().as_deref(), Some("open Firefox"));
    assert_eq!(ways.count(), 1);
    let way = ways.exactly("snorfle").unwrap();
    let history = ways.history(way.id);
    let what: Vec<_> = history.iter().map(|e| (e.how, e.meant.as_str())).collect();
    assert_eq!(
        what,
        [
            (How::Done, "open Firefox"),
            (How::Corrected, "open Chromium")
        ]
    );
}

#[test]
fn a_no_is_kept_until_it_is_right() {
    let (_dir, ways) = new_ones();
    let one = new("make it cozy", "turn on night light");
    ways.learn(&one, How::Done, true).unwrap();
    ways.learn(&one, How::No, false).unwrap();
    assert!(ways.exactly("make it cozy").is_none());
    assert!(ways.is_wrong("Make it cozy", "turn on night light"));
    assert!(!ways.is_wrong("make it cozy", "play music"));
    ways.learn(&one, How::Corrected, true).unwrap();
    assert!(!ways.is_wrong("make it cozy", "turn on night light"));
    assert_eq!(ways.count(), 1);
}

#[test]
fn a_word_of_theirs_leads_to_every_phrase_it_is_in() {
    let (_dir, ways) = new_ones();
    for (said, meant) in [
        ("snorfle the lamp", "dim the screen"),
        ("open the lamp folder", "open the lamp folder"),
        ("snorfle my old lamp notes", "delete my old lamp notes"),
    ] {
        ways.learn(&new(said, meant), How::Done, true).unwrap();
    }
    let words = ["snorfle".to_string(), "old".into(), "sock".into()];
    let found = ways.with_words(&words, 5);
    let said: Vec<_> = found.iter().map(|w| w.said.as_str()).collect();
    assert_eq!(said, ["snorfle my old lamp notes", "snorfle the lamp"]);
}

#[test]
fn what_is_forgotten_is_in_no_table_and_not_in_the_file() {
    let (dir, ways) = new_ones();
    let one = new(
        "snorfle the zanzibar letters",
        "delete the zanzibar letters",
    );
    ways.learn(&one, How::Yes, true).unwrap();
    ways.learn(&new("louder", "volume up"), How::Done, true)
        .unwrap();
    let id = ways.exactly(one.said).unwrap().id;
    ways.forget(&[id]).unwrap();
    assert_eq!(ways.count(), 1);
    let db = ways.open().unwrap();
    for table in ["learned_words", "learned_history", "learned_near"] {
        let left: i64 = db
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE way = ?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "{table}");
    }
    drop(db);
    let bytes = std::fs::read(dir.path().join("memory.db")).unwrap();
    assert!(!bytes.windows(8).any(|w| w == b"zanzibar"));
}

/// `WAYS=50000 cargo test --release years_of_it -- --ignored --nocapture`
#[test]
#[ignore = "takes minutes; it is for the numbers"]
fn years_of_it() {
    let count = std::env::var("WAYS").ok().and_then(|n| n.parse().ok());
    let count: u32 = count.unwrap_or(1000);
    let (dir, ways) = new_ones();
    let file = dir.path().join("memory.db");
    let said = |way: u32| format!("phrase {way} about thing {} of mine", way % 5003);
    let start = std::time::Instant::now();
    let mut db = ways.open().unwrap();
    let all = db.transaction().unwrap();
    for way in 1..=count {
        let said = said(way);
        put(&all, &new(&said, "open Firefox"), How::Done, true, 1).unwrap();
    }
    all.commit().unwrap();
    let filled = start.elapsed();
    drop(db);
    let took = |what: &str, times: u32, mut does: Box<dyn FnMut(u32)>| {
        let mut all: Vec<f64> = (0..times)
            .map(|nth| {
                let start = std::time::Instant::now();
                does(nth * 7919 % count + 1);
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        all.sort_by(f64::total_cmp);
        let (middle, slow) = (all[all.len() / 2], all[all.len() * 95 / 100]);
        println!("{count} phrases, {what}: {middle:.2} ms, 95 of 100 under {slow:.2} ms");
    };
    let at = |ways: &Ways| ways.clone();
    let w = at(&ways);
    took(
        "the very same words",
        300,
        Box::new(move |n| {
            assert!(w.exactly(&said(n)).is_some());
        }),
    );
    let w = at(&ways);
    took(
        "phrases with a word of theirs",
        300,
        Box::new(move |n| {
            assert!(!w.with_words(&[(n % 5003).to_string()], 5).is_empty());
        }),
    );
    let w = at(&ways);
    took(
        "one more",
        100,
        Box::new(move |n| {
            let said = format!("a new one {n}");
            w.learn(&new(&said, "open Files"), How::Done, true).unwrap();
        }),
    );
    let w = at(&ways);
    took(
        "the first page of the list",
        20,
        Box::new(move |_| {
            assert_eq!(w.all("", 0, 50).len(), 50);
        }),
    );
    let f = file.clone();
    took(
        "ready at start",
        50,
        Box::new(move |_| {
            Ways::at(&f).unwrap();
        }),
    );
    let size = std::fs::metadata(&file).unwrap().len();
    let memory = std::fs::read_to_string("/proc/self/status").unwrap();
    let most = memory.lines().find(|l| l.starts_with("VmHWM")).unwrap();
    println!(
        "{count} phrases: {} MB on the disk, filled in {:.0} s, {most}",
        size / 1_000_000,
        filled.as_secs_f64()
    );
}

#[test]
fn he_starts_with_a_list_and_what_they_did_to_it_stays() {
    let (dir, ways) = new_ones();
    let file = dir.path().join("memory.db");
    let start = ways.exactly("Reboot!").unwrap();
    assert_eq!((start.how, start.works), (How::Start, true));
    // None of it was learned from them.
    assert_eq!((ways.count(), ways.all("", 0, 9).len()), (0, 0));
    assert_eq!(ways.from_the_start().0, ways.from_the_start().1);

    ways.learn(&new("reboot", "restart to the bios"), How::Told, true)
        .unwrap();
    let gone = ways.exactly("full volume").unwrap();
    ways.forget(&[gone.id]).unwrap();
    // As after every start and every update.
    let ways = Ways::at(&file).unwrap();
    assert_eq!(ways.exactly("reboot").unwrap().meant, "restart to the bios");
    assert!(ways.exactly("full volume").is_none());
    assert_eq!(ways.count(), 1);

    // A new version says it another way: that reaches only what nobody touched.
    let old = "UPDATE learned_start SET meant = 'an old order' WHERE tidy IN ('reboot', 'mute')";
    let row = "UPDATE learned_ways SET meant = 'an old order' WHERE tidy = 'mute'";
    ways.open()
        .unwrap()
        .execute_batch(&[old, ";", row].concat())
        .unwrap();
    let ways = Ways::at(&file).unwrap();
    assert_ne!(ways.exactly("mute").unwrap().meant, "an old order");
    assert_eq!(ways.exactly("reboot").unwrap().meant, "restart to the bios");

    ways.back_to_the_start().unwrap();
    assert_eq!(ways.exactly("reboot").unwrap().meant, start.meant);
    assert!(ways.exactly("full volume").is_some());
}

#[test]
fn a_cleared_table_begins_again_with_the_list() {
    let (_dir, ways) = new_ones();
    ways.learn(&new("yeet the bar", "hide the dock"), How::Yes, true)
        .unwrap();
    for table in ["learned_ways", "learned_start", "learned_format"] {
        ways.open()
            .unwrap()
            .execute(&["DELETE FROM ", table].concat(), [])
            .unwrap();
    }
    assert!(ways.exactly("yeet the bar").is_none());
    assert_eq!(ways.exactly("reboot").unwrap().how, How::Start);
}
