//! "What are recommended firewall settings?", "how do I print on both sides?"
//!
//! The help and the manuals on this computer are read before the web is
//! asked: they fit the versions that are installed, and nothing of the
//! question leaves the computer. The answer says which page it is from.

use super::engine::Assistant;
use std::path::PathBuf;

use crate::core::manual::{self, Found, Kind, Shelf};
use crate::core::semantic_search::meaning::Embedder;
use crate::t;

/// Pages the model gets to read for one question.
const PAGES: usize = 3;
/// Pages that get their meaning read in one quiet moment.
const AT_A_TIME: usize = 32;

/// Where the pages are, and where the index of them is.
#[derive(Debug, Clone)]
pub struct Manuals {
    share: PathBuf,
    packages: PathBuf,
    index: PathBuf,
}

impl Manuals {
    pub fn usual() -> Self {
        Self::at(
            "/usr/share".into(),
            "/var/lib/dpkg/status".into(),
            crate::core::stores::at("manuals.db"),
        )
    }

    pub fn at(share: PathBuf, packages: PathBuf, index: PathBuf) -> Self {
        Self {
            share,
            packages,
            index,
        }
    }

    fn folders(&self) -> Vec<PathBuf> {
        manual::folders(&self.share, &self.packages)
    }

    /// The index, in line with what is installed now.
    fn open(&self, goes_on: &dyn Fn() -> bool) -> Result<Shelf, String> {
        let folders = self.folders();
        let mut shelf = Shelf::open(&self.index)?;
        if shelf.is_behind(&folders) {
            shelf.update(&folders, goes_on)?;
        }
        Ok(shelf)
    }

    /// One quiet moment of reading. Returns whether there is more to do.
    pub fn read_on(&self, model: Option<&dyn Embedder>) -> Result<bool, String> {
        use crate::core::exec::runner::gives_way;
        let mut shelf = self.open(&|| !gives_way())?;
        if shelf.is_behind(&self.folders()) {
            return Ok(true);
        }
        match model {
            Some(model) if !gives_way() => Ok(shelf.learn(model, AT_A_TIME)? > 0),
            _ => Ok(false),
        }
    }
}

/// How a page is opened: the help in its own app, a manual in the terminal.
fn opens(found: &Found) -> Option<String> {
    let name = found.path.file_name()?.to_str()?;
    match found.kind {
        Kind::Help => {
            let book = found.path.parent()?.file_name()?.to_str()?;
            Some(format!(
                "gio open help:{book}/{}",
                name.strip_suffix(".page")?
            ))
        }
        Kind::Man => {
            let (name, section) = name.trim_end_matches(".gz").rsplit_once('.')?;
            Some(format!("man {section} {name}"))
        }
        Kind::Package | Kind::Notes | Kind::Setting => None,
    }
}

fn source(found: &Found) -> String {
    match found.kind {
        Kind::Help => t!("in_manuals.from_the_help", title = found.page),
        Kind::Man => t!("in_manuals.from_the_manual", title = found.page),
        Kind::Package => t!("in_manuals.from_the_package", title = found.page),
        Kind::Notes => t!("in_manuals.from_the_notes", title = found.page),
        Kind::Setting => t!("in_manuals.from_a_setting", title = found.part),
    }
}

impl Assistant {
    /// What Ubuntu's own help and the manuals say about something, page by
    /// page, for whoever answers.
    pub(super) fn pages_about(&mut self, question: &str) -> Option<String> {
        let shelf = self.parts.manuals.open(&|| true).ok()?;
        let found = shelf.ask(question, self.parts.embedder.as_deref(), PAGES);
        let fits = found.iter().filter(|page| page.fits);
        let each = fits.map(|page| {
            let mut one = format!("{}:\n{}", source(page), page.text);
            if let Some(opens) = opens(page) {
                one.push_str(&t!("tools.opens_with", order = opens));
            }
            one
        });
        let all = each.collect::<Vec<_>>().join("\n\n");
        (!all.is_empty()).then_some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_opens_where_it_belongs() {
        let found = |path: &str, kind: Kind| Found {
            path: path.into(),
            kind,
            page: String::new(),
            part: String::new(),
            text: String::new(),
            far: 0.0,
            fits: true,
            alike: 1.0,
        };
        for (path, kind, says) in [
            (
                "/usr/share/help/C/gnome-help/power.page",
                Kind::Help,
                "gio open help:gnome-help/power",
            ),
            ("/usr/share/man/man8/ufw.8.gz", Kind::Man, "man 8 ufw"),
            ("/usr/share/man/man5/a.conf.5.gz", Kind::Man, "man 5 a.conf"),
        ] {
            assert_eq!(opens(&found(path, kind)).as_deref(), Some(says));
        }
    }
}
