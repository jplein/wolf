# `crates/wolf-gnome/src/pane_view.rs`

Last verified at commit `9627d9de77a37544d3d73f9af36c192624f9cbed`.

## One drag gesture

The whole press, drag and release sequence is one `gtk::GestureDrag` rather than a `GestureClick` plus another controller. A gesture takes an implicit grab on its sequence and keeps delivering after the pointer leaves the widget, which drag-past-the-edge selection needs, where an `EventControllerMotion` stops at the pane edge. One gesture rather than two also removes any question of the pair fighting over sequence claiming.

The press path relies on `drag-begin` firing for a plain press with no movement. Checked against the GTK 4.22.4 C source: `GtkGestureDrag` installs `gesture_class->begin`, and `GtkGesture::handle_event` emits `begin` straight from `GDK_BUTTON_PRESS` once the point count matches `n-points` (default 1). So `drag-begin` is not motion-gated, and focus plus `MouseAction::Press` on it is sound.

## Terminal restore

After a crash-restart the terminal sessions still run, but no window shows them. The shell's `restart_nvim` captures the terminals of the tab's tree, through `PaneHandle::tree_terminals`, and whether its drawer is open before the restart drops the bindings, so a hidden terminal stays hidden. `restore_terminals` computes the steps with `liveness_ui::terminal_restore` and hands them to the restarted tab. That tab runs them from its first render wake with a pane bound, through `queue_bind_terminal` and `toggle_terminal`, both input-pump events.

Nothing earlier or blocking is safe, for the two races [When Neovim dies](../../../../specs/terminal-panes.md#when-neovim-dies) states. Here a blocking bind would overtake the files `reopen_captured` queued, and a bind before the first wake would change the window `pick_initial_window` gives the first pane.
