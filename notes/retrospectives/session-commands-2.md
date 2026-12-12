# Retrospective: another machine's recent folders in the macOS palette

Last verified at commit `136ed7862e8c79b17dcfff3114536d3cd2c64dab`.

The task gave the macOS command palette GNOME's `Open Recent Folder: <machine>:<path>` rows. `wolf_core::rank_palette` takes `&[RecentFolder]`, `PaletteRow` carries `machine`, `FfiCommandRow::machine()` crosses the bridge, and `PaletteSeam.recentOpen(machine:path:)` chooses between Open Folder and Open Remote Folder for both the palette and File › Open Recent. GNOME's `recent_key` and `recent_action` went, and its `palette_action_for` reads the row's machine.

It ran straight through: one invocation of each agent, both gates passing on both workers at their first run, and review 1 approving with no note to fix and none for the retrospective. So no notes pass ran, and none of `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` ran.

The five invocations cost $18.24 and took about 56 minutes from the architect's prompt to this one (measured: `result` records and prompt times). `architect-1` cost $11.30 (132 turns, 21.2 minutes), `test-writer-1` $1.32 (27 turns), `coder-1` $1.81 (44 turns), `technical-writer-1` $0.94 (23 turns) and `reviewer-1` $2.87 (46 turns). The implementation gate took about 15 minutes, from `coder-1`'s output to `technical-writer-1`'s prompt.

## What went well

- **The plan's diff blocks again made every agent after the architect cheap.** `test-writer-1`, `coder-1` and `technical-writer-1` each applied their block of plan 1 with `tools/plan-diff.sh extract` and `git apply`, exit 0, with no hand edit after it (measured: their reports). Review 1 §1 found all 29 planned files byte-identical to what landed. The agents after the architect cost $6.94 together.
- **`build.md`'s "Compiling a scratch Rust probe" settled a lint before any agent met it.** `architect-1` ran the pinned `clippy-driver` on a scratch file and saw `type_complexity` fail a five-field tuple and pass a four-field one, so `palette_rank.rs`'s `open_recent_fields` was drafted under the limit (plan 1, "Lint considerations"; measured: transcript). [fixes-6](fixes-6.md) lost a round to the same lint.
- **The test writer compiled its tests against the planned code on Linux.** `test-writer-1` fed the plan's `coder` block into one `regina on linux` command and ran `cargo clippy --workspace --all-targets -- -D warnings` over every target, smokes included, exit 0 (measured: its report). The macOS side used a temporary Swift stub of `PaletteSeam.recentOpen`, deleted after.
- **One core field replaced a parser on each side.** The instructions asked for shared work over a Swift copy, and a row that carries its machine let GNOME drop `recent_key` and `recent_action` with no label or MRU key changing (review 1 §1, §2). No FFI discriminant was added, so the three-kind tables needed no edit.

## What did not go well

- **Nothing invited rework.** No rejection, failed gate, discrepancy or dispute happened. The architect was 62% of the cost, in line with [regina-land-session-commands](regina-land-session-commands.md)'s 61%: about 8 of its 21.2 minutes went to reading sources and 13 to drafting in a scratch tree and cutting the diffs (measured: transcript times).
- **One signature change touched five smoke files that only build a fixture.** `rank_palette` and `palette_rows` came to take `&[RecentFolder]`, so `close_tab.rs`, `close_window.rs`, `editor.rs`, `new_tab.rs` and `open_folder.rs` in `crates/wolf-gnome/tests/smoke_headless/` each gained the same four-line `RecentFolder { machine: None, … }` literal, and no assertion changed (plan 1, test writer list). `palette_rank.rs` and GNOME's in-source tests each gained a helper for the same construction. `RecentFolder` has no constructor, and 18 literals of it sit across `crates/` at `HEAD`.
- **`rustfmt_files.fix` cannot fix the architect's scratch tree.** It refuses a file outside the checkout without `--check`, as `tools/lint/README.md` says, and the architect drafts outside the checkout. `architect-1` met the refusal on GNOME's `palette.rs` and applied rustfmt's `--check` output to `palette.rs` and `palette_rank.rs` by hand in Python edits (measured: transcript, 01:25 to 01:28). It cost a few minutes, not a round.
- **The falsifier driver was written again.** `coder-1` wrote its own `fals.sh` to run 13 reds from plan 1's table, which took about three minutes (measured: transcript times 01:41 to 01:44). That is [session-b-1](session-b-1.md) recommendation 3, the shared falsifier driver, come up again, as it did in [regina-land-session-commands](regina-land-session-commands.md).
- **`crates/wolf-ffi/src/README.md` now sits near the instructions' cap.** It ended at 13,369 bytes, 131 under 13,500 (`technical-writer-1`'s report). It joins the two front-end source READMEs that [regina-land-session-commands](regina-land-session-commands.md) recommendation 4 names.

## Recommendations

1. **Give `RecentFolder` constructors.** In `crates/wolf-core/src/recent_dirs.rs`, add `RecentFolder::local(path)` and `RecentFolder::remote(machine, path)`, and use them in the five smoke premise helpers, `palette_rank.rs`'s `folder` and GNOME's in-source `local`. Each of those sites would have been a one-line edit in this task, and a later field added to `RecentFolder` would touch the constructors rather than 18 literals; the saving is a guess.
2. **Let `rustfmt_files.fix` fix a scratch tree.** In `tools/lint/rustfmt_files.sh`, accept a `--root <dir>` that replaces the checkout as the allowed root, so the architect's drafted tree can be formatted in place. It would have spared `architect-1` its hand edits of rustfmt's output; the cost was minutes.
3. **Build the shared falsifier driver.** This is [session-b-1](session-b-1.md) recommendation 3, which came up again here.
4. **Make room in the source READMEs near 13,500 bytes.** This is [regina-land-session-commands](regina-land-session-commands.md) recommendation 4, come up again, now with `crates/wolf-ffi/src/README.md` beside the two front-end READMEs.
