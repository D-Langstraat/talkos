# A five-minute demo

Everything here works with no network and no microphone. A small model on the computer reads what you type, so have it installed and let it answer once before anyone comes. The exact orders below also work without one.

## Before

```bash
talkos --fresh
mkdir -p ~/Documents && echo "Book the room. Bring the laptop." > ~/Documents/notes.txt
```

`--fresh` clears chats, facts and logs, and asks for the password first. Settings and models stay. Then type `take your own desktop`, if TalkOS is still a window among the others. From then on it has the desktop in the middle, web pages have the one on its left, and everything else opens on a usual one on its right. Open one terminal there and leave it on the screen.

To show an update without a network, fetch it the evening before and install nothing until the show:

```bash
sudo apt-get update && sudo apt-get upgrade --download-only -y && apt list --upgradable
```

If that lists nothing, leave the update out.

## The script

1. **One key.** Tap the Super key. The first time, Paco says who he is and asks what to call you, so give a name. Then type `open files`. The file manager opens on the usual desktop, and Super goes back to Paco. Super once more, or the arrow at the right, and the files are there again: what you ask takes no room from your work.

2. **It understands you, you don't learn its syntax.** Super again: `whats taking up space`, then `make everything dark`, then `undo`. Then a chain about one thing: `remove the clock`, `bring it back`, `move it to the right`.

3. **The one people remember.** In the plain terminal, type a command with a typo:

   ```bash
   cat Documents/notse.txt
   ```

   Press Super and ask `what went wrong?`. Nothing is copied or pasted: Paco has seen it from his own desktop, names the real mistake on this machine and offers the fix. Press **Yes**.

4. **It knows the computer it is on.** Ask `am i admin?`, then `install cowsay`. It shows the exact command and waits. Press **No**.

   With updates downloaded beforehand: `update apps`, **Yes**, the password in Paco's own line. He counts along, says in Ubuntu's own numbers what came of it, and offers to clean up what nothing needs anymore. Then ask `was the update successful?`.

5. **A whole job in one sentence.** `make folders for the last 25 years, each with q1 to q4, and the months of each quarter in them`. One yes makes all of them, and `undo` takes them away.

6. **It asks when it should.** `for work I need files, calculator and text editor`, then `open my work apps every day at 8`. It asks about weekends. Then `it's time for work`.

7. **It remembers like a friend.** Say `my flight is on Friday`, then `no, my flight is on Sunday`. Close the window, open it again and ask `when is my flight?`.

8. **With a model.** Type `df -h`, then ask `which one is nearly full?`. He answers from what was just printed. Then ask something open, like `why does a full disk make a computer slow?`. Try it beforehand on the computer you'll show it on, because a computer without a graphics card can take a while. The line at the bottom says which model answered, and that it was local.

9. **It is yours.** `what do you store?` lists every place. `how long do you keep my chats?`, then `delete my data`: tick a box, and it asks for the password.

## If something goes wrong

- The window doesn't open: `talkos --check` says which part isn't ready. `talkos` in the terminal does everything the window does.
- A model answer is slow: go on talking. The exact orders come at once, everything in your own words takes a few seconds.
- Someone wants to see it as a window: `go back to being a window`, and `take your own desktop` brings the three back.
- Start over at any time with `talkos --fresh`.
