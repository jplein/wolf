# wolf-gnome/tests

Integration tests for [`wolf-gnome`](../README.md). The crate has no Bazel target, so `cargo test` discovers every file here and no target needs wiring ([why](../../../notes/crates-wolf-gnome-decisions.md#platform-and-build)).

```sh
nix develop --command cargo test -p wolf-gnome
nix develop --command cargo test -p wolf-gnome --test <file stem>
```

The devShell is not optional: it supplies GTK, exports `WOLF_NVIM_BIN` and `WOLF_RG_BIN`, and pins the font stack, which makes Pango measurement and Cairo rasterization reproducible enough to assert on pixels. The rationale for the decisions below is in [the decisions of wolf-gnome's tests](../../../notes/crates-wolf-gnome-tests-decisions.md).

## What the tests cover

Each file's `//!` doc says what it covers.

Most test the library's pure code, with no display, Neovim or compositor: keys; the drawer divider's arithmetic, the `gtk::Paned` chain's, pane damage and a wake's passes; the preview's link refusals, navigation, width, colours and scroll report; which page a pane hosts, and when an edit-in-place page is presented its window's frame, the grid answer its pane takes, the scripts that tell the page, where a menu anchored to a cell of the page opens and which of the page's answers for its view go to core.

The pure tests also cover the sidebar's search panel and toggles; the overlay list's scrolling, the file picker's rows, and the terminal pickers' rows, placeholders, open refusal and Rename Terminal's target.

They also cover tabs' titles, focus, bar placement, closing and moving, and Close Window and Quit; the titlebar's background; the command line's scroll; the saved state, the launch restore, window stacking, Open Folder, a request from outside Wolf and the `wolf` command's window and tab commands; terminal panes; the session and remote seams; Save As; the About text; and the frame-time instrument with nothing armed.

The rest cover what pure code cannot reach:

- **A real Neovim**, with no display: GDK keys and input-method commits typed into it, the pointer seams' clicks, drags and scrolls, the refusal toast, Toggle Edit in Place on a tab's core with its toast, a saved tab's edit pane modes handed to a tab's core, the automatic restart's limit, a tab's core closing on an in-process session server, a tab's core on another machine through the real broker and relay behind a stand-in for `ssh`, which needs the `wolf` beside the app (`cargo build -p wolf-core --bin wolf`), and the guard that keeps every real-Neovim test off the user's Wolf state.
- **An offscreen paint** onto a Cairo image surface, in the pinned fonts: the grid's paint and its backing canvas, the text of the toast, the popup and the command line on their cells, with the command line's caret, a terminal pane's canvas over a real session, the symbols face's fallback, the characters drawn in place of the font, and the strikethrough's place through the lowercase letters, in the grid and in a terminal pane.
- **Files in the repository**: the release profile and the binary it builds, `flake.nix` against the Bazel side's vendored pins and treesitter languages and the packaged smokes' scrub lists, the Linux shell's export of the packages' dependency build, and the file picker's source, which must rank with the bounded ranker.
- **The installed packages**: `packaged_layout.rs` reads the tree `nix build .#wolf-gnome` installs, from `WOLF_PACKAGE_OUT`, `bin/wolf`'s runtime beside it included, and `packaged_wolf.rs` the `wolf` package's, from `WOLF_PACKAGE_WOLF_OUT`, and runs a remote session's searches and an image against its server through a stand-in for `ssh`. Each is a different artifact from the checkout build. Their tests are `#[ignore]`d, and the commands of [The Nix package](../../../build.md#the-nix-package) and [The `wolf` package](../../../build.md#the-wolf-package) build the packages and run them.
  - Both files check that each package's binaries keep their symbol table and crate list, and that its closure holds no Rust toolchain, vendored crate or dependency build.
- **The real window**: [`smoke_headless/`](smoke_headless/README.md) launches the built app under `cage`. Its edit-in-place smokes read the page, the slot's rows, the popup over the page and the grid the pane takes, after a full-width flip too. In [its DOM tests](smoke_headless/README.md#the-stylesheets-dom-tests) it checks the preview stylesheet and the active range's page logic in the laid-out DOM of a web view the app's constructor builds, and its load smokes read what such a view reports of a full load that another supersedes.
  - The edit-in-place smokes also read the rows a scroll through a code block taller than the viewport draws, an edit pane a relaunch restores in place, and the page after `zt`, `Ctrl-D` and `L`.

A measured gap, something the code does that no test observes, is recorded in the part of its subject that [What is still unproven](../../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md) links, under `notes/`. Read that part before ticking a behaviour as covered, and add to it when a smoke is found not to discriminate.

## Adding a test file

- A rule goes in a pure seam and is tested there, in the seam's own `#[cfg(test)] mod tests` or in a file here. A real Neovim, an offscreen paint or a smoke is for what a seam cannot reach ([why](../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)).
- Every expected value is written out by hand, never computed by the function under test. Ids are chosen so that none equals an index asserted on, and window lists are passed out of stacking order, so only the code under test can put an answer right.
- A premise a case rests on, such as a fixture colour differing from the frame's default or a font size at which a Pango run overruns its box, is asserted before the assertions that rest on it. When one fails, choose another fixture by it, and never weaken the assertions it guards.
- A file that shares its cases with a Swift test keeps the Swift test's ids and bounds, and a case added on one side belongs on the other where the other can hold it. [Cases shared with wolf-gnome](../../wolf-macos/Tests/README.md#cases-shared-with-wolf-gnome) lists the pairs.
- A real-Neovim test builds every `CoreConfig` through `common::config` or `config_in`, which panic when no pinned Neovim resolves, with no opt-out like wolf-ffi's `WOLF_TEST_ALLOW_NVIM_SKIP`. A case that leaves insert mode drains, sleeps a settle window and drains again before it reads a snapshot, since leaving it sends follow-up flushes.
- A missing tool or input fails a test rather than skipping it. A test whose precondition the default suite cannot meet is `#[ignore]`d, and the command that runs it provides the precondition first, as the package steps do for `packaged_layout.rs` and `packaged_wolf.rs`.
- A script or binary that a test or the app runs is written through `write_executable`, as [Executables a test runs](../../wolf-test-support/README.md#executables-a-test-runs) requires.
- A key case builds a printable key from its glyph with a local `key_from_char`, since gdk4-rs has no `Key::from_unicode`. It asserts on letter case and named keys, never on shifted punctuation, which depends on the keyboard layout.
- A paint test samples pixels and never hashes the whole image ([why](paint_golden.rs)).
- A test adds no dependency that moves `Cargo.lock` ([why](release_profile.rs)).
- A guard over a repository file that is no Bazel runfile, such as `flake.nix` or the workspace `Cargo.toml`, lives in this crate ([why](release_profile.rs)). It reads the file with a line scanner whose formatting contract the file keeps: reformat the file, and never teach the scanner a second shape.
- A case that reaches another machine writes its `ssh` stand-in with `wolf_test_support::ssh_stand_in`, in a binary of its own, as `remote_tab.rs` does ([why](../../../notes/crates-wolf-gnome-tests-decisions.md#a-stand-in-for-ssh)).
- `frame_metrics_gate.rs` stays a binary of its own, and nothing in it calls `frame_metrics::install()`, which fixes for the whole process whether the instrument is on ([why](frame_metrics_gate.rs)).

## The shared harness — `common/mod.rs`

`common/mod.rs` re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) points to their rules. It also defines the helpers of the edit-in-place tests, among them `hold_setting`, which takes the binary's own lock on the edit-in-place setting for a case that writes it, and `start_tab`, which starts a tab's core over a session server inside the test.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

## Deliberate test gaps

What this front-end does that is deliberately not smoked, and what covers it instead where anything does ([why](../../../notes/crates-wolf-gnome-tests-decisions.md#deliberate-test-gaps)).

- **The primary menu popover.** The action namespace's tests check that every item names a declared action and carries its command's title from the registry, and the accelerator smokes activate items' actions by their chords. The `:WolfCloseWindow` smokes perform Close Window through the command drain, and the two-window smoke reaches New Window's action through the palette and Quit's through `Ctrl+Shift+Q`. No smoke activates `win.close-tab`, though the Close Tab smoke runs its `UiAction` from the palette.
- **The About dialog**, reachable only from that popover. The tests of [`about.rs`](../src/about.rs) and `about_notices.rs` assert its text's licence phrases, `actions.rs` pins its row and `command_action.rs` its `UiAction`.
- **A click on the header bar's Back and Forward buttons.** The Alt+Left smoke drives the action Back activates, and the tables of [`nav_ui.rs`](../src/nav_ui.rs) cover the buttons' sensitivity and per-pane rules. [`smoke_headless/sidebar_toggles.rs`](smoke_headless/sidebar_toggles.rs) does click the sidebar's toggle group.
- **The toggle group's insensitivity in a project-less window.** No smoke clicks the group there, and nothing asserts that `apply_selected_tab` desensitizes it.
- **The Open File and Open Folder dialogs**, since no portal backend exists under `cage`. An Open Recent palette row reaches the same `AppShell::open_folder`, which [`smoke_headless/open_folder.rs`](smoke_headless/open_folder.rs) and `open_recent_from_a_folder_tab_opens_a_fresh_window_under_cage` drive. The save dialog is driven, under the in-process fallback [Smoke conventions](smoke_headless/README.md#smoke-conventions) requires.
- **Open Remote Folder's dialog and the typed-path dialogs** of a tab of another machine, since no smoke reaches another machine. `remote_ui.rs` covers what they take from their fields, and `remote_tab.rs` the broker calls behind them.
- **Toggle Edit in Place's toast in the real window**, since the smokes of [`edit_in_place_page.rs`](smoke_headless/edit_in_place_page.rs) run the toggle only on an edit pane, where it shows none. `edit_in_place_toggle.rs` runs `pane_view::toggle_edit_in_place` over a tab's core, the tests of `command_action.rs` pin its `UiAction`, and its toast on a display is a person's check.
- **The edit-in-place page as a person sees it.** On a display, with a Markdown file in an edit pane, a person checks that typing, holding `j` and `k` through blocks, extending a selection by holding `j`, and holding `k` after `ggVG` on a long document feel immediate, that nothing flashes at the slot, and how the slot's raw rows look. The edit-in-place smokes assert what the page and the slot show, and where the completion popup opens.
- **The edit-in-place page's scroll and links.** On a display, a person checks that a wheel or trackpad scroll over the page, and through a code block taller than the window, is smooth, that empty rows show at most briefly at an edge, that holding `Ctrl-E` and `Ctrl-Y` scrolls smoothly, that `Ctrl-D` and `Ctrl-U` move about half a page and keep the cursor's place, that `zt`, `zz` and `zb` behave through a code block taller than the window, and that an `https` link opens in the browser, which no smoke may launch ([why](../../../notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md)).
- **An edit pane restored plain in the real window.** The relaunch smokes of `restore.rs` read terms a grid and a page both draw, so none tells a pane restored plain from one restored in place. [`edit_in_place_view.rs`](smoke_headless/edit_in_place_view.rs) reads a pane restored in place, `edit_in_place_restore.rs` hands a saved tab to a tab's core through `pane_view::restore_saved_tab`, and wolf-core's [`edit_in_place_saved.rs`](../../wolf-core/tests/edit_in_place_saved.rs) restores and captures the modes, through a session server too.
- **Rename Terminal's name dialog**, from a terminal pane or the Rename picker, since no smoke runs Rename Terminal. `terminal_picker.rs` covers its target, placeholder and refusal, and wolf-core's [`terminal_names.rs`](../../wolf-core/tests/terminal_names.rs) the rename behind it.
- **The search panel's other routes**: a result activated over a preview pane, a click on a row, and a file row's collapse toggle. The table of `search_panel::activation_route` covers the first, and those of `row_activation` and `panel_rows` the toggle.
- **The restart of a session of another version**, its dialog and both its buttons, since no smoke starts a server of another version. `session_ui.rs` covers when a route restarts, prompts or refuses and the texts, `remote_tab.rs` a tab core's restart of one, and [PC11](../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc11-a-session-of-another-version-on-gnome) the rest.
- **Unsaved-edit recovery as a scenario of its own.** wolf-core's [`swap_recovery.rs`](../../wolf-core/tests/swap_recovery.rs) covers the mechanism, and the crash smoke asserts the unsaved edit on screen after the restart and its absence before the crash.
