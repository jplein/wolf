# `crates/wolf-core/tests/nav_history_live.rs`

Last verified at commit `064c1e6cdeb6efad23fc8209ad258927a65237eb`.

## Growth needs distinct targets

Every section but 14 drives nvim by typing. Section 14 drives it the way a front-end does, through the `InputEvent`s that a file picker, a sidebar row, a project-search hit, a buffer-picker row and a crash restart's `.chdir` re-root send. It measures which of them record a navigation entry; the same-file `OpenAt` case is the claim of [the search panel's rules](../../../../crates/wolf-gnome/src/sidebar/README.md#the-search-panel).

`history_entries` goes through `PaneHistory::menu_rows`, which keeps the first occurrence of each distinct `NavTarget` walking newest-first, so pushing a target the pane has already visited leaves the row count unchanged. Row growth is observable only when the target is new to the pane, so each case arranges that and asserts the precondition rather than assuming it. The buffer-picker case, whose point is switching to a buffer another pane listed, uses a buffer this pane has never shown, built with `:badd`.
