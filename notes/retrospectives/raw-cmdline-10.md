# Retrospective: merge `main` into `regina/land/raw-cmdline` (`raw-cmdline`, task 10)

Last verified at commit `eaf1e72147ee25838487ca3f4c13d493ee14fa59`.

The task merged `main`, at `3808562b`, into the land branch and was to change nothing else. Regina's merge left 95 conflicted paths. The flow took 14 invocations, three plans and two reviews, for $81.07 and about 223 minutes of agent time by the `result` records.

By invocation: `coder-1` $19.76, `architect-1` $13.44, `test-writer-1` $8.96, `coder-2` $11.49, `architect-2` $7.28, `test-writer-2` $1.43, `coder-3` $1.85, `technical-writer-1` $4.47, `reviewer-1` $6.11, `architect-3` $1.87, `coder-4` $0.78, `technical-writer-2` $0.45, `reviewer-2` $2.76 and `technical-writer-3` $0.42. There were three round trips, `coder-1`'s, `coder-2`'s and `reviewer-1`'s rejections, and no failed gate, discrepancy or resume.

## What went well

- **Plan 2's diffs made its round cheap.** `tools/plan-diff.sh extract plan-2.md … | git apply` exited 0 for `test-writer-2` and `coder-3` (their reports), which cost $1.43 and $1.85. Plan 1 carried no diff, since its edits went into files that still held markers, and `coder-2` applied K1 to K14 by hand for $11.49 and 63 minutes (measured: `plan-diff.sh` printed `FAIL: … has no closed ~~~diff coder block`).
- **`exit_bands_do_not_overlap` made the exit-code collision a static finding.** `coder-1` reported the overlapping bands before any smoke ran, and `coder-2`'s reds C8a and C8b showed that the guard with `SHARED_EXIT_BANDS` fails an unlisted overlap and a stale pair (its report).
- **`doc-lint`'s `md-anchor` named every anchor `main`'s heading rename broke.** `architect-1`'s run with `--skip-doc-anchor` printed exactly the three findings plan 1 gave as K14, so no anchor surfaced at a gate.
- **`//tools/lint:shared_helpers` caught two helpers redefined across branches.** The land branch moved `Panes` and `written` into `crates/wolf-core/tests/common/mod.rs`, and `main`'s `pane_model_move.rs` and `file_search_rescan.rs` defined their own (`coder-2`'s report, item 5).
- **File-local test IDs made renumbering a local edit.** Plan 1 T1's `git grep` found no `DG` ID cited outside `preview_dom.rs`, and `coder-1` moved the land branch's P, K and D IDs within their files alone (its report).
- **`regina on linux` kept reds and a candidate fix off the workspace.** `coder-2` measured the clamp exemption there, and C8a, C8b, C10b and C14a ran there with the local file's checksum unchanged (the coder reports).
- **Every gate passed on its first run.** Implementation runs 1 and 2 and documentation runs 1 to 3 exited 0 on both workers.

## What did not go well

**Round trip 1: `coder-1` rejected on six design questions (adds `architect-1`, $13.44).** The two branches had built rival designs of the preview's typing path, GNOME's full-load tracking, front matter's parse and the smoke exit bands (`coder-1`'s report). Nothing in the repository invited it: a merge of two redesigns of one feature needs a decision, and all 86 resolutions `coder-1` made stood (plan 1 D7).

**Regina's merge writes two-way markers.** `coder-1` rebuilt diff3 copies of all 95 paths from the index stages with `git merge-file -p --diff3 --diff-algorithm=histogram` before resolving any, and left diff3 markers in the nine it could not resolve, which `architect-1` then read (measured: `coder-1`'s report, and `git config merge.conflictstyle` printed nothing at its fifth call).

**Round trip 2: `coder-2` rejected on a run-time collision and four test files (adds `architect-2`, `test-writer-2` and `coder-3`, $10.56).** `main`'s scroll-rows clamp in `runtime/nvim/init.lua`, which did not conflict, scrolled edit-in-place windows off the range the land branch's refit pins. It failed four wolf-core `edit_in_place_*` targets on macOS and the smokes SL8, FR9 and SH2 on Linux (`coder-2`'s report). The four test files were `markdown_front_matter.rs`, `markdown_patch.rs` against `main`'s new `links*` fixtures, `EditInPlacePageTests.swift` and the `shared_helpers` pair.

- **Plan 1 was written without a whole-suite run on the merged tree.** `coder-1` ran 18 chosen wolf-core and wolf-ffi targets (its report), not `edit_in_place_click`, `_frames`, `_incsearch`, `_presentation`, `markdown_patch` or `//tools/lint:shared_helpers`. Those build from wolf-core alone, and none of `coder-2`'s edits touched what failed them, so they would have failed at `coder-1` and put the clamp in plan 1 (a guess: not run then). Review 1's note 4 makes the same point.
- **`--config=lint` compiles no Swift.** `coder-2`'s `bazel build --config=lint --keep_going … //crates/wolf-macos/...` exited 0 while `WolfMacOSTests` and the app's `presentPageFrames` did not compile, and only its gate run showed it (measured: its report; `.bazelrc` sets `build:lint --output_groups=clippy_checks,rustfmt_checks`). `build.md`'s lint section says the config runs clippy and rustfmt over every Rust target, and says nothing of what it skips.
- **One comparison bypassed its file's helper.** T18 made `assert_renders_as_its_fence` strip unit tags, but `a_document_of_only_front_matter_renders_its_fence` calls `strip_markers` itself, so it kept comparing unit tags (measured: plan 2's T22 diff).

**Round trip 3: `reviewer-1` rejected for finding E1 (adds `architect-3`, `coder-4`, `technical-writer-2` and `reviewer-2`, $5.86).** `test-writer-1` changed `assertMatchesCoresBody` and GNOME's `READ_SCRIPT` to strip the cell's probe, a comparison PP2 to PP6 and GP2 to GP6 share, and reasoned that C6a still trips (its departure 1). C6a's red is GP3's alone, so PP2 and GP2, materially changed, had no red. The reviewer's definition rejects such a test and the test writer's asks it to name no test a helper change reaches (measured: both system prompts), and nothing in the code invited it.

**A merge's own change is not `git diff <landed>`.** That diff holds all of `main`'s work, 372 files, and both reviewers rebuilt Git's automatic merge with `git merge-tree --write-tree` in a scratch clone to see the 130 files the agents wrote (reviews 1 and 2, "How I read it"). The mechanics every agent ran under call the diff from the landed commit "this task's own change", which a merge task makes false.

**The Linux snapshot lacks the land branch.** To tell a regression from a land-branch failure, `coder-2` wrote a 9 MB `git diff --binary` to an untracked file and rebuilt the land tree under `target/landtree` remotely (measured: its report and its calls 104 to 108).

**The merge landed over the size limits.** At `eaf1e721`, `specs/markdown-stylesheet.md` is 50,762 bytes, over the 50,000-byte ceiling, seven READMEs are over 15 KB and `notes/crates-wolf-core-src-markdown-decisions.md` is 34,988 bytes (measured with `wc -c`; review 1 note 1). No gate saw it: `tools/lint/markdown_size_check.sh` measures against `HEAD`, which is `main` while the merge is pending and the merge commit after it (measured: `architect-1`'s run printed no findings; review 1 note 2). Any later task that grows the spec by one byte now fails `markdown-size`.

**The smoke exit-code space is used up.** `architect-1` measured that the base left 27 codes free, of which `main` took 26 and the land branch 27, so 13 band pairs now share codes (plan 1 D5). This is [in-place-rest-24](in-place-rest-24.md) recommendation 5, [flakes-and-followups-7](flakes-and-followups-7.md) recommendation 2 and [preview-themes-11](preview-themes-11.md) recommendation 1, come up again.

**A plan's claim became a wrong note.** Plan 1 D2 said the two GNOME trackers "cannot disagree", and `technical-writer-1` wrote that into `notes/crates-wolf-gnome-src-preview-decisions.md`. Review 1 §5 called the note accurate though its own §2 named the web-process end where they do disagree, and review 2 caught it. That the writer took an unmeasured decision sentence for a fact is a guess.

**Review 1's note 3 stays unfixed.** After a web-process end during a full load, `FullLoad` stays in flight with no test, since the task forbade new tests (plan 3 D11).

**The notes pass.** The coder and the test writer had no note and no invocation, and `check-implementation-notes` skipped its gate, so `technical-writer-3`'s turn names `reviewer` with `reason: passed`. The technical writer fixed its one note for $0.42. `check-documentation-notes` ran documentation run 3, which exited 0 on both workers.

## Recommendations

1. **Bring the merged documents under their limits, the spec first.** Trim or split `specs/markdown-stylesheet.md` under 50,000 bytes, then the seven READMEs plan 1 D4 lists and the markdown decisions file, as plan 1's follow-ups say. Until the spec shrinks, any task that adds a sentence to it fails `markdown-size`.
2. **Measure a merge against both parents in `tools/lint/markdown_size_check.sh`.** When `MERGE_HEAD` exists or `HEAD` has two parents, fail a file over its limit that is over it in neither parent, as review 1's note 2 asks. It would have failed this merge's spec at `coder-1`, when a split was still the merge's own work.
3. **Free smoke exit codes in `crates/wolf-gnome/tests/smoke_headless/main.rs`.** This is [flakes-and-followups-7](flakes-and-followups-7.md) recommendation 2 again, now with no free code left and 13 shared pairs. Without it the next scenario with its own failure codes can only add to `SHARED_EXIT_BANDS`.
4. **Have the coder run every suite that compiles before a merge's first rejection.** In the coder definition's `reason: conflicted` bullet, ask for `bazel test //crates/wolf-core/... //crates/wolf-ffi/... //tools/lint/...` on the merged tree once those crates build, with the failures in the report. It would likely have put the clamp, PA2 and `shared_helpers` into plan 1, saving `architect-2`'s $7.28 round.
5. **Say in `build.md`'s lint section that `--config=lint` compiles no Swift.** Name `bazel build //crates/wolf-macos:WolfMacOSTests` as the Swift compile check. `coder-2` took a green lint build for a compiling Swift tree and learned otherwise from a gate run.
6. **Have Regina's merge write diff3 markers.** Running its merge with `-c merge.conflictStyle=zdiff3` would have spared `coder-1` rebuilding all 95 paths from the index stages, and every later reader the same rebuild.
7. **Name a merge task's own change in the mechanics.** For a task whose merge conflicted, give the tree of `git merge-tree --write-tree <base> <landed>` as the base of the task's diff, and hold the land commit in the Linux snapshot. Both reviewers rebuilt that tree, and `coder-2` shipped a 9 MB diff to get the land tree remotely.
8. **Have the test writer name each test a changed helper reaches.** In the test writer's definition, a departure that changes what a shared assertion helper compares lists every test that calls it, so that each gets an ID and a red. This is review 2's note, and it would have saved round trip 3's $5.86.
