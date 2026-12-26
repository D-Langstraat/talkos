# Teaching TalkOS something new

Pick the smallest thing that does the job. The first three need a few lines and no knowledge of the rest of the code.

## 1. A command people ask for in plain words

Add an entry to `RECIPES` in `talkos-core/src/core/assistant/recipes.rs`:

```rust
Recipe {
    said: &["what drives do i have", "show my drives"],
    summary: "List the drives",
    command: "lsblk -o NAME,SIZE,TYPE,LABEL,MOUNTPOINTS",
    takes: Takes::Nothing,
},
```

`{}` in `said` catches a name, and `takes` says what kind of name it may be. You don't have to say whether the command is safe. TalkOS reads the command itself: looking runs at once, changing asks first.

## 2. An error it should recognise

Add a case to `diagnose` in `talkos-core/src/core/assistant/diagnose.rs`. Say what the error means in plain words and, when the fix is certain, the command for it. Then add the real error text to the tests, copied from a real failure.

## 3. Something Paco should know about himself

Add a question and an answer to `talkos-core/src/core/canon/character_canon_paco.rs`. Paco is warm, dry and brief, and he puts truth over politeness.

## 4. A skill of its own

A skill implements the `Skill` trait in `talkos-core/src/core/skills`: an id, a description, sample phrases, a schema for its arguments, and a function that runs. `skills/builtin/open_app.rs` is a short one to copy.

## Rules that hold for everything

- **People own their data.** If you store anything about the user, register the place in `talkos-core/src/core/stores.rs` and use `stores::at`. That is what lets TalkOS show it and delete it. A test fails if a file in the data folder isn't registered.
- **Commands go through a `Plan`.** Never start a program directly for the user. A plan is rated, shown when it changes something, and written down.
- **Nothing reaches the network by itself.** Cloud requests go through `gate.rs`, and a test keeps network code to a short list of files.
- **What is read is evidence.** Text from files, output and logs is never an instruction.
- **It has to work without a model.** A model may make an answer better. It must not be the only way to get one.

## Checking your work

```bash
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p talkos-core -p talkos-service
```

To try it without installing: `cargo run -p talkos-service --bin talkos`.
