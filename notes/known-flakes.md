# Known flakes

Last verified at commit `07fc8788736cbddd48933a99056f218f414ed3b1`.

The tests that still fail intermittently, with what is known of each; an entry leaves this file when its flake is fixed.

## `restore`: `three_tabs_survive_a_relaunch_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: run 1's tab 2 saves `tbravo.md` and not `tcharlie.md`.
- Rate: it failed once in a Linux gate in [round-3-11](retrospectives/round-3-11.md), then passed 5 of 5 runs alone. On 2026-11-27 it failed 0 of 20 with `pick_initial_window`'s lowest-grid fallback and 0 of 20 without it, 4 test processes at a time.
- Rate under load: on 2026-12-24, in flakes-and-followups task 5, it passed 20 of 20 on the tree that task started from and 20 of 20 on its change, under `cargo nextest run --locked -p wolf-gnome --test smoke_headless --no-fail-fast --stress-count 10`, its `-E` selecting it with the `close_tab` batch smoke and `terminal_colours`' smoke, beside a loop of the gate's `cargo nextest run --locked --workspace --no-fail-fast`. It passed too in each of those whole-suite runs that reached its summary.
- Cause: unknown. round-3-11's lead, a first pane binding the previous tab's window after `:tabnew`, cannot occur here: each GNOME tab runs its own Neovim, and no `wolf-gnome` code opens a Neovim tabpage. Reading the code finds no other path to two tabs saving one fixture: tab IDs are random, `shell.rs`'s `new_tab` plans an empty tab at home and takes nothing from the selected tab, and `:cd` inside Neovim reads no project state ([§6](../specs/application-state.md#6-opening-a-folder)).
- On failure, assertion 1's messages on the tab count, on a tab's file name and on a tab with no single named pane, the signature's among them, quote `wolf_gnome_tabs_run1_swaps.txt`: the swap files each of run 1's Neovims held before its quit, one `<pid> <swap file>` per line. In a run whose Neovims loaded their fixtures, each holds two, its fixture's and an `Untitled*.md` one.

## `editorconfig`: `a_text_file_is_still_trimmed_on_save`

- Target: `cargo test -p wolf-core --test editorconfig`, Linux.
- Signature: `probe_values` (`crates/wolf-core/tests/common/mod.rs`) times out after `FLUSH_TIMEOUT` waiting for the test's one probe, `&filetype`, with `notes.txt` the active window's buffer at the timeout.
- Rate: it failed once under a whole `cargo test --workspace --no-fail-fast` on 2026-12-07, in a task that touched neither the test nor the code it runs, then passed 3 of 3 runs alone and the Linux gate's `test` step after it.
- Rate under load: on 2026-12-24, in flakes-and-followups task 4, every test of `wolf-core` and `wolf-ffi` passed in 3 runs of `cargo build --locked -p wolf-core -p wolf-ffi --all-targets && sync && cargo nextest run --locked -p wolf-core -p wolf-ffi --no-fail-fast`. Its binary's tests, with those of `commands`, `buffer_picker` and `drawer_last_pane`, also passed in 2 runs of `cargo nextest run` straight after a relinking build, with no `sync`.
- Cause: unknown; it did not recur under that load. The lead is the writeback stall that [the Linux gates](gates.sh.md#linux-gates) measured after a relink, since each recorded failure came under a `cargo test` or `cargo nextest run` outside the gate, which builds and then tests with no `sync` between. On that day the worker's `vm.dirty_bytes` was 1 GiB, and after a relink with no `sync` a file create, chmod and unlink in `TMPDIR`, timed every 0.2 s for 90 s, took at most 20 ms, so no such stall occurred.

## `TerminalPaneFlowTests`: `testFocusMovesInAndOutOfATerminalPaneAndASplitMakesANewSession`

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS.
- Signature: the assertion "`<C-w>l` in the editor must focus the terminal pane's window 0 and its session 1" fails with active window 1002 and active terminal 1, after 15.2 s, once the wait for focus runs out `TerminalViewFixture.timeout`.
- Rate: it failed once under a parallel `bazel test //crates/wolf-core/... //crates/wolf-ffi/... //crates/wolf-macos:WolfKeyMapTests //crates/wolf-macos:WolfMacOSTests` in session-f task 1 on 2026-12-09, then passed 3 of 3 runs alone with `--test_filter=TerminalPaneFlowTests --runs_per_test=3`, and the gate's `bazel test //...` after it. That task changed window and tab IDs, which the test's `LiveCore` does not reach.
- Cause: unknown. The window 0 in the message is `terminalWin`, which `fixture.window(showing:)` gives when no window of `handle.windows()` shows the session yet, and no active window is 0, so the wait could not succeed. A guess, not measured: under load, the split was shown and focused before the core's windows named its buffer, and a wait for `window(showing:)` to be non-zero would close it.

## `commands`: timeouts under a whole-crate run

- Target: `cargo test -p wolf-core --test commands`, Linux.
- Signature: a timeout. `no_quit_command_notifies_close_window` failed so in session-c task 2, its message not recorded; in session-c task 6 more of its tests failed in one run, each on a 10 s timeout, their names not recorded.
- Rate: `no_quit_command_notifies_close_window` failed once under a whole `cargo test --locked --no-fail-fast -p wolf-core` in session-c task 2 on 2026-12-10, then its binary passed 3 of 3 runs alone; that test calls neither close request that task gates on liveness. Those failed once under a fail-fast `cargo test -p wolf-core -p wolf-ffi` in session-c task 6 on 2026-12-10, a task whose change reaches the binary's code only in which ID a core's terminals carry; the binary alone then passed 43 of 43, and so did the whole rerun.
- Rate, again: `no_quit_command_notifies_close_window` and `ex_wqa_writes_every_modified_buffer_then_closes_tab` failed at 13.6 s and 13.7 s under a whole `cargo nextest run --locked -p wolf-core --no-fail-fast` in git-file-list task 2 on 2026-12-18, a task whose change reaches no code the binary runs, their messages not kept. The binary alone then passed 47 of 47, and so did the Linux gate's run.
- Rate under load: none of its tests failed in the runs of 2026-12-24 under `editorconfig` above.
- Cause: unknown, as for `editorconfig` above. After a relink, [the Linux gates](gates.sh.md#linux-gates) measured this binary and `drawer_last_pane` run together failing 5 of 10 times, and 0 of 10 with `sync` first.

## `buffer_picker`: `buffer_picker_lists_switches_and_restores_view`

- Target: `cargo test -p wolf-ffi --test buffer_picker`, Linux.
- Signature: the poll in `crates/wolf-ffi/tests/common/mod.rs` panics with `timed out after 10s waiting for the active pane to show buffer_c.md; the last read was "buffer_a.md"`.
- Rate: it failed once under `cargo test --locked --no-fail-fast -p wolf-ffi -p wolf-gnome` in session-c task 2 on 2026-12-10, a task that touched neither the test nor the buffer picker, then passed 10 of 10 runs of its binary alone.
- Rate under load: it passed in the runs of 2026-12-24 under `editorconfig` above.
- Cause: unknown, as for `editorconfig` above.

## `drawer_last_pane`: `x_beside_the_drawer_writes_and_closes_the_tab` and `zz_beside_the_drawer_writes_and_closes_the_tab`

- Target: `cargo test -p wolf-core --test drawer_last_pane`, Linux.
- Signature: `quit_beside_the_drawer`'s assertion that the quit drains `Command::CloseTab` fails with `left: (false, "1") right: (true, "1")`; the failing binary ran 24.58 s.
- Rate: they failed once under a fail-fast `cargo test --locked -p wolf-core` in session-c task 3 on 2026-12-10, a task that touched neither the tests nor a quit beside the drawer, then one run of the binary alone passed, 31 of 31, and every wolf-core binary passed under `--no-fail-fast`.
- Rate under load: neither test failed in the runs of 2026-12-24 under `editorconfig` above.
- Cause: unknown, as for `commands` above.

## `many_cores`: watcher threads past the settle

- Target: `//crates/wolf-core:many_cores`, macOS: `many_cores_return_threads_descriptors_and_children_to_baseline`.
- Signature: the threads did not return to the baseline within `SETTLE_TIMEOUT`, with an excess of 18, every one of them a `notify-rs fsevents loop` or a `wolf-fs-watch` thread.
- Rate: it failed once under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, beside `file_search_rescan`'s FSEvents stall, and once under a macOS `bazel test //crates/wolf-core/...` in list-updates task 3 on 2026-12-20, with an excess of 1 and three unnamed threads; each time it passed alone right after.
- Rate under load: on 2026-12-24, in flakes-and-followups task 2, `bazel test --lockfile_mode=error --symlink_prefix=/ --runs_per_test=20 --local_test_jobs=8 --flaky_test_attempts=1 --test_output=errors --test_summary=short` of `//crates/wolf-core:file_search_rescan`, `//crates/wolf-core:file_search_git` and `//crates/wolf-core:many_cores` gave it 0 failures in 20 runs on the tree that task started from, and 0 in 20 on that task's change. Its runs and `file_search_rescan`'s ended within about two minutes, so for most of each run the load was `file_search_git`'s alone.
- Cause: unknown; it did not recur under that load. The run on the starting tree carried `eprintln!` lines at each stage of the registry's threads; whether a line from a thread other than the test's lands in a failing case's captured output is not established.
- An inference, not measured: in each recorded `file_search_rescan` failure beside an FSEvents stall, the case reached its poll's timeout and printed a second watch's verdict, so that watch's start, and its drop at the case's end, returned while the stall held. So a stall need not hold FSEvents' start or stop calls, and what held these threads is unknown ([what the watcher thread waits on](wolf-core/fsevents.md#what-the-watcher-thread-waits-on)). A guess, not measured: under the stall, the threads' FSEvents calls ended late.

## `terminal_colours`: `terminal_pane_paints_lighthouses_ansi_colours_under_cage`

- Target: `cargo nextest run --locked --workspace` under the Linux gate, `wolf-gnome::smoke_headless`.
- Signature: the scenario exits 22 after run 2's `wolf-ready`, and the cage log's last line is `wolf-gnome terminal-colours smoke: readback file …/wolf_gnome_tc_theme_light.txt never appeared (or stayed empty).`
- Rate: it failed once, after 24.455 s, under the Linux implementation gate in preview-themes task 9 on 2026-12-24, a task whose change reaches the scenario only through the `preview_theme` table its startup connection to `wolf.sqlite` opens and the Preview Theme commands GNOME installs as actions. It then passed 10 of 10 runs alone, each in about 4.8 s, and the Linux gate's next run.
- Rate under load: in the runs of 2026-12-24 under `restore` above, it passed 20 of 20 on the tree that task started from and 20 of 20 on its change, each in about 5 s, and in each whole-suite run that reached its summary.
- Cause: unknown. An inference from the recorded run's timing, not measured: its wait for the light readback ran out `wait_file`'s `FILE_TRIES` tries of `WAIT_INTERVAL`, at least 20 s, so its other steps took at most about 4.5 s, against about 4.8 s for a whole passing run alone. Those steps ran at an unloaded pace, which tells against load delaying the readback, and suggests that the readback's keys or its command failed outright.
- On failure, a readback wait that runs out prints the screen's `tesseract` words to the cage log on one line, `the screen reads: …`, beside the failure line in the log's tail.
