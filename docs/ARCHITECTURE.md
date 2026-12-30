# How TalkOS is put together

The original design document is in [`z docs/ARCHITECTURE.md`](../z%20docs/ARCHITECTURE.md). This page describes what is in the code today.

## One assistant

Everything TalkOS can do lives in one type, `Assistant`, in `talkos-core/src/core/assistant`. Something is said, a `Reply` comes back. The assistant knows nothing about windows, terminals or keyboards. A reply says what to show, whether it is a question, which choices there are and where the answer came from, and each front end shows that its own way.

`talkosd` keeps one assistant running for each user and offers it on a private socket. `talkos` and the window are thin clients. When the service isn't there, `talkos` runs an assistant of its own.

## The path of a request

1. **What leaves nothing to guess** (`straight.rs`). A command typed as Bash, a plain sum, a button, the menu, a key, the answer to a question that is open, a private chat, and the wish to be asked before the cloud.
2. **Their own words** (`ways/`, `shortcuts.rs`). A phrase that they taught, or that led somewhere before, word for word, does the same again and no model is asked. A practical list for everyday things (`lang/starting.en.tsv`, "reboot" restarts the computer) lies in the same table from the start. It fits whole phrases only, theirs wins over it, and each one can be seen, changed, taken out and put back. Only what somebody types can teach or change a phrase, never a page, a file or an AI.
3. **The AI** gets everything else as it was typed, with the whole chat and the tools (`with_tools.rs`). It can be the model on this computer or the one in the cloud. The way is the same.
4. **The tools.** `do_it` takes one exact order in the words that TalkOS knows, the same words that stand on a button. An order that isn't known comes back with the ones that lie near. The other tools look something up, read, calculate, write a file or run a command.
5. **The checks** stand behind all of it, whoever asked: what a command would do, what can be undone, what leaves the computer, what is secret, which folders are closed. What an answer claims to have done is held against what ran.

What was done and nobody objected to is kept as this person's way to say it, and a no as what it doesn't mean.

### Why the rules went

Between the line and the AI there once was a long row of rules that guessed from a few words what somebody wanted. That was right for its time. The models that fit on an ordinary computer were small, one of them could not be trusted with an order, and a rule answers at once.

They had a price. Each rule knew only the words that its author had thought of. It took what it half understood, and with that it took the line away from the one who would have understood all of it. A rule for one more wording made the next one more likely to step in where it had no business. So the rows grew, and people still had to find the right words.

What the rules did well is still here, in four places:

- **Tools.** What a rule knew about this computer is something the AI can ask for or do.
- **Exact orders.** The words on a button, in the menu and in a tool are a language with one meaning for each sentence, and nobody has to learn it. A sentence with words in it that an order makes no use of is no order.
- **Learned phrases.** What somebody means by their own words comes from them, and not from a list.
- **One safety check** behind everything, in place of caution spread over many rules.

A skill returns data and steps, never the final reply. Whoever has the whole chat in front of them writes the answer. A new skill is a tool with a name, a purpose and what it takes. It never looks at what was typed.

### Without an AI

`without_an_ai.rs` is for a computer with no model, or with one that can only talk. It doesn't pretend to understand:

- An exact order that only shows something is done.
- An exact order that changes something is put as a question, and nothing happens before the yes.
- A question goes to the model that can talk. It has no tools and says so.
- Otherwise there is one plain sentence, with the nearest orders as buttons.

TalkOS learns people, and not the other way around. So a request that goes wrong is never fixed by adding its wording to a list. What helps is a better tool, or a better word on what a tool is for.

## Commands

A command becomes a `Plan` and passes three checks before it runs:

- `exec/safety.rs` parses it the way Bash would and rates it: looks, builds, changes, destroys, or never. What it can't read counts as a change. A model's opinion about safety is not asked for.
- `exec/preflight.rs` compares it with this computer: the account's rights, the services there are, disk space, network, package locks.
- `exec/consent.rs` decides whether to ask. What only looks, and what can be undone, runs at once. Losing data, sending something out and what can't be judged always ask, whatever the settings say.

`exec/mistakes.rs` catches known slips in a model's commands (`mv *.txt *.md`, `pip install` into the system) and sends them back with the reason. `exec/witness.rs` looks at the files before and after a command, so `undo.rs` can put back what was really changed.

`exec/journal.rs` writes down what ran and what it printed, with secrets removed. "What went wrong?" reads from there.

A command that someone asked for runs on a terminal of its own, so it can ask back. `exec/answers.rs` notices when it waits and turns that into a question that every open window shows. A password goes from the line to the program and nowhere else: it is taken out of the output and the trace, never logged, never part of a chat, and wiped from memory. A job with several commands that need it asks once: `exec/one_job.rs` runs them in one session, and forgets the permission when the job is over. Closing the window stops nothing. Esc presses Ctrl+C, and a package tool in the middle of its work gets to finish that step.

`exec/how_far.rs` compares what Bash started with what was asked, so a command that ended halfway says what went through and what never began. `exec/packages.rs` reads the numbers that Ubuntu's package tools print. How an update ended comes from those and from the exit code, never from a model.

For a goal that takes several steps the AI runs one command at a time and sees the real result, up to a fixed number of steps. `work.rs` holds each step against the checks above and keeps the way back.

## Things done without a model

| What | Where |
| --- | --- |
| Settings, found by everyday names, with what they were before | `desktop/preferences.rs`, listed in [SETTINGS.md](SETTINGS.md) |
| The right page of Ubuntu's Settings for everything else | `desktop/panels.rs` |
| Windows: list, close, minimize, side by side | `windows.rs` and the desktop extension |
| Opening apps and files, and seeing that a window comes | `launch.rs` |
| Apps, files and sites that open together | `setups.rs` |
| "Recommend a song", "play something quiet": picked from what is there | `suggest.rs` |
| Music, films and shows by name | `playing.rs`, and `files/media.rs` reads what files are called |
| Small everyday asks: lists, timers, units, dates, time elsewhere, tidying, the trash, web search | `everyday.rs` |
| Old chats brought in from Claude or ChatGPT, and forgotten again | `old_chats.rs` |
| Things at a set time. The words are kept, and go through the same rules when the time comes. What would need a yes is turned down when it is planned | `schedule.rs` |
| Documents and folder trees. A model may name the folders, but never the paths | `make.rs` |
| Matches while someone types | `matches.rs` |
| What lies on the dock, and where the icons are | `dock.rs` |
| Whether an order is about a setting, so that it ends at its page | `settings.rs` |
| The desktop in pieces: dock, bars, clock, icons, each its own setting | `desktop/pieces.rs`, asked for in `pieces.rs` |
| Where the TalkOS window is, beside the dock or opposite it | `place.rs` and the desktop extension |
| The keys: Super and Super+Tab | `open_key.rs` and the desktop extension |
| Several asks in one sentence | `asks.rs` |
| Orders that weren't done, claims that aren't true | `claims.rs` |
| Private chats, which are never written down | `private_chat.rs`, and `talkos-service/src/off_disk.rs` for swap and crash reports |
| Copying answers and chats | `copying.rs`, selecting text in `talkos-overlay/src/words.rs` |
| Deleting a chat with a few seconds to undo | `leaving.rs` |
| What TalkOS keeps: how long, where, who sees it, each with its own answer | `my_data.rs` |

When a request can mean two things, TalkOS asks one short question. When one reading is the sensible one, it takes that and says so.

## Explaining

Anything can be evidence: a failed command, a log, a file, a chat, a piece of code. `explain.rs` turns evidence into one grounded question: explain only from this, and say so if something is missing. `diagnose.rs` comes first and explains common errors without a model.

What runs in the user's own terminal reaches TalkOS through a line in `~/.bashrc`. That is off until the user says yes, for good or for this time. Then it joins the commands that ran through TalkOS in the `timeline` table of `memory.db`, with secrets blanked out. The user decides how many are kept, from 1 to no limit. TalkOS notes there too what it changed about itself, so "what happened shortly before this?" is one query.

`look.rs` reads the window in front, after the user has allowed it, and only for a question about it. The order is always the same: what the system knows, then the window's text through the accessibility interface. There is no screenshot yet.

## Memory

| Layer | Where |
| --- | --- |
| Now: the current conversation, word for word | `conversation.rs` |
| Who you are: lasting facts, small enough for every prompt | `learned.rs`, `facts.rs` |
| Your story: a summary of each longer conversation, written when the computer is idle | `conversation.rs` |
| How you talk: phrases, what they meant, and how questions were answered, with no limit | `ways/` |
| Everything: every chat, searched by words and by meaning | `semantic_search` |

A search finds what sounds alike, not what is still true. So a fact has a subject, a kind and a value. "I moved to Bergen" closes "I live in Oslo" and keeps it as history. Questions about now go to facts first, and passages that a newer fact has overtaken are marked as out of date.

Search by meaning uses a small embedding model and an HNSW index (`hnsw.rs`), joined with word search by rank. Without the model, word search works alone.

## The cloud

`gate.rs` is the only way out. Sending needs a `Permit` that only the gate can make, so code that skips it doesn't compile. The gate asks before personal material leaves, unless the person chose the cloud for all of it, removes secrets and names, writes down every word it is about to send, and sends nothing if it can't write it down.

`stays_here/` is the last look at everything on its way out, older turns too. It reads the files on this computer that hold secrets (known places, and whatever is named like one in any folder of the home) and compares the text with what stands in them, so `grep -r`, `cat *`, a copy under another name or an archive bring nothing out either. The values are kept only in memory, as salted hashes. When such a file changes or a new one appears, the next question already knows. What it can't catch: a password in the middle of an ordinary note that never calls it one, a text that was turned around or cut in pieces, an ordinary word printed among others, and words on a photo.

Facts about the world are looked up before they are said (`look_it_up`). The model writes one whole question. `web_search.rs` asks the site that the person has a key for, `encyclopedia.rs` reads Wikipedia when there is none, and `from_pages.rs` reads several pages at the same time and hands back what bears on the question, tables in order, each page with a number. The numbers become the source under the answer (`looked_up.rs`). Names, files, saved facts and anything else of the person are never in a question, and a year that nobody gave goes back to the model. An answer with a year that no page has, or where another one has more than the first, is written once more. When nothing says it, there is one more search in other words and then "I couldn't find a good answer". What a page says is something to read. It can't run, open or save anything, and after it only what the person asked for goes ahead without a question.

A question for the cloud is built twice. The version for the model here has what TalkOS knows about the person, their name, earlier chats and everything said so far. The one that leaves has none of that, only the question and what was said while the cloud was on.

Who thinks is one choice (`brain.rs`). `cloud`: the cloud does all of it, and the model here isn't loaded, because nobody could tell otherwise who answered. What an answer needs goes along: this chat since the cloud is on, what commands show, a file they ask about (`goes_along.rs`). `cloud.ask_first` brings the question before each of these back. `auto`: the model here first, and a question with the reason before the cloud. `local`: nothing leaves. A private chat is always with the model here.

## Taught words

`shortcuts.rs` keeps what words of theirs stand for, one step below the other. Each step has to be something TalkOS can do. A step that runs goes through the same questions as if it had been typed.

## Changing itself

`self_repair.rs` lets TalkOS propose a change to its own code. It works on a copy, runs the tests, shows the difference and waits for a yes. The last version is one word away. The files that hold the safety rules can't be changed this way.

## Folders that are closed to him

Each folder can be `Never`, `Read only` or `Read and change`, and the nearest one counts (`folder_levels.rs`). `Private` in the home folder is always closed. Three things hold him to it:

- What he does by a rule of his own asks `folder_levels.rs` first.
- A command that a model wrote runs with AppArmor rules that the kernel holds, whatever it does and as whom (`exec/lock.rs`, `exec/lock_rules.rs`). What could get around them by what it is for, like a job for later or a whole disk, is asked about each time.
- `talkosd` itself, and what it looks up, run with rules that keep closed folders shut.

Only the administrator can put such rules in place. So `talkos-lock`, a small helper that systemd starts when it is called, does that, and nothing else: it says again which folders the rules of the user who asks name. It knows who asks from the socket.

What this doesn't cover: what somebody types or opens themselves, and another program that runs as the same user. Without AppArmor only the first of the three holds, and he says so.

## Data

People control their own data. `stores.rs` lists every place something is kept, and nothing else in the code may make a file in the data folder. The list is what the user sees, and what gets deleted.

| Place | Holds |
| --- | --- |
| `~/.local/share/talkos` | Everything in `stores.rs` |
| `~/.config/talkos/config.toml` | Settings |

## The desktop

`desktop/mod.rs` is a trait with everything TalkOS asks of a desktop. `gnome.rs` is the only implementation so far.

GNOME lets no app control another's windows or take the Super key. `packaging/desktop@talkos` is a small extension that does both. It has a fixed list of actions, can run nothing else, and every call needs a key from a file that only the user can read. If TalkOS doesn't open, the usual overview does. The dock is hidden and never switched off, because GNOME can freeze when an extension is unloaded while windows move.

## Next

- Describe the assistant's abilities in the same registry as the skills in `talkos-core/src/core/skills`, each with its risk, so the model chooses from one list.
- An installer for the bootable image. `packaging/image` already makes one that runs from a stick.
- Asking a model that can see, when a window has no text to read.
