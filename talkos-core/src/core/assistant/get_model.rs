//! Getting a model without leaving TalkOS: the program that runs models, that
//! it is running, then the models themselves.
//!
//! Ollama goes into the user's own folder and runs as the user, the way its
//! documentation describes for a manual install. So nothing needs a password,
//! no script from the internet runs with an administrator's rights, and taking
//! it out again is deleting one folder. An Ollama that is there already is
//! used as it is.
//!
//! The work happens on a thread of its own, because a few gigabytes take a
//! while and TalkOS has to stay usable meanwhile. Whatever has come in stays
//! on the disk, so starting again goes on where it stopped.

use super::brain::{StillDown, Trouble};
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::everyday::together;
use super::reply::{Choice, Progress, Reply};
use super::schedule::notification;
use super::yes_or_no::{self, Heard};
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::{self, Runner};
use crate::core::files::find::human_size;
use crate::core::settings::LocalSettings;
use crate::t;
use reqwest::blocking::Client;
use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_RANGE, LOCATION, RANGE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The user service that the package brings along.
const SERVICE: &str = "talkos-ollama";
/// Tries in a row in which nothing came in, before giving up.
const TRIES: u32 = 6;

/// Where things come from and go to.
#[derive(Debug, Clone)]
pub struct Places {
    /// Where Ollama itself is downloaded from.
    pub site: String,
    /// Where its models are.
    pub registry: String,
    /// Where it answers once it runs.
    pub endpoint: String,
    /// Where TalkOS puts it. Holds nothing else.
    pub folder: PathBuf,
    /// Left by Ollama's own installer, when that was used.
    pub system_service: PathBuf,
    /// Between tries.
    pub pause: Duration,
}

impl Places {
    pub fn usual(home: &Path, local: &LocalSettings) -> Self {
        Self {
            site: "https://ollama.com".into(),
            registry: "https://registry.ollama.ai".into(),
            endpoint: local.endpoint.trim_end_matches('/').to_string(),
            folder: home.join(".local/share/talkos-ollama"),
            system_service: "/etc/systemd/system/ollama.service".into(),
            pause: Duration::from_secs(5),
        }
    }

    fn program(&self) -> PathBuf {
        self.folder.join("program/bin/ollama")
    }
}

/// What still has to happen.
#[derive(Debug, Clone, PartialEq)]
pub struct Needs {
    program: Option<Offer>,
    start: Option<Start>,
    /// Names, with sizes where the registry says.
    models: Vec<(String, Option<u64>)>,
}

#[derive(Debug, Clone, PartialEq)]
struct Offer {
    url: String,
    size: u64,
    sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    /// The one in the user's folder.
    Ours,
    /// The one that Ollama's own installer set up.
    Systems,
}

/// Get the program that runs the models going again, when that takes no
/// password. Comes back when it answers.
pub(super) fn wake(
    places: &Places,
    runner: &dyn Runner,
    trouble: Trouble,
) -> Result<(), StillDown> {
    let endpoint = places.endpoint.as_str();
    if !["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|here| endpoint.contains(here))
    {
        return Err(StillDown::Failed(t!(
            "get_model.it_runs_on_another_computer",
            endpoint = endpoint
        )));
    }
    let run = |command: &str| runner.run(command, Path::new("/"), Duration::from_secs(60));
    // The one for the whole computer goes before mine, as in my service file.
    let out = if places.system_service.exists() {
        return Err(StillDown::NeedsPassword(trouble));
    } else if places.program().is_file() {
        let verb = if trouble == Trouble::Stuck {
            "restart"
        } else {
            "start"
        };
        run(&format!("systemctl --user {verb} {SERVICE}"))
    } else if trouble == Trouble::Stuck {
        // Whoever started it that way knows how to stop it.
        return Err(StillDown::Failed(
            t!("get_model.it_got_stuck_restart_ollama_and").into(),
        ));
    } else if run("command -v ollama >/dev/null").success() {
        run(
            "systemd-run --user --quiet --collect --unit=talkos-ollama-by-hand \
         --setenv=LLAMA_ARG_CACHE_RAM=1024 ollama serve",
        )
    } else {
        return Err(StillDown::Missing);
    };
    if !out.success() {
        let why = out
            .stderr
            .trim()
            .lines()
            .last()
            .unwrap_or(t!("get_model.no_reason_given"));
        return Err(StillDown::Failed(why.to_string()));
    }
    match comes_back(places) {
        true => Ok(()),
        false => Err(StillDown::Failed(
            t!("get_model.it_doesnt_answer_yet_try_again").into(),
        )),
    }
}

/// A model that is in memory right now.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Loaded {
    pub(super) name: String,
    pub(super) size: u64,
    /// So much of it is on a graphics card.
    #[serde(default)]
    pub(super) size_vram: u64,
}

/// What Ollama has loaded. Asking loads nothing.
pub(super) fn loaded_models(endpoint: &str) -> Vec<Loaded> {
    #[derive(Deserialize)]
    struct Running {
        #[serde(default)]
        models: Vec<Loaded>,
    }
    let endpoint = endpoint.trim_end_matches('/');
    let http = Client::builder().timeout(Duration::from_secs(2)).build();
    let answer = http
        .ok()
        .and_then(|http| http.get(format!("{endpoint}/api/ps")).send().ok());
    let running = answer.and_then(|answer| answer.json::<Running>().ok());
    running.map_or(Vec::new(), |r| r.models)
}

/// Whether this one is there to be asked. No answer means no.
pub(super) fn has_the_model(places: &Places, runner: &Arc<dyn Runner>, model: &str) -> bool {
    let there = Getter::new(places.clone(), Arc::clone(runner))
        .ok()
        .and_then(|getter| getter.models());
    // One without a tag is the latest.
    let whole = |name: &str| match name.contains(':') {
        true => name.to_string(),
        false => [name, ":latest"].concat(),
    };
    there.is_some_and(|all| all.iter().any(|name| whole(name) == whole(model)))
}

/// Whether it takes a connection and then says nothing. A busy one answers
/// this at once, and one that isn't there refuses.
pub(super) fn is_stuck(endpoint: &str) -> bool {
    let http = Client::builder()
        .connect_timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(4))
        .no_proxy()
        .build();
    let answer = http.map(|http| http.get(format!("{endpoint}/api/version")).send());
    // With too many waiting before it, not even the line comes up.
    matches!(answer, Ok(Err(e)) if e.is_timeout())
}

/// Wait until it answers, for as long as a start may take.
pub(super) fn comes_back(places: &Places) -> bool {
    let Ok(http) = Client::builder().timeout(Duration::from_secs(2)).build() else {
        return false;
    };
    let until = Instant::now() + places.pause * 4;
    loop {
        if http
            .get(format!("{}/api/version", places.endpoint))
            .send()
            .is_ok()
        {
            return true;
        }
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(places.pause / 20);
    }
}

/// How a download is going, for whoever wants to know.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Going {
    pub text: String,
    /// The command it is about, when it is one.
    #[serde(default)]
    pub command: String,
    /// The last lines it printed.
    #[serde(default)]
    pub output: String,
    /// From 0 to 1, when the end is known.
    pub share: Option<f32>,
    pub over: bool,
}

#[derive(Default)]
struct State {
    what: String,
    done: u64,
    total: u64,
    /// How it ended.
    end: Option<Result<String, String>>,
    started: bool,
}

/// The one download there can be at a time.
#[derive(Default)]
pub struct Download {
    state: Mutex<State>,
    stop: AtomicBool,
}

impl Download {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_going(&self) -> bool {
        let state = self.state();
        state.started && state.end.is_none()
    }

    /// `None` when nothing was ever started.
    pub fn going(&self) -> Option<Going> {
        let state = self.state();
        if !state.started {
            return None;
        }
        if let Some(Ok(text) | Err(text)) = &state.end {
            return Some(Going {
                text: text.clone(),
                share: None,
                over: true,
                ..Going::default()
            });
        }
        if state.total == 0 {
            return Some(Going {
                text: state.what.clone(),
                ..Going::default()
            });
        }
        let done = state.done.min(state.total);
        let share = done as f64 / state.total as f64;
        Some(Going {
            text: t!(
                "get_model.of",
                what = state.what,
                done = human_size(done),
                total = human_size(state.total),
                floor = format!("{:.0}", (share * 100.0).floor())
            ),
            share: Some(share as f32),
            over: false,
            ..Going::default()
        })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn begin(&self) {
        self.stop.store(false, Ordering::Relaxed);
        *self.state() = State {
            what: "Starting".into(),
            started: true,
            ..State::default()
        };
    }

    fn now(&self, what: impl Into<String>, total: u64) {
        let mut state = self.state();
        state.what = what.into();
        state.done = 0;
        state.total = total;
    }

    /// Wait, but not past a stop.
    fn pause(&self, long: Duration) {
        let until = Instant::now() + long;
        while Instant::now() < until && !self.stopped() {
            std::thread::sleep(Duration::from_millis(50).min(long));
        }
    }
}

const STOPPED: &str = "Stopped. What came in is kept, so \"get a model\" goes on from there.";

struct Getter {
    places: Places,
    http: Client,
    runner: Arc<dyn Runner>,
}

impl Getter {
    fn new(places: Places, runner: Arc<dyn Runner>) -> Result<Self, String> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // Between two pieces, not for the whole.
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            places,
            http,
            runner,
        })
    }

    /// The models that are there, or `None` when Ollama doesn't answer.
    fn models(&self) -> Option<Vec<String>> {
        #[derive(Deserialize)]
        struct Tags {
            models: Vec<Model>,
        }
        #[derive(Deserialize)]
        struct Model {
            name: String,
        }
        let answer = self
            .http
            .get(format!("{}/api/tags", self.places.endpoint))
            .timeout(Duration::from_secs(5))
            .send()
            .ok()?;
        let tags: Tags = answer.json().ok()?;
        Some(tags.models.into_iter().map(|m| m.name).collect())
    }

    /// Follow the way to Ollama's download without taking it, for its size and
    /// for the version it leads to.
    fn look_up_program(&self) -> Result<Offer, String> {
        let file = format!("ollama-linux-{}.tar.zst", machine()?);
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let mut url = format!("{}/download/{file}", self.places.site);
        // One version stays the same file, however long the download takes.
        let mut version = None;
        for _ in 0..8 {
            let answer = http
                .get(&url)
                .header(RANGE, "bytes=0-0")
                .send()
                .map_err(|_| offline("ollama.com"))?;
            let status = answer.status();
            let header = |name| answer.headers().get(name).and_then(|v| v.to_str().ok());
            if status.is_redirection() {
                let next = header(LOCATION)
                    .and_then(|to| answer.url().join(to).ok())
                    .ok_or(t!("get_model.ollama_com_sent_me_nowhere"))?;
                url = next.to_string();
                if url.contains("/releases/download/v") && url.ends_with(&file) {
                    version = Some(url.clone());
                }
                continue;
            }
            let size = match status.as_u16() {
                206 => header(CONTENT_RANGE).and_then(|range| range.rsplit('/').next()),
                200 => header(CONTENT_LENGTH),
                code => return Err(t!("get_model.ollama_com_answered_with_error", code = code)),
            };
            let size = size
                .and_then(|size| size.parse().ok())
                .filter(|size| *size > 0)
                .ok_or(t!("get_model.ollama_com_didnt_say_how_big"))?;
            let sha256 = version.as_ref().and_then(|url| self.checksum(url, &file));
            return Ok(Offer {
                url: version.unwrap_or(format!("{}/download/{file}", self.places.site)),
                size,
                sha256,
            });
        }
        Err(t!("get_model.ollama_com_sent_me_in_circles").into())
    }

    /// The fingerprint published next to a version.
    fn checksum(&self, url: &str, file: &str) -> Option<String> {
        let list = format!("{}sha256sum.txt", url.strip_suffix(file)?);
        let text = self.http.get(list).send().ok()?.error_for_status().ok()?;
        text.text().ok()?.lines().find_map(|line| {
            let (sum, name) = line.split_once(char::is_whitespace)?;
            let name = name.trim().trim_start_matches(['*', '.', '/']);
            (name == file && sum.len() == 64).then(|| sum.to_lowercase())
        })
    }

    /// How big a model is, from the registry that has it.
    fn model_size(&self, model: &str) -> Result<Option<u64>, String> {
        #[derive(Deserialize)]
        struct Manifest {
            #[serde(default)]
            layers: Vec<Layer>,
        }
        #[derive(Deserialize)]
        struct Layer {
            size: u64,
        }
        let (path, tag) = match model.rsplit_once(':') {
            Some((path, tag)) if !tag.contains('/') => (path, tag),
            _ => (model, "latest"),
        };
        let parts: Vec<&str> = path.split('/').collect();
        let (registry, path) = match parts.as_slice() {
            [name] => (self.places.registry.clone(), format!("library/{name}")),
            [host, rest @ ..] if host.contains('.') => (format!("https://{host}"), rest.join("/")),
            _ => (self.places.registry.clone(), path.to_string()),
        };
        let answer = self
            .http
            .get(format!("{registry}/v2/{path}/manifests/{tag}"))
            .header(
                ACCEPT,
                "application/vnd.docker.distribution.manifest.v2+json",
            )
            .timeout(Duration::from_secs(20))
            .send()
            .map_err(|_| offline(t!("get_model.ollamas_models")))?;
        if answer.status().as_u16() == 404 {
            return Err(t!("get_model.there_is_no_model_called", model = model));
        }
        let size = answer
            .json::<Manifest>()
            .map(|m| m.layers.iter().map(|l| l.size).sum())
            .unwrap_or(0);
        Ok((size > 0).then_some(size))
    }

    fn fetch(&self, offer: &Offer, to: &Path, download: &Download) -> Result<(), String> {
        download.now(t!("get_model.getting_ollama"), offer.size);
        let mut tries = 0;
        loop {
            let have = std::fs::metadata(to).map_or(0, |m| m.len());
            download.state().done = have;
            if have == offer.size {
                return Ok(());
            }
            if have > offer.size {
                std::fs::remove_file(to).map_err(|e| e.to_string())?;
                continue;
            }
            let result = self.fetch_from(have, offer, to, download);
            if download.stopped() {
                return Err(STOPPED.into());
            }
            if let Err(Broken::ForGood(e)) = result {
                return Err(e);
            }
            let now = std::fs::metadata(to).map_or(0, |m| m.len());
            tries = if now > have { 0 } else { tries + 1 };
            if tries >= TRIES {
                return Err(cut_off("Ollama"));
            }
            if now < offer.size {
                download.pause(self.places.pause);
            }
        }
    }

    fn fetch_from(
        &self,
        have: u64,
        offer: &Offer,
        to: &Path,
        download: &Download,
    ) -> Result<(), Broken> {
        let mut answer = self
            .http
            .get(&offer.url)
            .header(RANGE, format!("bytes={have}-"))
            .send()
            .map_err(|_| Broken::ForNow)?;
        let mut file = std::fs::OpenOptions::new();
        file.create(true).write(true);
        match answer.status().as_u16() {
            206 => file.append(true),
            // From the beginning, whatever was asked.
            200 => file.truncate(true),
            400..=499 => {
                return Err(Broken::ForGood(t!(
                    "get_model.ollama_com_answered_with_error_2",
                    as_u16 = answer.status().as_u16()
                )))
            }
            _ => return Err(Broken::ForNow),
        };
        let mut done = if answer.status().as_u16() == 206 {
            have
        } else {
            0
        };
        let mut file = file.open(to).map_err(disk)?;
        let mut piece = vec![0; 256 * 1024];
        while !download.stopped() {
            let n = answer.read(&mut piece).map_err(|_| Broken::ForNow)?;
            if n == 0 {
                break;
            }
            file.write_all(&piece[..n]).map_err(disk)?;
            done += n as u64;
            download.state().done = done;
        }
        Ok(())
    }

    /// Check what came in, unpack it beside the old one, then swap.
    fn unpack(&self, expected: &str, packed: &Path, download: &Download) -> Result<(), String> {
        let folder = &self.places.folder;
        let bash = |command: &str| {
            self.runner
                .run(command, folder, Duration::from_secs(30 * 60))
        };
        let name = quoted(packed);
        download.now(t!("get_model.checking_ollama"), 0);
        let sum = bash(&format!("sha256sum {name}")).stdout;
        if sum.split_whitespace().next() != Some(expected) {
            let _ = std::fs::remove_file(packed);
            return Err(t!("get_model.what_came_in_isnt_what_ollama").into());
        }
        download.now(t!("get_model.unpacking_ollama"), 0);
        let (new, place) = (folder.join("new"), folder.join("program"));
        let _ = std::fs::remove_dir_all(&new);
        std::fs::create_dir_all(&new).map_err(|e| e.to_string())?;
        let out = bash(&format!("tar --zstd -xf {name} -C {}", quoted(&new)));
        if !out.success() || !new.join("bin/ollama").is_file() {
            let _ = std::fs::remove_dir_all(&new);
            let _ = std::fs::remove_file(packed);
            let why = out.stderr.trim().lines().last().unwrap_or("it was damaged");
            return Err(t!("get_model.i_couldnt_unpack_ollama", why = why));
        }
        // The one that is there goes only once the new one has its place.
        let before = place.with_extension("before");
        let _ = std::fs::remove_dir_all(&before);
        let _ = std::fs::rename(&place, &before);
        if let Err(e) = std::fs::rename(&new, &place) {
            let _ = std::fs::rename(&before, &place);
            return Err(e.to_string());
        }
        let _ = std::fs::remove_dir_all(&before);
        let _ = std::fs::remove_file(packed);
        Ok(())
    }

    fn start(&self, which: Start, download: &Download) -> Result<(), String> {
        download.now(t!("get_model.starting_ollama"), 0);
        let command = match which {
            Start::Ours => format!(
                "systemctl --user daemon-reload && systemctl --user enable {SERVICE} \
                 && systemctl --user restart {SERVICE}"
            ),
            // It was started in front, where the password can be asked for.
            Start::Systems => "systemctl is-active --quiet ollama".to_string(),
        };
        let out = self
            .runner
            .run(&command, Path::new("/"), Duration::from_secs(120));
        if !out.success() {
            let why = out
                .stderr
                .trim()
                .lines()
                .last()
                .unwrap_or("no reason given");
            return Err(t!("get_model.ollama_is_here_but_it_didnt", why = why));
        }
        let until = Instant::now() + self.places.pause * 12;
        while self.models().is_none() {
            if download.stopped() {
                return Err(STOPPED.into());
            }
            if Instant::now() > until {
                return Err(t!("get_model.ollama_is_here_but_it_doesnt").into());
            }
            download.pause(self.places.pause / 10);
        }
        Ok(())
    }

    fn pull(&self, model: &str, size: Option<u64>, download: &Download) -> Result<(), String> {
        download.now(t!("get_model.getting", model = model), size.unwrap_or(0));
        let mut tries = 0;
        let mut most = 0;
        loop {
            let result = self.pull_once(model, size, download);
            if download.stopped() {
                return Err(STOPPED.into());
            }
            match result {
                Ok(()) => return Ok(()),
                Err(Broken::ForGood(e)) => return Err(e),
                Err(Broken::ForNow) => {}
            }
            let now = download.state().done;
            tries = if now > most { 0 } else { tries + 1 };
            most = most.max(now);
            if tries >= TRIES {
                return Err(cut_off(model));
            }
            download.pause(self.places.pause);
        }
    }

    /// Ollama fetches; this only listens to how far it is.
    fn pull_once(&self, model: &str, size: Option<u64>, download: &Download) -> Result<(), Broken> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Line {
            status: String,
            digest: String,
            total: u64,
            completed: u64,
            error: Option<String>,
        }
        let answer = self
            .http
            .post(format!("{}/api/pull", self.places.endpoint))
            .json(&serde_json::json!({ "model": model, "stream": true }))
            .send()
            .map_err(|_| Broken::ForNow)?;
        let mut pieces: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for line in BufReader::new(answer).lines() {
            let line = line.map_err(|_| Broken::ForNow)?;
            if download.stopped() {
                return Ok(());
            }
            let Ok(line) = serde_json::from_str::<Line>(&line) else {
                continue;
            };
            if let Some(error) = line.error {
                return Err(what_ollama_means(model, &error));
            }
            if line.status == "success" {
                return Ok(());
            }
            let mut state = download.state();
            if line.total > 0 {
                pieces.insert(line.digest, (line.completed, line.total));
                state.done = pieces.values().map(|p| p.0).sum();
                state.total = size.unwrap_or_else(|| pieces.values().map(|p| p.1).sum());
                state.what = t!("get_model.getting", model = model);
            } else if line.status.starts_with("verifying") {
                state.what = t!("get_model.checking", model = model);
                state.total = 0;
            }
        }
        Err(Broken::ForNow)
    }

    fn everything(&self, needs: &Needs, download: &Download) -> Result<(), String> {
        if let Some(offer) = &needs.program {
            // Asked for once more, since one lost answer isn't a no. Without
            // it nothing can tell whether the file is the real one.
            let sum = offer.sha256.clone();
            let sum = sum.or_else(|| self.checksum(&offer.url, offer.url.rsplit('/').next()?));
            let sum = sum.ok_or(t!("get_model.no_fingerprint"))?;
            std::fs::create_dir_all(&self.places.folder).map_err(|e| e.to_string())?;
            // The size stands for the version: a newer one starts afresh.
            let packed = self
                .places
                .folder
                .join(format!("ollama-{}.tar.zst", offer.size));
            self.only(&packed);
            self.fetch(offer, &packed, download)?;
            self.unpack(&sum, &packed, download)?;
        }
        if let Some(which) = needs.start {
            self.start(which, download)?;
        }
        for (model, size) in &needs.models {
            self.pull(model, *size, download)?;
        }
        Ok(())
    }

    /// Clear away what is left of another version.
    fn only(&self, packed: &Path) {
        let entries = std::fs::read_dir(&self.places.folder);
        for entry in entries.into_iter().flatten().flatten() {
            let path = entry.path();
            if path != packed && path.extension().is_some_and(|e| e == "zst") {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

enum Broken {
    ForNow,
    ForGood(String),
}

fn disk(e: std::io::Error) -> Broken {
    Broken::ForGood(match e.raw_os_error() {
        Some(libc::ENOSPC) => t!("get_model.the_disk_is_full").to_string(),
        _ => t!("get_model.i_couldnt_write_it_down", e = e),
    })
}

fn what_ollama_means(model: &str, error: &str) -> Broken {
    let low = error.to_lowercase();
    if low.contains("file does not exist") || low.contains("not found") {
        Broken::ForGood(t!("get_model.there_is_no_model_called", model = model))
    } else if low.contains("no space left") {
        Broken::ForGood(t!("get_model.the_disk_is_full").into())
    } else if low.contains("newer version") {
        Broken::ForGood(t!("get_model.needs_a_newer_ollama_than_the", model = model))
    } else {
        log::warn!("pulling {model}: {error}");
        Broken::ForNow
    }
}

fn offline(place: &str) -> String {
    t!("get_model.i_cant_reach_so_i_cant", place = place)
}

fn cut_off(what: &str) -> String {
    t!("get_model.the_connection_dropped_while_i_was", what = what)
}

fn machine() -> Result<&'static str, String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("amd64"),
        "aarch64" => Ok("arm64"),
        other => Err(t!(
            "get_model.ollama_doesnt_come_for_this_processor",
            other = other
        )),
    }
}

fn quoted(path: &Path) -> String {
    quote(&path.to_string_lossy())
}

fn is_there(list: &[String], model: &str) -> bool {
    list.iter()
        .any(|name| name == model || name.strip_suffix(":latest") == Some(model))
}

const USUAL: &str = "qwen3.5:4b";
const SMALL: &str = "qwen3.5:2b";
/// On the shelf of what was offered: put off at the start, and said again.
const WAITS: &str = "the model, later";
const SAID_AGAIN: &str = "the model, said again";

/// Why a model can't be got.
#[derive(Debug)]
enum Cant {
    /// No way to the place it comes from.
    Reach(String),
    /// What it takes, and what is free.
    NoRoom(u64, u64),
    /// This much memory.
    TooSmall(u64),
    Else(String),
}

/// The model for a computer with this much memory and this many cores. The
/// usual one needs about 6 GB for itself while it thinks, and on a few slow
/// cores the small one answers in time. 0 is a computer that doesn't say.
fn suits(memory: u64, cores: usize) -> Option<&'static str> {
    const GB: u64 = 1_000_000_000;
    match memory {
        0 => Some(USUAL),
        m if m < 7 * GB / 2 => None,
        m if m < 12 * GB || cores < 4 => Some(SMALL),
        _ => Some(USUAL),
    }
}

impl Needs {
    /// What comes in, all together.
    fn size(&self) -> u64 {
        let program = self.program.as_ref().map_or(0, |offer| offer.size);
        program + self.models.iter().filter_map(|m| m.1).sum::<u64>()
    }

    fn list(&self) -> String {
        let program = self
            .program
            .iter()
            .map(|offer| ("Ollama", Some(offer.size)));
        let models = self
            .models
            .iter()
            .map(|(name, size)| (name.as_str(), *size));
        let lines: Vec<String> = program
            .chain(models)
            .map(|(name, size)| {
                let size = size.map_or("?".to_string(), human_size);
                format!("{size:>8}  {name}")
            })
            .collect();
        lines.join("\n")
    }
}

impl Assistant {
    /// How far the download is, for the window. Doesn't wait for anything.
    pub fn download(&self) -> Arc<Download> {
        Arc::clone(&self.download)
    }

    /// What is still missing on this computer to think with, in the size that
    /// suits it. `None` when all of it is there.
    fn what_is_missing(&mut self) -> Result<Option<Needs>, Cant> {
        let getter = Getter::new(self.parts.models_from.clone(), self.parts.runner.clone())
            .map_err(Cant::Else)?;
        let there = getter.models();
        self.pick_for_this_computer(there.as_deref().unwrap_or_default())?;
        let needs = self.what_that_takes(&getter, there.as_deref())?;
        let Some((room, free)) = needs.as_ref().and_then(|n| self.lacks_room(n)) else {
            return Ok(needs);
        };
        // The small one may still fit.
        if self.settings.local.model == USUAL {
            self.think_with(SMALL)?;
            let needs = self.what_that_takes(&getter, there.as_deref())?;
            if needs.as_ref().and_then(|n| self.lacks_room(n)).is_none() {
                return Ok(needs);
            }
            self.think_with(USUAL)?;
        }
        Err(Cant::NoRoom(room, free))
    }

    fn what_that_takes(
        &self,
        getter: &Getter,
        there: Option<&[String]>,
    ) -> Result<Option<Needs>, Cant> {
        let local = &self.settings.local;
        let missing: Vec<&String> = [&local.model, &local.embedding_model]
            .into_iter()
            .filter(|model| !model.is_empty())
            .filter(|model| !there.is_some_and(|list| is_there(list, model)))
            .collect();
        if missing.is_empty() {
            return Ok(None);
        }
        let mut needs = Needs {
            program: None,
            start: None,
            models: Vec::new(),
        };
        if there.is_none() {
            if self.parts.models_from.program().is_file() {
                needs.start = Some(Start::Ours);
            } else if self.parts.models_from.system_service.exists() {
                needs.start = Some(Start::Systems);
            } else if self.look_up("command -v ollama").success() {
                return Err(Cant::Else(
                    t!("get_model.ollama_is_on_this_computer_but").into(),
                ));
            } else {
                needs.program = Some(getter.look_up_program().map_err(Cant::Reach)?);
                needs.start = Some(Start::Ours);
            }
        }
        for model in missing {
            let size = getter.model_size(model).map_err(Cant::Reach)?;
            needs.models.push((model.clone(), size));
        }
        Ok(Some(needs))
    }

    /// How much it takes and how much there is, when that is too little.
    fn lacks_room(&self, needs: &Needs) -> Option<(u64, u64)> {
        // Packed and unpacked are on the disk together for a moment.
        let program = needs.program.as_ref().map_or(0, |offer| offer.size);
        let models: u64 = needs.models.iter().filter_map(|m| m.1).sum();
        let room = program * 4 + models + 1_000_000_000;
        let free = free_space(&self.parts.home)?;
        (free < room).then_some((room, free))
    }

    /// Why not, in words.
    fn why_not(why: Cant) -> Reply {
        match why {
            Cant::Reach(why) | Cant::Else(why) => Reply::sorry(why),
            Cant::NoRoom(room, free) => Reply::sorry(t!(
                "get_model.that_needs_about_of_room_and",
                room = human_size(room),
                free = human_size(free)
            ))
            .choice(
                t!("get_model.whats_taking_up_space"),
                "what's taking up space?",
            ),
            Cant::TooSmall(memory) => Reply::sorry(t!(
                "get_model.this_computer_is_too_small",
                memory = human_size(memory)
            )),
        }
    }

    pub(super) fn get_model(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        if self.download.is_going() {
            return self.how_is_the_download();
        }
        progress(Progress::Doing(
            t!("get_model.looking_what_it_takes").into(),
        ));
        let needs = match self.what_is_missing() {
            Ok(Some(needs)) => needs,
            Ok(None) => {
                return Reply::say(t!(
                    "get_model.is_here_and_ollama_is_running",
                    wanted = self.settings.local.model
                ))
            }
            Err(why) => return Self::why_not(why),
        };
        let all = needs.size();
        let names: Vec<String> = needs.models.iter().map(|m| m.0.clone()).collect();
        let mut text = String::new();
        if needs.program.is_some() {
            text.push_str(t!("get_model.i_think_with_ollama_a_free"));
        }
        text.push_str(&t!(
            "get_model.shall_i_download_thats_in_all",
            is_some = if needs.program.is_some() {
                "it and "
            } else {
                ""
            },
            names = together(&names),
            all = match all {
                0 => t!("get_model.a_few_gigabytes").to_string(),
                all => format!("about {}", human_size(all)),
            }
        ));
        if needs.start == Some(Start::Systems) {
            text.push_str(t!("get_model.ollama_has_to_be_started_first"));
        }
        let list = needs.list();
        session.pending = Some(Pending::GetModel(needs));
        Reply::ask(text, "yes").details(list)
    }

    /// After the yes. Starting the one for the whole computer takes a password,
    /// so that comes first, while they are looking: a job in the background has
    /// nobody to ask.
    pub(super) fn get_the_model(
        &mut self,
        session: &mut Session,
        needs: Needs,
        progress: OnProgress,
    ) -> Reply {
        if needs.start == Some(Start::Systems) {
            let start = vec!["sudo systemctl start ollama".to_string()];
            let plan = Plan::new(t!("get_model.start_the_program"), start);
            let started = self.run_plan(session, &plan, progress);
            if !started.ok {
                return started;
            }
        }
        self.start_download(needs)
    }

    /// Part of setting TalkOS up, right after the name: what it thinks with.
    /// `None` when nothing is missing, or when it can't be got in this way.
    pub(super) fn set_up_the_model(
        &mut self,
        session: &mut Session,
        hello: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.download.is_going() {
            return None;
        }
        progress(Progress::Doing(
            t!("get_model.looking_what_it_takes").into(),
        ));
        let says = match self.what_is_missing() {
            Ok(None) | Err(Cant::Else(_)) => return None,
            Ok(Some(needs)) => {
                let size = match needs.size() {
                    0 => t!("get_model.a_few_gigabytes").to_string(),
                    size => human_size(size),
                };
                let text = t!(
                    "get_model.talkos_runs_on",
                    hello = hello,
                    model = self.settings.local.model,
                    size = size
                );
                let list = needs.list();
                session.pending = Some(Pending::FirstModel(needs));
                let mut reply = Reply::ask(text, "yes").details(list);
                reply.choices = vec![
                    Choice::new(t!("get_model.download"), "yes"),
                    Choice::new(t!("get_model.later"), "later"),
                ];
                return Some(reply);
            }
            Err(Cant::Reach(_)) => {
                self.the_model_waits();
                t!("get_model.no_connection_yet").to_string()
            }
            Err(why) => Self::why_not(why).text,
        };
        Some(Reply::say([hello, &says].join(" ")))
    }

    /// What someone says to the download that belongs to setting up.
    pub(super) fn first_model(
        &mut self,
        session: &mut Session,
        needs: Needs,
        text: &str,
    ) -> Option<Reply> {
        let low = text.to_lowercase();
        let words: Vec<&str> = low
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
        let short = words.len() <= 7;
        let not_now = has(&["later", "tomorrow"]) || yes_or_no::has_a_no(text);
        if short && not_now {
            self.the_model_waits();
            return Some(self.then_the_terminal(session, Reply::say(t!("get_model.until_then"))));
        }
        // "Get it", "download the model": nothing else is in it.
        let yes = matches!(
            yes_or_no::heard(text, "download get the model go"),
            Heard::Yes | Heard::Always
        ) || has(&["download", "get"])
            && words
                .iter()
                .all(|w| ["download", "get", "it", "that", "the", "model", "now"].contains(w));
        if short && yes {
            let reply = self.start_download(needs);
            return Some(match reply.ok {
                true => self.then_the_terminal(session, Reply::say(t!("get_model.its_coming_in"))),
                false => reply,
            });
        }
        if has(&["why", "what", "how", "cloud"]) && words.len() <= 12 {
            session.pending = Some(Pending::FirstModel(needs));
            let mut reply = Reply::ask(t!("get_model.why_a_model"), "yes");
            reply.choices = vec![
                Choice::new(t!("get_model.download"), "yes"),
                Choice::new(t!("get_model.later"), "later"),
            ];
            return Some(reply);
        }
        None
    }

    /// Setting up goes on with the terminal, when that is still open.
    fn then_the_terminal(&self, session: &mut Session, reply: Reply) -> Reply {
        match self.may_ask_for_the_terminal() {
            true => self.ask_for_the_terminal(session, reply),
            false => reply.choice(t!("engine.what_can_you_do_2"), "what can you do?"),
        }
    }

    fn the_model_waits(&mut self) {
        self.offers_once(WAITS);
    }

    /// Someone put the model off when they set TalkOS up. Said once more, when
    /// there is a connection that costs nothing extra, and never again.
    pub(super) fn model_could_come_now(&self) -> Option<&'static str> {
        if !self.was_offered(WAITS) || self.was_offered(SAID_AGAIN) || self.download.is_going() {
            return None;
        }
        let line = self.look_up(
            "nmcli networking connectivity; \
             nmcli -t -g GENERAL.METERED device show | grep -c '^yes'",
        );
        let mut line = line.stdout.lines().map(str::trim).map(str::to_string);
        if line.next().as_deref() != Some("full") || line.next().as_deref() != Some("0") {
            return None;
        }
        let getter = Getter::new(self.parts.models_from.clone(), self.parts.runner.clone());
        let there = getter.ok()?.models().unwrap_or_default();
        if !self.offers_once(SAID_AGAIN) || is_there(&there, &self.settings.local.model) {
            return None;
        }
        Some(t!("get_model.it_could_come_now"))
    }

    pub(super) fn start_download(&mut self, needs: Needs) -> Reply {
        if self.download.is_going() {
            return self.how_is_the_download();
        }
        let runner = self.parts.runner.clone();
        let getter = match Getter::new(self.parts.models_from.clone(), runner.clone()) {
            Ok(getter) => getter,
            Err(e) => return Reply::sorry(e),
        };
        self.log("INFO", &format!("getting a model: {needs:?}"));
        self.download.begin();
        let download = Arc::clone(&self.download);
        std::thread::spawn(move || {
            // Stopping another job must not stop this one.
            runner::on_my_own();
            let end = getter.everything(&needs, &download).map(|()| {
                let model = needs
                    .models
                    .first()
                    .map_or(t!("get_model.my_model"), |m| &m.0);
                t!("get_model.is_here_ask_me_anything", model = model)
            });
            let (Ok(text) | Err(text)) = &end;
            if text != STOPPED {
                runner.run(
                    &notification(text, false),
                    Path::new("/"),
                    Duration::from_secs(10),
                );
            }
            download.state().end = Some(end);
        });
        Reply::say(t!("get_model.on_it_you_can_close_this"))
            .choice(t!("get_model.stop"), "stop the download")
    }

    /// How far it is, while one is coming in.
    pub(super) fn download_in_words(&self) -> Option<String> {
        let going = self.download.going().filter(|going| !going.over)?;
        Some(format!("{}.", going.text))
    }

    pub(super) fn how_is_the_download(&self) -> Reply {
        match self.download.going() {
            None => Reply::say(t!("get_model.nothing_is_coming_in_right_now")),
            Some(going) if going.over => Reply::say(going.text),
            Some(going) => Reply::say(format!("{}.", going.text))
                .choice(t!("get_model.stop"), "stop the download"),
        }
    }

    pub(super) fn stop_the_download(&self) -> Reply {
        if !self.download.is_going() {
            return Reply::say(t!("get_model.nothing_is_coming_in_right_now"));
        }
        self.download.stop();
        Reply::say(STOPPED).choice(t!("get_model.go_on"), "get a model")
    }

    /// The one that suits this computer, unless someone chose another or it is
    /// here already.
    fn pick_for_this_computer(&mut self, there: &[String]) -> Result<(), Cant> {
        let model = &self.settings.local.model;
        if ![USUAL, SMALL].contains(&model.as_str()) || is_there(there, model) {
            return Ok(());
        }
        let memory = self.look_up("cat /proc/meminfo").stdout;
        let total: u64 = memory
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))
            .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
            .map_or(0, |kb| kb * 1024);
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        match suits(total, cores) {
            Some(model) => self.think_with(model),
            None => Err(Cant::TooSmall(total)),
        }
    }

    fn think_with(&mut self, model: &str) -> Result<(), Cant> {
        if self.settings.local.model == model {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.local.model = model.to_string();
        settings
            .save()
            .map_err(|e| Cant::Else(t!("get_model.i_couldnt_save_that", e = e)))?;
        self.settings = settings;
        self.brain.models.model = model.to_string();
        Ok(())
    }

    /// The way back: only what TalkOS put there.
    pub(super) fn remove_model(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        if self.download.is_going() {
            self.download.stop();
        }
        let folder = self.parts.models_from.folder.clone();
        let plan = if folder.exists() {
            Plan::new(
                t!("get_model.take_ollama_and_its_models_off"),
                vec![
                    format!("systemctl --user disable --now {SERVICE}"),
                    format!("rm -r {}", quoted(&folder)),
                ],
            )
        } else {
            let local = &self.settings.local;
            Plan::new(
                t!("get_model.take_my_models_off_this_computer"),
                [&local.model, &local.embedding_model]
                    .into_iter()
                    .filter(|model| !model.is_empty())
                    .map(|model| format!("ollama rm {}", quote(model)))
                    .collect(),
            )
        };
        self.propose(session, plan, progress)
    }
}

fn free_space(home: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(home.as_os_str().as_bytes()).ok()?;
    // SAFETY: a plain system call that fills in the struct it is given.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut stat) == 0)
            .then(|| stat.f_bavail as u64 * stat.f_frsize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::{BashRunner, Outcome};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicU32;

    #[test]
    fn each_computer_gets_the_model_that_suits_it() {
        const GB: u64 = 1_000_000_000;
        assert_eq!(suits(33 * GB, 24), Some(USUAL));
        assert_eq!(suits(16 * GB, 4), Some(USUAL));
        assert_eq!(suits(16 * GB, 2), Some(SMALL));
        assert_eq!(suits(8 * GB, 8), Some(SMALL));
        assert_eq!(suits(4 * GB, 4), Some(SMALL));
        assert_eq!(suits(2 * GB, 4), None);
        // It doesn't say.
        assert_eq!(suits(0, 1), Some(USUAL));
    }

    /// Ollama's site, its registry and Ollama itself, in one small server. It
    /// drops the connection in the middle of a download a few times.
    struct Fake {
        address: String,
        archive: Vec<u8>,
        sum: String,
        breaks: AtomicU32,
        running: AtomicBool,
        ranges: Mutex<Vec<String>>,
        models: Mutex<Vec<String>>,
    }

    impl Fake {
        fn start(archive: Vec<u8>, sum: String, breaks: u32) -> Arc<Self> {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let fake = Arc::new(Self {
                address: format!("http://{}", listener.local_addr().unwrap()),
                archive,
                sum,
                breaks: breaks.into(),
                running: AtomicBool::new(false),
                ranges: Mutex::default(),
                models: Mutex::default(),
            });
            let server = Arc::clone(&fake);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let _ = server.answer(stream.unwrap());
                }
            });
            fake
        }

        fn answer(&self, mut stream: std::net::TcpStream) -> std::io::Result<()> {
            let mut reader = BufReader::new(stream.try_clone()?);
            let mut first = String::new();
            reader.read_line(&mut first)?;
            let (mut from, mut length) = (None, 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line)?;
                let line = line.trim().to_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(range) = line.strip_prefix("range: bytes=") {
                    self.ranges.lock().unwrap().push(range.to_string());
                    from = range.split('-').next().and_then(|n| n.parse().ok());
                }
                if let Some(n) = line.strip_prefix("content-length: ") {
                    length = n.parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let path = first.split(' ').nth(1).unwrap_or_default().to_string();
            let mut send = |status: &str, headers: &str, body: &[u8], says: usize| {
                stream.write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {says}\r\n\
                         {headers}\r\n"
                    )
                    .as_bytes(),
                )?;
                stream.write_all(body)
            };
            let file = format!("ollama-linux-{}.tar.zst", machine().unwrap());
            if path == format!("/download/{file}") {
                let to = format!("Location: /releases/download/v1.2.3/{file}\r\n");
                return send("302 Found", &to, b"", 0);
            }
            if path.ends_with("sha256sum.txt") {
                if self.sum.is_empty() {
                    return send("404 Not Found", "", b"", 0);
                }
                let text = format!("{}  ./{file}\n", self.sum);
                return send("200 OK", "", text.as_bytes(), text.len());
            }
            if path.ends_with(&file) {
                let from: usize = from.unwrap_or(0);
                let all = self.archive.len();
                let headers = format!("Content-Range: bytes {from}-{}/{all}\r\n", all - 1);
                let rest = &self.archive[from..];
                if self.ranges.lock().unwrap().last().unwrap() == "0-0" {
                    return send("206 Partial Content", &headers, &rest[..1], 1);
                }
                // Says it will send all of it, and hangs up halfway.
                let left = self.breaks.load(Ordering::Relaxed);
                self.breaks.store(left.saturating_sub(1), Ordering::Relaxed);
                let part = if left > 0 {
                    &rest[..rest.len() / 2]
                } else {
                    rest
                };
                return send("206 Partial Content", &headers, part, rest.len());
            }
            if path.contains("/manifests/") {
                if path.contains("nothing") {
                    return send("404 Not Found", "", b"", 0);
                }
                let text = r#"{"layers":[{"size":3000},{"size":400}]}"#;
                return send("200 OK", "", text.as_bytes(), text.len());
            }
            if !self.running.load(Ordering::Relaxed) {
                return Ok(());
            }
            let text = if path == "/api/tags" {
                let models: Vec<_> = self.models.lock().unwrap().clone();
                let models: Vec<_> = models
                    .iter()
                    .map(|name| serde_json::json!({ "name": name }))
                    .collect();
                serde_json::json!({ "models": models }).to_string()
            } else {
                let ask: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let left = self.breaks.load(Ordering::Relaxed);
                self.breaks.store(left.saturating_sub(1), Ordering::Relaxed);
                let mut text = "{\"status\":\"pulling manifest\"}\n\
                     {\"status\":\"pulling a\",\"digest\":\"a\",\"total\":3000,\"completed\":1500}\n"
                    .to_string();
                if left == 0 {
                    self.models
                        .lock()
                        .unwrap()
                        .push(ask["model"].as_str().unwrap().to_string());
                    text.push_str("{\"status\":\"success\"}\n");
                }
                text
            };
            send("200 OK", "", text.as_bytes(), text.len())
        }
    }

    /// Checks and unpacks for real. The service is the fake's.
    struct Hands(Arc<Fake>);

    impl Runner for Hands {
        fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
            if command.starts_with("systemctl --user") {
                self.0.running.store(true, Ordering::Relaxed);
                return Outcome {
                    exit_code: Some(0),
                    ..Outcome::default()
                };
            }
            // Not every computer that runs the tests has zstd.
            BashRunner.run(&command.replace(" --zstd", ""), cwd, timeout)
        }
    }

    struct Bench {
        fake: Arc<Fake>,
        getter: Getter,
        download: Download,
        dir: tempfile::TempDir,
    }

    fn bench(breaks: u32, right: bool) -> Bench {
        bench_with(breaks, |sum| match right {
            true => sum.to_string(),
            false => "0".repeat(64),
        })
    }

    fn bench_with(breaks: u32, sum: impl Fn(&str) -> String) -> Bench {
        let dir = tempfile::tempdir().unwrap();
        let bash = |command: &str| BashRunner.run(command, dir.path(), Duration::from_secs(20));
        let made = bash(
            "mkdir -p bin lib && printf 'the program' > bin/ollama \
             && head -c 900000 /dev/urandom > lib/big && tar -cf a.tar bin lib && sha256sum a.tar",
        );
        assert!(made.success(), "{made:?}");
        let sum = sum(&made.stdout[..64]);
        let archive = std::fs::read(dir.path().join("a.tar")).unwrap();
        let fake = Fake::start(archive, sum, breaks);
        let places = Places {
            site: fake.address.clone(),
            registry: fake.address.clone(),
            endpoint: fake.address.clone(),
            folder: dir.path().join("ollama"),
            system_service: dir.path().join("none"),
            pause: Duration::from_millis(20),
        };
        let getter = Getter::new(places, Arc::new(Hands(Arc::clone(&fake)))).unwrap();
        Bench {
            fake,
            getter,
            download: Download::default(),
            dir,
        }
    }

    impl Bench {
        fn needs(&self) -> Needs {
            Needs {
                program: Some(self.getter.look_up_program().unwrap()),
                start: Some(Start::Ours),
                models: vec![("small:4b".into(), Some(3000)), ("words".into(), None)],
            }
        }
    }

    #[test]
    fn gets_everything_although_the_connection_drops() {
        let b = bench(3, true);
        assert_eq!(b.getter.model_size("small:4b"), Ok(Some(3400)));
        assert!(b.getter.model_size("nothing").is_err());
        let needs = b.needs();
        let offer = needs.program.clone().unwrap();
        assert_eq!(offer.size, b.fake.archive.len() as u64);
        // Pinned to the version it saw, with that version's fingerprint.
        assert!(offer.url.contains("/v1.2.3/") && offer.sha256.is_some());

        b.getter.everything(&needs, &b.download).unwrap();
        let program = b.getter.places.program();
        assert_eq!(std::fs::read_to_string(program).unwrap(), "the program");
        assert_eq!(*b.fake.models.lock().unwrap(), ["small:4b", "words"]);
        // It went on where it stopped.
        let half = format!("{}-", offer.size / 2);
        assert!(b.fake.ranges.lock().unwrap().contains(&half));
        // The packed file doesn't stay.
        let left = std::fs::read_dir(&b.getter.places.folder).unwrap().count();
        assert_eq!(left, 1);
    }

    /// No fingerprint, so nothing can say it's the real one.
    #[test]
    fn nothing_is_unpacked_without_a_fingerprint() {
        let b = bench_with(0, |_| String::new());
        let needs = b.needs();
        assert!(needs.program.as_ref().unwrap().sha256.is_none());
        let why = b.getter.everything(&needs, &b.download).unwrap_err();
        assert!(
            why.contains("fingerprint") && why.contains("again"),
            "{why}"
        );
        assert!(!b.getter.places.program().exists());
        // It wasn't even fetched, only asked how big it is.
        let ranges = b.fake.ranges.lock().unwrap().clone();
        assert!(ranges.iter().all(|range| range == "0-0"), "{ranges:?}");
        assert!(b.fake.models.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stuck_one_is_told_from_one_that_is_gone() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        // The line is up and nobody says anything.
        assert!(is_stuck(&endpoint));
        drop(listener);
        assert!(!is_stuck(&endpoint));
    }

    #[test]
    fn a_wrong_file_is_thrown_away() {
        let b = bench(0, false);
        let why = b.getter.everything(&b.needs(), &b.download).unwrap_err();
        assert!(why.contains("isn't what Ollama published"), "{why}");
        assert!(!b.getter.places.program().exists());
        let left = std::fs::read_dir(&b.getter.places.folder).unwrap().count();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_stop_keeps_what_came_in_and_the_next_time_goes_on() {
        let b = bench(1, true);
        let needs = b.needs();
        let offer = needs.program.clone().unwrap();
        std::fs::create_dir_all(&b.getter.places.folder).unwrap();
        let packed = b.dir.path().join("part");
        let broken = b.getter.fetch_from(0, &offer, &packed, &b.download);
        assert!(matches!(broken, Err(Broken::ForNow)));
        let have = std::fs::metadata(&packed).unwrap().len();
        assert!(have > 0 && have < offer.size);
        b.download.stop();
        let why = b.getter.fetch(&offer, &packed, &b.download).unwrap_err();
        assert_eq!(why, STOPPED);
        assert!(std::fs::metadata(&packed).unwrap().len() >= have);
        b.download.begin();
        b.getter.fetch(&offer, &packed, &b.download).unwrap();
        assert_eq!(std::fs::read(&packed).unwrap(), b.fake.archive);
    }

    #[test]
    fn says_so_when_there_is_no_connection() {
        let mut b = bench(0, true);
        b.getter.places.site = "http://127.0.0.1:9".into();
        b.getter.places.registry = "http://127.0.0.1:9".into();
        let why = b.getter.look_up_program().unwrap_err();
        assert!(why.contains("can't reach ollama.com"), "{why}");
        assert!(b.getter.model_size("small:4b").is_err());
    }

    #[test]
    fn says_how_far_it_is() {
        let download = Download::default();
        assert_eq!(download.going(), None);
        download.begin();
        download.now("Getting it", 2_000_000);
        download.state().done = 500_000;
        let going = download.going().unwrap();
        assert_eq!(going.share, Some(0.25));
        assert!(going.text.contains("25%"), "{}", going.text);
        download.state().end = Some(Ok("Done.".into()));
        assert!(download.going().unwrap().over);
    }
}
