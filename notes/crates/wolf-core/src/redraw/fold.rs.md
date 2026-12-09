# `crates/wolf-core/src/redraw/fold.rs`

Last verified at commit `3fb021a297ae7f460cdb7d8247f805737617fb21`.

## Orphaned nav history

`win_hide`, sent for every window of a tabpage being left, already removes the `windows` entry, so a later `win_close` for that grid cannot recover the window handle and the pane's navigation history is orphaned. This is a known limit, left alone on purpose. nvim never reuses window handles, so an orphan is only memory, bounded per pane per nvim process; `nav_history` is free of timers, epochs and reapers, and reclaiming a bounded leak is not worth a second authority over it.

## Confirm dialog stash

A `confirm()` dialog's options ride the cmdline while its prompt text rides the toast as a `confirm` message. Neovim never emits `msg_clear` when the dialog resolves, so a toast left alone would linger. An invalid key produces a byte-identical hide and re-prompt, so `cmdline_hide` cannot clear outright: it captures the options-line prompt before resetting the cmdline, stashes the toast's messages in `pending_confirm`, and hides the toast.

The next `cmdline_show` tells the two cases apart by the prompt. A prompt-style cmdline (empty `firstc`, non-empty `prompt`) whose prompt matches the stashed options line is the dialog re-prompting, and restores the toast. Anything else, such as a `:` or `/` cmdline or a fresh `input()`, means the dialog resolved, and the stash is dropped with the toast left cleared.

An invalid key therefore yields one flush in which the toast is hidden while the dialog is still open, so each front-end shows one frame without the toast, and the restored toast opens unscrolled. Neovim gives no signal that a dialog resolved, so the hide cannot wait for one. On macOS, [`ToastView.update`](../../../../../crates/wolf-macos/Sources/WolfMacOS/ToastView.swift) hides for that frame and resets its scroll because the line count changes; wolf-gnome's `cmdline_ui::prompt_answered` drives the same reset.
