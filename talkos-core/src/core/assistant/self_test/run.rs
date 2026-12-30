//! The test itself, in a program of its own that has all the time in the
//! world.
//!
//! It goes in small rounds: some items to the bare model, and then the same
//! ones to Paco. A model on a processor reads its instructions once and goes
//! on from there, so changing sides with every question would make Paco look
//! slower than he is. When the person asks Paco something, what is being
//! answered here is cut off and asked again later.

use super::kept::{Begun, Half, Kept, Line, Place, Sent, Turn, Which, Who, Works};
use super::models::{Client, Heard, Metered, Models, Notes};
use super::questions::{self, Item};
use super::report;
use super::room::{settings_for, OnPaper, Room, Web, Written};
use crate::core::ai_router::{LlmChatMessage, LlmRequest, LlmResponse};
use crate::core::assistant::gate::{CloudModel, Gate, Refused};
use crate::core::assistant::{search_key, Assistant, Reply, Session};
use crate::core::exec::runner;
use crate::core::keys;
use crate::core::memory::MemoryCache;
use crate::core::settings::Settings;
use crate::core::web_page::is_this_computer;
use crate::t;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ROUND: usize = 10;
/// After they said something to Paco, the model is theirs for this long.
const QUIET: Duration = Duration::from_secs(60);
const LOOK_EACH: Duration = Duration::from_millis(300);
/// One question may go wrong by chance.
const TRIES: usize = 2;

/// Why it goes no further.
#[derive(Debug, PartialEq)]
enum Halt {
    /// They said stop.
    Told,
    Because(String),
}

impl From<String> for Halt {
    fn from(why: String) -> Self {
        Self::Because(why)
    }
}

/// What became of one half.
enum Came {
    Turns(Vec<Turn>),
    /// Cut off for somebody, or to stop.
    Cut,
    Trouble(String),
}

/// Cuts off what the model is writing, as soon as somebody needs it.
#[derive(Clone)]
struct Watch {
    place: Place,
    did_cut: Arc<AtomicBool>,
}

impl Watch {
    fn begin(place: Place) -> Self {
        let watch = Self {
            place,
            did_cut: Arc::default(),
        };
        let looks = watch.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(LOOK_EACH);
            if looks.is_in_the_way() {
                looks.did_cut.store(true, Ordering::Relaxed);
                runner::stop();
            }
        });
        watch
    }

    fn is_in_the_way(&self) -> bool {
        self.place.has_to_stop() || self.place.someone_is_here(QUIET)
    }

    /// Wait until nobody needs the model.
    fn wait(&self) -> Result<(), Halt> {
        while self.is_in_the_way() {
            if self.place.has_to_stop() {
                return Err(Halt::Told);
            }
            std::thread::sleep(LOOK_EACH);
        }
        self.did_cut.store(false, Ordering::Relaxed);
        runner::carry_on();
        Ok(())
    }

    fn did_cut(&self) -> bool {
        self.did_cut.load(Ordering::Relaxed)
    }
}

/// Another place to search than the real one, for a try on this computer and
/// for no other.
pub fn searches_at() -> Option<String> {
    let at = std::env::var("TALKOS_SEARCHES_AT").ok();
    at.filter(|at| is_this_computer(at))
}

/// A test that was begun, in the room where it takes place.
pub struct Run {
    kept: Kept,
    place: Place,
    room: Room,
    settings: Settings,
    models: Models,
    cloud: Option<Arc<Metered>>,
    /// Where the searches that they pay for are counted, with how many are left
    /// this month.
    searches: Option<(MemoryCache, u32)>,
    _works: Works,
}

impl Run {
    /// Take up the test that Paco has written down. From here on this program
    /// has other folders than the person, so it comes before anything that
    /// runs beside it, and what is needed of theirs is read by then.
    pub fn begin(which: Which, theirs: &Settings) -> Result<Self, String> {
        let place = Place::usual();
        let kept = place.read(which).ok_or("nothing to go on with")?;
        let works = place.work_alone().ok_or("another one is at work")?;
        place.nobody_said_stop();
        let web = which.is_web().then(|| {
            let memory = MemoryCache::new().map_err(|e| e.to_string())?;
            let left = theirs
                .web
                .most_searches
                .saturating_sub(search_key::so_far(&memory));
            Ok::<_, String>((
                Web {
                    key: keys::search_key().map(|(_, key)| key),
                    searches_at: searches_at(),
                },
                (memory, left),
            ))
        });
        let (web, searches) = web.transpose()?.unzip();
        let room = Room::enter(which, web).map_err(|e| e.to_string())?;
        Ok(Self {
            searches,
            kept,
            place,
            room,
            settings: settings_for(theirs, which),
            models: Models::default(),
            cloud: None,
            _works: works,
        })
    }

    /// Ask everything that is still open, and write the result.
    pub fn go(mut self, mut models: Models) -> Result<(), String> {
        if self.kept.begun.which.is_cloud() {
            let cloud = models.cloud.take();
            self.cloud = cloud.map(|model| Arc::new(Metered::new(model, self.kept.spent)));
        }
        self.models = models;
        let watch = Watch::begin(self.place.clone());
        let went = self.all_rounds(&watch);
        self.note_the_cost()?;
        match went {
            // Whoever said it writes down what there is by then.
            Err(Halt::Told) => return Ok(()),
            Err(Halt::Because(why)) => self.kept.note(Line::Ended(why))?,
            Ok(()) => {}
        }
        report::write(&self.kept)
    }

    fn all_rounds(&mut self, watch: &Watch) -> Result<(), Halt> {
        let Begun { which, items, .. } = self.kept.begun;
        if which.is_cloud() && self.cloud.is_none() {
            return Err(Halt::Because(t!("self_test.no_cloud").into()));
        }
        let order: Vec<usize> = questions::order(which).into_iter().take(items).collect();
        for round in order.chunks(ROUND) {
            for who in [Who::Bare, Who::Paco] {
                let open: Vec<usize> = round
                    .iter()
                    .copied()
                    .filter(|nth| self.is_open(*nth, who))
                    .collect();
                if open.is_empty() {
                    continue;
                }
                let model = self.get_ready(who, watch)?;
                for nth in open {
                    self.one(nth, who, &model, watch)?;
                }
            }
        }
        Ok(())
    }

    fn is_open(&self, nth: usize, who: Who) -> bool {
        self.kept.of(nth, who).is_none()
    }

    /// The model for one side of a round. For Paco it reads his instructions
    /// first, as it does when somebody opens his window.
    fn get_ready(&self, who: Who, watch: &Watch) -> Result<Asked, Halt> {
        let notes = match &self.cloud {
            Some(cloud) => cloud.notes.clone(),
            None => Notes::default(),
        };
        let Some(make) = self.models.here.as_ref().filter(|_| self.cloud.is_none()) else {
            return Ok(Asked { here: None, notes });
        };
        let model = make();
        let asked = Asked {
            here: Some(Arc::new(Heard {
                model,
                notes: notes.clone(),
            })),
            notes,
        };
        watch.wait()?;
        if who == Who::Paco {
            let paper = Arc::default();
            let paco = self.paco(&paper, &asked)?;
            if let Some(read) = paco.reads_ahead() {
                read();
            }
        }
        Ok(asked)
    }

    fn paco(&self, paper: &Arc<OnPaper>, asked: &Asked) -> Result<Assistant, String> {
        let cloud = self.cloud.clone().map(|cloud| cloud as Arc<dyn CloudModel>);
        let embedder = self.models.embedder.clone();
        let here = asked.here.clone();
        self.room.paco(&self.settings, paper, here, cloud, embedder)
    }

    /// One half of an item, until it is there and written down.
    fn one(&mut self, nth: usize, who: Who, asked: &Asked, watch: &Watch) -> Result<(), Halt> {
        let item =
            questions::one(self.kept.begun.which, nth).ok_or("no such question".to_string())?;
        let mut tries = 0;
        loop {
            watch.wait()?;
            let came = match who {
                Who::Bare => self.bare(item, asked, watch),
                Who::Paco => self.with_paco(item, asked, watch)?,
            };
            let turns = match came {
                Came::Turns(turns) => turns,
                Came::Cut => continue,
                Came::Trouble(why) => {
                    if self.cloud.as_ref().is_some_and(|cloud| cloud.is_over()) {
                        return Err(Halt::Because(t!("self_test.at_the_limit").into()));
                    }
                    tries += 1;
                    if tries < TRIES {
                        continue;
                    }
                    if !self.is_it_there(asked, watch)? {
                        continue;
                    }
                    let answer = t!("self_test.no_answer", why = why);
                    vec![Turn {
                        answer,
                        ..Turn::default()
                    }]
                }
            };
            self.note_the_cost()?;
            self.kept.note(Line::Half(Half { nth, who, turns }))?;
            return Ok(());
        }
    }

    /// One question that goes wrong is a result. A model that answers nothing
    /// at all is not. False when somebody came in between, which says neither.
    fn is_it_there(&self, asked: &Asked, watch: &Watch) -> Result<bool, Halt> {
        watch.wait()?;
        let hello = [LlmChatMessage::new("user", "Hi")];
        let answer = self.ask(&hello, asked);
        if watch.did_cut() {
            return Ok(false);
        }
        answer.map(|_| true).map_err(Halt::Because)
    }

    /// The same model with nothing but the chat.
    fn bare(&self, item: &Item, asked: &Asked, watch: &Watch) -> Came {
        let mut chat: Vec<LlmChatMessage> = Vec::new();
        let mut turns = Vec::new();
        for said in item {
            chat.push(LlmChatMessage::new("user", *said));
            asked.notes.take();
            let began = Instant::now();
            let answer = self.ask(&chat, asked);
            let ms = began.elapsed().as_millis() as u64;
            if watch.did_cut() {
                return Came::Cut;
            }
            let answer = match answer {
                Ok(answer) => answer.text.trim().to_string(),
                Err(why) => return Came::Trouble(why),
            };
            chat.push(LlmChatMessage::new("assistant", &answer));
            turns.push(Turn {
                answer: self.room.clean(&answer),
                ms,
                sent: asked.notes.take(),
                ..Turn::default()
            });
        }
        Came::Turns(turns)
    }

    fn ask(&self, chat: &[LlmChatMessage], asked: &Asked) -> Result<LlmResponse, String> {
        let request = bare_request(chat, &self.settings);
        if let Some(cloud) = &self.cloud {
            let cloud: Arc<dyn CloudModel> = cloud.clone();
            let request = LlmRequest {
                model: None,
                ..request
            };
            let answer = Gate::default().send(&cloud, request, &[], true, &mut |_| {});
            return answer.map_err(|why| match why {
                Refused::Failed(why) => why.to_string(),
                Refused::NeedsConsent(_) => "it needs a yes".into(),
            });
        }
        let here = asked
            .here
            .as_ref()
            .ok_or(t!("brain.theres_no_model_on_this_computer"))?;
        here.stream(request, &mut |_| {}).map_err(|e| e.to_string())
    }

    /// The same words to Paco, one after the other.
    fn with_paco(&mut self, item: &Item, asked: &Asked, watch: &Watch) -> Result<Came, Halt> {
        let paper = Arc::new(OnPaper::default());
        let mut paco = self.paco(&paper, asked)?;
        if self.searches.as_ref().is_some_and(|(_, left)| *left == 0) {
            return Err(Halt::Because(t!("self_test.no_searches_left").into()));
        }
        let mut session = Session::default();
        let mut turns = Vec::new();
        for said in item {
            paper.take();
            asked.notes.take();
            let began = Instant::now();
            let reply = paco.handle(&mut session, said, &mut |_| {});
            let ms = began.elapsed().as_millis() as u64;
            if watch.did_cut() {
                self.count_for_them(&paco);
                return Ok(Came::Cut);
            }
            if let Some(why) = asked.notes.trouble().filter(|_| !reply.ok) {
                self.count_for_them(&paco);
                return Ok(Came::Trouble(why));
            }
            turns.push(self.turn_of(&reply, ms, asked.notes.take(), paper.take()));
        }
        self.count_for_them(&paco);
        Ok(Came::Turns(turns))
    }

    /// They go off their free ones, so he counts them with the others.
    fn count_for_them(&mut self, paco: &Assistant) {
        if let Some((memory, left)) = &mut self.searches {
            let went_out = paco.searches_so_far();
            search_key::count(memory, went_out);
            *left = left.saturating_sub(went_out);
        }
    }

    fn turn_of(&self, reply: &Reply, ms: u64, sent: Vec<Sent>, on_paper: Written) -> Turn {
        let mut answer = reply.with_its_credit();
        if let Some(details) = &reply.details {
            answer = [&answer, "", details].join("\n");
        }
        let clean = |all: Vec<String>| all.iter().map(|one| self.room.clean(one)).collect();
        Turn {
            answer: self.room.clean(&answer),
            ms,
            buttons: reply.choices.iter().map(|c| c.label.clone()).collect(),
            sent,
            ran: clean(on_paper.ran),
            looked: clean(on_paper.looked),
            from: reply.from_where.iter().map(|at| at.host.clone()).collect(),
        }
    }

    /// Also when what it was for got nowhere, so that going on later knows it.
    fn note_the_cost(&mut self) -> Result<(), String> {
        let Some(cloud) = &self.cloud else {
            return Ok(());
        };
        let new = cloud.spent() - self.kept.spent;
        match new > 0.0 {
            true => self.kept.note(Line::Spent(new)),
            false => Ok(()),
        }
    }
}

/// Who is asked in a round, and the notes on what went there.
struct Asked {
    here: Option<Client>,
    notes: Notes,
}

/// No word of ours goes along. The room to read and to write is the same as
/// Paco has, so the model stays loaded as it is.
fn bare_request(chat: &[LlmChatMessage], settings: &Settings) -> LlmRequest {
    let room = settings.local.context_tokens;
    LlmRequest {
        model: Some(settings.local.model.clone()),
        messages: Some(chat.to_vec()),
        max_tokens: Some(settings.ai.max_answer_tokens.min(room / 4)),
        temperature: Some(0.3),
        context_tokens: Some(room),
        ..LlmRequest::default()
    }
}
