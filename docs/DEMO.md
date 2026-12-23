# A five-minute demo

Everything here works with no network and no microphone. Steps 1 to 5 need no model.

## Before

```bash
talkos --fresh --yes
mkdir -p ~/Documents && echo "Book the room. Bring the laptop." > ~/Documents/notes.txt
```

`--fresh` clears chats, facts and logs. Settings and models stay. Then open one terminal and leave it on the screen.

## The script

1. **One key.** Press Super+Space and type `open files`. The window steps aside and the file manager is there.

2. **It understands you, you don't learn its syntax.** Super+Space again: `whats taking up space`, then `make it dark`.

3. **The one people remember.** In the plain terminal, type a command with a typo:

   ```bash
   cat Documents/notse.txt
   ```

   Press Super+Space and ask `what went wrong?`. Paco names the real mistake on this machine and offers the fix. Press **Yes**.

4. **It knows the computer it is on.** Ask `am i admin?`, then `install cowsay`. It shows the exact command and waits. Press **No**.

5. **It remembers like a friend.** Say `my flight is on Friday`, then `no, my flight is on Sunday`. Close the window, open it again and ask `when is my flight?`.

6. **With a model.** Ask something open, like `why does a full disk make a computer slow?`. The line at the bottom says which model answered, and that it was local.

7. **It is yours.** `what do you store?` lists every place. `nuke everything`, then `confirm`.

## If something goes wrong

- The window doesn't open: `talkos --check` says which part isn't ready. `talkos` in the terminal does everything the window does.
- A model answer is slow: go on talking. Steps 1 to 5 don't use one.
- Start over at any time with `talkos --fresh --yes`.
