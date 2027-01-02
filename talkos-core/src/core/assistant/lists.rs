// ============================================================================
// File: talkos-core/src/core/assistant/lists.rs
// Module: Lists (the folder for shopping, to-dos and the other lists)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Put milk and eggs on my shopping list", "i got the milk": the AI names the
// list and the things, and this file writes them down or takes them off.
//
//   - Where it is kept: in the same table as before, by to_do.rs. This file only
//     turns the blanks into calls.
//   - Which list: with only one there, that one is meant. With several and no
//     name, nothing is written and the AI hears which ones there are.
//   - Which thing: "the milk" finds "milk". What was got or done may stand on
//     any list, so without a name all of them are looked through.
//   - Looked at: afterwards the list is read again. Each thing has to be on it,
//     or gone from it.
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Stop, Takes, LISTS};
use super::engine::{Assistant, Session};
use super::everyday::{self, capital, items_in, together, Everyday};
use super::reply::Reply;
use super::to_do::{self, Ask, TO_DO};
use super::with_tools::{Found, Ran};
use crate::core::todos::{State, Todo};
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &["show", "add", "take off", "tick off", "new list"];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let words = Takes::Words;
    blanks::inputs(
        &[
            ("do", Takes::OneOf(DO)),
            ("list", words(|| t!("folders.lists_list"))),
            ("items", words(|| t!("folders.lists_items"))),
        ],
        &["do"],
    )
}

// ============================================================================
// Reading the blanks
// ============================================================================

/// Returns the plain name of a list: "my Shopping list" is "shopping", and "to
/// do" is "to-do". None when the blank is empty.
fn list_in(input: &Value) -> Option<String> {
    let low = text(input, "list")?.to_lowercase();
    let name = low.trim_start_matches("my ").trim_start_matches("the ");
    let name = name.trim_end_matches(" list").trim();
    let name = match name {
        "to do" | "todo" | "to-dos" | "todos" | "tasks" => TO_DO,
        "groceries" | "grocery" => "shopping",
        "" | "list" => return None,
        name => name,
    };
    Some(name.to_string())
}

/// Returns the things, one by one. They may come as a text or as a real list.
fn things_in(input: &Value) -> Vec<String> {
    let all = match &input["items"] {
        Value::Array(all) => {
            let each = all.iter().filter_map(Value::as_str);
            each.map(|one| one.trim().to_string()).collect()
        }
        _ => items_in(&text(input, "items").unwrap_or_default().replace('\n', ",")),
    };
    let bare = |one: String| one.trim_start_matches("- ").to_string();
    let all = all.into_iter().map(bare);
    all.filter(|one| !one.is_empty()).collect()
}

/// Whether an order in words is one of the things of this folder. To empty a
/// list or to save it as a file has no blank here.
pub(super) fn is_its(order: &str) -> bool {
    let on_a_list = matches!(
        everyday::understand(order),
        Some(Everyday::AddToList { .. } | Everyday::OffTheList { .. } | Everyday::ShowList(_))
    );
    let a_to_do = matches!(
        to_do::understand(order),
        Some(Ask::Mine | Ask::Add(_) | Ask::Finished(_) | Ask::Lists)
    );
    on_a_list || a_to_do
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "lists".
    pub(super) fn in_lists(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.lists_by_blanks(session, input))
    }

    fn lists_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(LISTS, input, "do", DO)?, "do")?;
        let (list, things) = (list_in(input), things_in(input));
        match to_do {
            "show" => self.shows_lists(list),
            "new list" => {
                let list = needed(list, "list")?;
                self.puts_on(session, list, things, true)
            }
            "add" => {
                let things = needed(Some(things).filter(|all| !all.is_empty()), "items")?;
                let list = match list {
                    Some(list) => list,
                    None => self.the_only_list()?,
                };
                self.puts_on(session, list, things, false)
            }
            _ => {
                let things = needed(Some(things).filter(|all| !all.is_empty()), "items")?;
                self.takes_off(list, things, to_do == "tick off")
            }
        }
    }

    /// The list that is meant when none is named: there is only this one.
    fn the_only_list(&self) -> Result<String, Stop> {
        let all = self.parts.todos.lists().unwrap_or_default();
        match all.as_slice() {
            [] => Err(blanks::missing("list")),
            [one] => Ok(one.clone()),
            _ => Err(blanks::several_fit(&all)),
        }
    }

    // -- show -------------------------------------------------------------------

    /// What stands on a list, or on all of them.
    fn shows_lists(&mut self, list: Option<String>) -> Did {
        let all = self.parts.todos.lists().unwrap_or_default();
        let Some(list) = list else {
            if all.is_empty() {
                return Ok(Found::facts(t!("to_do.no_lists")));
            }
            let each = all.iter().take(blanks::AT_MOST).map(|list| {
                let things = self.parts.todos.on_list(list).unwrap_or_default();
                match things.is_empty() {
                    true => t!("folders.empty_list", list = list),
                    false => t!(
                        "folders.each_list",
                        list = list,
                        items = to_do::lines(&things).replace('\n', ", ")
                    ),
                }
            });
            let each: Vec<String> = each.collect();
            return Ok(Found::facts(each.join("\n")));
        };
        // One that was a file once is taken over by looking at it.
        if self.list(&list).is_none() && list != TO_DO {
            return Err(blanks::not_there(&list, &all));
        }
        let reply = self.show_list(&list);
        let things = reply.details.unwrap_or_default();
        Ok(Found::facts(
            [reply.text.as_str(), &things].join("\n").trim(),
        ))
    }

    // -- add --------------------------------------------------------------------

    fn puts_on(
        &mut self,
        session: &mut Session,
        list: String,
        things: Vec<String>,
        new: bool,
    ) -> Did {
        let order = match things.is_empty() {
            true => ["make a ", &list, " list"].concat(),
            false => ["add ", &things.join(", "), " to my ", &list, " list"].concat(),
        };
        if let Some(waits) = self.waits_for_them(&order) {
            return waits;
        }
        let was_there = self.list(&list).unwrap_or_default();
        let reply = self.add_to_list(session, &list, things.clone(), new);
        if reply.asks || !reply.ok {
            return self.hands_on(session, reply);
        }
        let now = self.parts.todos.on_list(&list).unwrap_or_default();
        let is_on = |all: &[Todo], one: &String| {
            all.iter()
                .any(|todo| todo.text.eq_ignore_ascii_case(one.as_str()))
        };
        if !self.parts.todos.has_list(&list) || !things.iter().all(|one| is_on(&now, one)) {
            return Ok(blanks::not_seen());
        }
        let added: Vec<String> = things
            .into_iter()
            .filter(|one| !is_on(&was_there, one))
            .collect();
        // Nothing to have back when it was all there already.
        if added.is_empty() {
            return self.hands_on(session, reply);
        }
        let (list, items) = (capital(&list), together(&added));
        let line = t!("folders.on_the_list", list = list, items = items);
        Ok(blanks::changed(reply, line))
    }

    // -- take off and tick off ----------------------------------------------------

    /// Takes things off. Without the name of a list, every list is looked
    /// through for them.
    fn takes_off(&mut self, list: Option<String>, things: Vec<String>, ticks: bool) -> Did {
        let lists = self.parts.todos.lists().unwrap_or_default();
        let in_these: Vec<String> = match &list {
            Some(list) if self.list(list).is_none() => {
                return Err(blanks::not_there(list, &lists));
            }
            Some(list) => vec![list.clone()],
            None => lists,
        };
        let there: Vec<Todo> = in_these
            .iter()
            .flat_map(|list| self.parts.todos.on_list(list).unwrap_or_default())
            .collect();
        let mut meant: Vec<Todo> = Vec::new();
        for thing in &things {
            let Some(todo) = to_do::meant(&there, thing) else {
                let all: Vec<String> = there.iter().map(|todo| todo.text.clone()).collect();
                return Err(blanks::not_there(thing, &all));
            };
            if !meant.iter().any(|one| one.id == todo.id) {
                meant.push(todo.clone());
            }
        }
        let names: Vec<String> = meant.iter().map(|todo| todo.text.clone()).collect();
        let of = meant[0].list.clone().unwrap_or_default();
        let order = ["check ", &names.join(", "), " off my ", &of, " list"].concat();
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        let reply: Reply = match (meant.as_slice(), ticks) {
            ([one], false) => self.off_the_list(&of, &one.text),
            (all, ticks) => {
                let to = if ticks { State::Done } else { State::Dropped };
                self.close(all.to_vec(), to)
            }
        };
        let gone = |todo: &Todo| {
            let row = self.parts.todos.get(todo.id);
            row.is_none_or(|row| !row.state.is_open())
        };
        if !reply.ok || !meant.iter().all(gone) {
            return Err(blanks::because(reply));
        }
        let (list, items) = (capital(&of), together(&names));
        let line = match ticks {
            true => t!("folders.ticked_off", list = list, items = items),
            false => t!("folders.off_the_list", list = list, items = items),
        };
        Ok(blanks::changed(reply, line))
    }
}

// END OF FILE
