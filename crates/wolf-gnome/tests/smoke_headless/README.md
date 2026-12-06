# wolf-gnome/tests/smoke_headless

The `smoke_headless` test binary: the smokes that launch the built app under `cage`, and the compositor-free guards over them, with the shared harness in `main.rs`, its crate root. The crate's other tests, and what is deliberately not smoked, are in [`tests/README.md`](../README.md), and what no test proves is in [What is still unproven](../../../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md). The rationale for the conventions below is in [the decisions of `smoke_headless/`](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md), under the heading of each group.

```sh
nix develop --command cargo test -p wolf-gnome --test smoke_headless
nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact <module>::<name>
```

The smokes run in the standard suite, inside the devShell, which supplies their toolchain ([Building and testing](../../../../build.md#building-and-testing)), and a missing tool fails a smoke rather than skipping it. `--exact` takes a smoke by its module path, as `editor::window_renders_typed_text_under_cage`, and a guard in `main.rs` by its bare name. The `#[ignore]`d smokes of `packaged.rs` drive the artifact `nix build .#wolf-gnome` installs, and `./tools/wolf-package-smoke.sh` and the Linux gate run them with the filter `packaged::` ([The Nix package](../../../../build.md#the-nix-package)).

## What the smokes cover

Each file's `//!` doc says what its smokes cover, and each smoke's doc its scenario and evidence. Every `*_under_cage` test is a cage smoke and every other test a compositor-free guard, and the summary's `passed` counts both.

A smoke asserts on OCR of a capture or a crop of it, on raw pixels, or, for a claim no capture carries, on readbacks the captive Neovim writes, files, the frozen saved state, the cage log or the exit status.

`lighthouse.rs`, `ink.rs` and `scrub_lists.rs` hold no smoke. `lighthouse.rs` re-exports wolf-test-support's Lighthouse colour oracle, and `symbols_fallback.rs` and `flake_exports.rs` compile the other two through `#[path]`, so they read glyphs and scrub lists as the smokes do.

## Smoke conventions

### Launching

- A cage smoke lives in a module `main.rs` declares, since `CAGE_SLOTS` bounds concurrency only within its process. It spawns `cage` only through `cage_command`, which gives each cage a private runtime directory and session bus, the pinned GTK settings and the smoke's environment, and `cage_is_only_spawned_through_the_isolating_helper` fails a spawn anywhere else under `tests/`. A scenario runs inside `cage` as one shell command.
- **No scenario sends input before `wait_ready`.** `cage_command` sets `WOLF_READY_FILE` and prepends a prelude that primes the seat's keyboard with a key-free `wtype ""`. After each launch the scenario calls `wait_ready "$app_pid" <died-code> "<label>"`, which returns once the app has written its pid there; a dead app exits with the died-early code, and one never ready exits 40 after 30 s, its `wolf-ready:` stderr lines naming the condition it was stuck on.
- A launch is a line of one quoted expansion, as `"$WOLF_BIN" &`, the only form `every_launch_waits_for_readiness_before_its_first_input` recognises, so a variable for one launch is exported on a line before it. No sleep stands between a launch and its `wait_ready`, and no delivery margin follows it, though the guard checks only the launch side. A sleep that waits for something else may follow, as `TREE_SETTLE` does, and `SETTLE` is the settle between steps.
- A launch with no saved state starts on `<cwd>/Untitled.md`, which the `VimEnter` [naming](../../../../specs/init-lua-contract.md#wolf_name_untitled_currentextra_collision) names, so a name readback before any `:e` compares against `wolf_gnome::save_ui::UNTITLED_SAVE_NAME`. The sidebar starts on its Files page, so a smoke shows the Search page with Ctrl+Shift+F, as `search_toggles.rs`'s `st_field` does, before it clicks inside it.
- Every smoke launches in a fresh temp working directory whose rendered page must be identical on every run, as `make_temp_cwd` and `SIDEBAR_FILLER_COUNT` say, and its state and seeded config directories are its own, as `smoke_config_dir` and `write_smoke_config` say.
- The seeded config carries no `gtk-titlebar-style`, so a two-tab smoke keeps the one-tab pane origin, which `titlebar_tabs.rs` checks. A smoke that clicks or reads the tab bar's own row, or a size that includes it, pins `native` through `titlebar_pinned_config_dir`, and its pane area then starts at `OVERLAY_ORIGIN_Y_EXPECTED + TAB_BAR_HEIGHT_EXPECTED`.
- A smoke resizes the window only by resizing the output, through `main.rs`'s `RESIZE_OUTPUT_FRAGMENT`, since `cage` maximizes every parentless toplevel to the output, and injects no pointer event after it, since every pixel model here holds at the launch size only.
- A smoke that can reach a native `gtk::FileDialog`, on its red path or its green one, exports `GDK_DEBUG=no-portals`, which keeps GTK's in-process chooser.
- No palette query separates `Preview` from `Preview in Browser`, so no smoke activates Preview in Browser, and a smoke that needs the preview beside its source types `prvan`.
- A scenario whose quit only ends its run, a one-window relaunch's first run included, calls `quit_app "<label>"`, whose doc in `main.rs` gives what it clears and its exit codes.

### Fixtures and OCR

- **A fixture must not be named after the term its smoke asserts on**, since the sidebar draws every file in the cwd by name and `:e` echoes it. A smoke whose subject is a tree row, such as the launch reveal, is the exception, and `fixture_guards.rs` lists each such term.
- A smoke that OCRs a capture registers each term it asserts on in `fixture_guards.rs`'s `ASSERTED_OCR_TERMS`, and each fixture and readback in its cwd in `RELAUNCH_FIXTURE_NAMES`. It writes its fixtures through `write_relaunch_fixtures`, which checks each; a fixture written another way is unchecked. The guards also check the sidebar fillers, the temp cwd's fixed path components and the fixture bodies an assertion derives from, every term lowercase.
- A fixture sits where only the feature can answer for it, as the preview-link smoke's source and target sit in a subdirectory, which a guard asserts.
- A new scenario parks the cursor off the asserted row with a normal-mode `o` then Escape, since the block cursor turns the glyph beneath it into noise, and keeps the sparse-text segmentation the helpers pass, since the default mode reads nothing on the light-on-dark grid.
- When a drawn word misreads, a smoke asserts another word or a fragment that reads, as `CONFIRM_OCR_OPTIONS` (`ancel`) and `ST_OCR_RG_EXITED` (`exited`) do, and never adds a reader or restyles the text. A term is measured on a kept capture or band crop with `tesseract <png> stdout --psm 11`, in the `regina on linux` command that ran the smoke, never on a `pango-view` render.
- A terminal marker ends its line, as `; echo` does, so it sits on a row of its own: a pane resize makes readline redraw and clear the prompt row.
- A colour claim is read from pixels, never OCR, which cannot tell light-on-dark from dark-on-light. Its sample band is derived from the pane-area constants and paired with a control band in the counterpart pane.
- A message smoke presses no key after the one that produced the message: any `Key`, `Mouse` or `Scroll` dismisses a non-prompt toast in `wolf_core`, and so do the drawer toggle, a focus move into a terminal pane and input to one. The completion popup closes on the next key too.

### Evidence

- **A red-run demonstration is a deliverable, not a formality.** A check can be aimed at the right property and still look somewhere the defect cannot appear, and only running the revert shows it.
- A scenario ends at its first failed readback and the Rust side at its first failing assertion, so a red is measured, never predicted. A leg table names each row's ID, assertion and kind, and nothing a run decides: the disabling edit and its red belong to the plan and the coder's report, keyed by the row's ID, since in the source both go stale on the next change. [`falsifier-text`](../../../../tools/lint/README.md#falsifier_text) keeps both out of the source.
- A smoke that compares a reading against a constant prints it on a `<smoke> readings:` line before the assertion, and a floor or ceiling keeps its argument in its constant's doc.
- **Frozen evidence is asserted before the exit status.** A frozen file that tells one cause from another is read before `status.success()`, guarded on its existence, since a later failure also exits non-zero.
- Run 2 of a relaunch smoke reads what it restored live, from Neovim or the page, since a view still waiting to apply [keeps its seed](../../../../notes/wolf-gnome/application-state.md#restoring-the-extras) in the save.
- **Exit codes carry meaning**: each cause has a code of its own. A scenario's band is declared in `main.rs`'s `exit_bands!` table, which `exit_bands_do_not_overlap` guards.
- A smoke closes a tab by its close button or a middle-click only once the tab is unmodified, typing `:set nomodified` in it first, since the close asks the tab's Neovim, which refuses while any of its buffers is modified.
- A focus chord is an intent the shell applies on a later wake, so a smoke clicks a pane before typing into it: a click's `focus_win` rides the ordered input channel ahead of the keys that follow it.

### Pixels and the pointer

- **No pointer smoke hardcodes a pixel inside a pane.** It measures the cell through the metrics path, font size and line height the app launches with, takes the origin from one probe click, and expresses every later target as a delta from it. The derived origin is a precondition whose message names the candidate causes in order. The header bar's toggle group and the search panel's toggles are clicked at targets built from libadwaita's metrics instead, since a click that misses them changes nothing and so fails.
- A green run puts the derived origin within `PANE_ORIGIN_TOLERANCE_PX` plus one cell, which cannot tell a stale constant from a current one. `PANE_ORIGIN_X_EXPECTED` and `PANE_ORIGIN_Y_EXPECTED` are derived by hand, from a solo pointer-smoke run's persisted probe readback crossed with a cell measured through `CellMetrics::for_font`, and a change that could move a pane's chrome owes that derivation again.
- A probe click gives the text grid's corner, and the crash overlay is anchored to the pane area's corner: neither origin is derived from the other.
- A divider handle of a single `gtk::Paned` whose span is known is pressed at a modelled position, anchored at the pane area's corner with each child floored at `editor_inset::min_pane_size`, as `zoom_pane.rs`'s `tree_handle_x` and `terminal.rs`'s `drawer_strip_edges` model it, and its drag precondition names a missed press first. The `pointer.rs` divider smokes bisect clicks against the window Neovim reports as current instead, clicking at the low bound before each probe.

### Neovim readbacks

- Under `ext_multigrid` a width readback uses `winwidth()`, which follows a grid resize, never `nvim_win_get_width()`, the layout width, which a divider drag leaves untouched.
- `winnr` order is not screen order: a split's new window comes first in `winnr` order, while `PaneTree::split` draws it right of or below its origin, so a smoke measures `<C-w>w`'s target.
- `&lines` depends on the drawer, so a smoke compares the outer grid only between readbacks in the same drawer state.
- An Ex command that an autocommand runs fires autocommands of its own only under `++nested`, so a cwd readback proves that Wolf heard a `:cd` only when a `DirChanged` autocommand writes it.

## Diagnosing a smoke

A failing smoke keeps its runtime directory, with its captures and `cage.log`, and prints its path and the log's tail, whose length `WOLF_SMOKE_CAGE_LOG_LINES` sets: unset it is `CAGE_LOG_TAIL_LINES`, and it takes a whole number of at least 1, or `all`. Under `regina on linux` it sits under the command's `TMPDIR`, in a container that ends with the command ([why](../../../../notes/gates.sh.md#temporary-directory)), so read it in the command that ran the smoke.

**Readings lines.** `-- --nocapture` shows each smoke's `<smoke> readings:` lines on a green run. When a code-block smoke's run count is wrong, its failure also lists each row's exact-colour hits against the majority threshold.

**`WOLF_GEOMETRY_LOG=1`** in the test's environment reaches every cage's app, and each smoke then prints its cage log's `wolf-geometry:` lines as it ends, green or red, in [`window.rs`](../../src/window.rs)'s format.

**`capture_row_hits`** reads a kept capture through `decode_capture`, the decoder every pixel smoke uses. With `WOLF_CAPTURE_PNG` naming a capture at the pinned output size, `WOLF_CAPTURE_COLOUR` a colour as `rrggbb`, and optionally `WOLF_CAPTURE_RECT` a half-open `x0,y0,x1,y1`, it prints that colour's per-row hits; without them, it checks the reader against a capture it paints itself.

```sh
WOLF_CAPTURE_PNG=<capture.png> WOLF_CAPTURE_COLOUR=252525 \
  nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact capture_row_hits --nocapture
```

**A hung smoke hangs rather than fails.** A scenario's trailing `wait "$app_pid"` has no timeout, so a wedged run holds its cage slot and the binary never finishes. Libtest's `has been running for over 60 seconds` line also names a smoke waiting for a slot, or one slow under load.

**A failure that appears only when the cages run together is most likely load, not isolation.** Reproduce it with `WOLF_SMOKE_JOBS=1` first, then under load, and read the kept runtime directory before touching a settle.

## Pointer injection

Real pointer events reach the GTK controllers through [`wolf-pointer-inject`](../../../../tools/wolf-pointer-inject/README.md), this repo's own long-lived virtual-pointer client, whose README owns why it must be long-lived and its command grammar. A smoke that injects a pointer event starts it inside `cage` before the app, so the seat carries pointer capability when GTK binds, waits for its readiness line, and drives it over a FIFO, where an ack means the compositor has processed the event.

The scenario holds the FIFO's write end open on a descriptor of its own for its whole run, and its trapped cleanup kills the helper before the app. In-gesture commands are paced, and the pacing is load-bearing: when a drag smoke flakes, raise the pacing interval and never touch an assertion.

libwayland's client debug output prints `interface#id.event`, so a grep for `@` matches nothing, which reads like no events delivered.
