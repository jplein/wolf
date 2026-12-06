# wolf-gnome/tests decisions

Last verified at commit `b3c10d3ab6c9ec1b4f5eb776905146def160170f`.

The rationale behind the decisions of [`crates/wolf-gnome/tests/README.md`](../crates/wolf-gnome/tests/README.md). The smokes' own is in [the decisions of `tests/smoke_headless/`](crates-wolf-gnome-tests-smoke_headless-decisions.md).

## Deliberate test gaps

The keystroke injector cannot click a header-bar menu button, and keyboard navigation to one is too fragile to be worth the flake, so no smoke opens the primary menu popover. The About dialog's row is reachable only from that popover, so its widget layer is covered by nothing. Its text is asserted from the compiled artifact instead, with every licence phrase re-typed in the test rather than imported, so the assertion is about what ships.

A header-bar button offers no probe click for Neovim to report back. Clicking Back or Forward would need a theme-owned inset pinned as a second measured constant, with nothing to cross-check it, or buttons distorted to buy hit margin. The sidebar's toggle group is clicked from such an inset anyway, because its state shows in its own pixels and its effect in the sidebar band, so a wrong target fails instead of passing.

In a project-less window `search_panel::show_decision` would refuse a Search click either way, but a Files click would leave the sidebar hidden and still set the preference a later folder shows. Only `apply_selected_tab` desensitizing the group stops that.

No portal backend exists under `cage`, so neither the Open File nor the Open Folder dialog can be driven. Their callback bodies are trivial, and the empty state's presentation is smoked.

wolf-core's `swap_recovery.rs` covers unsaved-edit recovery headlessly and deterministically, so a compositor scenario of its own would duplicate it more flakily. The crash smoke already makes an unsaved edit and kills Neovim, and its check adds the one thing a core test cannot have: the front-end driving the reopen itself.
