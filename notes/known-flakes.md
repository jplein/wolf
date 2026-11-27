# Known flakes

Last verified at commit `385ab03665f1cb0d2fb2ec9db6eee051a3797525`.

The tests that still fail intermittently, with what is known of each; an entry leaves this file when its flake is fixed.

## `terminal_session`: `resize_reaches_the_frame_and_the_shell`

- Target: `//crates/wolf-core:terminal_session`, macOS.
- Signature: `stty size` prints `24 80` after the resize to 100 by 30, failing the assertion at `terminal_session.rs:138`.
- Rate: 1 of 5 under the whole binary and 0 of 5 alone in [close-followups-5](retrospectives/close-followups-5.md). On 2026-11-27 it failed 0 of 20 under the whole binary and 0 of 20 alone, with `--runs_per_test=20` and up to 8 runs in parallel, so no `stty size` output of a failure is on record.
- Cause: suspected, not shown. `Session::resize` returns early when the request matches Wolf's own record of the grid and the pty's size (`session.rs:397`), never the size the kernel holds, so a shell that resets the size during its start-up would make every resend a no-op. This is C8 in [the 2026-11-27 recommendations](recommendations-2026-11-27.md#c8-a-terminal-resize-can-be-dropped-for-good).

## `terminal_session`: `an_unreleased_render_hold_ends_at_the_maximum`

- Target: `//crates/wolf-core:terminal_session`, macOS.
- Signature: the assertion at `terminal_session.rs:826` that the held text is published at least 0.9 of `TERMINAL_RENDER_HOLD_MAX` after `pre` fails, saying "the hold is ignored or ends early". The failing run measured 753.673875 ms.
- Rate: 1 of 20 under the whole binary, in the 2026-11-27 batch above.
- Cause: unknown. The test measures from `pre_seen`, the instant it saw `pre`, and assumes the hold began about 0.2 s later. A late sight of `pre`, or an early start of the hold, would put the publication under the 0.9 s floor without the hold ending early; this is unmeasured.

## `restore`: `three_tabs_survive_a_relaunch_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: run 1's tab 2 saves `tbravo.md` and not `tcharlie.md`.
- Rate: it failed once in a Linux gate in [round-3-11](retrospectives/round-3-11.md), then passed 5 of 5 runs alone. On 2026-11-27 it failed 0 of 20 with `pick_initial_window`'s lowest-grid fallback and 0 of 20 without it, 4 test processes at a time.
- Cause: unknown. round-3-11's lead, a first pane binding the previous tab's window after `:tabnew`, cannot occur here: each GNOME tab runs its own Neovim, and no `wolf-gnome` code opens a Neovim tabpage.
