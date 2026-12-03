# Retrospective: guard the `wolf.sqlite` heal so it deletes only the file it found unusable

Last verified at commit `9cf11e78c60afa6588cc108db7a4b9079aa9812c`.

The task made both heal sites in `crates/wolf-core/src/db.rs`, `open_or_heal` and `Table::with_conn`, delete `wolf.sqlite` only while the path still names the device and inode that the failing connection opened. It added the race test `a_second_heal_keeps_the_file_the_first_heal_made` to `crates/wolf-core/tests/db.rs`, and the section `## The heal guard` to `notes/wolf-core-decisions.md`. There was no round trip: both gates exited 0 on both workers on their first run, and review 1 approved it.

The five invocations cost about $9.30 over about 51 minutes: `architect-1` $4.40 (43 turns, 17 min), `test-writer-1` $0.93, `coder-1` $1.64 (45 turns, 22 min), `technical-writer-1` $0.65 and `reviewer-1` $1.68.

## What went well

- **A recommendation that four reports repeated finally landed.** [application-state-1](application-state-1.md) recommendation 6 asked for this guard, and [application-state-4](application-state-4.md), [application-state-5](application-state-5.md) and [application-state-6](application-state-6.md) carried it forward. The task instructions named all four reports, the line to change and the falsifier, so plan 1 needed no second round. A cleanup round can mark that recommendation done.
- **The existing heal test was a template and a falsifier.** `a_file_that_is_not_a_database_is_replaced` in `tests/db.rs` gave the new test its doc-comment style and its `GARBAGE_LEN` constant. Plan 1 §4 reused it as H2, which shows that `open_or_heal` removes files only through `remove_unusable`. `tests/db.rs` was already the `rust_test` `//crates/wolf-core:db`, so no `BUILD.bazel` changed.
- **`markdown_check.sh --entry-words` gave the plan exact budgets.** `architect-1` measured the `db.rs` entries at 250 of 250 and 225 of 250 words, and plan 1 §5 named what to cut. `technical-writer-1` landed at 241 and 232 words, and the documentation gate passed on its first run.
- **`regina on linux` let the coder measure the plan's premises before writing code.** `coder-1` ran the new test on the base code on both workers, and both failed at step 6 with the path naming another inode. That measured P1 to P3, which `architect-1` had only read in SQLite's C source.

## What did not go well

- **macOS clippy missed a lint that Linux clippy fails on, and it cost a second run of both gates.**
  - `coder-1` started `./gates.sh` on both workers at once. The Linux run failed `clippy::result_large_err` on `OpenFailure`, and the macOS run passed the same code. The coder boxed the field and reran both gates, about 8 minutes of a 22-minute invocation (its remote commands 4 and 6).
  - `MODULE.bazel` pins Rust 1.85.0 for Bazel, while `flake.nix` takes the latest stable, so the two platforms run different clippies (review 1, note 2). [round-3-5](round-3-5.md) met the same split with `clippy::chunks_exact_to_as_chunks`.
  - `tools/lint/README.md` § Caveats has a "Two rustfmts" bullet that names Linux as the judge, but no such bullet for clippy. Plan 1 §8 wrote "clippy runs with `-D warnings` on both platforms", as if one run stood for both.
- **No Bazel target lints integration tests.** `rust_clippy` `:clippy_core` in `tools/lint/BUILD.bazel` covers only `//crates/wolf-core:wolf` and `:wolf_core`. `test-writer-1` found this and ran `cargo clippy --all-targets` on Linux, the only clippy that reached `tests/db.rs`. Neither `tools/lint/README.md` nor `build.md` says it.
- **The architect searched four places for SQLite's source before downloading it.** `architect-1` looked in the Linux worker's cargo registry, across its filesystem and in the Bazel output base, which a task's first build leaves cold, and then fetched `libsqlite3-sys-0.28.0.crate` from crates.io. That took about ten commands of 43. The four premises it read there all held, so no rework followed.
- **The inode-reuse window that review 1 note 1 describes is open.** `connect` records the id it reads before `Connection::open`. If the path is swapped between that read and the open, nothing holds the recorded inode open, so the claim that the descriptor "keeps the inode allocated" fails for that connection. That claim is in `remove_unusable`'s doc and in `notes/wolf-core/layout-and-state.md` § The heal guard. The chain needs two heals and inode reuse, and the plan chose the read order deliberately.
- **A falsifier loop produced build errors rather than reds.** `coder-1` first looped with `set -- $x`, which zsh does not split, so each edit wrote `if  {`. Its system prompt already says to use `${=var}`, and the coder caught it from the output. Nothing in the repository invited it, so there is no recommendation for it.

## Recommendations

1. **Name Linux clippy as the judge, and say what macOS clippy leaves out.**
   - In `tools/lint/README.md` § Caveats, beside "Two rustfmts", add a "Two clippies" bullet. Bazel's clippy is Rust 1.85.0 and lints only the library and binary targets, while Linux's gate runs the flake's newer clippy with `--all-targets`.
   - In `.claude/skills/regina/agents/coder.md`, whose example is `cargo clippy -p wolf-gnome --all-targets`, say to run it for every changed crate before the first `./gates.sh`, since a green macOS clippy proves nothing on Linux.
   - That would have saved `coder-1` about 8 minutes, and it would have let plan 1 §8 foresee `result_large_err`.
2. **Decide on reading the id both before and after the open** (review 1, note 1). In `connect` in `crates/wolf-core/src/db.rs`, record the id only when the two reads agree, and `None` otherwise, which skips the removal. That makes the "keeps the inode allocated" claim hold for every connection. It changes behaviour and `notes/wolf-core/layout-and-state.md` § The heal guard, so it needs a task that opens both.
3. **Say where to read the bundled SQLite source.** In `notes/wolf-core/layout-and-state.md` § The heal guard, which cites `databaseIsUnmoved` in the bundled 3.45.0, add that the source is `libsqlite3-sys-0.28.0/sqlite3/sqlite3.c` in that crate's archive on crates.io, not in any worker's cache. The next agent checking a premise would save the search `architect-1` made.
