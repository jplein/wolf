# wolf-gnome/tests decisions

Last verified at commit `edbaae9a8d566fb58a14f9dd2fbbb55d58b8da38`.

The rationale behind the decisions of [`crates/wolf-gnome/tests/README.md`](../crates/wolf-gnome/tests/README.md). The smokes' own is in [the decisions of `tests/smoke_headless/`](crates-wolf-gnome-tests-smoke_headless-decisions.md).

## Deliberate test gaps

No smoke clicks an item of the primary menu popover. An item whose action carries a chord, a drained command or a palette row is reached through those, which perform the same `UiAction`, and a font size smoke opens the popover with the pointer injector only to read its font size items.

The About dialog's row is reachable only from that popover, so its widget layer is covered by nothing. Its text is asserted from the compiled artifact instead, with every licence phrase re-typed in the test rather than imported, so the assertion is about what ships.

A header-bar button offers no probe click for Neovim to report back. Clicking Back or Forward would need a theme-owned inset pinned as a second measured constant, with nothing to cross-check it, or buttons distorted to buy hit margin. The sidebar's toggle group is clicked from such an inset anyway, because its state shows in its own pixels and its effect in the sidebar band, so a wrong target fails instead of passing.

In a project-less window `search_panel::show_decision` would refuse a Search click either way, but a Files click would leave the sidebar hidden and still set the preference a later folder shows. Only `apply_selected_tab` desensitizing the group stops that.

No portal backend exists under `cage`, so neither the Open File nor the Open Folder dialog can be driven. Their callback bodies are trivial, and the empty state's presentation is smoked.

Open Remote Folder's dialog and the typed-path dialogs need another machine, which no smoke has, and their bodies hand a field's text to a pure seam and its answer to the coordinator. The seams and the broker calls are tested, and the dialogs are a person's check ([What is still unproven](crates/wolf-gnome/tests/what-is-still-unproven-session-servers.md)).

Rename Terminal's dialog hands its field's text to `rename_terminal`, which wolf-core's `terminal_names.rs` tests against a real session server, and what it renames is `terminal_picker::rename_target`'s, a pure seam. A smoke would add only the dialog's widgets, so typing a name is a person's check ([What is still unproven](crates/wolf-gnome/tests/what-is-still-unproven-panes-and-terminals.md)).

wolf-core's `swap_recovery.rs` covers unsaved-edit recovery headlessly and deterministically, so a compositor scenario of its own would duplicate it more flakily. The crash smoke already makes an unsaved edit and kills Neovim, and its check adds the one thing a core test cannot have: the front-end driving the reopen itself.

## A stand-in for ssh

No `sshd` runs in the gates, so a case that reaches another machine runs the real broker, relay and servers behind a stand-in for `ssh`, as wolf-core's tests do ([A stand-in for ssh](crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh)).

`WOLF_SSH_BIN` is read from the process environment, so the file that sets it is a binary of its own. Each machine's `remote-wolf` path is the `wolf` beside the app, so no login shell runs, which wolf-core's `session_remote.rs` covers.
