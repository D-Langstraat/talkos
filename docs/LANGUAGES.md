# The words of TalkOS

Everything TalkOS says is in one file per language: `talkos-core/lang/en.toml`. English is complete. Another language may have holes, and then the English sentence is shown.

## Saying something

```rust
Reply::say(t!("clock.is_back"))
Reply::say(t!("files.moved", count = n, folder = name))
```

- One entry is one whole sentence. Never put a sentence together from pieces: other languages have another order.
- What changes is a `{slot}` with a name.
- With a `count`, an entry can have a text for each kind of number: `moved = { one = "Moved a file.", other = "Moved {count} files." }`
- A space at the start of an entry means it is added to a sentence before it. Keep it.
- What is sent to the language model stays in the code, in English. So does what a button says for the person (`"hide the dock"`): that is a name for an ability, and not shown.

## A new language

1. Copy `en.toml` to, for example, `es.toml` and put the sentences in that language. Leave out what isn't done yet.
2. Add the file to `FILES` in `talkos-core/src/core/lang.rs`, and the rule for its numbers to `kind` if it differs.
3. `cargo test -p talkos-core --test language` says if a slot is missing or an entry isn't in English.

## The test that keeps it this way

`still_in_the_code.tsv` counts the sentences that are still in the code, for each file. The test fails when a file gets more of them. After moving some, `UPDATE_THE_LIST=1 cargo test -p talkos-core --test language` writes the shorter list.
