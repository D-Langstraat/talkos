//! Makes past conversations searchable.
//!
//! Each chunk is one thing that was asked with what came of it. Two subjects in
//! one would be near neither of them. A message that says nothing by itself
//! ("yes, the second one") belongs to the one before it. Summaries are chunks of
//! their own.

use super::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use super::{database, tokenizer};
use crate::core::memory::{ConversationMessage, MemoryCache};
use crate::interprocess_communication::messages::SearchSource;
use rusqlite::{params, Connection, OptionalExtension};

/// Messages in one chunk, at most.
const MOST: usize = 8;
/// One pasted wall of text must not drown the rest of its chunk.
const MESSAGE_CHARS: usize = 1_500;
const LAST_ID_KEY: &str = "chat.last_indexed_line";
/// The same, from when a chunk was any four messages in a row, and from when a
/// picture began none.
const OLD_KEYS: [&str; 2] = ["chat.last_indexed_message_id", "chat.last_indexed_message"];

/// Chats have no project: they belong to the user.
const WORKSPACE: &str = "global";

struct Chunk {
    id: String,
    source: SearchSource,
    first: usize,
    last: usize,
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
}

pub fn index_chats(conn: &mut Connection, memory: &MemoryCache) -> Result<usize, String> {
    let text = |e: rusqlite::Error| e.to_string();
    let old = conn
        .execute("DELETE FROM meta WHERE key IN (?1, ?2)", OLD_KEYS)
        .map_err(text)?;
    if old > 0 {
        conn.execute(
            "DELETE FROM chunks WHERE source IN ('chat', 'chat_summary')",
            [],
        )
        .map_err(text)?;
    }
    let last_id: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [LAST_ID_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(text)?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);

    let changed = memory
        .conversations_with_messages_after(last_id)
        .map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(text)?;
    forget_deleted(&tx, memory)?;
    let mut written = 0;
    let mut newest = last_id;
    for conversation_id in changed {
        let messages = memory
            .load_conversation_messages(conversation_id)
            .map_err(|e| e.to_string())?;
        for chunk in chunks(conversation_id, &messages, last_id) {
            database::insert_chunk(
                &tx,
                &chunk.id,
                &chunk.source,
                WORKSPACE,
                &format!("chat/{conversation_id}"),
                chunk.first as u32,
                chunk.last as u32,
                &chunk.text,
                None,
                None,
                None,
                chunk.start_ms,
                chunk.end_ms,
                None,
                None,
                None,
            )
            .and_then(|id| {
                let vector = vectorize_text(&chunk.text);
                database::insert_vector(&tx, &id, VECTOR_DIMS, &vector, VECTOR_VERSION)
            })
            .map_err(|e| e.to_string())?;
            written += 1;
        }
        newest = newest.max(messages.last().map_or(0, |m| m.id));
    }
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![LAST_ID_KEY, newest.to_string()],
    )
    .map_err(text)?;
    tx.commit().map_err(text)?;
    Ok(written)
}

/// Drop every indexed copy of what was said, in chats, logs and history.
pub fn erase_all() -> Result<(), String> {
    erase("source IN ('chat', 'chat_summary', 'logs', 'history')", &[])
}

/// Drop the indexed copy of these conversations.
pub fn erase_chats(ids: &[i64]) -> Result<(), String> {
    let mut conn = database::open_database().map_err(|e| e.to_string())?;
    let mut remove = || -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch("CREATE TEMP TABLE gone (path TEXT PRIMARY KEY)")?;
        for id in ids {
            tx.execute(
                "INSERT OR IGNORE INTO gone VALUES (?1)",
                [format!("chat/{id}")],
            )?;
        }
        tx.execute_batch(
            "DELETE FROM chunks WHERE source IN ('chat', 'chat_summary')
                 AND path IN (SELECT path FROM gone);
             DROP TABLE gone;",
        )?;
        tx.commit()?;
        write_it_back(&conn)
    };
    remove().map_err(|e| e.to_string())
}

fn erase(which: &str, args: &[&dyn rusqlite::ToSql]) -> Result<(), String> {
    let conn = database::open_database().map_err(|e| e.to_string())?;
    conn.execute(&format!("DELETE FROM chunks WHERE {which}"), args)
        .and_then(|_| write_it_back(&conn))
        .map_err(|e| e.to_string())
}

/// Old pages stay readable in the journal until it is written back.
fn write_it_back(conn: &Connection) -> rusqlite::Result<()> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

/// Drop every indexed passage that contains a wording. The rest of those
/// conversations is indexed again the next time.
pub fn erase_text(text: &str) -> Result<(), String> {
    let conn = database::open_database().map_err(|e| e.to_string())?;
    let erased = conn
        .execute(
            "DELETE FROM chunks WHERE source IN ('chat', 'chat_summary', 'logs', 'history')
             AND instr(lower(text), lower(?1)) > 0",
            [text],
        )
        .map_err(|e| e.to_string())?;
    if erased > 0 {
        conn.execute("DELETE FROM meta WHERE key = ?1", [LAST_ID_KEY])
            .map_err(|e| e.to_string())?;
    }
    write_it_back(&conn).map_err(|e| e.to_string())
}

/// A conversation the user deleted must not live on in search results.
fn forget_deleted(conn: &Connection, memory: &MemoryCache) -> Result<(), String> {
    let kept: Vec<String> = memory
        .conversation_ids()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|id| format!("chat/{id}"))
        .collect();
    let remove = || -> rusqlite::Result<()> {
        let indexed: Vec<String> = conn
            .prepare("SELECT DISTINCT path FROM chunks WHERE source IN ('chat', 'chat_summary')")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for path in indexed.iter().filter(|p| !kept.contains(p)) {
            conn.execute(
                "DELETE FROM chunks WHERE source IN ('chat', 'chat_summary') AND path = ?1",
                [path],
            )?;
        }
        Ok(())
    };
    remove().map_err(|e| e.to_string())
}

/// The chunks of one conversation that contain anything newer than `after`.
/// A chunk's id depends only on where it starts, so one that had no answer yet
/// last time is replaced once it has.
fn chunks(conversation_id: i64, messages: &[ConversationMessage], after: i64) -> Vec<Chunk> {
    let mut out = Vec::new();
    // Positions count from 1, like lines.
    let numbered: Vec<(usize, &ConversationMessage)> = messages
        .iter()
        .enumerate()
        .map(|(i, m)| (i + 1, m))
        .collect();
    let make = |source: SearchSource, part: &[(usize, &ConversationMessage)]| {
        let lines: Vec<String> = part
            .iter()
            .map(|(_, m)| {
                let body = crate::core::text::shorten(m.message.trim(), MESSAGE_CHARS);
                let picture = if has_a_picture(m) { " (picture)" } else { "" };
                format!("{}{picture}: {}", m.role, body)
            })
            .collect();
        Chunk {
            id: database::generate_chunk_id(
                &source,
                WORKSPACE,
                &format!("chat/{conversation_id}"),
                part[0].0 as u32,
                0,
            ),
            source,
            first: part[0].0,
            last: part[part.len() - 1].0,
            text: lines.join("\n"),
            start_ms: time_ms(part[0].1),
            end_ms: time_ms(part[part.len() - 1].1),
        }
    };

    let (summaries, mut talk): (Vec<_>, Vec<_>) =
        numbered.into_iter().partition(|(_, m)| m.role == "summary");
    // Nobody looks for a hello, and what he said to it was about that hour.
    let mut greets = false;
    talk.retain(|(_, m)| {
        if m.role == "user" {
            greets = tokenizer::is_a_hello(&m.message) && !has_a_picture(m);
        }
        !greets
    });
    for summary in summaries.iter().filter(|(_, m)| m.id > after) {
        out.push(make(
            SearchSource::ChatSummary,
            std::slice::from_ref(summary),
        ));
    }
    let mut start = 0;
    for end in 1..=talk.len() {
        let over = talk.get(end).is_none_or(|(_, next)| {
            let begins = tokenizer::says_something(&next.message) || has_a_picture(next);
            end - start >= MOST || next.role == "user" && begins
        });
        if over {
            if talk[end - 1].1.id > after {
                out.push(make(SearchSource::Chat, &talk[start..end]));
            }
            start = end;
        }
    }
    out
}

/// "What does this say?" says nothing by itself. With a picture it is about
/// something of its own.
fn has_a_picture(message: &ConversationMessage) -> bool {
    let things = message.things.as_deref().unwrap_or_default();
    let things: serde_json::Value = serde_json::from_str(things).unwrap_or_default();
    things["pictures"]
        .as_array()
        .is_some_and(|all| !all.is_empty())
}

fn time_ms(message: &ConversationMessage) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(&message.timestamp)
        .ok()
        .map(|t| t.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Connection, MemoryCache) {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryCache::at(dir.path().join("memory.db")).unwrap();
        let conn = database::open_database_at(&dir.path().join("index.sqlite")).unwrap();
        (dir, conn, memory)
    }

    fn texts(conn: &Connection, source: &str) -> Vec<String> {
        let mut statement = conn
            .prepare("SELECT text FROM chunks WHERE source = ?1 ORDER BY start_line")
            .unwrap();
        let rows = statement.query_map([source], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn say(memory: &MemoryCache, conversation: i64, role: &str, text: &str) {
        memory
            .add_conversation_message(conversation, role, text, 1)
            .unwrap();
    }

    #[test]
    fn each_subject_is_a_chunk_and_fills_up_without_duplicates() {
        let (_dir, mut conn, memory) = setup();
        let chat = memory.create_conversation().unwrap();
        say(&memory, chat, "user", "bake bread");
        say(&memory, chat, "assistant", "White or dark?");
        say(&memory, chat, "user", "the second one");
        say(&memory, chat, "assistant", "45 minutes.");
        say(&memory, chat, "user", "lock the screen");
        index_chats(&mut conn, &memory).unwrap();
        let first = texts(&conn, "chat");
        assert_eq!(first.len(), 2);
        assert_eq!(
            first[0],
            "user: bake bread\nassistant: White or dark?\nuser: the second one\n\
             assistant: 45 minutes."
        );
        assert_eq!(first[1], "user: lock the screen");

        assert_eq!(index_chats(&mut conn, &memory).unwrap(), 0);

        say(&memory, chat, "assistant", "Locked.");
        assert_eq!(index_chats(&mut conn, &memory).unwrap(), 1);
        let second = texts(&conn, "chat");
        assert_eq!(second.len(), 2);
        assert!(second[1].ends_with("assistant: Locked."));
    }

    #[test]
    fn chunks_from_before_are_made_again() {
        let (_dir, mut conn, memory) = setup();
        let chat = memory.create_conversation().unwrap();
        for text in ["bake bread", "lock the screen"] {
            say(&memory, chat, "user", text);
        }
        super::super::meaning::tests::add(&conn, "old", "user: bake bread\nuser: lock the screen");
        conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, '2')",
            [OLD_KEYS[0]],
        )
        .unwrap();
        index_chats(&mut conn, &memory).unwrap();
        assert_eq!(
            texts(&conn, "chat"),
            ["user: bake bread", "user: lock the screen"]
        );
    }

    #[test]
    fn summaries_are_kept_apart_from_talk() {
        let (_dir, mut conn, memory) = setup();
        let chat = memory.create_conversation().unwrap();
        say(&memory, chat, "user", "hello");
        say(&memory, chat, "assistant", "Hey. Golden hour.");
        say(&memory, chat, "user", "the ferry leaves at noon");
        say(&memory, chat, "summary", "They told when it leaves.");
        say(&memory, chat, "assistant", "Noted.");
        index_chats(&mut conn, &memory).unwrap();
        assert_eq!(
            texts(&conn, "chat_summary"),
            ["summary: They told when it leaves."]
        );
        assert_eq!(
            texts(&conn, "chat"),
            ["user: the ferry leaves at noon\nassistant: Noted."]
        );
    }

    #[test]
    fn a_deleted_conversation_leaves_the_index() {
        let (_dir, mut conn, memory) = setup();
        let chat = memory.create_conversation().unwrap();
        say(&memory, chat, "user", "a private thing");
        index_chats(&mut conn, &memory).unwrap();
        memory.delete_conversation(chat).unwrap();
        index_chats(&mut conn, &memory).unwrap();
        assert!(texts(&conn, "chat").is_empty());
    }

    #[test]
    fn rebuilding_the_code_index_keeps_chats() {
        let (_dir, mut conn, memory) = setup();
        let chat = memory.create_conversation().unwrap();
        say(&memory, chat, "user", "remember the lisbon trip");
        index_chats(&mut conn, &memory).unwrap();
        database::cleanup_deleted_files(&mut conn, &[]).unwrap();
        assert_eq!(texts(&conn, "chat").len(), 1);
    }
}
