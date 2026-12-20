# In-place-rest task 3: a UI mode for `tools/nvim-probe.sh`

Last verified at commit `ad91288cb6b52a1095bfeddccbb4a0dce8fd42ee`.

The task gave the probe `--ui`, `--wolf`, `--only`, `--hide`, `--hl` and a `--resize` step, twelve cases in `tools/lint/nvim_probe_test.sh`, and the Visual-mode measurement in `notes/edit-in-place-plan.md`. It carries [unit-window-4](unit-window-4.md) recommendation 4, [unit-window-6](unit-window-6.md) recommendation 1 and [unit-window-9](unit-window-9.md) recommendation 2, and met all three.

It ran straight through: one plan, both gates green on both workers at their first run, and review 1 approved with three wording notes. No rejection, failed gate, discrepancy or resume occurred. The task took 70 minutes of wall time, from 12:05 to 13:15 (measured: file times).

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $14.27 | 126   | 38.4    |
| `test-writer-1`      | $0.57  | 13    | 0.8     |
| `coder-1`            | $1.40  | 31    | 6.7     |
| `technical-writer-1` | $1.12  | 30    | 2.1     |
| `reviewer-1`         | $3.47  | 37    | 4.6     |
| `coder-2`            | $0.44  | 14    | 2.0     |
| `technical-writer-2` | $0.38  | 12    | 1.0     |
| Total                | $21.65 | 263   | 55.6    |

Measured: each transcript's `result` record.

The notes pass cost $0.82: the test writer had no note and did not run, `coder-2` $0.44 and `technical-writer-2` $0.38. `check-implementation-notes` and `check-documentation-notes` both ran their gates, since `technical-writer-2`'s turn came from `gate-implementation-notes` and this one from `gate-documentation-notes`, each with exit 0 on both workers. `check-implementation-notes-last` did not run. The second implementation gate took about five minutes, from `coder-2`'s output at 13:09 to its logs at 13:14.

## What went well

- **The probe's test harness took twelve cases with three helpers and no wiring.** `run_case`, `want_status`, `want_stdout`, `want_stderr` and `done_case` already existed, and `gates.sh` already runs the script on both platforms, so plan 1 §4 needed no `BUILD.bazel` change. The new helpers, `want_stdout_from`, `want_line` and `want_found`, are about 25 lines.
- **`regina on linux` made every red cheap.** `test-writer-1`'s base run, twelve new cases red and six old ones green, took one call in an invocation of 50 seconds. `coder-1` ran all 28 falsifiers, one call each, from 20:46 to 20:48 by its transcript's clock, since a whole run of the script takes 0.6 s on Linux (plan 1 §3).
- **The pinned Neovim was enough to speak msgpack-rpc.** `vim.mpack`'s incremental unpacker and `vim.uv.spawn` gave the client a UI transport with no new dependency. `notes/tools-decisions.md` already said why the client is Lua, no `msgpack` in either `python3` and no `lua` in the Darwin shell, so `architect-1` read that at 20:05 and spent nothing on the choice.
- **The plan's per-owner diffs applied cleanly a third time in this request.** `test-writer-1`, `coder-1` and `technical-writer-1` each began with `tools/plan-diff.sh extract … | git apply`, exit 0, and review 1 §1 found the test and code identical to the blocks. Their first pass cost $3.09, as in [in-place-rest-1](in-place-rest-1.md) and [in-place-rest-2](in-place-rest-2.md).
- **The mode measured something the design note had wrong on its first use.** With Wolf's runtime, `j` across two units makes the cursor's unit alone the active range, where the plan note's "Visual mode" designs every unit from the selection's start, and `wolf_refit` arrives twice in one flush. The output was the same on macOS and Linux, and matched `architect-1`'s draft line for line (measured: `technical-writer-1`'s check against `coder-1`'s report).

## What did not go well

- **The architect was two-thirds of the cost, as in each task of this request.** `architect-1` was 66%, against 56% in [in-place-rest-1](in-place-rest-1.md) and 58% in [in-place-rest-2](in-place-rest-2.md). Its transcript's timestamps split its 38 minutes into reading, 5; measuring P1 to P5 with scratch clients, 8; drafting the client and measuring through it, 8; the test and its falsifiers, 8; the documents, 4; and writing the 68,563-byte plan, 3. The plan is the implementation, so most of this is work the task needed done once; which share a cheaper split would save is a guess.
- **The falsifiers ran three times, through two hand-written runners.** `architect-1` applied all of NP1a to NP12c on its scratch tree at 20:29, and again at 20:33 after rewriting the parser, through a `run.sh` it wrote around `tools/plan-diff.sh replace`. `coder-1` then wrote `edit.py` and a JSON spec of all 28 edits and ran them again on Linux, for the reds the review keys on (measured: both transcripts). This is [in-place-rest-1](in-place-rest-1.md) recommendation 2 and [split-frames-16](split-frames-16.md) recommendation 4 come up again.
- **The architect reached Linux with its drafts only through a base64 argument.** `regina on linux` runs the workspace, which the architect may not write, so `architect-1` tarred its three drafts into a base64 string inside `regina on linux -- sh -c` and copied `init.lua` and `nvim.rs` into a `/tmp` directory there. On macOS it stubbed the probe's Bazel lookup in its scratch copy (plan 1 §1). [edit-in-place-4](edit-in-place-4.md) recorded the same base64 workaround; what it cost here beyond a few commands is a guess.
- **The three notes came from plan 1's own drafted prose.** The comment "`nvim_probe_test.sh` fails when the two differ" is in plan 1's coder block twice, and the overclaiming test sentence and the `--only` bullet are in its technical-writer block. Plan 1 §2 itself describes NP9 as checking core's options against Neovim's and NP11 as checking only that each variable is set.

  `coder-1` and `technical-writer-1` applied the drafts as given, and `technical-writer-1` corrected two other plan sentences against the code but not these against the test. They cost the notes pass, $0.82 and a second run of both gates; nothing in the repository invited them, so there is no recommendation for them.

- **Four cases read `nvim.rs` by the form of its lines, and `nvim.rs` does not say so.** NP9 to NP12 read `ui_attach`'s `let opts = vec![`, `spawn`'s chain from `Command::new(&cfg.nvim_bin);` and `set_up`'s `self.setup_` lines with `sed`, and plan 1's NP9c, NP10c and NP10d show that behavior-neutral rewrites, such as `.arg("NONE")` to `.args(["NONE"])`, fail them.

  `ui_attach`, `set_up` and `spawn` carry no word of the probe (measured: `git grep` over `crates/`), and `nvim-probe-test` runs last in `gates.sh`. A refactor of core's start-up will therefore meet it at the end of a gate run; it cost nothing in this task, and its future cost is a guess.

- **Two of those checks are one-way.** Review 1's first note: NP9 passes when only the probe passes an option, and NP11 checks that each variable is set, not its value, so a changed `NVIM_APPNAME` passes. The task asked for exactly the direction NP9 checks, and the README and comments say so since the notes pass.
- **A spec names the wrong file for the setup order.** `specs/init-lua-contract.md` says the helpers run "in the order [`api.rs`] gives", but that order is `set_up`'s in `crates/wolf-core/src/nvim.rs`. `architect-1` searched for it at 20:07, and plan 1 §6, `technical-writer-1` and review 1's second note each recorded it, since no task of this request opens the spec.

## Recommendations

1. **Say in `nvim.rs` what the probe test reads, and check its form early.** Add to the doc comments of `ui_attach`, `set_up` and `spawn` in `crates/wolf-core/src/nvim.rs` that `tools/nvim-probe.lua` keeps copies which `tools/lint/nvim_probe_test.sh` reads line by line. Then move the checks that start no Neovim, NP12's `diff` and NP9's and NP10's unreadable-line and found-nothing guards, into a script that runs among the early lint steps, so a rewrite fails in seconds rather than after `test`. What it saves is a guess: no task has yet changed these functions.
2. **Make NP9 and NP11 two-way.** Review 1's first note: compare `nvim_list_uis()[1]`'s whole `ext_*` set with core's, allowing for the implied `ext_cmdline`, and compare `NVIM_APPNAME`'s value with the `NVIM_APPNAME` constant in `nvim.rs`. It needs a decision on implied options, so it is a task of its own.
3. **For whoever writes task files: open `specs/init-lua-contract.md` to name `set_up`.** Review 1's second note. The sentence should name `set_up` in `crates/wolf-core/src/nvim.rs` as the order's source; three agents of this task wrote it down and none could fix it.
4. **For whoever writes the Visual-mode and scrolling tasks: start from the new measurement.** Review 1's third note. `notes/edit-in-place-plan.md`, "Visual mode across two units", shows the runtime's active range in Visual mode differing from the note's "Visual mode" design, and `wolf_refit` sent twice with the same arguments; the command there reruns it on either platform.
5. **Build the shared falsifier driver, and let the architect skip its scratch reds.** These are [split-frames-16](split-frames-16.md) recommendation 4, also [session-b-1](session-b-1.md) recommendation 3, and [in-place-rest-1](in-place-rest-1.md) recommendation 2, come up again. What is new is that `tools/plan-diff.sh replace` already applies one exact edit and `architect-1` built its runner on it, so a mode that applies a plan's falsifier by ID, runs a command and restores would serve the architect and the coder alike.
6. **Let `regina on linux` run a directory other than the workspace.** For Regina's flow: a scratch tree the architect drafts in cannot reach the Linux worker but as a base64 argument, as here and in [edit-in-place-4](edit-in-place-4.md). An option that ships a named directory would replace the workaround; the saving is a guess.
