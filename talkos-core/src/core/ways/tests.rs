use super::near::tests::phrase;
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
    let first = ways.learn(&new("browser", "open Firefox"), How::Done, true);
    assert_eq!(first.unwrap(), None);
    let then = ways.learn(&new("browser", "open Chromium"), How::Corrected, true);
    assert_eq!(then.unwrap().as_deref(), Some("open Firefox"));
    assert_eq!(ways.count(), 1);
    let way = ways.exactly("browser").unwrap();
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
    ways.place(id, &phrase(1)).unwrap();
    ways.forget(&[id]).unwrap();
    assert_eq!(ways.count(), 1);
    assert!(ways.nearest(&phrase(1), 3).is_empty());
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

#[test]
fn another_model_means_another_graph() {
    let (_dir, ways) = new_ones();
    ways.learn(&new("louder", "volume up"), How::Done, true)
        .unwrap();
    ways.is_placed_by("one").unwrap();
    let (id, _) = ways.without_a_place(10)[0];
    ways.place(id, &phrase(1)).unwrap();
    ways.is_placed_by("one").unwrap();
    assert!(ways.without_a_place(10).is_empty());
    assert_eq!(ways.nearest(&phrase(1), 3)[0].0.said, "louder");
    ways.is_placed_by("two").unwrap();
    assert_eq!(ways.without_a_place(10).len(), 1);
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
        Near::new(&all).add(way, &phrase(way.into())).unwrap();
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
        "the nearest five",
        300,
        Box::new(move |n| {
            assert_eq!(w.nearest(&phrase(u64::from(n) + 9_000_000), 5).len(), 5);
        }),
    );
    let w = at(&ways);
    took(
        "one more",
        100,
        Box::new(move |n| {
            let said = format!("a new one {n}");
            w.learn(&new(&said, "open Files"), How::Done, true).unwrap();
            let (id, _) = w.without_a_place(1)[0].clone();
            w.place(id, &phrase(id as u64)).unwrap();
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
