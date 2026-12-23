# How TalkOS is put together

The original design document is in [`z docs/ARCHITECTURE.md`](../z%20docs/ARCHITECTURE.md). This page describes what is in the code today.

## One assistant

Everything TalkOS can do lives in one type, `Assistant`, in `talkos-core/src/core/assistant`. Something is said, a `Reply` comes back. The assistant knows nothing about windows, terminals or keyboards. A reply says what to show, whether it is a question, which choices there are and where the answer came from, and each front end shows that its own way.

`talkosd` keeps one assistant running for each user and offers it on a private socket. `talkos` and the window are thin clients. When the service isn't there, `talkos` runs an assistant of its own.

## The path of a request

1. **A pending question.** "Yes" belongs to whatever was just asked in that window.
2. **Rules** (`understand.rs`). Plain requests, with typos forgiven, become an `Intent`.
3. **Facts** (`learned.rs`). Something the user told Paco.
4. **Written answers** (`canon`). Who Paco is, what TalkOS does.
5. **A model picks an action.** Only from a fixed list; it can't invent one.
6. **Conversation** with the local model, or the cloud if that is on.

Each step is cheaper than the next, and the first that can answer does.

## Commands

A command becomes a `Plan` and passes three checks before it runs:

- `exec/safety.rs` parses it the way Bash would and rates it: looks, builds, changes, destroys, or never. What it can't read counts as a change. A model's opinion about safety is not asked for.
- `exec/preflight.rs` compares it with this computer: the account's rights, the services there are, disk space, network, package locks.
- The user, for anything that does more than look.

`exec/journal.rs` writes down what ran and what it printed, with secrets removed. "What went wrong?" reads from there.

For a goal that takes several steps, `work.rs` lets the model propose one command at a time and see the real result, up to a fixed number of steps.

## Explaining

Anything can be evidence: a failed command, a log, a file, a chat, a piece of code. `explain.rs` turns evidence into one grounded question: explain only from this, and say so if something is missing. `diagnose.rs` comes first and explains common errors without a model.

## Memory

| Layer | Where |
| --- | --- |
| Now: the current conversation, word for word | `conversation.rs` |
| Who you are: lasting facts, small enough for every prompt | `learned.rs`, `facts.rs` |
| Your story: a summary of each longer conversation, written when the computer is idle | `conversation.rs` |
| Everything: every chat, searched by words and by meaning | `semantic_search` |

A search finds what sounds alike, not what is still true. So a fact has a subject, a kind and a value. "I moved to Bergen" closes "I live in Oslo" and keeps it as history. Questions about now go to facts first, and passages that a newer fact has overtaken are marked as out of date.

Search by meaning uses a small embedding model and an HNSW index (`hnsw.rs`), joined with word search by rank. Without the model, word search works alone.

## The cloud

`gate.rs` is the only way out. Sending needs a `Permit` that only the gate can make, so code that skips it doesn't compile. The gate asks before personal material leaves, removes secrets and names, writes down every word it is about to send, and sends nothing if it can't write it down.

## Changing itself

`self_repair.rs` lets TalkOS propose a change to its own code. It works on a copy, runs the tests, shows the difference and waits for a yes. The last version is one word away. The files that hold the safety rules can't be changed this way.

## Data

People control their own data. `stores.rs` lists every place something is kept, and nothing else in the code may make a file in the data folder. The list is what the user sees, and what gets deleted.

| Place | Holds |
| --- | --- |
| `~/.local/share/talkos` | Everything in `stores.rs` |
| `~/.config/talkos/config.toml` | Settings |
| `~/.config/talkos/cloud.key` | The cloud key, if there is one |

## The desktop

`desktop/mod.rs` is a trait with everything TalkOS asks of a desktop. `gnome.rs` is the only implementation so far.

## Next

- Describe the assistant's abilities in the same registry as the skills in `talkos-core/src/core/skills`, each with its risk, so the model chooses from one list.
- A bootable image made from the same package.
