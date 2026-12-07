# Architecture

Wolf is a Markdown editor that embeds Neovim as its editing engine. The GUI is a front-end for Neovim, not an editor in its own right: Neovim owns all editor state — buffer, cursor, modes, syntax, undo, file I/O — and Wolf renders what Neovim tells it to render and forwards input back.

This document is the cross-crate view: what the components are, what crosses the boundaries between them, and the decisions that only make sense at the system level. Each crate's own constraints live in its `notes/<crate>-decisions.md`, linked below, and are not repeated here.

## Guiding principle

There is one hard rule everything else follows from:

> `wolf-core` must compile with no GUI toolkit in its dependency tree.

All the Neovim-specific work — and it is the large majority of the work — lives in `wolf-core` and is shared verbatim across platforms. Each platform front-end is a thin shell: native window chrome, native file dialogs, a paint backend, and OS-event translation. If a type from GTK or AppKit ever appears in core, the boundary has leaked.

The rule is checked rather than assumed, by the `wolf-core-deps` gate of [`gates.sh`](../gates.sh). How the gate checks it, and the dependencies chosen because they are toolkit-free, are in [wolf-core's decisions](../notes/crates-wolf-core-decisions.md#the-one-hard-rule).

## Components

| Crate                                          | Role                                                                                                                                                                                                                            | Built with            |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------- |
| [`wolf-core`](../crates/wolf-core/README.md)   | Everything Neovim-related, drawing no pixels. Spawns the captive `nvim --embed`, folds `redraw` into a snapshot, accepts abstract input, signals a wake.                                                                        | Cargo and Bazel       |
| [`wolf-ffi`](../crates/wolf-ffi/README.md)     | The swift-bridge surface over core, and the only crate swift-bridge touches.                                                                                                                                                    | Bazel                 |
| [`wolf-macos`](../crates/wolf-macos/README.md) | The AppKit front-end, over the bridge.                                                                                                                                                                                          | Bazel                 |
| [`wolf-gnome`](../crates/wolf-gnome/README.md) | The GTK 4 front-end, consuming core as an ordinary crate dependency.                                                                                                                                                            | Cargo, Linux only     |
| [`wolf-vt`](../crates/wolf-vt/README.md)       | The binding over libghostty-vt, Ghostty's terminal-emulation library; GUI-free, drawing no pixels. `wolf-core` depends on it for its terminal sessions. See [Building libghostty-vt](terminal-panes.md#building-libghostty-vt). | Cargo and Bazel       |
| [`runtime/nvim`](../runtime/nvim/README.md)    | The captive Neovim configuration, and [the `_G.wolf_*` RPC contract](init-lua-contract.md) core drives it through.                                                                                                              | Bundled as a resource |

Both front-ends do the same four things: paint the render state core produces, provide native chrome and dialogs, translate OS input into core's abstract input events, and bridge their native event loop to core's async runtime. They differ in how they reach core — see decision 1 — and in what they have built, which each crate's README states.

`wolf-gnome` has no Bazel target at all. That absence is deliberate and load-bearing: it is what keeps the GTK stack out of `wolf-core`'s Bazel dependency graph, so the guiding principle holds under the macOS build as well as under `cargo tree`.

## Architectural decisions

### 1. Core↔front-end boundary: swift-bridge on macOS, direct crate on Linux

Swift cannot import a Rust crate, so the macOS side needs a generated binding regardless. Wolf generates it with [`swift-bridge`](https://github.com/chinedufn/swift-bridge). Linux and GTK, being Rust, link `wolf-core` directly with no FFI at all.

The annotated bridge module lives in [`wolf-ffi`](../crates/wolf-ffi/README.md) and never in core. That containment is what keeps core's GUI-free rule enforceable, and it is the bridge crate's first decision — see [wolf-ffi's decisions](../notes/crates-wolf-ffi-decisions.md#containment).

The design constraint that follows: everything crossing to Swift has to be expressible over swift-bridge — plain structs, slices, opaque handles, and registered callbacks, with no Rust-only generics or trait objects on the line. `wolf-ffi` adapts core's API into that shape rather than distorting core to fit, and the GTK front-end consumes that same core API directly. The result is one front-end-facing surface rather than two divergent ones.

A uniform C ABI on both platforms is rejected. It would cost Linux its type safety and async ergonomics to buy a symmetry Wolf does not need, since the boundary is defined once in Rust either way.

### 2. Rendering: native paint per platform

The render-state model is toolkit-agnostic, and each front-end paints it natively: Cairo and Pango under GTK, CoreText and CoreGraphics under AppKit. This buys the best text rendering each OS offers, at the cost of writing the cell-painting loop twice — which is cheap once the render-state model exists.

The corollary is itself a contract: what to paint is a front-end decision and is not part of the core↔front-end contract. Core always publishes the full render state for every grid, and a front-end may decline to paint any of it. Core is never told, and the render state does not change.

A skip has to be provably invisible, and both front-ends exercise it on the same surface: a pane whose text grid is covered by an opaque Markdown-preview web view paints no grid. macOS proves the invisibility with the zero-tolerance containment seam in [`PaneOcclusion.swift`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), and additionally declines to read that grid's frame across the FFI. The GTK front-end needs no containment test at all, for a structural reason recorded in [Window structure](../notes/wolf-gnome/window-structure.md).

A shared portable canvas such as Skia or wgpu is rejected: it would force surface handles across the FFI and give up native text quality. The render-state model sits behind a clean interface, so a shared renderer could still be introduced later without touching core's logic.

### 3. Neovim is embedded as a child process over stdio

Core launches `nvim --embed` and speaks msgpack-RPC over its stdin and stdout. There are no sockets, and Wolf never attaches to a shared user Neovim instance. The launch flags, the isolation, and the supervision that owning a child process implies are core's own constraints — see [how core embeds Neovim](../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim).

### 4. Neovim owns the document model

Wolf has no document representation of its own. Opening a file is `edit <path>` and saving is `write` or `saveas`; because Markdown is plain text, Neovim's buffer is the document model. The grid is a projection of the visible viewport, never of the whole file.

### 5. Scrolling belongs to Neovim; the scrollbar is synthesized

The grid is sized to the visible viewport only, resized through `nvim_ui_try_resize` when the widget resizes. Scroll gestures are forwarded to Neovim as ordinary input; Neovim scrolls itself and emits `grid_scroll`. The editor widget is never placed inside a scrolled window that owns a tall child.

A scrollbar is therefore a projection, not a control. Its position and range come from the `win_viewport` event (`topline`, `botline`, `curline`, `linecount` — 0-based buffer line indices, with `botline` one past the last visible line). Whether a front-end draws one at all is its own decision, per decision 2.

### 6. Syntax highlighting is whatever Neovim produces

The front-ends are semantically dumb. A cell carries an `hl_id`, which resolves through the `hl_attr_define` and `default_colors_set` table into RGB plus attributes, which get painted. Treesitter, LSP semantic tokens, diagnostics, `Visual`, and `Search` are all decided inside Neovim and arrive pre-resolved. To change or extend highlighting you configure Neovim, never the renderer.

### 7. UI extensions: native command line / messages / completion (with `ext_multigrid` for native panes)

Core attaches with `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages`, and `rgb`. `ext_messages` implicitly enables `ext_cmdline` and forces `cmdheight=0`, so the outer grid 1 carries no command line: Neovim routes the command line, the completion menu, and messages off the grid into the `cmdline_*`, `popupmenu_*`, and `msg_*` events. Core folds those into `Snapshot.cmdline`, `Snapshot.pum`, and `Snapshot.toast` — see "The core↔front-end contract".

`ext_multigrid` moves window content onto per-window grids (id 2 and up), which is what lets a shell own a native split-pane layout instead of receiving Neovim's own splits drawn into a single grid.

How the three surfaces are presented is a front-end decision, per decision 2: each paints them from the snapshot fields with whatever native widget suits it, and both front-ends realize all three. The captive `init.lua` sets `wildoptions+=pum`, so cmdline completion arrives as a vertical popup rather than the horizontal wildmenu.

Two contract details bind any presentation. A `confirm()` dialog splits across two of the three fields — its question is a `confirm`-kind message in `toast` and its options line is `cmdline.prompt` — so a front-end that shows only one of them leaves the dialog unanswerable. And core, not the front-end, decides when a prompt toast goes: `redraw::cmdline_hide` stashes a confirm toast's messages and hides it, restoring them only for a matching re-prompt, because a resolve and an invalid keypress produce byte-identical hides.

The toast is also where a failure reaches the user. Neovim shows no error that an RPC request raised, so core logs every error Neovim answers an input event's request with, and echoes the Ex error in it as an `ErrorMsg`.

A front-end says why it refused a user action, or why one failed, through core's `echo_error` in the toast of the tab the user acted in, and logs it too. It echoes only while that tab's Neovim is alive: a stalled or dead Neovim is under the front-end's crash or stall overlay, which says why, and an echo queued to it would show after a restart. An action that reports every outcome in a dialog of its own reports a refusal there.

### 8. The captive Neovim is hermetic, pinned, and Markdown-only

Wolf ships its own Neovim, tuned for Markdown. It must not read the user's `~/.config/nvim`, plugins, or shada, and core locates the binary only through `WOLF_NVIM_BIN`, never through `PATH`. The isolation flags and the private state directories that enforce this belong to core — see [the decisions of wolf-core's `src/`](../notes/crates-wolf-core-src-decisions.md).

The captive `init.lua` lives in this repo at `runtime/nvim/init.lua` and is referenced by the build, so editor behavior is version-controlled alongside the code that depends on it. Swap files are deliberately left enabled, because they are what recovers unsaved edits after a crash restart. The one exception is a file whose path is too long for Neovim to name its swap uniquely, which gets none ([`runtime/nvim/README.md`](../runtime/nvim/README.md#decisions)).

A save first copies the file into a private directory and then overwrites the file in place, so a write that fails partway leaves the file as it was, and the copy stays behind; a write that succeeds deletes its copy ([`runtime/nvim/README.md`](../runtime/nvim/README.md#decisions)).

Each platform pins the binary its own way: the Nix devShell on Linux, and a sha256-pinned Neovim tree bundled into the `.app` on macOS, alongside the vendored plugin, colorscheme, treesitter parsers, and fonts. [Building Wolf](../build.md) holds the pinned versions and how each asset is downloaded and assembled.

### 9. The macOS UI: AppKit, Swift, Tahoe-only, all-Bazel — locked

The macOS front-end's foundations are fixed, and they are load-bearing rather than incidental: Tahoe (macOS 26) and newer only, AppKit rather than SwiftUI, Swift built with Xcode 26 or newer, and a Bazel build that is authoritative with the generated Xcode project used for debugging alone. Each of them, with its reason, is in [wolf-macos's decisions](../notes/crates-wolf-macos-decisions.md#platform-and-build).

The workspace-level half of that lock is the resolved `rules_swift`, `rules_apple`, `rules_xcodeproj`, and `apple_support` pins in `MODULE.bazel` — the highest releases that declare Bazel 8 compatibility and support Xcode 26 and the Tahoe SDK. Those live with the build they constrain, in [Building Wolf](../build.md).

### 10. Commands: one canonical id → two faces; the captive nvim stays hermetic

A command is a no-parameter, no-return user action, invocable from inside Neovim, from the native menu, and from the command palette. It is user-triggered only: there is no emit-on-attach, so a freshly attached core has an empty command queue.

One canonical snake_case id derives both faces. `wolf-core`'s `COMMAND_SPECS` maps each id to a PascalCase Ex-command such as `:WolfCloseWindow` (Neovim forces the uppercase first letter) and to an idiomatic Lua function `require('wolf').close_window()`. The mapping is stored explicitly as data rather than computed by a transform, so the registry is the single source of truth.

The registry stays canonical in core, and the front-end maps a discriminant to an action. Only the `command_kind` byte crosses the FFI — the front-end never learns the ids — and the `Command` enum's variant order is that byte, append-only for the reason every discriminant table here is. See [the bridge's decisions](../notes/crates-wolf-ffi-src-decisions.md#discriminant-tables-are-append-only), with the table itself in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs).

The captive Neovim stays hermetic, and that shapes what a command can be. The `wolf` Lua module and the `:Wolf*` Ex-commands exist for Wolf's own bundled configuration, not as a user keybinding hook. The captive Neovim's one user-config source is `init_user.lua` in `runtime_user/` under Wolf's state directory, which `init.lua` runs as its last statement ([`runtime/nvim/README.md`](../runtime/nvim/README.md#decisions)).

Because `--clean` means no clipboard integration, each front-end owns the system clipboard — `NSPasteboard` on macOS, `gdk::Clipboard` on Linux: Copy yanks the visual-mode selection over a blocking RPC so the shell can write it out, and Paste inserts through `nvim_paste`. On macOS a Markdown-preview pane is the one exception: Copy takes its bytes from the web view with no RPC at all.

Not every user-visible menu item is a command. A path-parameterized action such as Open Recent does not fit the no-argument model and is not a `Command` at all: macOS realizes it as a native dynamic submenu fed by a data accessor over the FFI, and `wolf-gnome` as a command-palette row carrying the path. A standard AppKit item such as Enter Full Screen carries no discriminant at all.

See [Command lifecycle](command-lifecycle.md) for the per-command inventory, the invocation-to-dispatch path, the three command flavors, and the checklist for adding one.

## The core↔front-end contract

The boundary is narrow and FFI-shaped (decision 1): only plain data crosses it, and no callback crosses it mid-stream. Everything below is delivered in one of three shapes.

- **A snapshot read under a wake.** Core folds state into a lock-guarded value and fires the front-end's wake callback; the front-end reads it on its UI thread and paints. Render state and the streaming sessions all use this shape.
- **A drainable queue.** Core enqueues discrete requests — layout intents, commands — in arrival order, and the front-end drains them on each wake.
- **A blocking query.** A few calls need an answer from Neovim before the front-end can act. Each returns a neutral fallback (`""`, `0`, `None`, an empty `Vec`) on any error or timeout, so no error channel crosses the boundary and a wedged nvim is indistinguishable from an empty answer.

One rule governs every wake: every change to the snapshot advances `Snapshot.generation`, and only a redraw `flush` advances `Snapshot.seq`. A snapshot-facing out-of-band [`wolf_*` notification](init-lua-contract.md#setup-helpers) that changes its facet advances `generation` and fires the same wake but leaves `seq` alone, so a front-end that gates its repaint on `seq` alone still misses every buffer, theme and preview update ([`redraw.rs`](../crates/wolf-core/src/redraw.rs)). A wake that leaves `generation` where a front-end last read it, such as a terminal session's publish, changed nothing the snapshot holds.

A `wolf_*` notification wakes the front-end when it changes something a front-end reads: the snapshot, a drainable queue, or the state behind a `WolfCore` accessor such as `live_cwd`, `live_terminals` or `terminal_frame`. A new notification is checked against this condition rather than against a list. Its handler fires the wake once the change is in place, unless the change brings a later wake of its own, and fires none when it changes nothing a front-end reads. The notifications whose handler fires no wake are examples:

- `wolf_fs_changed` only feeds the file-search rescan, and each affected session fires its own wake when a rescan swaps its list.
- `wolf_terminal_open` only hands the window to a runtime task, whose bind wakes the front-end through its own `wolf_buffers` emit.
- `wolf_cwd` changes `live_cwd`, but the `:cd` that fires it produces its own redraw flush, which arrives after it and wakes.

The FFI-level shape of each contract — the Swift-facing signatures and the opaque handle types — is in [`crates/wolf-ffi/src/lib.rs`](../crates/wolf-ffi/src/lib.rs), and the discriminant tables that are the ABI are in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs). What follows is the language-neutral form both front-ends consume.

### Output: render state (core → front-end)

`Snapshot` holds only flushed redraw state. The redraw handler applies each `redraw` notification to a working copy that only it reads, and at `flush` publishes each changed grid as an immutable frame with a version per row and a stamp per grid, replaces the other painting fields with the copy's, and advances `seq` and `generation`, so a read never sees a screen update partly applied. The write lock is held only for that swap, so a reader can clone the grid frames it needs and drop the lock before painting. Its painting fields:

- `grids: HashMap<u64, Arc<GridFrame>>` — one immutable frame per Neovim grid id. A `GridFrame` derefs to its `Grid` of cells, row-major, each `Cell` one grapheme cluster plus an `hl_id`. Its `row_versions` hold the `seq` at which each row last changed and its `stamp` the `seq` at which anything in it did; a resize, a clear or new default colors set every row, and a flush that leaves a grid untouched keeps its frame. Editor window content lives on grids `>= 2`; grid 1 is the outer grid.
- `highlights: HighlightTable` — the `hl_id` table plus the editor defaults. `resolve` applies defaults and reverse video, so a front-end paints `fg`/`bg` verbatim.
- `cursor: Cursor` — `grid`, `row`, `col`, and `mode_idx` into `mode_infos: Vec<ModeInfo>` (`name`, `shape`, `cell_percentage`, `attr_id`).
- `windows: HashMap<u64, WinInfo>` — keyed by grid id: the window handle `win`, `start_row`/`start_col`/`width`/`height` in outer-grid cells, and a `viewport` (`topline`, `botline`, `curline`, `linecount`) for a synthesized scrollbar.
- `seq: u64` — the frame counter.
- `generation: u64` — the change counter: every change to the snapshot advances it, a flush and each out-of-band facet alike.

The native widget surfaces are folded from the same notifications and published at the same `flush`:

- `cmdline: Cmdline` — `active`, `firstc`, `prompt`, `content` chunks, `pos` (a byte offset), `indent`, `level`.
- `pum: Pum` — `visible`, `items` (`word`/`kind`/`menu`/`info`), `selected`, and the anchor `grid`/`row`/`col`, where `grid == -1` anchors to the command line.
- `toast: Toast` — `visible` plus `messages`, each a `kind`, an `id` and styled `lines`.

The remaining facets arrive out-of-band, each from its own [`wolf_*` notification](init-lua-contract.md#setup-helpers), each advancing `generation` and firing the wake when it changes the facet, without bumping `seq`:

- `current_file: Option<PathBuf>`, `current_filetype: String`, `current_is_preview: bool`, `current_is_full_width: bool` — the active buffer, all four from one notification. `is_markdown_active`, `is_preview_active` and `is_full_width_active` read them as command gates.
- `active_win: Option<i64>`, `current_tabpage: i64` — the focused window and tabpage.
- `buffers: HashMap<i64, PathBuf>`, `win_buffers: HashMap<i64, WinBuffer>` — per-window buffer state keyed by window handle. `buffers` omits unnamed windows; the parallel `win_buffers` keeps them and adds `bufnr`, plus the drawer flag and the session the window shows.
- `full_width: HashMap<i64, bool>`, `previews: HashMap<i64, PreviewInfo>` — per-window, keyed by window handle.
- `markdown_ticks: HashMap<i64, u64>` — a `changedtick` per source buffer number.
- `tab_cwds: HashMap<i64, PathBuf>`, `open_files: HashMap<i64, TabFiles>` — per tabpage handle.
- `theme: ThemeColors` — the optional `WolfCursor` / `WolfTitlebar` colors (see "Theming"); every channel is `Option`.

Two rules bind a consumer of those maps. The first is that each is replaced wholesale on its notification — `markdown_ticks` alone upserts — so a closed window or tabpage vanishes rather than going stale.

The second is that tabpage scope varies from map to map, and assuming it uniform is how a consumer reads a background tabpage wrongly. `windows`, `grid_for_win`, `active_win` and `cursor` describe the current tabpage alone; `win_buffers`, `buffers`, `full_width` and `previews` are global across every tabpage, because `runtime/nvim/init.lua` builds them by sweeping `nvim_list_wins()`. `open_files` is keyed per tabpage, but its `files` are the instance's whole `buflisted` set and only its `active` is per-tab.

The consequence is worth stating outright: `pane_status` joins a grid to `windows`, so asking it about a background tabpage's grid answers `[No Name]` with an empty `abs_path` rather than failing. The working directory of a tabpage that is not current comes from `tab_cwds` through `cwd_for_tabpage`.

Field-level detail — why `Grid::resize` preserves rather than clears, why `WinInfo.hidden` is inert, why a toast keeps its colors while the command line does not — is in [`render.rs`](../crates/wolf-core/src/render.rs).

### Output: file-search session (core → front-end)

`start_file_search(wake)` returns a `FileSearch` whose `read()` yields an owned guard over `entries: Vec<FileEntry>`, `complete`, `truncated`, a monotonic `version`, and `tree`, the tree index of `entries`, which core builds with each `version` so a front-end never builds one. The recent-files seed is present synchronously; a background walk streams the rest in, bumping `version` and firing the same wake after each batch. Dropping or cancelling the handle stops the traversal. A `FileEntry` carries an absolute `path`, a root-relative `display`, and an optional `mru_rank`.

A live session also tracks the filesystem: a change on disk, which core's filesystem watcher reports, or one made through the captive Neovim re-walks the session and swaps its entry list, bumping `version` and firing the same wake, so a long-lived session — the tree sidebar — follows the project. A change the watcher cannot see waits for the next event that re-walks the session ([`wolf-core/search.md`](../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).

A `truncated` session lacks files by design, so a new file, from a `:w` or made on disk, starts no re-walk: the re-walk would reproduce the same truncated list. The file appears at the next re-walk that a forced event starts, such as a delete, a rename or the app regaining focus ([which events force](../notes/crates-wolf-core-src-decisions.md#present-limitations)).

Ranking belongs to core, not the front-end: `rank_matches` decides which entries match a query and in what order ([`rank.rs`](../crates/wolf-core/src/rank.rs)), so both front-ends and the tests agree on the result. Selection feeds back as an `Open` input event, which core also records in the per-project recent-files cache.

Content search and the sidebar's file tree use this same session shape over their own wake channels, and a new streaming capability should adopt it rather than inventing another — see [the snapshot-and-wake session pattern](../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern). Both traversals root at Neovim's live working directory read from a tracked cell rather than an RPC, so opening a picker never blocks on a wedged nvim.

A content-search session also hands the front-ends the rows they draw. `SearchSession::projection(budget)` returns its current version capped and windowed: the matched files in display order, at most `SEARCH_MAX_ROWS` line rows across them, each line cut to `budget` characters, beside the counts, `complete`, `truncated` and the notice a panel shows when it does not show every match. Core builds it once per version and budget and every read shares it, so a front-end draws from it and never projects the matches itself, which on the UI thread costs work that grows with every batch.

### Output: intents (core → front-end)

An intent is something only the platform can do, requested abstractly. Layout is the realized channel: core parses the captive nvim's [`wolf_layout`](init-lua-contract.md#wolf_setup_layoutchan) notifications into `LayoutIntent::Split { orientation, from, win }`, `FocusDir { dir, from }`, and `DrawerOpen { win }`, queued for `drain_intents()`. The shell owns the resulting pane geometry and binds each pane to a Neovim window and its grid.

The asymmetry between the three is the load-bearing part. A split and a drawer-open are performed by nvim and also reported, so the window and its grid genuinely exist by the time the shell reacts; a focus move is a pure intent that nvim does not act on, leaving the shell to resolve the neighbour in its own layout; a close has no intent in either direction and is observed through the `win_close` redraw event. Reversing any of the three breaks the side that depends on the other behaviour ([`layout.rs`](../crates/wolf-core/src/layout.rs)).

Zoom Pane is front-end geometry: nothing of it crosses the boundary as an intent, an input event or a Neovim command, and only the saved application state records it. The `zoom_pane` command toggles a view's active pane, the drawer included, between zoomed and not. A zoomed pane fills the whole pane area, and every other pane is hidden while its Neovim window, buffer and terminal session live on at their last grid and session size. With nothing to hide, one pane and no drawer, it does nothing.

Five things unzoom a view: Zoom Pane again; the zoomed pane closing by any path, such as Close Pane, `:close` or its shell exiting; a pane joining the layout, through the drawer opening or any split the front-end applies, from the split commands, `<C-w>s` or `<C-w>v`, `:split` or `:vsplit`, or an other-pane command, which unzooms first and then splits; a focus move to another pane; and Toggle Terminal. While zoomed, the other-pane commands treat the zoomed pane as the only pane and take their split path.

A focus move to another pane, by the `<C-w>` focus chords, a terminal pane's chords, or any path that moves Neovim's current window, such as `<C-w>w` or `:wincmd`, unzooms and focuses that pane. Its target is resolved from the zoomed pane in the unzoomed layout, as if the move had been made unzoomed, and a move with no target there keeps the zoom and the focus. Toggle Terminal unzooms and then opens the drawer, focuses it, or closes it as it would unzoomed. When the drawer is the zoomed pane, Toggle Terminal closes it, and the close unzooms as any zoomed pane's does.

A saved tab records the unzoomed layout and its zoomed pane, as [application-state.md](application-state.md) §2 and §5 define. A relaunch rebuilds the layout, the rebuild ending with Neovim's current window on the zoomed pane so that no focus move is left in flight to unzoom it, and then re-zooms it. The tab restores unzoomed when that pane is not restored: its file or preview source is gone, the rebuild falls back to one pane, or the restored pane has nothing to hide.

A Neovim crash-restart unzooms, because it rebuilds no saved leaf: the view's tree goes, each live split session comes back in a new split, and the drawer comes back through Toggle Terminal, each of which unzooms. A launch rebuild still pending at the restart is the exception, since it rebuilds the saved leaves and so re-zooms its leaf as a launch does. Unzooming restores the layout exactly, divider weights and the drawer's share included, fitted to the window's size at that moment, so a resize while zoomed resizes only the zoomed pane.

The non-layout intents — open and save dialogs, the window title, modified-versus-clean state — are designed and deferred.

Rebuilding a saved layout runs the other way and is a three-party contract rather than a two-party one. A front-end hands core a saved tree, core renders it to a JSON document, and `init.lua` decodes that document and recreates the windows, returning their handles in the same depth-first order the leaves were emitted in. The document deliberately differs from the saved tree's own serde shape, so core's renderer is its only producer — no front-end renders it, macOS included, which hands core the saved tab back across the FFI — and the renderer and the Lua decoder must agree; changing it on one side silently breaks the other. Once the handles return, core starts a session for each terminal leaf and binds it into that leaf's window.

### Output: commands (core → front-end)

A `Command` is a no-parameter, no-return user action, and its registry is canonical in core: one `CommandSpec { command, id, ex_command, title, menu }` per row of `COMMAND_SPECS`. A single snake_case id derives both faces — the Ex-command `:Wolf<Pascal>` and the Lua function `require('wolf').<snake>()` — and invoking either `rpcnotify`s [`wolf_command`](init-lua-contract.md#wolf_setup_commandschan-commands), which core folds onto the queue behind `drain_commands()` (decision 10). Commands are user-triggered only: nothing is emitted on attach, so a freshly attached core drains empty.

The `Command` variant order is the FFI `command_kind` discriminant and is append-only; the value table lives in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs). Only that discriminant crosses the FFI, so a native menu keeps its own item list while the command palette reads titles and groups from the registry through its own session.

Where a command lands is a front-end decision, and there are three answers: entirely in the shell (the font-size and sidebar commands issue no `InputEvent` at all), in a shell overlay (the pickers and the palette), or back into Neovim as an input event (Terminal, Use full width for content, Close Pane). [Command lifecycle](command-lifecycle.md) walks one end to end and lists what adding a command touches.

### Output: preview (core → front-end)

A preview pane is a real Neovim scratch buffer carrying [`b:wolf_preview_source`](init-lua-contract.md#wolf_ensure_preview_bufsource_buf-source_path), so the shell invents no document type of its own. Core reports one `PreviewInfo { source_bufnr, source_path, source_full_width }` per preview window in `Snapshot.previews`, and each source buffer's `changedtick` in `Snapshot.markdown_ticks`. The front-end joins the two by `source_bufnr`: when a tick advances it re-pulls through the blocking `render_preview(source_bufnr)`, which returns a complete HTML document with CSS and fonts inlined. Because the in-app render pins one theme and full width, that document's `<head>` is byte-identical on every render, including across a dark/light flip, so a front-end may replace only the body.

What a previewed document may do — the content security policy in that head, page script off in both web views, and the cancelling of every navigation a front-end did not issue — is specified in [Preview trust](preview-trust.md).

A pane's mode is derived, never stored: a pane is in preview mode iff its window appears in `Snapshot.previews`, and in edit mode otherwise. The Preview and Edit commands act in place on the active pane — `open_preview()` replaces its buffer with the preview scratch, and its inverse `edit_source()` replaces the preview with the source. Both return the resulting buffer number, or `0`, and the front-end learns the new bind on the next wake rather than from the return value.

Their other-pane flavors, `preview_in_other(target_win)` and `edit_in_other(target_win)`, split the decision across the boundary: the front-end chooses the target window from its own pane-tree geometry and passes it to core, with `0` requesting a split. The split and bind then happen atomically in the Lua helper, and a split surfaces to the shell as an ordinary vertical `Split` intent.

Pane mode also routes navigation: a preview-mode pane previews whatever a picker, an open dialog, or a sidebar row (the file tree, a search result) chooses, through `preview_file(win, path)` or `preview_buffer(win, bufnr)`. `preview_file` is also the link-follow entry, and its `path` must be absolute, because core does no relative resolution and Neovim would otherwise resolve it against its own working directory rather than the document's. Each returns the source bufnr or `0`, and on `0` the front-end falls back to a plain open or buffer switch, converting the pane to edit mode. `open_in_browser()` returns a loopback URL for the same rendered document (decision 10).

Two gotchas fall out of the scratch-buffer design. The path-based trackers skip preview scratch buffers, so a scratch name never surfaces as a real path in `current_file` or `buffers`. A preview scratch reports its source buffer's flags rather than its own, which is what keeps a menu gate or checkmark tracking the document instead of the pane.

**Content width.** A buffer's content area is capped near 90 columns and centered by default, in both the editor and its preview, and the Use full width for content command flips the buffer-local `b:wolf_full_width` for that one buffer. There is no global default-to-full-width setting; the per-buffer toggle is the only control.

The contract is three fields and one event: `full_width` keyed by window handle, `PreviewInfo.source_full_width` for a preview pane, `current_is_full_width` for the menu checkmark, and `InputEvent::ToggleFullWidth`. Applying the flag is the front-end's job, and it caps the content, never the pane: an editor pane centres its capped grid in the full pane, and a preview's web view spans its pane below the statusbar while an inline style on the page's root element caps and centres the content, so the page's scrollbar sits at the pane's edge and its margins scroll and click as the page — see [WolfMacOS's decisions](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width) and [GTK's](../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width).

That style travels outside the `<head>`, which stays byte-identical as described above. Terminal panes, the drawer's included, default to full width because `init.lua` seeds the flag on their placeholders, and the browser preview is always capped and carries no toggle.

**Cursor position.** A third out-of-band notification closes the loop from the editor cursor to the preview's scroll position. `wolf_markdown_cursor` carries three flat scalars `(source_bufnr, line, col)`, which core upserts into `Snapshot.markdown_cursors` keyed by the source buffer number — the same key space as `markdown_ticks` and `PreviewInfo.source_bufnr`, so a front-end joins all three on one key. An absent entry, or a `line` of `0`, is the cursor-unknown sentinel, and a front-end must not scroll for it.

The column semantics are the contract: `line` is a 1-based hard buffer line and `col` a 0-based character column, not a byte offset, so nothing on the path converts. They pair with the `wl-{L}-{C}` position markers `render_html` emits into the preview HTML. Whether a front-end scrolls at all is its own decision, per decision 2.

### Output: terminal sessions (core → front-end)

Terminals emulated in core by libghostty-vt, with Neovim keeping the layout through a placeholder window per terminal pane, are specified in [Terminal panes](terminal-panes.md). A window whose `win_buffers` entry carries a session is a terminal pane: the front-end paints it from `terminal_frame` and sends its input to the session API, never to the input channel. A session's publish fires the wake without bumping `seq`.

### Input: open requests (outside → front-end)

Requests from the `wolf` command reach the app over the channel [cli-and-file-open.md](cli-and-file-open.md#2-the-channel) §2 specifies. Core's listener queues each one for the front-end to drain on a wake, the drainable-queue shape above.

### Input: events (front-end → core)

The front-end pushes `InputEvent`s onto an ordered FIFO channel that a single consumer task translates into Neovim RPC. Delivery is fire-and-forget: the channel keeps keystrokes in order and fuses a run of consecutive `Key` events into one `nvim_input` call, so a burst produces one redraw flush.

- Input proper — `Key`, `Mouse`, `Scroll`. A mouse or scroll event carries its target grid with grid-local row and column, because under `ext_multigrid` each pane has its own window grid.
- Geometry — `Resize { cols, rows }` for the outer UI, `ResizeGrid { grid, cols, rows }` per pane, and `FocusWin { win }` for click-to-focus and resolved focus moves.
- Documents — `Open { path }`, `OpenAt { path, line, col }`, `Save`, `SaveAs { path, force }`, `SaveBufferAs { buf, path, force }`, `NewBuffer`, `Paste { text }`, `SwitchBuffer { win, bufnr }`, `ClosePane`. `SaveBufferAs` saves buffer `buf` rather than the current one. A restart renumbers buffers, so a front-end that pins `buf` reads `restart_generation` with it and sends the event through `send_input_pinned`, and core refuses the event when Neovim restarted after its buffer was pinned: it writes nothing, and the message toast says the save did not happen.
- Views — `Chdir { path }`, `SetTabpage { handle }`, `CloseTabpage { handle }`. `Chdir` applies `:tcd`, so in a Neovim that holds several tabpages it moves only the current one. On both front-ends every tab runs its own Neovim with one tabpage, so `:tcd` moves that tab alone.
- Toggles — `SetBackground { dark }`, `ToggleTerminal { id }`, `ToggleFullWidth`, `SetUiFocus { gained }`.
- Terminals — `BindTerminal { id, target }`, which shows a running session in a window behind the input queued before it.

Key translation happens in core, not the front-end: `key_to_notation` is the single source of Neovim notation, and a front-end delivers the already-shifted glyph for a printable character.

A `Key`, `Mouse` or `Scroll` also dismisses a showing message toast unless that toast is a `confirm` prompt, and so does the same deliberate action aimed at a terminal pane: a key, text, paste, mouse press or scroll sent to its session, a `ToggleTerminal` in either direction, or a `FocusWin` into a terminal pane. A `confirm` prompt is never dismissed this way. A dismissal by a terminal pane's action fires the wake without bumping `seq`, since no redraw flush need follow it. The exemption for a scroll gesture landing over the toast lives in the front-end, which never forwards that gesture.

Several variants delegate to [helpers](init-lua-contract.md#on-demand-helpers) in `runtime/nvim/init.lua`, so their behaviour is defined there rather than in core ([`input.rs`](../crates/wolf-core/src/input.rs)).

## Threading and event-loop model

`nvim-rs` is async on tokio; the platform UIs run their own event loops — glib on Linux, the AppKit run loop on macOS. Neither may block the other.

Core owns a tokio runtime on its own threads and updates the render-state snapshot there. On `flush` it invokes a front-end-registered wake callback. The callback marshals onto the UI thread — a glib idle source on Linux, dispatch-to-main on macOS — and triggers a paint that reads the snapshot. Input flows the other way as plain calls into core, which hands them to the tokio side to issue RPC.

The wake is the one piece each front-end implements. The snapshot and the RPC are entirely in core. Core's locking discipline around that snapshot is in [`wolf-core/threading.md`](../notes/wolf-core/threading.md#threading-and-locking).

On macOS the wake is routed rather than global, because one process-global callback per channel serves every tab's core. Each wake carries its core's token, which the front-end resolves to the owning tab. The mechanism, and why identity crosses the boundary as a plain scalar, is in [the bridge's decisions](../notes/crates-wolf-ffi-src-decisions.md#the-wake-is-a-registered-c-function-pointer-not-extern-swift); how a tab's core hands a wake to its view is in [WolfMacOS's decisions](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading). `wolf-gnome` gives each tab's core a wake closure of its own, so a wake carries no token and needs no routing at all.

## Theming

Theming goes through Neovim's highlight groups rather than through a parallel styling channel. Both front-ends realize the Neovim-to-chrome direction: on macOS the colorscheme reaches the cursor and the titlebar, and on `wolf-gnome` `WolfCursor` reaches its cursor paint, the titlebar rule reaches its header bar and tab bar, and an empty tab's "no folder open" view takes its own Neovim's `Normal` background by that rule without `WolfTitlebar`. Neither front-end realizes the front-end-to-Neovim direction: no OS colour is read into a highlight group. The OS-appearance channel below is separate and is realized on both.

**Front-end to Neovim, a present limitation.** Neither front-end reads live OS colours, such as `NSColor` or the accent colour, into Neovim's highlight groups. What crosses from the OS into Neovim is only the resolved appearance, as `background` ("OS appearance to Neovim" below). The limitation is recorded for each front-end in [`notes/wolf-gnome/present-limitations.md`](../notes/wolf-gnome/present-limitations.md) and [`notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md`](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#present-limitations).

**Neovim to app chrome.** A colorscheme drives two app-level colors through the optional highlight groups `WolfCursor` (background is the cursor fill, foreground the glyph color) and `WolfTitlebar` (background is the titlebar). These are never painted on the grid, so the redraw stream never carries them. Core installs a `ColorScheme` autocmd that notifies [`wolf_theme`](init-lua-contract.md#wolf_setup_theme_trackingchan) with the groups' effective colors, folded into the snapshot's theme field. An unset `WolfCursor` falls back to the reverse-video logic, and the vendored Lighthouse colorscheme defines it.

On both front-ends the titlebar background is `WolfTitlebar`'s background when set, and otherwise the `Normal` background the grid fills with, so the two match; only before the first frame, when neither is known, does it keep the toolkit's own colour. It follows a live `:colorscheme` or `:set background`, and is the same whether or not the window is focused. On `wolf-gnome` the titlebar is the header bar, and the tab bar, which sits inside it or below it according to `gtk-titlebar-style` and has no macOS counterpart, takes the same colour by the same rule either way. Lighthouse leaves `WolfTitlebar` unset, so the titlebar takes its `Normal` background.

The title text takes no colour from the colorscheme. It is drawn in the toolkit's title colours, focused or not, for the app's resolved appearance ("OS appearance to Neovim" below), not the OS's; on `wolf-gnome` so are the header bar's icons and the tabs' text.

**OS appearance to Neovim.** The user-level `appearance` config key (`auto`, `dark`, `light`; default `auto`) is read in core's GUI-free config module. Both front-ends resolve it at launch and push the result as `:set background=dark|light`, which re-sources the colorscheme, so the existing theme notification repaints the grid and the chrome with no new surface. In `auto` a front-end also observes live OS appearance changes and re-pushes; `dark` and `light` force the value and also set the app's own chrome so it matches. The config value is read at startup, so only `auto`'s response is live.

The two mechanisms differ and neither is portable. macOS reads `NSApp.effectiveAppearance`, observes it with KVO, and forces `NSApp.appearance`; `wolf-gnome` reads `adw::StyleManager`'s `dark` property, observes its notify signal, and calls `set_color_scheme` — `Default` for `auto`, which is libadwaita's own "follow the desktop", and `ForceDark` or `ForceLight` for a forced value.

## Build

See [Building Wolf](../build.md) for every command and workflow. In outline: on Linux, `wolf-core` and `wolf-gnome` build with Cargo under Nix. On macOS, `wolf-core`, `wolf-ffi` and the `wolf-macos` app all build with Bazel, with `rules_rust` and `crate_universe` consuming the same `Cargo.toml` and `Cargo.lock`.

One cross-cutting choice worth stating here: the C and link toolchain uses the host Xcode SDK rather than the older SDK inside Nix. That matters because `rusqlite` compiles a bundled SQLite through `cc`, and the two SDKs are not interchangeable for it.

Both platforms build libghostty-vt from its release tarball with a pinned Zig and link it statically ([Building libghostty-vt](terminal-panes.md#building-libghostty-vt)).

The `.app` bundles its own pinned Neovim, the captive `init.lua`, the vendored plugin and colorscheme trees, and its fonts, so a packaged app runs with no shell environment. The inventory and what consumes each item is in [`crates/wolf-macos/README.md`](../crates/wolf-macos/README.md).

## Deferred and open

- Whether a shared portable renderer, rather than a native paint backend per platform, ever earns its keep. See decision 2.
- **Marker granularity below the block.** A source line longer than `MARKER_COLUMN_STRIDE` is anchored inside its block, at the marker's true position in the rendered inline flow. A paragraph hard-wrapped into several shorter source lines is not: all of its `wl-{L}-0` markers resolve to the block's opening tag. Injection is suppressed entirely in a fenced code block, an HTML block and a table, which anchor to their opening tag, and in an image's alt text, which anchors just after the image. Generalizing is rejected rather than pending — an anchor between `<tbody>` and `<tr>` is foster-parented out of the table by the HTML parser, and one between `<ul>` and `<li>` is invalid.
- **Preview scroll-sync is macOS-only.** The GTK preview pane reads none of the `wl-{L}-{C}` markers `render_html` emits, and the browser preview reloads on a poll with no cursor coupling.
- **One preview theme ships.** The `PreviewTheme` enum, `theme_css`, and the embedded stylesheets are structured for more, with a config key as the intended selector. The preview follows the app's resolved light or dark appearance through a `prefers-color-scheme` block, and is not wired to the live Neovim colorscheme.

### Split panes — present limitations

These are scoped deliberately, and each has a clear direction.

- **Only windows Wolf opens itself become panes.** A pane comes from a `Split` intent, which [`wolf_do_split`](init-lua-contract.md#wolf_setup_layoutchan) in `runtime/nvim/init.lua` reports, from the drawer's `drawer_open`, or from a window core hands back to the front-end that asked for it, as the whole-tab split and a restored layout are. A window created another way — `:help`, quickfix, a location list, `:pedit`, `:diffsplit` — still gets a grid and a `WinInfo` but no pane, so its content is not shown. The direction is to auto-pane any unbound window grid.
- **Floating and external windows are ignored**, so they never appear as panes.

The lockout on Neovim-internal tabpage navigation is best-effort, because it lives in `runtime/nvim/init.lua`, so a determined user can still move a Neovim to a tabpage its front-end does not show ([`runtime/nvim/README.md`](../runtime/nvim/README.md)).
