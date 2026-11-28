# Retrospective: share the integration-test helpers of wolf-core, wolf-ffi and wolf-gnome

Last verified at commit `58216a621e53d752c3171f267e87d8768e69b074`.

The task carried out recommendation 1 of [followups-2](followups-2.md). It moved the copied test helpers into the `tests/common/mod.rs` of wolf-core and wolf-ffi, moved `deescape` and the state-isolation re-exec harness into `crates/wolf-test-support/src/reexec.rs`, shared one ink mask through `crates/wolf-gnome/tests/smoke_headless/ink.rs`, and corrected the `qa!` and `self_sigkill` claims. Plan 1 was the only plan, every gate passed on its first run on both workers, and review 1 approved with two comment notes.

The eight invocations cost about $28.40. `architect-1` alone was $12.72 (132 turns, 28 minutes), then `test-writer-1` $6.03, `reviewer-1` $3.79, `technical-writer-1` $2.63 and `coder-1` $2.45. The notes pass, `test-writer-2`, `coder-2` and `technical-writer-2`, cost $0.78 together.

## What went well

- **`wolf-test-support` and the existing wiring took the new shared code without a build change.**
  - It is the one crate all three suites reach, and `//crates/wolf-test-support:wolf_test_support` globs `src/**/*.rs`, so `reexec.rs` was built with no edit.
  - Every wolf-core and wolf-ffi `rust_test` already lists `tests/common/mod.rs` and `wolf_test_support`. Plan 1 §2 established this by reading, and review 1 §3 confirmed that no `BUILD.bazel` needed a change.
- **Plan 1 bounded a 69-file sweep by rules and checks, not by sites.**
  - D3 defined the shared set by name, and checks A to E were `git grep` patterns with their expected output. `test-writer-1` ran each one and reported its result.
  - Check D found two items the plan had not foreseen: an identical `channel_distance` in `smoke_headless/preview.rs` and a `type Rgb8` in `terminal_paint.rs`. Check C found five stale "Mirrors …" references to consts and files that no longer exist.
  - This is the opposite of the site-by-site plan that [retro-fixes-5](retro-fixes-5.md) found drifting, and nothing had to be re-planned.
- **`regina on linux -- sh -c '<edit> && …'` let falsifiers break shared test files without a local edit.** Plan 1 D7 used it for C1a to C1d, C2a and C5a, whose edits are to test files the coder may not write. `coder-1` took a checksum of each target before and after, and every ID in the plan got its own red, as review 1 §4 checked.
- **Type-checking against stubs gave a green first gate.**
  - `test-writer-1` ran Linux `cargo clippy --workspace --all-targets` with throwaway stubs of plan 1 §3.4's signatures appended to `wolf-test-support`'s `lib.rs` inside the command. It pruned the unused imports and consts that the runs reported.
  - It then proved the green run compiled the test targets by injecting a type error into `ink.rs` and wolf-ffi's `common/mod.rs`.
  - The first implementation gate passed on both workers. This is recommendation 1 of [close-commands-2-4](close-commands-2-4.md) at work.
- **`assert_reads_every_module` in `smoke_headless/main.rs` made a layout choice decidable by reading.** It maps every `mod <name>;` line to `smoke_headless/<name>.rs`, so plan 1 D5 could tell that a `#[path]` module declared in `main.rs` would fail it. That led to the `scrub_lists.rs` precedent: a plain `mod ink;` in `main.rs`, and `#[path]` only in `symbols_fallback.rs`.

## What did not go well

- **The plan cost most of the task because nothing records or limits the copies.**
  - The request counted 10 `ex_command` copies and 12 files with "Copy of" helpers. The duplicate finder `architect-1` wrote, which hashes every `fn` body under `crates/wolf-ffi/tests`, found 26 `char_key`, 21 `enter_key` and 24 `send_ex_command` definitions, the last in 3 variants.
  - Each variant had to be read to decide whether it kept the same contract, which is how D1 folded `send_ex` into `ex_command` and how D3 kept `history.rs`'s `wait_for_active_win`. The result was a 46 KB plan, patched five times after it was first written.
  - No check stops a new test file from copying a helper again. The task's own "done" condition, two `git grep` lines, is that check, run once.
- **Many copies are still there, by the plan's bound.**
  - D3 kept out every helper that no "Copy of" line names. `wait_for_window_count` is still defined in 7 wolf-ffi test files and `frame_text` 9 times in 3 variants, and `ranked_snapshot`, `rows_ending_with` and `wait_for_preview_active` 3 times each.
  - D11 kept out `crates/wolf-gnome/tests/mouse_nvim.rs`'s `send_ex_command`, `char_key` and `enter_key`.
  - Review 1, in its notes for the retrospective, adds `cmdline_pum.rs::start_core_in` (a copy of `common::start_core_at`), `multi_window.rs::wait_attached` (a renamed `wait_for_attach`) and `file_search_bounds.rs`'s block copied from `file_search.rs`.
- **Plan 1 §3.3 dictated the wording that review 1 note 2 rejected.** It told the test writer that `ink.rs`'s `//!` doc says "the ink mask both symbols tests measure with", and `test-writer-1` wrote it so. `CLAUDE.md` forbids a comment that counts its users, and no lint checks that rule. This is the pattern of recommendation 1 of [cleanup-3](cleanup-3.md), come up again: a plan's suggested wording is not checked against the rules that bind it.
- **Review 1 note 1 was one false fact kept in two places.**
  - At the base, `crates/wolf-core/tests/README.md`'s `cmdline_pum.rs` entry and `start_core_in`'s `///` doc both said that no `common` helper lets a test choose nvim's cwd, which `common::start_core_at` does.
  - Plan 1 §5 had the technical writer cut the README clause but did not give the doc comment to the test writer. `technical-writer-1` saw the doc and left it, because the file was not its own.
  - The fix was one line, and it cost a review note and $0.29 in `test-writer-2`.
- **The notes pass ran gates that Regina ran next.** `coder-2` had no note of its own and still ran `./gates.sh` on macOS ($0.22), and `technical-writer-2` ran the documentation gate ($0.27), just before the gate states ran them on both workers. This is recommendation 3 of [regina-cleanup-1](regina-cleanup-1.md) and recommendation 4 of [cleanup-3](cleanup-3.md), come up again.
- **The two state-isolation guards share a harness but not its precondition.**
  - Plan 1's C3b expected the edit that trips wolf-ffi's guard to trip wolf-gnome's. It gave a green run: wolf-gnome's parent calls `common::require_nvim_bin()`, which runs no `ensure_hermetic_state_dir`, while wolf-ffi's goes through `nvim_bin_or_skip` and does (`crates/wolf-test-support/src/resolve.rs`).
  - So `run_child`'s `.env_remove("WOLF_STATE_DIR")` is unexercised by wolf-gnome's guard under the gate. `coder-1` needed an extra Linux run with an exported `WOLF_STATE_DIR` to get its red. Review 1 lists it among its notes for the retrospective, and `technical-writer-1` recorded it in the wolf-gnome `state_isolation.rs` Gotchas.
- **The commit messages misattribute the test writer's work.** Commit `aabe4bf`, `coder: Share the re-exec harness and deescape; publish WOLF_RG_BIN once`, holds the 69 test files of `test-writer-1` beside the coder's three. Commit `58216a6`, `coder: Notes pass: no note of review 1 names the coder`, holds the two edits of `test-writer-2`, so `git log` on `ink.rs` says a change was none. [sidebar-toggles-1](sidebar-toggles-1.md) found the same grouping.
- **The review range held three earlier tasks.** The base this task was given, `0f92851`, comes before cleanup-1 to cleanup-3, so `git diff <base>` shows their `specs/`, `flake.nix` and `crates/wolf-gnome/src` edits. `reviewer-1` separated them by `git log`, and review 1 lists it among its notes for the retrospective.
- **One self-inflicted rework.** A scripted Python replacement of `coder-1`'s matched an empty slice and corrupted `crates/wolf-test-support/src/resolve.rs`. It rewrote the file from `HEAD` and redid the change with the Edit tool, which its definition already says to use for Rust, so nothing in the repository invited it.

## Recommendations

1. **Share the copies that the plan left out**, the same way. Start with `wait_for_window_count` (7 wolf-ffi test files) and the three `frame_text` variants, then `ranked_snapshot`, `rows_ending_with` and `wait_for_preview_active`. Add `cmdline_pum.rs::start_core_in`, `multi_window.rs::wait_attached` and `file_search_bounds.rs`'s copied block from review 1's notes for the retrospective. A future task that fixes one of them would otherwise meet the drift that cost followups-2 its round.
2. **Gate the shared helpers against new copies.**
   - Add a `tools/lint` check on the model of `wolf_gnome_wording_check.sh` and its allowlist. It fails when a name the `common` modules define, such as `ex_command`, `self_sigkill`, `send_ex_command`, `char_key`, `enter_key`, `live_windows` or `wait_for_attach`, is defined as a `fn` in another file under `crates/wolf-core/tests/` or `crates/wolf-ffi/tests/`.
   - Allowlist the different contracts that plan 1 kept: `history.rs`'s `wait_for_active_win` and `file_search_rescan.rs`'s `send_ex`. Wire it into `gates.sh` on both workers.
   - `char_key` reached 26 copies with nothing to stop it, and counting the copies was most of `architect-1`'s $12.72.
3. **Check a plan's dictated comment wording against `CLAUDE.md`'s comment rules.** This extends recommendation 1 of [cleanup-3](cleanup-3.md). In `.claude/skills/regina/agents/architect.md`, where a plan gives wording for a comment or doc, add that the wording must pass the comment rules as well, the rule against counting users among them. It would have saved review 1 note 2.
4. **When a plan cuts a false claim from a README, have it search for the same claim in code.** In `architect.md`, beside the documentation section of the plan, say to `git grep` the source and test docs for the claim, and to give each hit to its file's owner. Plan 1 §5 cut the README clause about `start_core_in` and left its doc comment, which became review 1 note 1.
5. **Give a notes pass with no note of its own no gate run.** This is recommendation 3 of [regina-cleanup-1](regina-cleanup-1.md), come up again: `coder-2` and `technical-writer-2` spent $0.49 on gates that Regina ran next.
6. **Decide whether wolf-gnome's guard runs the state-dir funnel** (review 1, notes for the retrospective). Having its parent call `ensure_hermetic_state_dir`, as wolf-ffi's does through `nvim_bin_or_skip`, would make `run_child`'s `.env_remove("WOLF_STATE_DIR")` load-bearing in both guards. C3b would then be the plain falsifier the plan expected, without `coder-1`'s extra run.
7. **Commit each agent's files under its own message.** Where Regina commits after an implementation gate, commit the test writer's files with the test writer's message, or join the two messages. That would make `git log` on `ink.rs` and the 69 swept files name their author, as [sidebar-toggles-1](sidebar-toggles-1.md) also found.
8. **Name the task's own start in the reviewer's mechanics** (review 1, notes for the retrospective). In a later task of a request, give the commit that the previous task ended on beside the request's base, so that `reviewer-1` would not have had to separate cleanup-1 to cleanup-3 from this task by `git log`.
