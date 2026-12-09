# Known flakes

Last verified at commit `73e3ff6ba1395b1724c27b7a414d2c9b029e50c1`.

The tests that still fail intermittently, with what is known of each; an entry leaves this file when its flake is fixed.

## `terminal_session`: `an_unreleased_render_hold_ends_at_the_maximum`

- Target: `//crates/wolf-core:terminal_session`, macOS.
- Signature: the test's assertion that the held text is published at least 0.9 of `TERMINAL_RENDER_HOLD_MAX` after `pre` fails, saying "the hold is ignored or ends early". The failing run measured 753.673875 ms.
- Rate: 1 of 20 under the whole binary on 2026-11-27, with `--runs_per_test=20` and up to 8 runs in parallel. On 2026-12-07, with `--runs_per_test=100` and up to 8 runs in parallel, it failed 0 of 100 with no `RUST_TEST_THREADS` and 0 of 100 under `NVIM_TEST_THREADS`, so whether the thread cap affects it is unmeasured.
- Cause: unknown. The test measures from `pre_seen`, the instant it saw `pre`, and assumes the hold began about 0.2 s later. A late sight of `pre`, or an early start of the hold, would put the publication under the 0.9 s floor without the hold ending early; this is unmeasured.

## `restore`: `three_tabs_survive_a_relaunch_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: run 1's tab 2 saves `tbravo.md` and not `tcharlie.md`.
- Rate: it failed once in a Linux gate in [round-3-11](retrospectives/round-3-11.md), then passed 5 of 5 runs alone. On 2026-11-27 it failed 0 of 20 with `pick_initial_window`'s lowest-grid fallback and 0 of 20 without it, 4 test processes at a time.
- Cause: unknown. round-3-11's lead, a first pane binding the previous tab's window after `:tabnew`, cannot occur here: each GNOME tab runs its own Neovim, and no `wolf-gnome` code opens a Neovim tabpage.

## `editorconfig`: `a_text_file_is_still_trimmed_on_save`

- Target: `cargo test -p wolf-core --test editorconfig`, Linux.
- Signature: `probe_values` (`crates/wolf-core/tests/common/mod.rs`) times out after `FLUSH_TIMEOUT` waiting for the test's one probe, `&filetype`, with `notes.txt` the active window's buffer at the timeout.
- Rate: it failed once under a whole `cargo test --workspace --no-fail-fast` on 2026-12-07, in a task that touched neither the test nor the code it runs, then passed 3 of 3 runs alone and the Linux gate's `test` step after it.
- Cause: unknown. A guess, not measured: the whole workspace's load slowed Neovim's answer past `FLUSH_TIMEOUT`.

## `paint_golden`: a crash before any test reports

- Target: `cargo test -p wolf-gnome --test paint_golden`, Linux.
- Signature: the test binary dies with `signal: 11, SIGSEGV` before any of its tests reports.
- Rate: it failed once in a Linux gate in [review-2-13](retrospectives/review-2-13.md). The binary then failed 0 of 2,360 runs alone, and the whole Linux gate passed once after it.
- Cause: unknown. A `SIGSEGV` gives no Rust backtrace, and none was taken; review-2-13 records a guess, fontconfig's first initialisation on parallel test threads.

## `pane_model_zoom`: `closing_the_zoomed_pane_unzooms`

- Target: `//crates/wolf-core:pane_model_zoom`, macOS.
- Signature: the terminal case's assertion "the shell's exit must close the zoomed terminal pane B alone" fails with the leaves `[1, 2]` where `[1]` is expected: `wait_unzoomed` polls `zoomed.is_none()` alone, and it returned while both panes were still bound.
- Rate: it failed once under a parallel `bazel test //crates/wolf-ffi/... //crates/wolf-core/...` in session-b task 4, then passed 8 of 8 runs alone with `--runs_per_test=8`. That task changed the focus a Close or a Split queues first, which this case, a shell's exit, does not reach.
- Cause: unknown. A guess, not measured: under load the zoom clears on the shell's exit a sync before the pane's window goes, and a poll for the leaves as well as the zoom would wait it out.

## `TerminalPaneFlowTests`: `testFocusMovesInAndOutOfATerminalPaneAndASplitMakesANewSession`

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS.
- Signature: the assertion "`<C-w>l` in the editor must focus the terminal pane's window 0 and its session 1" fails with active window 1002 and active terminal 1, after 15.2 s, once the wait for focus runs out `TerminalViewFixture.timeout`.
- Rate: it failed once under a parallel `bazel test //crates/wolf-core/... //crates/wolf-ffi/... //crates/wolf-macos:WolfKeyMapTests //crates/wolf-macos:WolfMacOSTests` in session-f task 1 on 2026-12-09, then passed 3 of 3 runs alone with `--test_filter=TerminalPaneFlowTests --runs_per_test=3`, and the gate's `bazel test //...` after it. That task changed window and tab IDs, which the test's `LiveCore` does not reach.
- Cause: unknown. The window 0 in the message is `terminalWin`, which `fixture.window(showing:)` gives when no window of `handle.windows()` shows the session yet, and no active window is 0, so the wait could not succeed. A guess, not measured: under load, the split was shown and focused before the core's windows named its buffer, and a wait for `window(showing:)` to be non-zero would close it.
