# Retrospective: one `wolf_nvim_test` macro for the real-Neovim `rust_test`s

Last verified at commit `25abd1a18c41869915ca8b56b93cfbba7287df7c`.

The task carried out recommendation 1 of [round-4-3](round-4-3.md), which [fixes-1](fixes-1.md), [regina-land-terminfo-2](regina-land-terminfo-2.md) and [regina-land-toast](regina-land-toast.md) had each raised again. It added `crates/wolf-test-support/defs.bzl` and turned the 53 real-Neovim targets of `crates/wolf-core/BUILD.bazel` and the 41 of `crates/wolf-ffi/BUILD.bazel` into `wolf_nvim_test` calls under the same names. The two BUILD files lost about 2,300 lines net. Plan 1 was the only plan, both gates passed on their first run on both workers, and review 1 approved with no fix asked.

The four invocations cost about $11.08: `architect-1` $5.58 (61 turns, 17 minutes), `reviewer-1` $2.35, `coder-1` $1.91 and `technical-writer-1` $1.24. There was no round trip, so nothing below is rework.

## What went well

- **The base targets had one shape, so the conversion was a script with assertions.** Plan 1's Decisions established by an `ast` parse that a target lists `//bazel/nvim:nvim_tree` exactly when it lists `tests/common/mod.rs`, with the same `srcs` and `crate_root` pattern. `coder-1` converted both files with a scratch script that asserted that shape and stopped on any comment it could not classify, and none was left over.
- **`bazel query --output=build` made the conversion checkable attribute by attribute.**
  - Plan 1 §4 V2 compared the evaluated rules before and after, parsed as Starlark with Python `ast`. `coder-1`'s run printed exactly the three allowed differences: `WOLF_NVIM_BIN` and three crate labels on wolf-ffi's 41 targets, and an explicit `medium` on `terminal_terminfo`.
  - F2 showed V2 can fail: blanking `env_inherit = ["HOME"]` gave a fourth difference for `swap_recovery`.
  - This guards the failure the test run cannot see, a wolf-ffi test that loses a tree and skips while it still passes.
- **`$(rootpath)` turns a missing runfile into an analysis error.** Dropping `init.lua` from the macro's `data` failed exactly the 53 and 41 macro targets at analysis, with `label '//runtime/nvim:init.lua' in $(location) expression is not a declared prerequisite`, while the 23 and 7 headless targets passed (F1a, F1b). `coder-1` compared the failed set with the macro names by `cmp`, so the falsifier also proved that no real-Neovim target was left off the macro.
- **`wolf-test-support` already had a lint glob for `.bzl` files.** Its `comment_srcs()` covers `**/*.bzl`, so `defs.bzl` reached doc-lint with no wiring (plan 1 §8).

## What did not go well

- **The plan was half the cost, spent measuring what the BUILD files did not say.**
  - The instructions gave 76 and 48 targets, which is every `rust_test` of the two crates. `architect-1` had to write an `ast` classifier to find the 53 and 41 real-Neovim ones and the two crates' differences in `env` and `deps` (plan 1 D1).
  - It then read `rules_rust`'s `expand_dict_value_locations` and crate_universe's generated `crates.bzl` from the Bazel cache, to settle `all_crate_deps(normal = True)` and to predict F1's analysis failure.
  - The 3,000 lines of copied stanzas were the cause, and this task removed them, so this recommends nothing.
- **`timeout` is not on the macOS worker.** `architect-1` wrapped its first `bazel query` in `timeout 500` with stderr sent to `/dev/null`, which printed zero lines, and only the rerun showed `command not found: timeout`. It cost two calls. The command ran outside `nix develop`, so adding coreutils to the flake would not have helped, and nothing in the repository invited it.
- **Review 1's notes for the retrospective are all unfixed.** The review approved outright, so no notes pass ran. The notes are the recommendations below, by number: 1 is review 1 note 4, 2 is note 1, 3 is note 2, 4 is note 3 and 5 is note 5.
- **The review range held four earlier tasks again.** The base, `0f92851`, comes before cleanup-1 to cleanup-4, and review 1 opens by separating this task's two commits from `560385d` by `git log`. This is recommendation 8 of [cleanup-4](cleanup-4.md), come up again.
- **Nothing checks that a real-Neovim test file uses the macro.** `notes/wolf-ffi-decisions.md` says a real-Neovim test declared as a plain `rust_test` skips silently on the Bazel host. Review 1 §1 checked by a scratch script that every `tests/*.rs` with `mod common;` is a `wolf_nvim_test`, and nothing will repeat that check for the next test file.

## Recommendations

1. **Name `wolf_nvim_test` in the test writer's definitions.** The Rust bullet at `.claude/agents/test-writer.md` line 54 and `.claude/skills/regina/agents/test-writer.md` line 112 still says to add a `rust_test` "mirroring a sibling" and restates the set of runfiles, env and tag. It should name the macro and link `crates/wolf-test-support/README.md#defsbzl`. The two bullets are copies of each other, so they are edited together, or one should link the other.
2. **Settle a file at a crate root in `CLAUDE.md`.** It says a `crates/<crate>/README.md` has no per-file entries and that a source directory's README has one per file. `crates/wolf-test-support/README.md` is both and now holds the first `####` entry in a crate-root README, as both `technical-writer-1` and review 1 raised. Only the user can say which rule wins, or that a `.bzl` file never sits at a crate root.
3. **Correct the Headless bullets of both tests READMEs.** Line 15 of `crates/wolf-core/tests/README.md` says a headless target has no `data` and no env, but `wolf_command` stages `:wolf` and sets `WOLF_TEST_WOLF_BIN`. Line 15 of `crates/wolf-ffi/tests/README.md` says no tag, but `open_requests` carries `no-sandbox`. Both predate this task; fixing them means deciding whether "Declare it by kind" gets a third kind.
4. **Rewrite line 13 of `notes/wolf-core-decisions.md`.** "Every wolf-core and wolf-ffi Bazel test links it" is false for the headless targets that do not use the harness. It could say that every real-Neovim Bazel test links `wolf-test-support` through `wolf_nvim_test`.
5. **Mark T5 of `notes/recommendations-2026-11-27.md` as partly done.** Its "No Bazel macro" half is this task, and its rows still give 124 hand-written stanzas. The Swift `srcs` lists and the wolf-ffi harness half are still open. Recommendation 1 of [round-4-3](round-4-3.md) is now carried out, and so are its repeats in [fixes-1](fixes-1.md), [regina-land-terminfo-2](regina-land-terminfo-2.md) and [regina-land-toast](regina-land-toast.md).
6. **Gate the macro's use.** Add a `tools/lint` check, on the model of `wolf_gnome_wording_check.sh`, that fails when a `crates/wolf-core/tests/*.rs` or `crates/wolf-ffi/tests/*.rs` file with `mod common;` has no `wolf_nvim_test(name = "<stem>")` in its crate's `BUILD.bazel`, or one without it has. Wire it into `gates.sh` on both workers, since it reads text and needs no Bazel. It turns review 1 §1's one-off script into a check, and it closes the silent-skip case that `notes/wolf-ffi-decisions.md` names.
7. **Name the task's own start in the reviewer's mechanics.** This is recommendation 8 of [cleanup-4](cleanup-4.md), come up again. It would spare the next reviewer separating earlier tasks' commits by `git log`.
