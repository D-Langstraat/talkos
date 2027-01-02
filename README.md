# TalkOS - Voice-First. Inference-Native. Human-Aligned.

TalkOS is a next-generation, voice-first operating environment designed by **Douglas Langstraat** under **TacoShell Technologies**.

Modern computers make people adapt to machines.  
TalkOS flips the model - it lets computers adapt to people.

It is built for a world where **conversation is the interface** and **AI inference is a native operating-system primitive**, not an add-on.

<p align="center">
  <img src="https://img.shields.io/badge/Rust-stable-orange?logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Python-3.11-blue?logo=python" alt="Python">
  <img src="https://img.shields.io/badge/License-Apache_2.0-green.svg" alt="License">
  <img src="https://img.shields.io/badge/Status-Early_Development-yellow" alt="Status">
  <img src="https://img.shields.io/github/actions/workflow/status/D-Langstraat/talkos/ci.yml?label=Build" alt="Build Status">
  <img src="https://img.shields.io/github/issues/D-Langstraat/talkos" alt="Issues">
  <img src="https://img.shields.io/github/stars/D-Langstraat/talkos" alt="Stars">
</p>

**TalkOS is based on Ubuntu.** It is a layer that builds AI into the computer itself: press a key, say what you want in plain words, and it happens.

```text
you    > cat Documents/notse.txt
Paco   > There's no Documents/notse.txt, but there is a notes.txt right there.
         Want me to run cat Documents/notes.txt?
you    > yes
```

Paco read the real error on the real machine. No copying, no pasting, no screenshots, and no model was needed for that one.

---

# Try it

You need Ubuntu 24.04 or 26.04 with its standard desktop. A virtual machine is fine, and so is a computer without a graphics card.

**1. Build the package and install it**

```bash
sudo apt install -y git curl build-essential pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && . ~/.cargo/env
git clone https://github.com/D-Langstraat/talkos.git && cd talkos
packaging/build-deb.sh
sudo apt install -y ./target/talkos_*.deb
talkos --setup
```

`--setup` binds Super+Space, starts the background service, and adds one line to `~/.bashrc` so TalkOS notices when a command fails in a terminal. Log out and in once, so the desktop picks TalkOS up.

TalkOS takes no room from your work. It has a desktop of its own, web pages open on the one on its left, and your usual desktop with the dock and the top bar is on its right. The Windows key goes there and back. `be a window among my others` puts it on your usual desktop instead, and `take your own desktop` brings the three back. The dock reads the same way: the browser left of the taco, the other apps after it. An order you make yourself stays, and `put firefox left of the taco` moves one icon.

Your own settings stay the way they are. Only two keys change: a tap of Super, the Windows key, opens TalkOS from anywhere, and Super+Tab shows all your windows. Every piece of the desktop is yours to set by asking: `put the dock at the bottom`, `hide the top bar`, `a clock in the corner`, `make the clock green`, `give me a little more desktop`, or `hide everything` for a bare screen, which `--minimal` does right at setup. `what can I change on the desktop?` lists the pieces. `talkos --remove` undoes everything.

**2. Add a local model (optional)**

Opening things, finding files, changing settings, running commands, explaining common errors and remembering facts all work without a model. TalkOS then says what it took a sentence for and waits for your yes. With a model it reads whole sentences, whichever way you put them. For open conversation and unusual errors, install [Ollama](https://ollama.com/download) and get one:

```bash
ollama pull qwen3.5:4b        # conversation and explaining, about 3.4 GB
ollama pull nomic-embed-text  # search by meaning, about 0.3 GB
talkos --check
```

Once Ollama is there, saying `get a model` does the rest and picks the one that fits.

On a computer with 8 GB of memory, pull `qwen3.5:2b` instead and put its name in `~/.config/talkos/config.toml`:

```toml
[local]
model = "qwen3.5:2b"
```

**3. Say something**

Tap **Super**, or type `talkos` in any terminal:

| Say | What happens |
| --- | --- |
| `open firefox` | It opens. |
| `terminal on top, bar at the bottom` | The TalkOS window takes the upper half, the dock goes below. |
| `close everything but firefox` | Windows close, minimize, or go side by side. |
| `for work I need mail, files and calculator` → `it's time for work` | All of it opens. |
| `open my work apps every day at 8` | It asks whether you mean weekends too. |
| `save a blank doc called ideas in Documents` | Made, opened, and `undo` takes it back. |
| `make 5 folders for the last 5 years, each with q1 to q4` | One yes for all of them. |
| `make everything dark` | The system and the apps. [All settings](docs/SETTINGS.md). |
| `the scroll bars keep disappearing on me` | He finds the setting behind it, says which one it is, and asks before he changes it. |
| `how do I format a USB stick?` | Told from Ubuntu's own help, with the page named. |
| `play the sound through the headphones` | Done. So are `connect my VPN`, `switch to power saver mode` and `limit my screen time to 3 hours a day`. |
| `change the background to all black` | Done, and `undo` brings your picture back. |
| `will it snow this week?` | The weather, day by day. |
| `what state makes the most honey?` | An answer with where it comes from in small letters under it. A press on that opens the page. Until you allow look-ups for good, he shows the question first and waits. |
| `add a web search key`, then `what's the price of gold today?` | He searches the whole web with a key of your own: a free one from Tavily, or one from Brave. Tavily or Brave gets the search words, and the answer names its page. He counts the searches and stops at 950 a month, so nobody sends you a bill. |
| A picture that you drop or paste, then `what does this error say?` | He looks at it, when the AI that thinks for him can see, and names what he recognizes. The picture stands above the typing line, then beside what you said, and a small copy is kept with the chat. It goes when the chat is deleted, and a private chat keeps none. |
| `get me a picture of a grass field` | A free picture from Wikimedia Commons, or from Openverse if that has none, in your Pictures folder and small in the answer, with who made it, and buttons for another one or to make it the background. |
| `what does https://example.com say?` | What the page says. The next question can be about it too, and two links are compared. |
| `copy that` | The last answer, ready to paste. Selecting with the mouse works too. |
| `why is my computer slow?` | Real figures, what was busy earlier, what makes this computer slow in general, and one question to narrow it down. `what's running` shows the list. |
| `back up the system` | A snapshot of programs, updates and settings, to go back to when an update breaks something. `back up my files` puts your own files on another drive. No AI can touch either. |
| `add bread to my shopping list` | A plain text file in Documents. Timers, time in other cities and units work too. |
| `tidy up my downloads` | Sorted into folders by kind, and `undo` puts it all back. |
| `i deleted a file by accident` | What's in the trash, newest first. Pick one and it's back. |
| `find the budget from last week` | Files, by name and date. |
| `what's taking up space` | The biggest folders. |
| `what's using port 8080` | It looks and tells you. |
| `df -h`, then `which one is nearly full?` | An answer from what was just printed, with the command it stands in. |
| `install vlc` | Shows the exact command, then asks. |
| *a command fails* → `what went wrong?` | The real error in plain words, and a fix to approve. |
| `what does tar -xzf a.tgz do?` | Each part explained, and whether it is safe. |
| `show me what you ran` | The commands. Or `always show commands`, or `never`. |
| `what does this window say?` | Asks if it may look, then reads the text in front of you. |
| `my sister's birthday is May 4` | Paco remembers, and says so. |
| `import my chats` | Reads a chat export from Claude or ChatGPT in your Downloads, so Paco knows what was said before TalkOS. `forget my old chats` takes it all out again. |
| `remove the clock`, `bring it back`, `move it to the right` | "It" is what you were just talking about: a piece of the desktop, a window, a file, the music or a setting. |
| `remember Low Tide is a band from Cork` | Kept, and known in every chat after this one. A name he can't place gets "I don't know", not a story. |
| `stay out of my letters folder`, `only read in my documents` | Each folder is Never, Read only or Read and change. The folder Private is always closed to Paco, and Ubuntu itself sees to that. |
| `when I say reboot, just lock the screen` | Your word, your meaning. Everyday phrases work from the start, and each of them is yours to change, take out or put back. |
| `play some music` | A line stands over the chat with pause, next, mute, hide and close. `hide the player` and `bring the player back` work too. |
| `think harder about this` | One answer with more thought from the model on your computer. `set thinking to high` keeps it that way, `low` is quicker. |
| A click on the taco, `Paste and prompt` | A slim line opens over what you are doing, with what you copied in it. You stay where you are, and the taco shows whether he is working, done or needs you. |
| `private chat` | A chat that is never written down, and gone when you end it. |
| `how long do you keep my chats?` | Until you delete them. |
| `what do you store?` | Every place, with sizes. |
| `delete my data` | Ten boxes to tick, from chats to settings. It runs in Bash and asks for your password. |
| `export my data` | The same boxes, copied into a plain folder on your desktop. |

---

# What you can count on

- **You control your data.** Everything TalkOS keeps is listed when you ask, stays on your computer, and can be deleted for good, one fact at a time or all at once.
- **Local by default.** Nothing goes to the cloud unless you turn it on. Then it gets what an answer needs: the chat you are in, what a command shows, a file you ask about. Secrets and names are taken out, and every word that was sent is on record. What TalkOS knows about you and your older chats don't go along by themselves: when something in there would help, it shows you what and asks, and a switch lets them go along for good. Your Private folder, closed folders and private chats never do. A switch makes it ask before each time.
- **No tracking.** There is no telemetry of any kind.
- **You stay in charge without clicking yes all day.** What can be undone just happens, and `undo` takes it back. A bigger job takes one yes. Losing data asks every time. Commands that could wreck the system are refused.
- **It can be heard as well as seen.** Ubuntu's screen reader reads the window: answers, questions, every button, the settings and what you type. A password is asked for by name and never read. The window follows the desktop's large text and high contrast, and all of it works with the keyboard: Tab goes to every button and back to the line, Enter presses it.
- **It looks only when asked.** Seeing your screen is off until you allow it. It reads text, takes no pictures and keeps nothing.
- **Honest answers.** Every reply says what answered it (built in, local model or cloud), how long it took and which evidence it used.
- **Quiet by default.** Paco speaks out loud only after `talk to me`, and `be quiet` stops him mid-sentence. His voice has a volume of its own, apart from the music: `talk louder`, `voice at 50`. The microphone stays off and nothing needs it.

---

# How it works

```text
 The window (Super) ─┐
 talkos in a terminal ├─ private socket ─ talkosd ─ Assistant
 failed commands ────┘                               │
       rules → facts → written answers → search → local model → cloud (if on)
```

The cheapest step that can answer does. Most requests never reach a model, which is why they take milliseconds.

| Folder | What it holds |
| --- | --- |
| `talkos-core` | The assistant: understanding, safety, explaining, memory, search |
| `talkos-service` | `talkosd`, the background service, and `talkos`, the command line |
| `talkos-overlay` | The window behind the quick key |
| `talkos-shell` | The original shell, with voice and slash commands |
| `llm/ollama`, `llm/cloud` | The clients for local and cloud models |
| `talkos-skills-runtime` | The Python skills runtime |
| `packaging` | The Ubuntu package, the desktop extension, and a script for a bootable stick |

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) has the longer version, and [docs/ADDING-A-SKILL.md](docs/ADDING-A-SKILL.md) shows how to teach TalkOS something new.

---

# Showing it to people

[docs/DEMO.md](docs/DEMO.md) is a five-minute script that works offline. `talkos --fresh` resets between runs.

`packaging/image/build-image.sh` makes a USB stick image that starts straight into TalkOS and forgets everything at a restart.

---

# Status

Early and experimental. It is tested on Ubuntu 24.04 and 26.04 with GNOME. It needs Rust 1.88 or newer to build. Speaking to TalkOS (the microphone) is the weakest part and lives only in the original shell. Other desktops can be added behind one trait.

# Contributing

You are welcome here. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Good first contributions are in [docs/ADDING-A-SKILL.md](docs/ADDING-A-SKILL.md): a new everyday phrase, a command recipe, or an error TalkOS should recognise. None of them needs a model or a graphics card.

# License

Apache 2.0. See [LICENSE](LICENSE). TalkOS is an independent project and is not affiliated with or endorsed by Canonical. Ubuntu is a trademark of Canonical Ltd.
