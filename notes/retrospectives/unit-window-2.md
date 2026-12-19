# Retrospective: unit-window w02, the edit-in-place test helpers moved into each crate's `common`

Last verified at commit `dc7fd1b50949ccddc0222c6cb06b8267d9138cb3`.

The task moved the helpers that five wolf-core and two wolf-gnome edit-in-place test files copied into `crates/wolf-core/tests/common/mod.rs` and `crates/wolf-gnome/tests/common/mod.rs`, carrying [edit-in-place-4](edit-in-place-4.md) recommendation 3, [edit-in-place-5](edit-in-place-5.md) recommendation 2 and [edit-in-place-6](edit-in-place-6.md) recommendation 6. It took two rounds: review 1 rejected plan 1 for one same-body pair it left copied, and plan 2 moved it as `edit_in`. Every gate run passed on both workers.

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $7.16 | 92    | 17.2    |
| `test-writer-1`      | $0.53 | 14    | 1.5     |
| `coder-1`            | $1.14 | 40    | 12.1    |
| `technical-writer-1` | $0.60 | 18    | 1.2     |
| `reviewer-1`         | $2.13 | 31    | 4.7     |
| `architect-2`        | $2.83 | 52    | 7.7     |
| `test-writer-2`      | $0.46 | 11    | 1.4     |
| `coder-2`            | $0.70 | 20    | 5.3     |
| `technical-writer-2` | $0.48 | 11    | 1.0     |
| `reviewer-2`         | $2.06 | 36    | 3.2     |

The total is $18.09. The second round, from `architect-2` to `reviewer-2`, is $6.53 of it, 36%.

## What went well

- **A plan that carries its diff made the move cheap to apply and to check.** Plan 1's `~~~diff test-writer` block is 1,397 lines, and `test-writer-1` applied it with `tools/plan-diff.sh extract` for $0.53 in 1.5 minutes. Review 1 §1 and review 2 §1 each re-extracted the plan's diffs onto an archive of the landed tree and found no difference from `HEAD`, so conformance took no reading of hunks (measured: both reviews).
- **`shared_helpers_check.sh` made "a new copy fails" a static falsifier.** H3 and H4 appended empty copies of each moved name to a scratch tree and read one `FAIL:` line per name, with no build (measured: review 2 §4, 9 and 5 lines). Keep the lint's rule that a file with `mod common;` never redefines a `common` name: it is what made plan 2 delete `pane_model_targets.rs`'s copy and rename `saved_tab.rs`'s variant without a dispute.
- **The tests README settled every naming question.** Its rule that "a helper with another contract takes another name" decided `pane_edit_mode` for the `mode_of` clash and `edit_path_in` for `saved_tab.rs` (measured: plan 1 Decisions, plan 2 Decisions, review 2 §5). No agent argued a name.
- **`wolf_nvim_test` compiles `tests/common/mod.rs` into every real-Neovim target.** No `BUILD.bazel` wiring changed, and a `static` in `common` is one lock per binary for free (measured: plan 1 Test plan V3, review 1 §3). H1 showed the lock is load-bearing, with 14 of 32 cases failing under a lock that locks nothing.
- **Harness edits lived in the Linux snapshot alone.** H1, H2 and V1's "before" list edited or restored files only inside a `regina on linux -- sh -c` command, so the worktree was never dirtied, and round 2 reused round 1's "before" list from `coder-1`'s command log instead of rebuilding it (measured: plan 2 Test plan V1).

## What did not go well

- **Review 1 rejected plan 1 for a same-body pair under two names, a round trip of $6.53.** `open_other` in `edit_in_place_page.rs` and `edit_in` in `file_open_placement.rs` had one body, which the task asked to move. Plan 1 intersected `fn` name lists and compared bodies only for the names found (measured: plan 1 Decisions; review 1 §2.1). The only copy check, `tools/lint/shared_helpers_check.sh`, matches names against `common`, so it cannot see a copy under another name; [prep-3](prep-3.md) and [session-e-1](session-e-1.md) found the same limit.
- **Three agents wrote the same body-hash probe by hand, and two disagreed.** `reviewer-1`, `architect-2` and `reviewer-2` each normalised every `fn`'s own name away and hashed the bodies with a script of their own (measured: review 1 §2.1, plan 2 "How the bodies were compared", review 2 §2). Plan 2's script kept `&C` and `&WolfCore` apart, so it reported `leaf_index` but missed `written`, which review 2's script found (measured: review 2, first retrospective note).
- **Five identical comments in `crates/wolf-core/BUILD.bazel` went stale through review 1.** Each said "every case holds the file's lock on the setting", which plan 1 made false when the lock left the file. `architect-1` searched for "file's lock" only in `*.md` (measured: its transcript), so plan 1 missed them, review 1 did not flag them, and `architect-2` found and fixed all five in `coder-2`'s diff. The fact is kept five times beside the test files that state it.
- **Copies outside the task's sites remain, and nothing stops the next one.** `written` and `leaf_index` have the same bodies in `edit_in_place_saved.rs` and `saved_tab.rs`, which also declare an equal `STORE_FLUSH` (review 2, first note). The alias `type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>)` is in all five wolf-core sites and `pane_model_layout.rs`, and `shared-helpers` covers only `fn`s (review 1, first note; review 2, second note).
- **`technical-writer-2` ran with nothing to change, for $0.48.** Plan 2 said "The technical writer has nothing to change", but the flow sends every pass of the implementation gate to the writer. This is the flow's shape, and the cost is small; no recommendation.
- **Plan 2 predicted a grep against the wrong tree.** Its Documentation section said `git grep -c -w -E 'open_other|edit_in'` hits `saved_tab.rs`, which held only before the rename it planned (review 2, third note). It was harmless, and nothing in the repository invited it.

The notes pass did not run: review 1 rejected, and review 2 approved with no minor notes, so no owner had a note and no `check-*-notes` state ran. Every review note above is under `### Notes for the retrospective`.

## Recommendations

1. **Add a same-body check for test helpers under `tools/lint/`.** Hash every column-0 non-test `fn` of `crates/*/tests/*.rs` with its own name and its core type (`C: CoreApi`, `&WolfCore`) normalised away, and print each group spanning two files. Plan 1 would have found `open_other`/`edit_in` and saved the $6.53 round, and the three hand-written probes, one of which missed `written`, would have been one command. Run it as a report first; making it a gate with an allowlist is a design call, as [prep-3](prep-3.md) found for its own copies.
2. **Move `written`, `leaf_index` and `STORE_FLUSH` into `crates/wolf-core/tests/common/mod.rs`, and delete the copies in `edit_in_place_saved.rs` and `saved_tab.rs`.** Review 2 names them as the next helpers a saved-tab test will copy, and the w03 to w10 tasks of this request each add edit-in-place tests. Once in `common`, `shared-helpers` fails a third copy.
3. **Cover `type` aliases in `shared_helpers_check.sh`, and move `Panes<C>` into wolf-core's `common`.** Six files hold the same alias today (review 1, first note), and the lint's `rust_names` reads only `pub fn` and `pub use`. Whether an alias belongs in `common` is the design call review 1 leaves open.
4. **State the size reason of the five edit-in-place targets once in `crates/wolf-core/BUILD.bazel`.** One comment above the contiguous `edit_in_place_*` and `file_open_placement` stanzas, linking the tests README's process-global-state convention, would have left one line for plan 1 to miss instead of five. That this would have been caught is a guess: plan 1's grep would still have needed to search `BUILD.bazel`.
