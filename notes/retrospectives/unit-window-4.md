# Retrospective: unit-window w04, the refit and the frame it sends

Last verified at commit `68792af7ecd3036527e276364b9c22fabe07f8aa`.

The task gave `runtime/nvim/init.lua` the refit, which pins a listed window's view to its active range and sends `wolf_refit`. It gave core `Snapshot.in_place_frames`, published at the flush that carries the frame's rows, and raised `PROTOCOL_VERSION` to 16. It took three plans: `coder-1` rejected plan 1 with four test disputes, and then the Linux leg of the first implementation gate failed on two GNOME smokes. Review 1 approved with nothing to fix, so no notes pass ran.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $21.03 | 157   | 45.3    |
| `test-writer-1`      | $6.21  | 71    | 15.2    |
| `coder-1`            | $3.47  | 54    | 17.9    |
| `architect-2`        | $4.55  | 54    | 11.6    |
| `test-writer-2`      | $0.55  | 11    | 1.3     |
| `coder-2`            | $1.49  | 32    | 11.5    |
| `architect-3`        | $4.48  | 57    | 9.2     |
| `test-writer-3`      | $0.64  | 14    | 4.1     |
| `coder-3`            | $0.79  | 20    | 4.8     |
| `technical-writer-1` | $1.62  | 35    | 2.4     |
| `reviewer-1`         | $8.95  | 60    | 10.1    |

The total is $53.78 over about 2 hours 35 minutes, of which the three architects are 56%. The two round trips added $12.50: $6.59 for the rejection and $5.91 for the failed gate, plus a second run of the implementation gate on both workers.

## What went well

- **The plan's coder diff applied and compiled, and the review checked it line for line.** `coder-1` applied plan 1's diff of 11 files with `tools/plan-diff.sh extract … coder | git apply`, and needed one fix in it. `reviewer-1` compared the plan's `+` and `-` lines with the tree. Drafting on a scratch tree, which [unit-window-3](unit-window-3.md) also credits, kept the code from being written twice.
- **Earlier recommendations reached the plan.** Plan 1 decision 10 gave the test writer the `PROTOCOL_VERSION` line, as [edit-in-place-6](edit-in-place-6.md) recommendation 1 asked. Decision 3 measured `2GOx<Esc>` and settled the `O` question of [unit-window-3](unit-window-3.md) recommendation 3, which W8 now tests. The module doc of `edit_in_place_frames.rs` names its probes and never the plan, as that report's recommendation 2 asked.
- **The GNOME smoke's printed readings made its failure cheap to diagnose.** `edit_in_place_page.rs` prints R3's lines and P1's OCR text, so `architect-3` read `R3 [809, 809]` and the lines above the view straight from the Linux gate log. It traced both failures to the pin in 9 minutes, with no rerun of its own.
- **`notes/known-flakes.md` turned a red macOS gate into a rerun.** `coder-2`'s first gate run failed `session_server` at `session_server.rs:861` and four `file_search_rescan` cases. Both matched recorded signatures, so it ran the gate again instead of rejecting, and `technical-writer-1` added the dates to both entries.
- **`wolf_nvim_test` and w02's shared `common` kept the wiring cheap.** The new target is one stanza in `crates/wolf-core/BUILD.bazel`. `test-writer-1` moved `feed`, `HOLD` and `RELEASE` into `crates/wolf-core/tests/common/mod.rs` rather than copy them, and `shared_helpers_check.sh` reported every helper name clean.

## What did not go well

**`coder-1` rejected plan 1, a round trip of $6.59 and about 25 minutes.** It added `architect-2`, `test-writer-2` and `coder-2`, though `coder-2`'s gate run would have been spent anyway. Each cause below was measured by `coder-1` on both workers unless it is marked as a guess.

- **D1, a prose expectation that `linebreak` broke.** Plan 1's W1 expected grid row 0 to start with `alpha one` after a wrap, but `runtime/nvim/init.lua` sets `linebreak`, so row 0 reads `alpha`. Plan 1 measured that each edit refits in one flush, but not the rows' text. Nothing in the repository invited it.
- **D2, a frame from the window's first buffer.** Before `edit_in`, the first pane's window shows buffer 1, which is listed in place, takes a table of one unit and so has a correct frame. The row check of W2 and W4 compared that frame's empty grid with the fixture. Neither `edit_in`'s doc nor `crates/wolf-core/tests/README.md` says what the window shows before it; that a sentence there would have prevented this is a guess.
- **D3, a falsifier whose prediction was not measured.** Plan 1 predicted that C2a, which refits only the current window on `TextChanged`, turns W9 red. An insertion above B's top line fires `WinScrolled` for B, which refits it anyway. `architect-2` measured an insertion inside B's range that fires none, and W9 gained that step. Nothing in the repository invited it.
- **D4, a helper that a resync heals.** Under C21a the client's digest disagreed, a resync healed it, and `poll_states_match` in `crates/wolf-core/tests/common/mod.rs` then matched, so W12 stayed green. W12 now asserts `client.divergences() == 0` by hand. `session_replica.rs` calls the same helper with no divergence check, so its cases may pass on a replica that folds a record wrongly; that is a guess, not measured.
- **A bug in the plan's diff.** The `scrolloff` writes of `wolf_set_in_place` fire its own `OptionSet` handler, so a listed window recorded `0` as its own value, and W5 failed. Plan 1 decision 8 had measured only a typed `:set`. `coder-1` fixed it, and plan 2 decision 5 kept the fix.
- **The test writer ran no test against the coder's diff.** `test-writer-1` applied plan 1's coder diff in the Linux snapshot for clippy and, as plan 1's implementation order said, ran no test. D1 and D2 fail on correct code every time, so one run there would have shown them a step earlier. D3 and D4 need the falsifiers, so the round trip would have stood, and I recommend nothing for it.

**The Linux implementation gate failed on two GNOME smokes, a round trip of $5.91 and about 40 minutes.** It added `architect-3`, `test-writer-3`, `coder-3` and a second gate run on both workers, which ended about 10 minutes after `coder-3` (measured: the files' times). Both failures in `crates/wolf-gnome/tests/smoke_headless/edit_in_place_page.rs` are the pin the task asks for: EP6 assumed a plain grid starting at line 1, and R3 a top line other than the cursor's (plan 3, decisions 1 and 2). The fix was to the scenarios alone.

- **No agent ran those smokes before the gate.** `architect-1` listed the edit-in-place smokes with a `git grep` over `crates/wolf-gnome/tests/smoke_headless/*.rs` (measured: its transcript), but plan 1 named only wolf-core suites for the coder, and the macOS gate cannot build wolf-gnome. `coder-3` ran each smoke on Linux in about 50 seconds. That a run after `coder-1`'s apply would have caught both inside plan 1's round trip is a guess, resting on plan 3's finding that the pin alone fails them.
- **The UI-client probe was hand-written twice.** `architect-1` wrote a msgpack client that attaches a UI as core does and logs notifications and redraw events in order. `architect-2` wrote another for D3, after grepping `tools/nvim-probe.lua` for `nvim_ui_attach` and finding none (measured: both transcripts). This is [session-b-15](session-b-15.md) recommendation 1 and [harness-2-1](harness-2-1.md) recommendation 4, come up again; how much of `architect-1`'s $21.03 it took is not measured.
- **`specs/architecture.md` is 5 bytes under the 50,000-byte limit.** This task took it from 49,808 to 49,995 bytes (measured: `wc -c` at `371f1040` and `HEAD`). Plan 1 decision 11 drafted to the byte and told the coder that "any added word risks the warning". [unit-window-3](unit-window-3.md) recommendation 1 asked for room before w04, and no task of this request has carried it, which is for whoever writes the request's task files.
- **Two known macOS flakes failed one gate run together.** `coder-2` ran the implementation gate twice because `session_server` and `file_search_rescan` failed in its first run (measured: its report). Both are recorded in `notes/known-flakes.md` with no fix.

Review 1 listed five notes for the retrospective. The review approved without a notes pass, so the flow went from the reviewer to this report: no owner ran, and neither `check-implementation-notes`, `check-implementation-notes-last` nor `check-documentation-notes` ran. All five stand unfixed:

- While a completion menu is open in Insert mode, Neovim fires only `TextChangedP`, which the refit does not listen to, so a frame's `rows` can lag the grid. It is unmeasured.
- W13 has never been seen red after the restart: C5b trips at `start_on`, before the SIGKILL, and a fresh Neovim reloading the file reaches the same tick, so a frame kept across `reset_snapshot` would pass.
- W5 types `:set scrolloff=3`, which leaves the local value at `-1`, so deleting the `OptionSet` handler's record passes every test. The spec's typed `:setlocal` case is untested.
- The row check covers W2 and W4 only, not W1's edits, which the task's "In every snapshot these steps publish" also covers.
- A defect in the landed work: the known-gap paragraph of `notes/wolf-core/preview.md` names only a typed `:edit`, but every buffer switch whose `wolf_windows` report is scheduled shares it, `wolf_switch_buffer` and the history moves included.

## Recommendations

1. **Run the front-end smokes of a changed feature on Linux before the gate.** In `.claude/skills/regina/agents/architect.md`, have a plan that changes what `runtime/nvim/init.lua` draws or where its view sits list the `crates/wolf-gnome/tests/smoke_headless/` scenarios driving that feature, and have the coder run them with `cargo test -p wolf-gnome --test smoke_headless -- --exact …` after its apply. `architect-1` had already found `edit_in_place_page.rs`; the run costs about a minute a smoke, against the $5.91 and 40 minutes of plan 3's round trip.
2. **Make `poll_states_match` fail when the client resynced.** In `crates/wolf-core/tests/common/mod.rs`, have it take the client and fail when `divergences()` is above zero, and drop W12's hand-written assertion. D4 shows that the helper alone passes a replica that diverged and was healed, which left C21a green; `session_replica.rs` would gain the check for free.
3. **Say what the first window shows before `edit_in`.** In `edit_in`'s doc comment in `crates/wolf-core/tests/common/mod.rs`, state that with the edit-in-place setting on, the window shows buffer 1 in place, with a table of one unit and a frame, so a check over published snapshots filters by buffer. D2 was this, and w05 to w08 record frames too.
4. **Give `tools/nvim-probe.sh` a UI mode.** This is [session-b-15](session-b-15.md) recommendation 1, come up again, with two hand-written clients in this task alone. A step that attaches with core's options and logs notifications and redraw events in arrival order would have answered plan 1's flush questions and plan 2's D3.
5. **Make room in `specs/architecture.md` before w05.** This is [unit-window-3](unit-window-3.md) recommendation 1, come up again with 5 bytes of headroom; the next task to add a sentence fails `markdown_size_check.sh` or cuts text it was not planned to cut.
6. **Carry review 1's notes into w05 to w08.** Widen the known-gap paragraph of `notes/wolf-core/preview.md` to every scheduled buffer switch, and measure `TextChangedP` before w07 and w08 read `rows`. Give W13 a falsifier that keeps `in_place_frames` across `reset_snapshot`, and give W5 a typed `:setlocal scrolloff=5` read back after the flip to plain.
