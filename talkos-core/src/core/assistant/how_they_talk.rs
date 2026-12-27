//! "How you talk": every phrase and word that he learned from this person,
//! what it means and how often it was used, with a button to take it out.

use super::ambiguity::ENOUGH;
use super::engine::Assistant;
use super::learned::{Questions, Way};
use super::menu::{self, Kind, Row, Section};
use super::read_in::date_in_words;
use super::reply::Reply;
use crate::t;

/// The page with them.
pub(super) const PAGE: &str = "how-you-talk";
/// As many are on the page, those that were used last. The rest by asking.
const ON_THE_PAGE: usize = 100;
const FORGET: &str = "forget phrase ";

/// The number in what such a button says.
pub(super) fn one_to_forget(text: &str) -> Option<i64> {
    text.trim().strip_prefix(FORGET)?.parse().ok()
}

fn day(ms: i64) -> chrono::NaiveDate {
    let at = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default();
    at.with_timezone(&chrono::Local).date_naive()
}

fn line(way: &Way) -> Row {
    let label = format!("\"{}\"", way.said);
    let forget = format!("{FORGET}{}", way.id);
    let button = [(t!("how_you_talk.forget"), forget.as_str())];
    let mut row = menu::row(&label, Kind::Acts, &button, None);
    row.about = Some(match (way.works, way.is_their_own()) {
        (true, true) => t!("how_you_talk.means", meant = way.meant),
        (true, false) => t!("how_you_talk.as_he_says_it").to_string(),
        (false, _) => t!("how_you_talk.not_that", meant = way.meant),
    });
    row.aside = Some(match way.used {
        0 => t!("how_you_talk.since", day = date_in_words(day(way.since_ms))),
        used => t!("how_you_talk.used", count = used as usize),
    });
    row
}

/// How often he asks about one kind of thing by now.
fn about_questions(one: &Questions) -> Row {
    let label = match one.kind.split_once(' ') {
        Some(("deed", area)) => t!("how_you_talk.what_to_do", area = area_in_words(area)),
        Some(("thing", area)) => t!("how_you_talk.which_one", area = area_in_words(area)),
        _ => t!("how_you_talk.a_detail").to_string(),
    };
    let mut row = menu::row(&label, Kind::Fact, &[], None);
    row.about = Some(match one.in_a_row >= ENOUGH {
        true => t!("how_you_talk.stopped_asking").to_string(),
        false => t!("how_you_talk.still_asks").to_string(),
    });
    let (yes, wrong) = (one.yes as usize, one.wrong as usize);
    row.aside = Some(t!("how_you_talk.right_and_wrong", yes = yes, wrong = wrong));
    row
}

fn area_in_words(area: &str) -> &'static str {
    match area {
        "files" => t!("how_you_talk.files"),
        "programs" => t!("how_you_talk.programs"),
        "settings" => t!("how_you_talk.settings"),
        _ => t!("how_you_talk.other_things"),
    }
}

/// What the button under them says.
pub(super) const FORGET_QUESTIONS: &str = "ask me as if we just met";

impl Assistant {
    pub(super) fn row_for_how_they_talk(&self) -> Row {
        let count = self.learned.how_many_ways() + self.shortcuts().len();
        let many = t!("how_you_talk.phrases", count = count);
        menu::row(
            t!("how_you_talk.title"),
            Kind::Opens,
            &[(&many, PAGE)],
            None,
        )
        .more(t!("how_you_talk.more"))
    }

    pub(super) fn page_of_how_they_talk(&self) -> Vec<Section> {
        // What they told him in so many words comes first.
        let told = self.shortcut_rows();
        let ways = self.learned.ways_from(0, ON_THE_PAGE);
        let told = (!told.is_empty()).then(|| menu::section(t!("how_you_talk.told"), told));
        if ways.is_empty() {
            return told.into_iter().collect();
        }
        let all = menu::row(
            "",
            Kind::Acts,
            &[(t!("how_you_talk.forget_all"), super::meant::FORGET_WAYS)],
            None,
        );
        let mut sections: Vec<Section> = told.into_iter().collect();
        sections.push(menu::section("", ways.iter().map(line).collect()));
        let questions = self.learned.questions();
        if !questions.is_empty() {
            let mut rows: Vec<Row> = questions.iter().map(about_questions).collect();
            let button = [(t!("how_you_talk.forget"), FORGET_QUESTIONS)];
            rows.push(menu::row(
                t!("how_you_talk.start_over"),
                Kind::Acts,
                &button,
                None,
            ));
            sections.push(menu::section(t!("how_you_talk.when_he_asks"), rows));
        }
        let more = self.learned.how_many_ways().saturating_sub(ways.len());
        if more > 0 {
            let note = t!("how_you_talk.and_more", count = more);
            sections.push(menu::section(
                "",
                vec![menu::row(&note, Kind::Fact, &[], None)],
            ));
        }
        sections.push(menu::section("", vec![all]));
        sections
    }

    /// He asks again as he did on the first day, and still knows their words.
    pub(super) fn forget_questions(&mut self) -> Reply {
        match self.learned.forget_questions() {
            Ok(()) => Reply::say(t!("how_you_talk.asks_again")),
            Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
        }
    }

    pub(super) fn forget_one_phrase(&mut self, id: i64) -> Reply {
        match self.learned.forget_way(id) {
            Ok(()) => Reply::say(t!("how_you_talk.forgotten")),
            Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
        }
    }
}
