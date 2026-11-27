# Retrospective: fix the recorded flakes at their causes, add Linux debugging tools, start the flake ledger

Last verified at commit `e1ea20c8b56d4ca0a3af1ec0860f88c082c10275`.

The task fixed six intermittent failures that earlier retrospectives had traced, added `strace`, `procps` and `perl` to the Linux dev shell, and started `notes/known-flakes.md`. There was no round trip: the implementation gate and the documentation gate each exited 0 on both workers on their first run, and review 1 approved with two minor notes.

The six invocations cost $27.75 over about 131 minutes: `architect-1` $13.51 (146 turns, 40 min), `test-writer-1` $2.94, `coder-1` $4.76 (103 turns, 64 min), `technical-writer-1` $2.11, `reviewer-1` $4.12 and `technical-writer-2` $0.32.

## What went well

- **The new tools paid for themselves within the task.** Once `flake.nix` carried `perl`, `coder-1` applied every Linux falsifier edit inside the remote command with `perl -pi`, and checked by checksum that the local tree never moved. [pane-ui-5](pane-ui-5.md) had to build the same kind of edits as `difflib` patches. `strace -f -T` also ran there, since the worker allows ptrace.
- **Shared test helpers made two fixes small.** `poll_until` in `crates/wolf-core/tests/common/mod.rs` turned `terminal_toast.rs`'s one-shot read into one call, and its timeout message was T1a's red verbatim. `tracing`'s thread-local `with_default` let `nav_history_live.rs` name the cause of a `0` with no change to `src/`, because both `warn!`s run on the calling thread.
- **The paused-clock fix needed no dependency change.** tokio's `test-util` feature was already on, as a wolf-core dev-dependency and in `Cargo.Bazel.lock`'s `crate_features`, which plan 1 §3 checked before choosing it. B1a's red came back in 0.00 s of wall time, so the test measures the deadline and not the host.
- **The gate's `writeback` step already held the `nav_history_live` fix.** The `M-NAV` batch measured 1 of 20 `Timeout`s after a relink without `sync`, and 0 of 20 with it, so no code changed. `notes/gates.sh.md`'s writeback paragraph, which plan 1 §3 cited for the lead, was right.
- **Every falsifier and batch was named in the plan.** Plan 1 §4.1 gave each disabling edit as a line-for-line replacement, and `reviewer-1` matched all ten reds against the coder's remote command logs. That is why the review found no test gap.

## What did not go well

- **The notes pass fixed a decisions-file reason that contradicted the task's own measurement.**
  - Plan 1 §5 told the writer to delete the false `cage` sentence from the paragraph whose lead says `is_active` is a "rejected reading", and to keep that lead. Left with a lead and no reason, `technical-writer-1` wrote one from P1's case D: "being active says nothing about whether a key can land".
  - The reviewer read the architect's raw probe output and found the opposite: the window was active exactly when keys reached it (review 1, note 1). P1's summary of case D, "`is-active=1` as that keyboard appears, `i` is lost", can be read both ways.
  - This cost `technical-writer-2` ($0.32) and a second documentation gate run on both workers. Nothing in the repository invited it, so there is no recommendation for it.
- **A review note was left unfixed, after two agents had each seen it.**
  - Six statements still say `cage` focuses or activates each window as it maps, without the condition that the seat already has a keyboard (review 1, note 3). They are `crates/wolf-gnome/tests/README.md:366`, `crates/wolf-gnome/tests/tab_focus.rs:8`, `crates/wolf-gnome/src/state_seam.rs:654`, `crates/wolf-gnome/tests/smoke_headless/restore.rs:2501`, and lines 106 and 120 of `notes/crates/wolf-gnome/tests/what-is-still-unproven.md`.
  - `test-writer-1` listed `restore.rs:2501` "for the technical writer", although a test file is the test writer's own. `technical-writer-1` declined it as "not mine to edit", and called the README and notes lines true in context. The plan named only the three places `architect-1` had grepped.
  - The unconditioned claim is the misreading that made S4 fail 15 of 20 runs in [cli-open-2-3](cli-open-2-3.md).
- **The `nav_history_live` conclusion rests on one failure, because the trace that could confirm it was lost.**
  - `coder-1` wrote its `strace -f -T` trace to the Linux worker's `/tmp`, and a later command found the file gone. So its report shows that the writeback stalls file syscalls for up to 28 s, but not which `preview_file` syscall stalled (review 1, note 2).
  - The coder and test-writer definitions say that `target/` survives between `regina on linux` commands, and say nothing of `/tmp`. Their examples make scratch directories with `mktemp -d /tmp/…`. [sidebar-toggles-3](sidebar-toggles-3.md) lost a capture the same way.
- **D1a passed falsely on its first try.**
  - With `pkgs.strace` commented out, `nix develop --command ./tools/lint/dev_shell_test.sh` inside the remote dev shell passed, because a nested `nix develop` appends to the outer `PATH`, which still held `strace` (coder-1, remote command 2). The red needed `PATH=$(dirname "$(command -v nix)")` first.
  - The gate step is unaffected, since it enters the shell once. The next falsifier written for `dev_shell_test.sh` will meet the same trap; here it cost one remote command.
- **The `three_tabs` fix rested on a lead that the code refutes.**
  - The task instructions carried [round-3-11](round-3-11.md) recommendation 1, which blamed `pick_initial_window` after `:tabnew`. `architect-1` found that GNOME runs one Neovim per tab and that no `wolf-gnome` code opens a tabpage.
  - The `M-3T` batch then measured 0 of 20 both before and after the change. The change stands because `specs/terminal-panes.md` asks for it, and the flake is now a `notes/known-flakes.md` entry. round-3-11 had marked its lead unproven, so there is no recommendation for it.
- **The G falsifiers ran twice.** Plan 1's G3a edit also restores the `active_win: None` fallback, so it trips row G2 before G3. `coder-1` made its table test collect every failing row, and reran the G series (remote commands 42–46 after 19–23). The plan's edit caused it, not the repository.
- **A new macOS flake was found.** `terminal_session`'s `an_unreleased_render_hold_ends_at_the_maximum` failed 1 of 20 under the whole binary, measuring 753 ms against the 0.9 s floor at `terminal_session.rs:826` (review 1, note 4). It is in the ledger with an unmeasured lead. `resize_reaches_the_frame_and_the_shell` failed 0 of 40, so no `stty size` output of its failure is on record yet.

## Recommendations

1. **State the `cage` focus rule once and link it from the six other places.**
   - The measured rule stands in `notes/wolf-gnome-decisions.md`, "The readiness file": `cage` activates a toplevel as it maps only once its seat has a keyboard. At each place review 1 note 3 lists, add "once its seat has a keyboard" or link that section.
   - The two test files are the test writer's, `state_seam.rs` is the coder's, and the README and the notes mirror are the technical writer's. Two agents in this task saw the claim and each left it, and cli-open-2-3 lost 15 of 20 S4 runs to it.
2. **Tell agents which Linux paths survive a command.** In `.claude/skills/regina/agents/coder.md`, `test-writer.md` and `architect.md`, beside "`target/` survives between your commands", add that `/tmp` does not. A file that a later command reads then goes under `target/`, and is deleted before the gate. This came up again: sidebar-toggles-3 lost a capture, and `coder-1` lost the trace that would have made the `nav_history_live` finding more than one failure.
3. **Record how to falsify `dev_shell_test.sh`.** In `tools/lint/README.md`'s `dev_shell_test.sh` entry, add one Gotcha: inside a dev shell, a nested `nix develop` keeps the outer `PATH`. So a check against an edited shell runs as `PATH=$(dirname "$(command -v nix)") nix develop --command …`, which would have saved `coder-1`'s false green.
4. **Decide whether `is_active` joins the readiness predicate** (review 1, note 1).
   - `crates/wolf-gnome/src/ready_seam.rs` documents that the keyboard conjunct reads true in P1's case A while no key lands, and P1 shows `is_active` is false in exactly that case.
   - Adding it would turn a prime that follows a map into a `wolf-ready` timeout instead of a silently lost key. The current prelude reaches no such state, so this guards the next harness change.
5. **Measure the render-hold flake's lead** (review 1, note 4). In `crates/wolf-core/tests/terminal_session.rs`, `an_unreleased_render_hold_ends_at_the_maximum` measures from `pre_seen`. Recording the hold's start in the message as well would tell a late sight of `pre` from a hold that ends early. Then update or remove its `notes/known-flakes.md` entry.
