# wolf-gnome/tests

Integration tests for [`wolf-gnome`](../README.md). The crate has no Bazel target, so `cargo test` discovers every file here and no target needs wiring ([why](../../../notes/crates-wolf-gnome-decisions.md#platform-and-build)).

```sh
nix develop --command cargo test -p wolf-gnome
nix develop --command cargo test -p wolf-gnome --test <file stem>
```

The devShell is not optional, for the reasons [Activating the dev environment](../../../build.md#activating-the-dev-environment) gives. The rationale for the decisions below is in [the decisions of wolf-gnome's tests](../../../notes/crates-wolf-gnome-tests-decisions.md).

## What the tests cover

Each file's `//!` doc says what it covers.

Most test the library's pure code, with no display, Neovim or compositor: keys; a pane drag's gesture and its ghost's place; a scrollbar's geometry in rows, its presses, its drag's pace and its fade; the layout's arithmetic, pane damage and a wake's passes; the preview, with its editor cells, theme-change load, patch rule and the body it holds back during a full load; the page a pane hosts and, for an edit-in-place page, its frames, grid, scripts, menus, view and presses.

They also cover the sidebar, the overlays and the pickers; tabs and windows, and a tab's font size; the titlebar, the header bar's pane mode group and theme control, and the command line; the saved state and opening files; terminal panes; the session and remote seams; Save As; the About text; and the frame-time instrument with nothing armed.

The rest cover what pure code cannot reach:

- **A real Neovim**, with no display: typed keys and input-method commits, the pointer seams, the refusal toast, Edit in Place and a saved tab's modes on a tab's core, the automatic restart's limit, a tab's core on an in-process session server, and one on another machine through the real broker and relay behind a stand-in for `ssh`, which needs the `wolf` beside the app (`cargo build -p wolf-core --bin wolf`); and the guard that keeps every real-Neovim test off the user's Wolf state.
- **An offscreen paint** onto a Cairo image surface, in the pinned fonts: the grid, the toast, the popup, the command line and its caret, a terminal pane's canvas over a real session, the symbols face's fallback, the characters drawn in place of the font, and the strikethrough.
- **Files in the repository**: the release profile and the binary it builds, `flake.nix` against the Bazel side's vendored pins and treesitter languages and the packaged smokes' scrub lists, the Linux shell's export of the packages' dependency build, the file picker's source, which must rank with the bounded ranker, and the header bar's symbolic icons against the dark icons they redraw, through `rsvg-convert`.
- **The installed packages**: `packaged_layout.rs` reads the tree `nix build .#wolf-gnome` installs, from `WOLF_PACKAGE_OUT`, `bin/wolf`'s runtime beside it included, and `packaged_wolf.rs` the `wolf` package's, from `WOLF_PACKAGE_WOLF_OUT`, and runs a remote session's searches and an image against its server through a stand-in for `ssh`. Their tests are `#[ignore]`d, and the commands of [The Nix package](../../../build.md#the-nix-package) and [The `wolf` package](../../../build.md#the-wolf-package) build the packages and run them.
  - Both files check that each package's binaries keep their symbol table and crate list, and that its closure holds no Rust toolchain, vendored crate or dependency build.
- **The real window**: [`smoke_headless/`](smoke_headless/README.md) launches the built app under `cage`. Its edit-in-place smokes read the page, the slot's rows, the popup over it and the pane's grid, and [its DOM tests](smoke_headless/README.md#the-stylesheets-dom-tests) check the preview stylesheet and the active range's page logic in the laid-out DOM of a web view the app builds, [the typing path's](smoke_headless/README.md#the-typing-paths-dom-tests) what the app's in-place update keeps of such a page, and its load smokes a full load that another supersedes.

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

`common/mod.rs` re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) points to their rules. It also defines the helpers of the edit-in-place tests.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

## Deliberate test gaps

What this front-end does that is deliberately not smoked, and what covers it instead where anything does ([why](../../../notes/crates-wolf-gnome-tests-decisions.md#deliberate-test-gaps)).

- **A click on an item of the primary menu.** The action namespace's tests check that every item names a declared action with its command's title, a font size smoke reads its font size items off the open popover, and the smokes reach items' actions by their chords, the command drain and the palette.
- **The About dialog**, reachable only from the primary menu. The tests of [`about.rs`](../src/about.rs) and `about_notices.rs` assert its text's licence phrases, `actions.rs` pins its row and `command_action.rs` its `UiAction`.
- **A click on the header bar's Back and Forward buttons.** The Alt+Left smoke drives the action Back activates, and the tables of [`nav_ui.rs`](../src/nav_ui.rs) cover the buttons' sensitivity and per-pane rules. [`smoke_headless/sidebar_toggles.rs`](smoke_headless/sidebar_toggles.rs) does click the sidebar's toggle group.
- **The Files/Search group's insensitivity in a project-less window.** No smoke clicks the group there, and nothing asserts that `apply_selected_tab` desensitizes it.
- **The pane mode group as a person sees it**: its icons on a dark and a light header bar and dimmed while disabled, a real click's look, its tooltips on hover, and a window at the header bar's minimum width, which `cage`'s maximized window never is. The smoke `pane_mode_toggles.rs` reads its place and colours, and the icons and tooltips of a group it builds.
- **The Open File and Open Folder dialogs**, since no portal backend exists under `cage`. An Open Recent palette row reaches the same `AppShell::open_folder`, which [`smoke_headless/open_folder.rs`](smoke_headless/open_folder.rs) and `open_recent_from_a_folder_tab_opens_a_fresh_window_under_cage` drive. The save dialog is driven, under the in-process fallback [Smoke conventions](smoke_headless/README.md#smoke-conventions) requires.
- **Open Remote Folder's dialog and the typed-path dialogs** of a tab of another machine, since no smoke reaches another machine. `remote_ui.rs` covers what they take from their fields, and `remote_tab.rs` the broker calls behind them.
- **The edit-in-place page as a person sees it.** On a display, with a Markdown file in an edit pane, a person walks the page in this order. The edit-in-place smokes assert what the page and the slot show, where the completion popup opens, and what a click, a drag and an Alt-click do.
  - The command: Edit in Place's refusal toast, which no smoke shows, since the smokes run it only where it is offered. `edit_in_place_command.rs` runs `pane_view::edit_in_place` over a tab's core, and the tables of `command_action.rs` and `preview_ui.rs` pin its `UiAction` and its gate.
  - Typing: it feels immediate, nothing flashes at the slot, and the slot's raw rows look right.
  - A long document of their own: typing in a paragraph, splitting one, joining two and deleting one each show at once, the page does not jump when a body arrives, and a selection made in rendered text outside the edited block survives a pause in typing.
  - Moving through blocks: holding `j` and `k` through them feels immediate.
  - Scrolling a tall block: a wheel or trackpad scroll over the page, and through a code block taller than the window, is smooth, and empty rows show at most briefly at an edge.
  - The scroll commands: holding `Ctrl-E` and `Ctrl-Y` scrolls smoothly, `Ctrl-U` moves about half a page, `Ctrl-D` and `Ctrl-U` keep the cursor's place, and `zt`, `zz` and `zb` behave through a code block taller than the window.
  - A Visual selection: extending one by holding `j`, and holding `k` after `ggVG` on a long document, feel immediate.
  - Searching: a match on the rendered text reads as the same highlight as one in the raw rows, in light and dark.
  - A search line: on a long document, typing `/` and a pattern feels immediate, and at each key the blocks of the match it would land on show raw, in Neovim's own rows and colours, with the page rendered around them, as [The landing range](../../../specs/page-search.md#the-landing-range) says. A match far below moves the page once, to where Neovim's window shows it, further keys on that match leave it still, and `<Esc>` brings it back where it stood and `<CR>` leaves it there, as [Page rules](../../../specs/edit-in-place-page.md#page-rules) says.
  - A `:` line: `:s` on the cursor's line previews where the line stands, `:%s` turns to the window shown whole and back without reading as a jump, and the slot grows or shrinks by a row as a preview wraps a line, as [A preview's rows](../../../specs/page-search.md#a-previews-rows) says.
  - Clicking: a click on rendered text puts the cursor at or beside the clicked character and the text does not jump under the pointer, a double click in the raw rows selects a word, and an `https` link opens in the browser, which no smoke may launch ([why](../../../notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md)).
- **An edit pane restored plain in the real window.** The relaunch smokes of `restore.rs` read terms a grid and a page both draw, so none tells a pane restored plain from one restored in place. [`edit_in_place_view.rs`](smoke_headless/edit_in_place_view.rs) reads a pane restored in place, `edit_in_place_restore.rs` hands a saved tab to a tab's core through `pane_view::restore_saved_tab`, and wolf-core's [`edit_in_place_saved.rs`](../../wolf-core/tests/edit_in_place_saved.rs) restores and captures the modes, through a session server too.
- **Rename Terminal's name dialog**, from a terminal pane or the Rename picker, since no smoke runs Rename Terminal. `terminal_picker.rs` covers its target, placeholder and refusal, and wolf-core's [`terminal_names.rs`](../../wolf-core/tests/terminal_names.rs) the rename behind it.
- **The search panel's other routes**: a result activated over a preview pane, a click on a row, and a file row's collapse toggle. The table of `search_panel::activation_route` covers the first, and those of `row_activation` and `panel_rows` the toggle.
- **The restart of a session of another version**, its dialog and both its buttons, since no smoke starts a server of another version. `session_ui.rs` covers when a route restarts, prompts or refuses and the texts, `remote_tab.rs` a tab core's restart of one, and [PC11](../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc11-a-session-of-another-version-on-gnome) the rest.
- **A navigation the pane refuses before its own load starts**, which cancels that load, since no smoke can raise one in that moment. `preview_load_in_flight.rs` covers what `LoadInFlight` drops and keeps.
- **Unsaved-edit recovery as a scenario of its own.** wolf-core's [`swap_recovery.rs`](../../wolf-core/tests/swap_recovery.rs) covers the mechanism, and the crash smoke asserts the unsaved edit on screen after the restart and its absence before the crash.
