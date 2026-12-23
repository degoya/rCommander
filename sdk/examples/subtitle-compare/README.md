# Subtitle compare: an example of a compare plugin

A complete plugin of the kind `compare` to read, run and take apart. It compares two SubRip
subtitle files (`.srt`) by what they hold: one new subtitle is one change, although every number
after it differs, and a file shifted by two seconds is a file of moved subtitles, not of rewritten
lines.

## Try it

From the root of rCommander's repository:

```bash
scripts/check-sdk-scaffold.sh subtitle-compare
```

This leaves `target/sdk-examples/subtitle-compare.rcplug`, signed with a key made for this one run.
In rCommander, install it under Settings, Plugins. Then write two small files, compare them by
content and choose the Structure view:

```text
1
00:00:01,000 --> 00:00:03,000
The tide is late.

2
00:00:04,000 --> 00:00:06,000
So is the ferry.
```

Change a word in the second one, give a subtitle another time, add a third, and leave out a time
altogether: that last one shows a notice. A click on a change jumps to its line in both files.

## Read it

Read the files in this order:

1. `manifest.toml` - what the plugin is, the extension it compares and the largest file it wants.
   It asks for nothing else: a compare plugin reaches the two files and no more.
2. `src/types.rs` - the contract's shapes as plain Rust.
3. `src/srt.rs` - the format: blocks up to an empty line, each with its times. A block without a
   readable time is remembered by its line, not guessed at.
4. `src/lib.rs` - the comparison:
   - `changes` pairs the cues of both files in three rounds, the surest first: the same text at the
     same time, the same text elsewhere (`moved`), another text at the same time (`changed`). What
     is alone after that was added or removed.
   - `Found::written` says what changed: the `column` is `text`, `time` or `end`, the values are
     what the person reads, the lines are where a click goes.
   - `compare` counts every change, lists the first 10 000 and sets `truncated` when there are
     more. A longer list would be refused as a whole.
5. `src/guest.rs` - reads both files in windows of 1 MiB, asks between two windows whether the
   person has moved on, and translates the answer. Compiled for `wasm32` only.
6. `src/srt_tests.rs` and `src/lib_tests.rs` - the tests, on plain text.

## Refusal or notice

- A **failure** ends the comparison and leaves the person with the line diff: a file that is not
  UTF-8 text, and one with lines and not one subtitle. An empty file is neither - it has no
  subtitles yet.
- A **notice** comes with the answer: some blocks could not be read, how many, and the first one's
  line. One notice for all of them, with a code per file, so that a translation never has to put
  the word "old" or "new" into a sentence.

Each code starts with the plugin's id, and its text is in `locales/`.

## Make it yours

Do not copy this folder; it is a member of rCommander's workspace. `rcommander plugin new --type
compare --out <folder>` writes a crate of your own, with its own id, key and copy of the contract.
Then replace `src/srt.rs` with your format: the pairing in `src/lib.rs` works for anything that has
a place and a text.

Licence: MIT.
