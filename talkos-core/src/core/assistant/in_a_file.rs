//! "What's the average price in costs.csv?" The numbers go from the file to
//! the calculator. The model only hears what the columns are called, and says
//! which one is meant and what for.

use std::path::Path;

use super::engine::{Assistant, OnProgress, Session};
use super::front::Understood;
use super::lookups::{self, Lookup};
use super::reply::{Progress, Reply};
use super::shape;
use crate::core::calc::{asked, columns};
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::t;

const SHEET: &str = include_str!("columns.py");

/// The file with numbers in it that they name.
fn named(text: &str) -> Option<String> {
    let clean = |word: &str| {
        word.trim_matches(['"', '\'', '?', ',', '!', '(', ')', ':'])
            .trim_end_matches('.')
            .to_string()
    };
    text.split_whitespace().map(clean).find(|word| {
        let end = word.rsplit_once('.').map(|(_, end)| end.to_lowercase());
        end.is_some_and(|end| ["csv", "tsv", "xlsx", "ods", "txt"].contains(&end.as_str()))
    })
}

impl Assistant {
    pub(super) fn numbers_in_a_file(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let name = named(text).filter(|_| shape::is_about_numbers(text))?;
        let path = self.path_of(session, &name)?;
        if let Some(no) = self.shut_out(&path, true) {
            return Some(no);
        }
        progress(Progress::Doing(t!("in_a_file.reading").into()));
        let all = columns::read(&self.table_in(&path)?);
        let there: Vec<String> = all
            .iter()
            .filter_map(|column| match column {
                c if c.is_numbers() => Some(t!(
                    "in_a_file.numbers",
                    name = c.name,
                    count = c.values().len()
                )),
                c if c.is_groups() => Some(t!("in_a_file.groups", name = c.name)),
                _ => None,
            })
            .collect();
        if !all.iter().any(columns::Column::is_numbers) {
            return Some(Reply::say(t!("in_a_file.none", name = name)));
        }
        let shown = paths::friendly(&path);
        let before = t!("in_a_file.has", name = name, columns = there.join(", "));
        let Understood { wants, request } = self.ask_what_they_want(text, &before)?;
        self.log("INFO", &format!("of {name}: {wants:?} {request}"));
        let calls = lookups::read(&request);
        let call = calls.iter().find_map(|one| match one {
            Lookup::Sum(call) => Some(call),
            _ => None,
        });
        let filled = call.and_then(|call| {
            let bare = call.replace(&name, "");
            let filled = columns::filled_in(&bare, &all);
            // One column is the one they mean, whatever it was called.
            let only: Vec<_> = all.iter().filter(|c| c.is_numbers()).collect();
            filled.or_else(|| match only.as_slice() {
                [one] => {
                    let verb = bare.split_whitespace().next()?;
                    columns::filled_in(&[verb, &one.name].join(" "), &all)
                }
                _ => None,
            })
        });
        let Some(ask) = filled.and_then(|call| asked::read(&call)) else {
            let which: Vec<&str> = all
                .iter()
                .filter(|c| c.is_numbers())
                .map(|c| c.name.as_str())
                .collect();
            return Some(Reply::say(t!(
                "in_a_file.which",
                name = name,
                columns = which.join(", ")
            )));
        };
        let reply = self.worked_out_for(session, ask);
        Some(reply.evidence(vec![shown]))
    }

    /// Lines with something between the columns, whatever wrote the file.
    fn table_in(&self, path: &Path) -> Option<String> {
        let end = path.extension()?.to_string_lossy().to_lowercase();
        if !["xlsx", "ods"].contains(&end.as_str()) {
            return self.words_in(path);
        }
        let name = quote(&path.to_string_lossy());
        let command = format!("python3 -I -c {} {name} | head -c 20000000", quote(SHEET));
        let said = self.look_up(&command);
        Some(said.stdout).filter(|text| !text.trim().is_empty())
    }
}
