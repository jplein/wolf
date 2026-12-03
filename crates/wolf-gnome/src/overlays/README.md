# wolf-gnome/src/overlays

The transient overlays, the file picker, the command palette and the buffer picker, and the look they share. Each file is a top-level module, such as `crate::palette`, declared in [`lib.rs`](../README.md#librs) by `#[path]` ([why](../README.md#files)).

## Files

#### `buffer_picker.rs`

Purpose: the buffer-picker overlay, a search entry over the selected tab's listed buffers ranked by `wolf_core::rank_buffers`; a row switches the active window to its buffer.

**Decisions**

- Candidates are snapshotted once at open, by a blocking RPC, so [`picker.rs`](#pickerrs)'s wake bridge must not be added for symmetry. A refusal returns before any widget is touched, and nothing is shown until the snapshot returns.

#### `overlay_style.rs`

Purpose: the shared look of the transient overlays ([`picker.rs`](#pickerrs), [`palette.rs`](#paletters), [`buffer_picker.rs`](#buffer_pickerrs)), a GNOME-menu surface as one CSS class in libadwaita's named colours. Call `apply` instead of `add_css_class("background")`, whose window colours it replaces.

**Decisions**

- The scroller, its viewport and the list are forced transparent, since GTK gives a bare `list` the view background. The viewport paints nothing under Adwaita dark, captures byte-identical, and is named for the light path and future themes.
- A thread-local flag installs the provider once per process ([compared](../../../../notes/wolf-gnome/the-coordinator-and-its-windows.md)). `mod overlay_style;` is private in [`lib.rs`](../README.md#librs), since nothing outside the crate consumes it.

**Gotchas**

- The `entry`/`label` bottom margin is scoped to direct children: a new direct child of the box gains it, and row labels deliberately do not.

#### `palette.rs`

Purpose: the command-palette overlay: registry commands, an Open Recent row per usable recent directory, and a Switch to Window row per other window, whose `PaletteAction::SwitchWindow` carries the coordinator's window id.

**Decisions**

- One directory can yield both a Switch to Window row, raising that window as it stands, and an Open Recent row, Open Folder, which can focus a background tab.
- Activation records, closes, then dispatches: Close Window may tear the window down synchronously.

#### `picker.rs`

Purpose: the file-picker overlay, a search entry over ranked results, opened from `win.go-to-file` ([`actions.rs`](../README.md#actionsrs)). Activation tries `opener`, then sends `InputEvent::Open`, which records the file in the MRU. Its `pub(crate)` `next_selection`, `restored_index`, `activation_index` and `query_changed` are every overlay's, and `next_selection` also [`search_panel.rs`](../sidebar/README.md#search_panelrs)'s.

**Decisions**

- Each overlay's Enter re-ranks first when `query_changed` says the entry's text differs from the last ranking's, since GTK delays `search-changed`, and an Enter inside that delay would activate the previous query's top row.

**Gotchas**

- `FocusTarget` is `pub(crate)`, shared by the overlays, the tree and the search panel; [Window structure](../../../../notes/wolf-gnome/window-structure.md) says why it is a closure.
