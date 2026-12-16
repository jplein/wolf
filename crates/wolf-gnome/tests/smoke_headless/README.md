# wolf-gnome/tests/smoke_headless

The `smoke_headless` test binary: the tests that run under `cage`, the compositor-free guards over them, and their harness in `main.rs`, its crate root. The crate's other tests, what is deliberately not smoked and what no test proves are in [`tests/README.md`](../README.md). The rationale for the conventions below is in [the decisions of `smoke_headless/`](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md).

## Running the smokes

```sh
nix develop --command cargo test -p wolf-gnome --test smoke_headless
nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact <module>::<name>
```

The smokes run in the standard suite, inside the devShell, which supplies `cage`.

The file-open and window-command smokes run the `wolf` command at `target/debug/wolf`, which a bare `cargo test -p wolf-gnome` does not build: run `cargo build -p wolf-core --bin wolf` first.

Several cages run at once. `WOLF_SMOKE_JOBS=<n>` sets how many, and `1` runs them serially; unset, `parse_smoke_jobs` in `main.rs` derives it from the host's CPUs. Never overlap two `cargo test` runs: each sizes its slots for the whole host.

libtest's threads bound the cages too, so a `WOLF_SMOKE_JOBS` above `RUST_TEST_THREADS` needs that raised, within the limits of [test threads](../../../wolf-test-support/README.md#test-threads).

A guard in `main.rs` takes `--exact` by its bare name. The `#[ignore]`d smokes of `packaged.rs` drive the installed package, and [The Nix package](../../../../build.md#the-nix-package) says what runs them.

## What the smokes cover

Each file's `//!` doc says what its smokes cover, and each smoke's doc its scenario and evidence. Every `*_under_cage` test runs under `cage` and every other test is a compositor-free guard, and the summary's `passed` counts both. A cage smoke launches the app, and [the DOM tests](#the-stylesheets-dom-tests) this binary's `#[ignore]`d payload, which returns at once outside their cage.

A smoke asserts on OCR of a capture or a crop of it, on raw pixels, or, for a claim no capture carries, on readbacks the captive Neovim writes, files, the frozen saved state, the cage log or the exit status.

## The stylesheet's DOM tests

`preview_dom.rs` holds a test for each fixture of wolf-core's `tests/testdata/stylesheet/`: its payload loads the fixture's page, as `preview_page` composes it, into a view from `pane_view::new_preview_view` and runs [`MEASURE_SCRIPT`](../../../wolf-core/src/markdown/README.md) on it, and the test asserts that `check` finds no violation and the body's background is `Normal`'s or the theme's ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-stylesheets-dom-tests)). `-- preview_dom::` runs them.

A new fixture gets a test of its own here, and holds no image or link, since the view belongs to no pane.

## Smoke conventions

### Launching

- A cage smoke lives in a module `main.rs` declares. It spawns `cage` only through `cage_command`, which isolates each cage, and `cage_is_only_spawned_through_the_isolating_helper` fails a spawn anywhere else under `tests/`. A scenario runs inside `cage` as one shell command.
- **No scenario sends input before `wait_ready`.** `cage_command` sets `WOLF_READY_FILE` and primes the seat's keyboard with a key-free `wtype ""`, and after each launch the scenario calls `wait_ready "$app_pid" <died-code> "<label>"`, whose doc in `main.rs` gives its exits. An app never ready names what it waits on in `wolf-ready:` stderr lines.
- A launch is a line of one quoted expansion, as `"$WOLF_BIN" &`, the only form `every_launch_waits_for_readiness_before_its_first_input` recognises, so a variable for one launch is exported on a line before it. No sleep stands between a launch and its `wait_ready`, and no delivery margin follows it. A sleep that waits for something else may follow, as `TREE_SETTLE` does, and `SETTLE` is the settle between steps.
- A launch with no saved state starts on `<cwd>/Untitled.md`, which the `VimEnter` [naming](../../../../specs/init-lua-contract.md#wolf_name_untitled_currentextra_collision) names, so a name readback before any `:e` compares against `wolf_gnome::save_ui::UNTITLED_SAVE_NAME`. The sidebar starts on its Files page, so a smoke shows the Search page with Ctrl+Shift+F, as `search_toggles.rs`'s `st_field` does, before it clicks inside it.
- Every smoke launches in a fresh temp working directory whose rendered page must be identical on every run, as `make_temp_cwd` and `SIDEBAR_FILLER_COUNT` say, and its state and seeded config directories are its own, as `smoke_config_dir` and `write_smoke_config` say.
- The seeded config carries no `gtk-titlebar-style`, so a two-tab smoke keeps the one-tab pane origin, which `titlebar_tabs.rs` checks. A smoke that clicks or reads the tab bar's own row, or a size that includes it, pins `native` through `titlebar_pinned_config_dir`, and its pane area then starts at `OVERLAY_ORIGIN_Y_EXPECTED + TAB_BAR_HEIGHT_EXPECTED`.
- A smoke resizes the window only by resizing the output, through `main.rs`'s `RESIZE_OUTPUT_FRAGMENT`, and injects no pointer event after it.
- A smoke that can reach a native `gtk::FileDialog`, on its red path or its green one, exports `GDK_DEBUG=no-portals`.
- No palette query separates `Preview` from `Preview in Another Pane`, so no smoke activates Preview in Another Pane before it types `prv`, and a smoke that needs the preview beside its source types `prvan`.
- A palette query meant to select one command alone is checked before launch through `main.rs`'s `assert_palette_queries_are_unique`, so the row Enter runs rests on no ranking.
- `cage_command` removes `WOLF_INIT_LUA`, so every tab's core runs in a session server inside the app. A smoke that sets `WOLF_INIT_LUA` after it, or runs the package, attaches its folder tabs to session server processes. It keeps each state directory it hands an app inside its cage's runtime directory, through `sessions.rs`'s `server_state_dir`, and ends every server it started once its scenario exits and before it waits for `cage`, through `sessions.rs`'s `wait_for_cage` ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)).
- A scenario typing into a tab a `wolf new-window` or `new-tab` opened retries a typed readback that only that tab's Neovim can write until it lands, as `session_commands.rs`'s `sc_type_until` does ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)).
- A scenario whose quit only ends its run, a one-window relaunch's first run included, calls `quit_app "<label>"`, whose doc in `main.rs` gives what it clears and its exit codes.

### Fixtures and OCR

- **A fixture must not be named after the term its smoke asserts on.** A smoke whose subject is a tree row, such as the launch reveal, is the exception, and `fixture_guards.rs` lists each such term.
- A smoke that OCRs a capture registers each term it asserts on in `fixture_guards.rs`'s `ASSERTED_OCR_TERMS`, and each fixture and readback in its cwd in `RELAUNCH_FIXTURE_NAMES`. It writes its fixtures through `write_relaunch_fixtures`, which checks each.
- A fixture sits where only the feature can answer for it, as the preview-link smoke's source and target sit in a subdirectory, which a guard asserts.
- A new scenario parks the cursor off the asserted row with a normal-mode `o` then Escape, and keeps the sparse-text segmentation the helpers pass.
- When a drawn word misreads, a smoke asserts another word or a fragment that reads, as `CONFIRM_OCR_OPTIONS` and `ST_OCR_RG_EXITED` do, and never adds a reader or restyles the text. A term is measured on a kept capture or band crop with `tesseract <png> stdout --psm 11`, never on a `pango-view` render.
- A terminal marker ends its line, as `; echo` does, so it sits on a row of its own.
- A colour claim is read from pixels, never OCR. Its sample band is derived from the pane-area constants and paired with a control band in the counterpart pane.
- A message smoke presses no key after the one that produced the message, which [dismisses a toast](../../../../specs/architecture.md#input-events-front-end--core), and the completion popup closes on the next key too.

### Evidence

- **A red-run demonstration is a deliverable, not a formality**, and a red is measured, never predicted. A leg table names each row's ID, assertion and kind, and nothing a run decides: the disabling edit and its red belong to the plan and the coder's report. [`falsifier-text`](../../../../tools/lint/README.md#falsifier_text) keeps both out of the source.
- A smoke that compares a reading against a constant prints it on a `<smoke> readings:` line before the assertion, and a floor or ceiling keeps its argument in its constant's doc.
- A doc or message gives a reading taken off a capture, such as a pixel count, a row where something was found or a band's fraction, as an order of magnitude or a bound, never exactly, and a reading of nothing as none. A figure derived from the constants is exact and says so ([why](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#evidence)).
- **Frozen evidence is asserted before the exit status.** A frozen file that tells one cause from another is read before `status.success()`, guarded on its existence.
- Run 2 of a relaunch smoke reads what it restored live, from Neovim or the page, since a view still waiting to apply [keeps its seed](../../../../notes/wolf-gnome/application-state.md#restoring-the-extras) in the save.
- **Exit codes carry meaning**: each cause has a code of its own. A scenario's band is declared in `main.rs`'s `exit_bands!` table, which `exit_bands_do_not_overlap` guards.
- A smoke closes a tab by its close button or a middle-click only once the tab is unmodified, typing `:set nomodified` in it first.
- A smoke clicks a pane before typing into it, and never moves to it with a focus chord.

### Pixels and the pointer

- **No pointer smoke hardcodes a pixel inside a pane.** It measures the cell through the metrics path, font size and line height the app launches with, takes the origin from one probe click, and expresses every later target as a delta from it. The derived origin is a precondition whose message names the candidate causes in order. The header bar's toggle group and the search panel's toggles are clicked at targets built from libadwaita's metrics instead.
- A change that could move a pane's chrome owes `PANE_ORIGIN_X_EXPECTED` and `PANE_ORIGIN_Y_EXPECTED` a fresh derivation, which their docs give.
- A probe click gives the text grid's corner, and the crash overlay is anchored to the pane area's corner: neither origin is derived from the other.
- A divider handle of a single `gtk::Paned` whose span is known is pressed at a modelled position, as `zoom_pane.rs`'s `tree_handle_x` and `terminal.rs`'s `drawer_strip_edges` model it, and its drag precondition names a missed press first. The `pointer.rs` divider smokes bisect clicks against the window Neovim reports as current instead, clicking at the low bound before each probe.

### Neovim readbacks

- Under `ext_multigrid` a width readback uses `winwidth()`, which follows a grid resize, never `nvim_win_get_width()`.
- `winnr` order is not screen order, so a smoke measures `<C-w>w`'s target.
- `&lines` depends on the drawer, so a smoke compares the outer grid only between readbacks in the same drawer state.
- An Ex command that an autocommand runs fires autocommands of its own only under `++nested`, so a cwd readback proves that Wolf heard a `:cd` only when a `DirChanged` autocommand writes it.

## Diagnosing a smoke

A failing smoke keeps its runtime directory, with its captures and `cage.log`, and prints its path and the log's tail, whose length `WOLF_SMOKE_CAGE_LOG_LINES` sets: unset it is `CAGE_LOG_TAIL_LINES`, and `all` prints the whole log. Under `regina on linux` it ends with the command's container, so read it in the command that ran the smoke ([why](../../../../notes/gates.sh.md#temporary-directory)).

**Readings lines.** `-- --nocapture` shows each smoke's `<smoke> readings:` lines on a green run.

**`WOLF_GEOMETRY_LOG=1`** in the test's environment reaches every cage's app, and each smoke then prints its cage log's `wolf-geometry:` lines as it ends, green or red, in [`window.rs`](../../src/window.rs)'s format.

**`capture_row_hits`** reads a kept capture through the pixel smokes' own `decode_capture` and prints a colour's per-row hits.

```sh
WOLF_CAPTURE_PNG=<capture.png> WOLF_CAPTURE_COLOUR=252525 \
  nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact capture_row_hits --nocapture
```

**A hung smoke hangs rather than fails**: a scenario's trailing `wait "$app_pid"` has no timeout. Libtest's `has been running for over 60 seconds` line also names a smoke waiting for a slot, or slow under load.

**A failure seen only when the cages run together is most likely load.** Reproduce it with `WOLF_SMOKE_JOBS=1` first, then under load, and read the kept runtime directory before touching a settle.

## Pointer injection

Real pointer events reach the GTK controllers through [`wolf-pointer-inject`](../../../../tools/wolf-pointer-inject/README.md). A pointer smoke's body follows `main.rs`'s `POINTER_PREAMBLE`, whose doc gives how it starts, drives and stops the helper. In-gesture commands are paced: when a drag smoke flakes, raise the pacing interval and never touch an assertion.
