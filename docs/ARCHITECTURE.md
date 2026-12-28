# How TalkOS is put together

The original design document is in [`z docs/ARCHITECTURE.md`](../z%20docs/ARCHITECTURE.md). This page describes what is in the code today.

## One assistant

Everything TalkOS can do lives in one type, `Assistant`, in `talkos-core/src/core/assistant`. Something is said, a `Reply` comes back. The assistant knows nothing about windows, terminals or keyboards. A reply says what to show, whether it is a question, which choices there are and where the answer came from, and each front end shows that its own way.

`talkosd` keeps one assistant running for each user and offers it on a private socket. `talkos` and the window are thin clients. When the service isn't there, `talkos` runs an assistant of its own.

## The path of a request

1. **What needs no reading.** A command typed as Bash, a plain sum, a button, and the answer to a question that was just asked.
2. **Their own words** (`ways/`). A sentence that was understood before, word for word, does the same again and no model is asked. TalkOS starts with none of these.
3. **The model reads the whole sentence** (`front.rs`), with the lines before it and with what words of theirs stood for. It says what kind of sentence it is and puts an order in words that TalkOS knows. It can't invent one. No rule acts before it on a few words that it happens to know.
4. **Whether to ask** (`ambiguity.rs`), decided in one function and by nothing else. The first that fits: what can't be undone is always asked about, what was taught is done, what was named is done, a small detail is picked and said, and anything else is asked about once, with a guess in the question. The model has no say in it. Three yeses in a row to one kind of question end that kind of question, and one correction brings it back.
5. **The skills** do it, each with its own checks. What the sentence asks to know is answered from the computer, and the model may ask for facts first (`lookups.rs`): a sum, the programs that are here, what is known of this computer.
6. **Conversation** with the local model, or the cloud if that is on.

What came of a guess is kept: a yes and what nobody objected to as this person's way to say it, a no as what it doesn't mean. "Why did you ask me that?" gets the reason that decided it.

Without a model on the computer, the rules (`understand.rs`, `sense.rs`, `manner.rs`) make a guess, and it is only offered with a button.

TalkOS learns people, and not the other way around. So a request that goes wrong is never fixed by adding its wording to a list. `talkos-core/tests/people` holds made-up people with their own words, files and apps, written by a language model that never saw the code. Most of them are for counting only: the test says how many of their requests come out right and shows none of them.

## Commands

A command becomes a `Plan` and passes three checks before it runs:

- `exec/safety.rs` parses it the way Bash would and rates it: looks, builds, changes, destroys, or never. What it can't read counts as a change. A model's opinion about safety is not asked for.
- `exec/preflight.rs` compares it with this computer: the account's rights, the services there are, disk space, network, package locks.
- `exec/consent.rs` decides whether to ask. What only looks, and what can be undone, runs at once. Losing data, sending something out and what can't be judged always ask, whatever the settings say.

`exec/mistakes.rs` catches known slips in a model's commands (`mv *.txt *.md`, `pip install` into the system) and sends them back with the reason. `exec/witness.rs` looks at the files before and after a command, so `undo.rs` can put back what was really changed.

`exec/journal.rs` writes down what ran and what it printed, with secrets removed. "What went wrong?" reads from there.

A command that someone asked for runs on a terminal of its own, so it can ask back. `exec/answers.rs` notices when it waits and turns that into a question that every open window shows. A password goes from the line to the program and nowhere else: it is taken out of the output and the trace, never logged, never part of a chat, and wiped from memory. A job with several commands that need it asks once: `exec/one_job.rs` runs them in one session, and forgets the permission when the job is over. Closing the window stops nothing. Esc presses Ctrl+C, and a package tool in the middle of its work gets to finish that step.

`exec/how_far.rs` compares what Bash started with what was asked, so a command that ended halfway says what went through and what never began. `exec/packages.rs` reads the numbers that Ubuntu's package tools print. How an update ended comes from those and from the exit code, never from a model.

For a goal that takes several steps, `work.rs` lets the model propose one command at a time and see the real result, up to a fixed number of steps.

## Things done without a model

| What | Where |
| --- | --- |
| Settings, found by everyday names, with what they were before | `desktop/preferences.rs`, listed in [SETTINGS.md](SETTINGS.md) |
| The right page of Ubuntu's Settings for everything else | `desktop/panels.rs` |
| Windows: list, close, minimize, side by side | `windows.rs` and the desktop extension |
| Opening apps and files, and seeing that a window comes | `launch.rs` |
| Apps, files and sites that open together | `setups.rs` |
| "Recommend a song", "play something quiet": picked from what is there | `suggest.rs` |
| What a model offers in its own words, made real or left out | `offers.rs` |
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

Looking something up is the last step, after the built-in answers, what is on this computer and the model here. `sure.rs` asks the model again before a name, a year or a number of its own is believed, because a small model makes those up, and what it made up comes out different each time. `looked_up.rs` then offers to look in an encyclopedia and shows the few words that would go out. Names, files, saved facts and anything else of the person are never among them. `encyclopedia.rs` is the only part that connects. What it reads is material for one answer and nothing else: it can't run, change, open or save anything.

A question for the cloud is built twice. The version for the model here has what TalkOS knows about the person, their name, earlier chats and everything said so far. The one that leaves has none of that, only the question and what was said while the cloud was on.

Who thinks is one choice (`brain.rs`). `cloud`: the cloud does all of it, and the model here isn't loaded, because nobody could tell otherwise who answered. What an answer needs goes along: this chat since the cloud is on, what commands show, a file they ask about (`goes_along.rs`). `cloud.ask_first` brings the question before each of these back. `auto`: the model here first, and a question with the reason before the cloud. `local`: nothing leaves. A private chat is always with the model here.

## Taught words

`shortcuts.rs` keeps what words of theirs stand for, one step below the other. `taught.rs` reads what they say about it later: the model writes the whole list anew, and each step has to be something TalkOS can do. A step that runs goes through the same questions as if it had been typed.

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
