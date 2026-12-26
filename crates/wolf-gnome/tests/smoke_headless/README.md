# wolf-gnome/tests/smoke_headless

The `smoke_headless` test binary: the smokes under `cage`, the guards over them, and their harness, whose modules `main.rs`'s `//!` doc names. The crate's other tests, what is deliberately not smoked and what no test proves are in [`tests/README.md`](../README.md). The rationale for the conventions below is in [the decisions of `smoke_headless/`](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md).

## Running the smokes

```sh
nix develop --command cargo test -p wolf-gnome --test smoke_headless
nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact <module>::<name>
```

The file-open and window-command smokes run the `wolf` command at `target/debug/wolf`, which a bare `cargo test -p wolf-gnome` does not build: run `cargo build -p wolf-core --bin wolf` first.

Several cages run at once. Under `cargo test`, `WOLF_SMOKE_JOBS=<n>` sets how many, `1` runs them serially, and one above `RUST_TEST_THREADS` needs that raised, within the limits of [test threads](../../../wolf-test-support/README.md#test-threads).

Under `cargo nextest run`, the `cage-smokes` group of [`.config/nextest.toml`](../../../../.config/nextest.toml) caps them at `DEFAULT_SMOKE_JOBS_CAP`, `WOLF_SMOKE_JOBS` bounds nothing, and a smoke run outside the group fails. Never overlap two runs of either runner: each sizes its bound for the whole host.

A guard in `main.rs` takes `--exact` by its bare name. The `#[ignore]`d smokes of `packaged.rs` drive the installed package, and [The Nix package](../../../../build.md#the-nix-package) says what runs them.

## What the smokes cover

Each file's `//!` doc says what its smokes cover, and each smoke's doc its scenario and evidence. Every `*_under_cage` test runs under `cage` and every other test is a compositor-free guard.

## The stylesheet's DOM tests

`preview_dom.rs` loads every fixture of wolf-core's `tests/testdata/stylesheet/` into the app's own preview view, each in a cage of its own and in the theme it names, and asserts that [`check`](../../../wolf-core/src/markdown/README.md) finds no violation ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-stylesheets-dom-tests)). `stylesheet_manuscript_takes_the_editors_cells_under_cage` runs the Manuscript fixture again with editor cells of its own on the page's root.

`-- preview_dom::` runs them. Each page is measured with the active range's page logic installed and nothing active.

`stylesheet_links_take_lighthouses_face_under_cage` and `stylesheet_links_take_a_bold_italic_undercurl_face_under_cage` load each link fixture under Lighthouse's link face and under a bold italic undercurl one. Each reads the page with the pointer off its links, and again with [`wolf-pointer-inject`](../../../../tools/wolf-pointer-inject/README.md)'s pointer over its first link.

A new fixture needs no test of its own here. It holds no image but a `data:` one, and nothing clicks a link in one.

`preview_dom.rs` also runs wolf-core's swap check in a cage of its own, which times the page logic's `swap()` of two bodies and asserts that the sheets keep their [selector cost](../../../../specs/markdown-stylesheet.md#selector-cost). It also runs wolf-core's [parts](../../../../specs/markdown-stylesheet.md#parts) checks, each in a cage of its own: the tree check over every fixture of wolf-core's stylesheet, active-range and parts directories, and the layout and cost checks on the long document.

It runs wolf-core's [call checks](../../../../specs/edit-in-place-page.md#active-range) and [patch checks](../../../../specs/edit-in-place-page.md#the-patch), each in a cage of its own, reads the cell across a `present()` and a root style, loads every stylesheet fixture with the cell's probe in place, and reads a painted range's colour from the view's snapshot, before a patch and after one, which no wolf-macos test can ([why](../../../../notes/crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges)).

## The typing path's DOM tests

`preview_patch.rs` loads a page core renders into the app's own preview view, in a cage of its own per test as the stylesheet's DOM tests do ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-stylesheets-dom-tests)), patches it with the app's `preview_patch_script` and core's body for an edit, and asserts which top-level elements and images the page keeps, that its body equals core's, where its scroll offset and the cursor's anchor stay, and that the page reports the offset the update leaves. `-- preview_patch::` runs them.

Their images are `data:` URIs, since a view that belongs to no pane gets no image through the `wolf-preview:` scheme.

## The active range's DOM tests

`preview_active_range.rs` runs every fixture of wolf-core's `tests/testdata/active-range/` the same way, and asserts that [`check`](../../../wolf-core/src/markdown/README.md) finds no violation of [Active range](../../../../specs/edit-in-place-page.md#active-range) in its scenario's readings ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-stylesheets-dom-tests)). `-- preview_active_range::` runs them.

Each page's root is capped narrower than the cage's viewport, and a page whose content column starts within the root's padding fails as a premise. `cell.markdown` also runs on a full-width root, whose content column must start within its padding.

## Smoke conventions

### Launching

- A cage smoke lives in a module `main.rs` declares. It spawns `cage` only through `cage_command`, which isolates each cage, and `cage_is_only_spawned_through_the_isolating_helper` fails a spawn anywhere else under `tests/`. A scenario runs inside `cage` as one shell command.
- **No scenario sends input before `wait_ready`.** After each launch the scenario calls `wait_ready "$app_pid" <died-code> "<label>"`.
- A launch is a line of one quoted expansion, as `"$WOLF_BIN" &`, the only form `every_launch_waits_for_readiness_before_its_first_input` recognises, so a variable for one launch is exported on a line before it. No sleep stands between a launch and its `wait_ready`, and no delivery margin follows it. A sleep that waits for something else may follow, as `TREE_SETTLE` does.
- A launch with no saved state starts on `<cwd>/Untitled.md`, so a name readback before any `:e` compares against `wolf_gnome::save_ui::UNTITLED_SAVE_NAME`. The sidebar starts on its Files page, so a smoke shows the Search page with Ctrl+Shift+F, as `search_toggles.rs`'s `st_field` does, before it clicks inside it.
- Every smoke launches in a fresh temp working directory whose rendered page must be identical on every run, as `make_temp_cwd` and `SIDEBAR_FILLER_COUNT` say, and its state and seeded config directories are its own, as `smoke_config_dir` and `write_smoke_config` say.
- The seeded config carries no `gtk-titlebar-style`, so a two-tab smoke keeps the one-tab pane origin. A smoke that clicks or reads the tab bar's own row, or a size that includes it, pins `native` through `titlebar_pinned_config_dir`, and its pane area then starts at `OVERLAY_ORIGIN_Y_EXPECTED + TAB_BAR_HEIGHT_EXPECTED`.
- A smoke resizes the window only by resizing the output, through `RESIZE_OUTPUT_FRAGMENT`, and injects no pointer event after it.
- A smoke that can reach a native `gtk::FileDialog`, on its red path or its green one, exports `GDK_DEBUG=no-portals`.
- No palette query separates `Preview` from the other titles that start with `Preview`, and a command in the command MRU outranks every better match, so no smoke activates from the palette, before it types `prv` or `prvan`, another command that query matches. A smoke that needs the preview beside its source types `prvan`.
- A palette query meant to select one command alone is checked before launch through `main.rs`'s `assert_palette_queries_are_unique`.
- `cage_command` removes `WOLF_INIT_LUA`, so every tab's core runs in a session server inside the app. A smoke that sets it again, or runs the package, starts servers for its folder tabs: it keeps their state directories inside its cage's runtime directory through `sessions.rs`'s `server_state_dir`, and ends them before it waits for `cage` through `wait_for_cage` ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)).
- A scenario typing into a tab a `wolf new-window` or `new-tab` opened retries a typed readback that only that tab's Neovim can write until it lands, as `session_commands.rs`'s `sc_type_until` does.
- A Neovim step that must wait for another tab's selection, such as a background tab queueing a command, waits for a file the scenario creates once a readback from the selected tab lands, never for a timer, as `close_tab.rs`'s batch smoke does ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)).
- A scenario whose quit only ends its run, a one-window relaunch's first run included, calls `quit_app "<label>"`.

### Fixtures and OCR

- **A fixture must not be named after the term its smoke asserts on.** A smoke whose subject is a tree row is the exception, and `fixture_guards.rs` lists each such term.
- A smoke that OCRs a capture registers each term it asserts on in `fixture_guards.rs`'s `ASSERTED_OCR_TERMS`, and each fixture and readback in its cwd in `RELAUNCH_FIXTURE_NAMES`. It writes its fixtures through `write_relaunch_fixtures`, which checks each.
- A fixture sits where only the feature can answer for it, as the preview-link smoke's source and target sit in a subdirectory, which a guard asserts.
- A new scenario parks the cursor off the asserted row with a normal-mode `o` then Escape, and keeps the sparse-text segmentation the helpers pass.
- When a drawn word misreads, a smoke asserts another word or a fragment that reads, as `CONFIRM_OCR_OPTIONS` does, and never adds a reader or restyles the text. A term is measured on a kept capture or band crop with `tesseract <png> stdout --psm 11`, never on a `pango-view` render.
- A terminal marker sits on a row of its own, ending its line as `; echo` does.
- A colour claim is read from pixels, never OCR. Its sample band is derived from the pane-area constants and paired with a control band in the counterpart pane.
- A smoke that tells the preview's pixels from the editor's by a seeded colour keeps that element out of every editor pane it samples.
- A smoke that OCRs a term on an edit-in-place page keeps the cursor out of that term's unit.
- A message smoke presses no key after the one that produced the message, which [dismisses a toast](../../../../specs/architecture.md#input-events-front-end--core), and the completion popup closes on the next key too.

### Evidence

- **A red-run demonstration is a deliverable, not a formality**, and a red is measured, never predicted. A leg table names each row's ID, assertion and kind, and nothing a run decides: the disabling edit and its red belong to the plan and the coder's report. [`falsifier-text`](../../../../tools/lint/README.md#falsifier_text) keeps both out of the source.
- A doc or message outside a smoke names the smoke whose assertion it cites, as "the appearance smoke's assertion 6", never "assertion 6" alone.
- A smoke's doc states its own reason, and never points to another file's heading by its words.
- A smoke that compares a reading against a constant prints it on a `<smoke> readings:` line before the assertion, and a floor or ceiling keeps its argument in its constant's doc.
- A doc or message gives a reading taken off a capture or a clock as an order of magnitude or a bound, never exactly, and a reading of nothing as none. A figure derived from the constants is exact and says so ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#evidence)).
- **Frozen evidence is asserted before the exit status.** A frozen file that tells one cause from another is read before `status.success()`, guarded on its existence.
- A smoke runs a script in a page through the test-only `smoke-page-script` action, which `WOLF_SMOKE_PAGE_SCRIPT` arms, over the cage's bus as `edit_in_place_view.rs` does, and waits for its answer line ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#evidence)).
- Run 2 of a relaunch smoke reads what it restored live, from Neovim or the page ([why](../../../../notes/wolf-gnome/application-state.md#restoring-the-extras)).
- **Exit codes carry meaning**, with the line a scenario echoes as it exits. `main.rs`'s `exit_bands!` table, which `exit_bands_do_not_overlap` guards, declares each scenario's band and is full, so a new scenario declares none and reuses the shared preamble's codes and its helpers', as `edit_in_place_click.rs` does. The table holds none of the codes scenarios share, the preambles' and `quit_app`'s (`QUIT_APP_TIMEOUT_EXIT` and `QUIT_APP_STATUS_EXIT` in `readiness.rs`), so a new band is checked against them by hand.
- A smoke closes a tab by its close button or a middle-click only once the tab is unmodified, typing `:set nomodified` in it first.
- A smoke clicks a pane before typing into it, and never moves to it with a focus chord.

### Pixels and the pointer

- **No pointer smoke hardcodes a pixel inside a pane.** It measures the cell through the metrics path, font size and line height the app launches with, takes the origin from one probe click, and expresses every later target as a delta from it. The header bar's toggle group and the search panel's toggles are clicked at targets built from libadwaita's metrics instead.
- A change that could move a pane's chrome owes `PANE_ORIGIN_X_EXPECTED` and `PANE_ORIGIN_Y_EXPECTED` a fresh derivation, which their docs give.
- A probe click gives the text grid's corner, and the crash overlay is anchored to the pane area's corner: neither origin is derived from the other.
- A page's view starts at the pane area's corner moved down by the statusbar strip, and ends at the tab's command-line strip, which `preview_theme_pane_area()` counts in the area, so a smoke takes the page's height from its `innerHeight`, not from the area ([measurement](../../../../notes/edit-in-place-measurements-clicks.md#the-click-smokes-view)).
- A divider handle of a single `gtk::Paned` whose span is known is pressed at a modelled position, as `zoom_pane.rs`'s `tree_handle_x` models it, and its drag precondition names a missed press first. The `pointer.rs` divider smokes bisect instead, clicking at the low bound before each probe.

### Neovim readbacks

- Under `ext_multigrid` a width readback uses `winwidth()`, never `nvim_win_get_width()`.
- `winnr` order is not screen order, so a smoke measures `<C-w>w`'s target.
- `&lines` depends on the drawer, so a smoke compares the outer grid only between readbacks in the same drawer state.
- An Ex command that an autocommand runs fires autocommands of its own only under `++nested`, so a cwd readback proves that Wolf heard a `:cd` only when a `DirChanged` autocommand writes it.

## Diagnosing a smoke

A failing smoke keeps its runtime directory, with its captures and `cage.log`, and prints its path and the log's tail, whose length `WOLF_SMOKE_CAGE_LOG_LINES` sets. Under `regina on linux` it ends with the command's container, so read it in the command that ran the smoke ([why](../../../../notes/gates.sh.md#temporary-directory)).

**`WOLF_GEOMETRY_LOG=1`** in the test's environment makes each smoke print its cage log's `wolf-geometry:` lines as it ends, in [`window.rs`](../../src/window.rs)'s format.

**`WOLF_ACTIVE_RANGE_LOG=1`** makes an app write to its cage log the lines `ACTIVE_RANGE_LOG_ENV`'s doc in [`page_presentation.rs`](../../src/preview/page_presentation.rs) lists, of an edit-in-place page's active range, popup, views and presses. A smoke that reads them sets it on its own command and prints them as readings.

**`capture_row_hits`** prints a kept capture's per-row hits of a colour, run as its doc in `capture.rs` says.

**A hung smoke hangs rather than fails**: a scenario's trailing `wait "$app_pid"` has no timeout. Libtest's `has been running for over 60 seconds` line also names a smoke waiting for a slot, or slow under load.

**A failure seen only when the cages run together is most likely load.** Reproduce it under `cargo test` with `WOLF_SMOKE_JOBS=1` first, then under load, and read the kept runtime directory before touching a settle.

## Pointer injection

A pointer smoke's body follows `POINTER_PREAMBLE`, whose doc gives how it drives [`wolf-pointer-inject`](../../../../tools/wolf-pointer-inject/README.md). In-gesture commands are paced: when a drag smoke flakes, raise the pacing interval and never touch an assertion.
