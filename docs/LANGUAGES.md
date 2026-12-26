# The words of TalkOS

Everything TalkOS says is in one folder per language, `talkos-core/lang/en` for English:

- `says.toml`: its sentences
- `paco.toml`: what Paco answers about himself
- `system.toml`: what TalkOS is and how it works
- `hears.toml`: how people say what it can do

English is complete. Another language may have holes, and then the English sentence is shown.

TalkOS speaks the language of the system. "Speak Spanish" chooses another one, and "speak the system's language" goes back.

## Hearing something

The code knows each request by one English sentence, like "make the volume quieter". English has its own grammar in the code on top of that, so it needs no model. In another language a request is found by its meaning: what someone says is compared with the ways in `hears.toml`, and with how they said it before. A few ways for each line are enough. This needs a model for meanings that reads that language; `nomic-embed-text` only reads English well.

## Saying something

```rust
Reply::say(t!("clock.is_back"))
Reply::say(t!("files.moved", count = n, folder = name))
```

- One entry is one whole sentence. Never put a sentence together from pieces: other languages have another order.
- What changes is a `{slot}` with a name.
- With a `count`, an entry can have a text for each kind of number: `moved = { one = "Moved a file.", other = "Moved {count} files." }`
- `none` is for zero, where "no files" is better than "0 files".
- A space at the start of an entry means it is added to a sentence before it. Keep it.
- What is sent to the language model stays in the code, in English. So does what a button says for the person (`"hide the dock"`): that is a name for an ability, and not shown.

## A new language

1. Copy the folder `en` to, for example, `es` and put the sentences in that language. Leave out what isn't done yet.
2. Add it to `LANGUAGES` in `talkos-core/src/core/lang.rs`, and the rule for its numbers to `kind` if it differs.
3. `cargo test -p talkos-core --test language` says if a slot is missing or an entry isn't in English.

## The test that keeps it this way

`still_in_the_code.tsv` counts the sentences that are still in the code, for each file. The test fails when a file gets more of them. After moving some, `UPDATE_THE_LIST=1 cargo test -p talkos-core --test language` writes the shorter list.
