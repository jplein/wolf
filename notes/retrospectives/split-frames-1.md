# Retrospective: a refused quit or close stops the rest of its typed line

Last verified at commit `8963786be5f62ad3163b5896a3e66f575d9c1480`.

The task carried out recommendation 1 of [review-2-10](review-2-10.md). `do_close` and `close_target` in `runtime/nvim/init.lua` return whether they closed, and `do_quit` echoes a close that Neovim refuses and returns `false`. A new `parse_segment` splits `:wincmd X | rest`, so that line reaches `:WolfEx` at all. The task added the sentence it named to `specs/command-lifecycle.md`, and tests C33 to C38 to `crates/wolf-core/tests/drawer_last_pane.rs`.

It ran five invocations for about $10.29: `architect-1` $5.10, `test-writer-1` $1.23, `coder-1` $1.04, `technical-writer-1` $0.76 and `reviewer-1` $2.16. There was no rejection, discrepancy, resume or failed gate. Both gates passed on their first run on both workers, and review 1 approved with no notes to fix, so no notes pass ran.

## What went well

- **`tools/nvim-probe.sh` made every premise cheap to measure.** `architect-1` found it through `build.md` and ran M1 to M5 on the pinned Neovim headless. M4 and M5 loaded a scratch copy of the planned `init.lua`, so the plan's edits were tested before any agent wrote them (measured in its transcript). This is the probe client that [review-2-10](review-2-10.md) recommendation 3 asked for, committed in `47c48b3`. `coder-1` made no departure from the plan, reports that "each edit applied as written", and cost $1.04.
- **One-line falsifiers checked against a scratch copy again made the reds cheap.** Plan 1 checked that each of the ten disabling lines was unique in the planned file. `coder-1` ran all ten through one script that edits, runs, restores and compares SHA-256 (its report). Review 1 §4 matched each red against the transcript without asking for a rerun. [review-2-10](review-2-10.md) found the same.
- **`markdown_check.sh --entry-words` let the plan budget a full entry.** `wolf_setup_layout(chan)` in `runtime/nvim/README.md` was at 226 of 250 words. Plan 1 measured a draft at 229 and set that as the cap, and `technical-writer-1` landed at 222 in one pass. The cut that [cleanup-14](cleanup-14.md) made to this entry left the room.
- **The test file was already wired.** `wolf_nvim_test(name = "drawer_last_pane")` ran the six new tests on both workers with no `BUILD.bazel` edit (review 1 §3).

## What did not go well

- **The router's parse was wrong for `:wincmd`, and no test had typed it.** `nvim_parse_cmd` leaves a `|` after `:wincmd`'s argument inside the argument (plan 1 M2). So on the base, `:wincmd c | e other.md` was never routed: Neovim's own close removed the tab's last pane beside the drawer (M4). [review-2-10](review-2-10.md), whose task built the router, did not foresee it, nor did the task instructions; `architect-1` found it by measurement, and it became a third fix. This is a gap that [review-2-10](review-2-10.md) recommendation 5 ("type the untested routes") would have exposed.
- **The reason `do_quit` caught its window close was in no document.** `do_quit`'s closable branch ran `pcall(nvim_win_close, …)` and returned `true`, which swallowed `E37` under `'nohidden'` (M1, M5). `architect-1` spent five `git log -S` and `git show` calls tracing where the `pcall` came from before deciding to keep it. Plan 1 gives the reason: `ZZ` and `ZQ` call `do_quit` from keymap callbacks, where a raise prints a Lua traceback. That reason is still not in the comment above `do_quit` (a guess that it would have spared the archaeology).
- **The reviewer had to dig the transcript to learn who changed what.** Commit `6a1e713`, `coder: Stop a typed line at a refused quit or close`, holds `test-writer-1`'s `drawer_last_pane.rs` beside the coder's files. To check review 1 §6, that the coder left the tests alone, `reviewer-1` spent six tool calls grepping the coder's transcript for `Edit` and `Write` calls through the JSON escaping. This is the finding of [cleanup-4](cleanup-4.md) and [sidebar-toggles-1](sidebar-toggles-1.md), come up again.
- **`crates/wolf-core/tests/README.md` grew further past the `big-file` warning.** It went from 59,770 to 60,117 bytes, while `runtime/nvim/README.md` shrank by 35 bytes to 55,294 (`technical-writer-1`'s report). The documentation gate's Linux log lists both, with five others. Splitting them is [app-state-fixes-2](app-state-fixes-2.md) recommendation 1 and [review-2-10](review-2-10.md) recommendation 6, come up again.
- **The architect was half the cost.** `architect-1` took 60 turns, about 15.6 minutes and $5.10, against $5.19 for the other four together. The measurements it bought are why the later steps ran without a correction, so nothing in the repository invited this beyond the three items above.

Review 1 lists two notes for the retrospective, both outside the task:

- **`:bd` and `:bw` may not stop a `|` line.** `:WolfBdelete` and `:WolfBwipeout` are `bar = true` user commands, and `do_bdelete` echoes the native command's error without raising. From reading the code, `:bd | e other.md` on a modified buffer would show `E89` and still open `other.md`. Review 1 marks it as unmeasured.
- **A `g`-prefixed `:wincmd` lets a close after it bypass the router.** `parse_segment` leaves `:wincmd gt | close` unsplit, as plan 1 intends, so Neovim runs its own `:close` after the `|`, with no guard for the tab's last pane. Review 1 reads this from the code.

## Recommendations

1. **Measure and settle the `:bd` and `:bw` refusal.** Review 1's first note. Type `:bd | e other.md` on a modified buffer through `ex_command` in a `crates/wolf-core/tests/` file, and if the rest runs, decide whether the sentence this task added to `specs/command-lifecycle.md` extends to them. Settling it in its own task keeps it from landing as an exception, as the refused close did in [review-2-10](review-2-10.md).
2. **Route a `g`-prefixed `:wincmd` argument.** Review 1's second note. In `parse_segment` in `runtime/nvim/init.lua`, let the pattern take `^(g?%S)`, and add `:wincmd gt | close` on the tab's last pane to `drawer_last_pane.rs`. It closes a route around the last-pane guard that review 1 found by reading.
3. **Say why `do_quit` catches its close.** Add the keymap-traceback reason from plan 1 to the comment above `do_quit` in `runtime/nvim/init.lua`, or to its mirror. `architect-1`'s five history calls were spent finding it, and the next agent who reads the `pcall` would otherwise make it raise.
4. **Type the untested routes.** This is [review-2-10](review-2-10.md) recommendation 5, come up again: with a `|` after each routed `:wincmd` form, it would have caught the parse gap this task found as a side effect.
5. **Commit the test writer's work under its own name.** This is the finding of [cleanup-4](cleanup-4.md), come up again. Here it would have let `reviewer-1` answer §6 with `git diff` rather than six transcript searches.
6. **Split the READMEs over the size warning.** This is [app-state-fixes-2](app-state-fixes-2.md) recommendation 1, come up again; `crates/wolf-core/tests/README.md` grew in this task.
