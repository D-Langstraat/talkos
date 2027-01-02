// ============================================================================
// File: talkos-core/src/core/assistant/read_in.rs
// ----------------------------------------------------------------------------
// The folders Paco may read inside. Nothing gets on this list without a yes to
// a question that says what it means, whoever asks for it, the menu too. Each
// one has its day and how it got there. Taking one off needs no second
// question, works for a folder that is gone, and looks afterwards whether
// anything of it is left.
// ============================================================================

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::folder_levels::said_for;
use super::reply::{Choice, Progress, Reply};
use super::said_at;
use crate::core::paths;
use crate::core::settings::{AiMode, Allowed, May};
use crate::core::web_page::is_this_computer;
use crate::t;
use std::path::{Path, PathBuf};

/// Said when someone wants to point at one. The window opens the desktop's own
/// box for it.
pub const CHOOSE: &str = "choose a folder for you to read";

/// Folders nearly everyone has something in.
const USUAL: &[&str] = &["Documents", "Downloads", "Desktop", "Pictures"];

const KEY: &str = "asked about folders from before";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Wish {
    /// Which ones are there?
    Which,
    /// One more, or none that was named.
    Add(Option<String>),
    /// They want to point at one, where there is no box for that.
    Choose,
    Remove(String),
    /// Since when, and how did it get there?
    Since(Option<String>),
    /// The ones from before stay.
    Keep,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    if low == CHOOSE {
        return Some(Wish::Choose);
    }
    // A button names it by its whole path, which may have any word in it.
    let path = |start: &str| {
        let rest = text.trim().get(..start.len())?.eq_ignore_ascii_case(start);
        let rest = rest.then(|| text.trim()[start.len()..].trim())?;
        rest.starts_with(['~', '/']).then(|| rest.to_string())
    };
    if let Some(folder) = path("stop reading ") {
        return Some(Wish::Remove(folder));
    }
    if let Some(folder) = path("read my folder ") {
        return Some(Wish::Add(Some(folder)));
    }
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !"'/~._-".contains(c))
        .map(|w| w.trim_matches(['.', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    let at = |any: &[&str]| words.iter().position(|w| any.contains(w));
    let has = |any: &[&str]| at(any).is_some();
    if words.len() > 18 {
        return None;
    }
    let you = has(&["you", "you're", "your", "paco", "talkos", "he"]);
    let usual = |w: &&&str| USUAL.iter().any(|u| u.eq_ignore_ascii_case(w));
    let one = words.iter().find(usual).map(|w| (*w).to_string());
    let folder = has(&["folder", "folders", "directory", "directories"]);
    // What he may do with them. "See" alone is said of windows and files too.
    let reads = has(&["read", "reading", "reads", "index", "indexing"]);
    let allowed = has(&[
        "allow",
        "allowed",
        "access",
        "permission",
        "permitted",
        "let",
        "allowing",
    ]);
    let sees = reads || allowed || (folder && you && has(&["see", "look", "looking"]));
    if !sees || !(folder || one.is_some() || (you && has(&["files"]))) {
        return None;
    }
    if has(&["keep"]) && reads && folder {
        return Some(Wish::Keep);
    }
    if you && (has(&["when", "since"]) && (allowed || reads) || has(&["who", "why"]) && allowed) {
        return Some(Wish::Since(one));
    }
    let list = has(&["list", "folders", "ones"]);
    let adds = has(&["add", "include", "another"]);
    // "The one I add folders to", with no folder named.
    if adds && you && !has(&["how", "don't", "never"]) {
        return Some(Wish::Add(one));
    }
    let off = has(&["remove", "take", "drop", "delete", "revoke", "off"]);
    if off && you && (list || allowed || reads) && !has(&["how", "everything"]) {
        return one.map(Wish::Remove);
    }
    let asks =
        has(&["which", "what", "show", "list", "see"]) && !has(&["can't", "how", "make", "in"]);
    (folder && you && asks && (reads || allowed || list) && one.is_none() && !adds && !off)
        .then_some(Wish::Which)
}

/// The folder's own name, as people say it.
fn name_of(folder: &str) -> &str {
    folder
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(folder)
}

/// "December 22", and the year when it was another one.
fn day_in_words(day: &str) -> String {
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(day) => date_in_words(day),
        Err(_) => day.to_string(),
    }
}

pub(super) fn date_in_words(day: chrono::NaiveDate) -> String {
    let this_year = chrono::Local::now().format("%Y").to_string();
    match day.format("%Y").to_string() == this_year {
        true => day.format("%B %-d").to_string(),
        false => day.format("%B %-d, %Y").to_string(),
    }
}

/// One press is the yes, and how much of one.
fn with_levels(mut reply: Reply, change: String) -> Reply {
    reply.choices = vec![
        Choice::new(t!("folder_levels.read"), "yes"),
        Choice::new(t!("folder_levels.change"), change),
        Choice::new(t!("folder_levels.cancel"), "no"),
    ];
    reply
}

impl Assistant {
    pub(super) fn folders_to_read(&mut self, session: &mut Session, wish: Wish) -> Reply {
        match wish {
            Wish::Which => self.which_folders(),
            Wish::Add(Some(said)) => self.read_folder(session, &said, None),
            Wish::Add(None) => self.which_to_add(),
            Wish::Choose => Reply::say(t!("read_in.say_its_name")),
            Wish::Remove(said) => self.forget_folder(session, &said),
            Wish::Since(said) => self.since_when(said.as_deref()),
            Wish::Keep => self.keep_reading(),
        }
    }

    /// The folders, the newest first, each with how and since when.
    pub(super) fn read_folders(&self) -> Vec<(String, String)> {
        let files = &self.settings.files;
        let mut all: Vec<(&String, Option<&Allowed>)> = files
            .indexed_folders
            .iter()
            .rev()
            .map(|folder| (folder, files.allowed.get(folder)))
            .collect();
        all.sort_by_key(|(_, how)| std::cmp::Reverse(how.map(|how| how.at.clone())));
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        all.into_iter()
            .map(|(folder, how)| {
                let mut says = match how {
                    None => t!("read_in.from_before").to_string(),
                    Some(how) if how.at.starts_with(&today) => t!("read_in.new_today").to_string(),
                    Some(how) if how.kept => t!("read_in.kept", day = day_in_words(day_of(how))),
                    Some(how) => t!("read_in.since", day = day_in_words(day_of(how))),
                };
                if !paths::expand_home(folder).is_dir() {
                    says = t!("read_in.isnt_there", says = says);
                }
                (folder.clone(), says)
            })
            .collect()
    }

    pub(super) fn which_folders(&self) -> Reply {
        let folders = self.read_folders();
        if folders.is_empty() {
            let mut reply = Reply::say(t!("read_in.none"));
            reply.choices = self.which_to_add().choices;
            return reply;
        }
        let lines: Vec<String> = folders
            .iter()
            .map(|(folder, says)| [folder.as_str(), ": ", says].concat())
            .collect();
        let mut reply = Reply::say(match folders.len() {
            1 => t!("read_in.one").to_string(),
            count => t!("read_in.these", count = count),
        })
        .details(lines.join("\n"));
        for (folder, _) in &folders {
            let label = t!("read_in.remove", name = name_of(folder));
            reply = reply.choice(label, format!("stop reading {folder}"));
        }
        reply.choice(t!("read_in.add"), "add a folder that you may read")
    }

    pub(super) fn which_to_add(&self) -> Reply {
        let mut reply = Reply::ask_back(t!("read_in.which_one"));
        for name in USUAL {
            let shown = format!("~/{name}");
            let there = self.parts.home.join(name).is_dir();
            if there && !self.settings.files.indexed_folders.contains(&shown) {
                reply = reply.choice(*name, format!("read my {} folder", name.to_lowercase()));
            }
        }
        // One press too many is taken back with the next one.
        if let Some(folder) = &self.just_removed {
            let there = paths::expand_home(folder).is_dir();
            let say = format!("read my folder {}", paths::expand_home(folder).display());
            let known = USUAL.iter().any(|name| *folder == format!("~/{name}"));
            if there && !known && !self.settings.files.indexed_folders.contains(folder) {
                reply = reply.choice(name_of(folder), say);
            }
        }
        reply.choice(t!("read_in.another_one"), CHOOSE)
    }

    /// Ask first, and say what it means. `then` is what they were after.
    pub(super) fn read_folder(
        &mut self,
        session: &mut Session,
        said: &str,
        then: Option<String>,
    ) -> Reply {
        let Some(path) = self.folder(said) else {
            return Reply::missed(t!("engine.i_cant_find_a_folder_called_2", said = said));
        };
        if self.is_the_whole_home(&path) {
            return Reply::sorry(t!("engine.thats_your_whole_home_folder_pick"));
        }
        if self.is_the_private_one(&path) {
            return Reply::sorry(t!("folder_levels.its_private"));
        }
        let shown = paths::friendly(&path);
        if self.settings.files.indexed_folders.contains(&shown) {
            let mut reply = self.since_when(Some(&shown));
            if then.is_none() {
                reply.text = format!("{} {}", t!("read_in.already"), reply.text);
            }
            return reply;
        }
        // Pointed at in the window for folders, which is a yes already.
        if self.by_menu && said.starts_with('/') {
            return self.read_in_at_once(&path);
        }
        let more = said_for(May::Change, &path.to_string_lossy());
        session.pending = Some(Pending::ReadIn(path, then));
        // One quick yes, right where it was pressed.
        if self.by_menu {
            return with_levels(
                Reply::ask_back(t!("read_in.quick", name = name_of(&shown))),
                more,
            );
        }
        let cloud = match (self.status().mode, self.settings.voice.cloud) {
            // The address of the model can be another computer, and then this
            // would be no true word.
            (AiMode::Local, _) if !is_this_computer(&self.settings.local.endpoint) => {
                t!("read_in.goes_to_your_model")
            }
            (AiMode::Local, _) => t!("read_in.stays_here"),
            (AiMode::Cloud, _) if !self.settings.cloud.ask_first => t!("read_in.may_go_out"),
            _ if self.settings.cloud.share_personal_context => t!("read_in.may_go_out"),
            _ => t!("read_in.asks_before_the_cloud"),
        };
        with_levels(
            Reply::ask_back(t!("read_in.may_i", folder = shown, where_it_goes = cloud)),
            more,
        )
    }

    /// It is on the list from now on, and gets read as soon as nobody waits.
    fn read_in_at_once(&mut self, path: &Path) -> Reply {
        if let Err(reply) = self.put_on_the_list(path, May::Read) {
            return *reply;
        }
        self.hold_to_the_levels();
        self.has_to_read = true;
        let shown = paths::friendly(path);
        Reply::say(t!("read_in.added", name = name_of(&shown)))
    }

    pub(super) fn put_on_the_list(&mut self, path: &Path, may: May) -> Result<(), Box<Reply>> {
        let shown = paths::friendly(path);
        let files = &mut self.settings.files;
        if !files.indexed_folders.contains(&shown) {
            files.indexed_folders.push(shown.clone());
        }
        let how = Allowed {
            at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            by_menu: self.by_menu,
            kept: false,
        };
        files.allowed.insert(shown.clone(), how);
        files.may.insert(shown.clone(), may);
        if let Err(e) = self.settings.save() {
            self.settings.files.indexed_folders.retain(|f| *f != shown);
            self.settings.files.allowed.remove(&shown);
            self.settings.files.may.remove(&shown);
            let sorry = Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
            return Err(Box::new(sorry));
        }
        Ok(())
    }

    /// They said yes to exactly this folder.
    pub(super) fn read_in_after_yes(
        &mut self,
        session: &mut Session,
        path: &Path,
        then: Option<String>,
        progress: OnProgress,
    ) -> Reply {
        if self.by_menu && then.is_none() {
            return self.read_in_at_once(path);
        }
        if let Err(reply) = self.put_on_the_list(path, May::Read) {
            return *reply;
        }
        self.hold_to_the_levels();
        let shown = paths::friendly(path);
        progress(Progress::Doing(t!("engine.reading", shown = shown)));
        if let Err(e) = self.update_files() {
            return Reply::sorry(t!("engine.i_couldnt_read_it", e = e));
        }
        if let Some(asked) = then {
            return self.answer(session, &asked, progress);
        }
        let count = self
            .parts
            .files
            .as_ref()
            .map_or(0, |index| index.count_in(path));
        Reply::say(match count {
            0 => t!("read_in.nothing_to_read", folder = shown),
            1 => t!("engine.i_can_look_inside_one_file", shown = shown),
            count => t!(
                "engine.i_can_look_inside_now_thats",
                shown = shown,
                count = count
            ),
        })
        .choice(
            t!("read_in.remove", name = name_of(&shown)),
            format!("stop reading {shown}"),
        )
    }

    /// Which of the folders on the list was meant, there or not.
    fn on_the_list(&self, said: &str) -> Option<String> {
        let all = &self.settings.files.indexed_folders;
        let low = said.trim().trim_end_matches('/').to_lowercase();
        let short = paths::friendly(&paths::expand_home(said.trim()));
        let resolved = self.folder(said).map(|path| paths::friendly(&path));
        let same = |f: &&String| f.to_lowercase() == low || **f == short;
        all.iter()
            .find(same)
            .or_else(|| all.iter().find(|f| Some(*f) == resolved.as_ref()))
            .or_else(|| all.iter().find(|f| name_of(f).to_lowercase() == low))
            .cloned()
    }

    pub(super) fn forget_folder(&mut self, session: &mut Session, said: &str) -> Reply {
        // What was found or answered from it goes with it.
        session.results.clear();
        let reply = self.forget_folder_at(said);
        self.hold_to_the_levels();
        reply
    }

    pub(super) fn forget_folder_at(&mut self, said: &str) -> Reply {
        let all = said == super::understand::EVERY_FOLDER;
        let gone: Vec<String> = match all {
            true => self.settings.files.indexed_folders.clone(),
            false => self.on_the_list(said).into_iter().collect(),
        };
        if gone.is_empty() {
            // The last time it may have been taken off and still be in there.
            let path = self.folder(said);
            let index = self.parts.files.as_ref().zip(path);
            let left = index.is_some_and(|(index, path)| index.count_in(&path) > 0);
            if left || self.has_to_read {
                if let Err(e) = self.drop_what_is_closed() {
                    return Reply::sorry(t!("engine.i_couldnt_drop_what_i_had", e = e));
                }
            }
            return self.wasnt_on_the_list(said, all);
        }
        // What the files are called, before that is gone too.
        let roots: Vec<PathBuf> = gone.iter().map(|f| paths::expand_home(f)).collect();
        let index = self.parts.files.as_ref();
        let names: Vec<String> = roots
            .iter()
            .flat_map(|root| index.map(|index| index.names_in(root)).unwrap_or_default())
            .collect();
        let files = &mut self.settings.files;
        files.indexed_folders.retain(|f| !gone.contains(f));
        self.just_removed = match gone.as_slice() {
            [one] if self.by_menu => Some(one.clone()),
            _ => None,
        };
        files.allowed.retain(|f, _| !gone.contains(f));
        // Not read any more is no leave to change it.
        let by_a_press = self.by_menu;
        files
            .may
            .retain(|f, may| !gone.contains(f) || *may != May::Change && !by_a_press);
        if let Err(e) = self.settings.save() {
            // Not read any more from now on, but it would be after a restart.
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        if let Err(e) = self.drop_what_is_closed() {
            return Reply::sorry(t!("engine.i_couldnt_drop_what_i_had", e = e));
        }
        let still: Vec<PathBuf> = self
            .settings
            .files
            .indexed_folders
            .iter()
            .map(|f| paths::expand_home(f))
            .collect();
        let left = roots
            .iter()
            .filter(|root| {
                !still
                    .iter()
                    .any(|s| s.starts_with(root) || root.starts_with(s))
            })
            .map(|root| {
                self.parts
                    .files
                    .as_ref()
                    .map_or(0, |index| index.count_in(root))
            })
            .sum::<usize>();
        if left > 0 {
            return Reply::sorry(t!(
                "engine.i_couldnt_drop_what_i_had",
                e = t!("read_in.something_is_left")
            ));
        }
        let name = match gone.as_slice() {
            [one] => name_of(one).to_string(),
            _ => t!("read_in.all_of_them").to_string(),
        };
        let mut says = t!("read_in.gone", name = name);
        // Honest about the parts that aren't.
        if let Some(outer) = still
            .iter()
            .find(|s| roots.iter().any(|root| root.starts_with(s)))
        {
            says = t!(
                "read_in.but_the_one_around_it",
                name = name,
                outer = paths::friendly(outer)
            );
        } else if let Some(inner) = still
            .iter()
            .find(|s| roots.iter().any(|root| s.starts_with(root)))
        {
            says = t!("read_in.but_one_inside_it", inner = paths::friendly(inner));
        }
        if self.was_talked_about(&names) {
            says = format!("{says} {}", t!("read_in.our_chats"));
        }
        Reply::say(says)
    }

    fn wasnt_on_the_list(&self, said: &str, all: bool) -> Reply {
        if all {
            return Reply::say(t!("engine.i_wasnt_reading_any_of_your"));
        }
        // A part of one that is.
        let path = self
            .folder(said)
            .unwrap_or_else(|| paths::expand_home(said));
        let around = self.settings.files.indexed_folders.iter();
        let around = around
            .clone()
            .find(|f| path.starts_with(paths::expand_home(f)));
        match around {
            Some(outer) => Reply::say(t!("read_in.its_part_of", outer = outer)).choice(
                t!("read_in.remove", name = name_of(outer)),
                format!("stop reading {outer}"),
            ),
            None => Reply::say(t!("engine.i_wasnt_reading_that_folder")),
        }
    }

    /// Whether a chat has the name of one of these files in it.
    fn was_talked_about(&self, names: &[String]) -> bool {
        names.iter().take(300).any(|name| {
            let said = self.parts.memory.said_with(name);
            said.is_ok_and(|lines| !lines.is_empty())
        })
    }

    fn since_when(&self, said: Option<&str>) -> Reply {
        let folder = match said {
            Some(said) => self.on_the_list(said),
            None => match self.settings.files.indexed_folders.as_slice() {
                [one] => Some(one.clone()),
                [] => None,
                _ => return self.which_folders(),
            },
        };
        let Some(folder) = folder else {
            return Reply::say(t!("read_in.never"));
        };
        let how = self.settings.files.allowed.get(&folder);
        let says = match how {
            None => t!("read_in.i_didnt_write_it_down", folder = folder),
            Some(how) => {
                let day = day_in_words(day_of(how));
                let time = said_at::time_in_words(how.at.split(' ').nth(1).unwrap_or_default());
                match (how.kept, how.by_menu) {
                    (true, _) => t!(
                        "read_in.you_kept_it",
                        folder = folder,
                        day = day,
                        time = time
                    ),
                    (_, true) => t!(
                        "read_in.you_said_yes_in_the_menu",
                        folder = folder,
                        day = day,
                        time = time
                    ),
                    (_, false) => t!(
                        "read_in.you_said_yes",
                        folder = folder,
                        day = day,
                        time = time
                    ),
                }
            }
        };
        Reply::say(says).choice(
            t!("read_in.remove", name = name_of(&folder)),
            format!("stop reading {folder}"),
        )
    }

    /// Folders from before this was written down are told about once.
    pub(super) fn folders_from_before(&self) -> Option<String> {
        let files = &self.settings.files;
        let old: Vec<&String> = files
            .indexed_folders
            .iter()
            .filter(|f| !files.allowed.contains_key(*f))
            .collect();
        if old.is_empty() || self.is_private() || self.parts.memory.exists(KEY).unwrap_or(true) {
            return None;
        }
        self.parts.memory.set(KEY, "yes").ok()?;
        self.says_what_he_reads.set(true);
        let names: Vec<String> = old.iter().map(|f| name_of(f).to_string()).collect();
        Some(t!(
            "read_in.from_before_hello",
            names = super::changed::some_of(&names, 4)
        ))
    }

    fn keep_reading(&mut self) -> Reply {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let files = &mut self.settings.files;
        for folder in &files.indexed_folders {
            files.allowed.entry(folder.clone()).or_insert(Allowed {
                at: now.clone(),
                by_menu: false,
                kept: true,
            });
        }
        match self.settings.save() {
            Ok(()) => Reply::say(t!("read_in.okay_kept")),
            Err(e) => Reply::sorry(t!("engine.i_couldnt_save_that", e = e)),
        }
    }
}

fn day_of(how: &Allowed) -> &str {
    how.at.split(' ').next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_more_and_no_more() {
        for (ask, wish) in [
            (
                "can we add a folder to the allowed list you can see?",
                Some(Wish::Add(None)),
            ),
            (
                "add another folder that you may read",
                Some(Wish::Add(None)),
            ),
            (
                "add my downloads to the folders you can read",
                Some(Wish::Add(Some("downloads".into()))),
            ),
            ("which folders do you read", Some(Wish::Which)),
            (
                "show me the folders you're allowed to see",
                Some(Wish::Which),
            ),
            ("what folders do you have access to?", Some(Wish::Which)),
            (
                "take documents off the list of folders you can read",
                Some(Wish::Remove("documents".into())),
            ),
            (
                "when did I let you read my documents?",
                Some(Wish::Since(Some("documents".into()))),
            ),
            (
                "since when are you reading my downloads",
                Some(Wish::Since(Some("downloads".into()))),
            ),
            ("who allowed you to read my files", Some(Wish::Since(None))),
            ("read the folder names out loud", None),
            ("add a folder called trips", None),
            ("which folders are the biggest", None),
            ("what's in my documents folder", None),
            ("remove the downloads folder", None),
            ("let me see my documents folder", None),
            ("show me my folders", None),
            ("can you see my window", None),
            ("take a look at my downloads folder", None),
        ] {
            assert_eq!(understand(ask), wish, "{ask}");
        }
    }
}
