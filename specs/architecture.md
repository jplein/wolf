# Architecture

Wolf is a Markdown editor that embeds Neovim as its editing engine. The GUI is a front-end for Neovim, not an editor in its own right: Neovim owns all editor state — buffer, cursor, modes, syntax, undo, file I/O — and Wolf renders what Neovim tells it to render and forwards input back.

This document is the cross-crate view: what the components are, what crosses the boundaries between them, and the decisions that only make sense at the system level. Each crate's own constraints live in its `notes/<crate>-decisions.md`, linked below, and are not repeated here.

## Guiding principle

There is one hard rule everything else follows from:

> `wolf-core` must compile with no GUI toolkit in its dependency tree.

All the Neovim-specific work — and it is the large majority of the work — lives in `wolf-core` and is shared verbatim across platforms. Each platform front-end is a thin shell: native window chrome, native file dialogs, a paint backend, and OS-event translation. If a type from GTK or AppKit ever appears in core, the boundary has leaked.

The rule is checked rather than assumed, by the `wolf-core-deps` gate of [`gates.sh`](../gates.sh). How the gate checks it, and the dependencies chosen because they are toolkit-free, are in [wolf-core's decisions](../notes/crates-wolf-core-decisions.md#the-one-hard-rule).

## Components

| Crate                                          | Role                                                                                                                                                     | Built with            |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------- |
| [`wolf-core`](../crates/wolf-core/README.md)   | Everything Neovim-related, drawing no pixels. Spawns the captive `nvim --embed`, folds `redraw` into a snapshot, accepts abstract input, signals a wake. | Cargo and Bazel       |
| [`wolf-ffi`](../crates/wolf-ffi/README.md)     | The swift-bridge surface over core, and the only crate swift-bridge touches.                                                                             | Bazel                 |
| [`wolf-macos`](../crates/wolf-macos/README.md) | The AppKit front-end, over the bridge.                                                                                                                   | Bazel                 |
| [`wolf-gnome`](../crates/wolf-gnome/README.md) | The GTK 4 front-end, consuming core as an ordinary crate dependency.                                                                                     | Cargo, Linux only     |
| [`wolf-vt`](../crates/wolf-vt/README.md)       | The binding over libghostty-vt, Ghostty's terminal-emulation library, for `wolf-core`'s terminal sessions. GUI-free, drawing no pixels.                  | Cargo and Bazel       |
| [`runtime/nvim`](../runtime/nvim/README.md)    | The captive Neovim configuration, and [the `_G.wolf_*` RPC contract](init-lua-contract.md) core drives it through.                                       | Bundled as a resource |

Both front-ends do the same four things: paint the render state core produces, provide native chrome and dialogs, translate OS input into core's abstract input events, and bridge their native event loop to core's async runtime. They differ in how they reach core — see decision 1 — and in what they have built, which each crate's README states.

A front-end reaches core only through a session server, which owns a `WolfCore` and serves it to a `SessionClient` in the front-end's process: a folder tab's session's own server process, or a server inside the application for an empty tab, and for a folder tab when the application cannot start a server process ([application-state.md §8](application-state.md#8-one-neovim-per-tab)). `WolfCore` satisfies `CoreApi` as the client does, so core's own tests drive a `WolfCore` through the calls a front-end makes on its client. [Sessions](sessions.md) specifies the server and the protocol.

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

A skip has to be provably invisible. Both front-ends skip the text grid of a pane that an opaque web view covers with a rendered Markdown page, a preview's or that of an edit pane that edits in place, and each proves it its own way: [macOS](../crates/wolf-macos/Sources/WolfKeyMap/README.md#previews) with a containment seam, [GTK](../notes/wolf-gnome/window-structure.md) by its structure.

A shared portable canvas such as Skia or wgpu is rejected: it would force surface handles across the FFI and give up native text quality. The render-state model sits behind a clean interface, so a shared renderer could still be introduced later without touching core's logic.

#### Cells drawn from code

In every cell a front-end paints, Box Drawing (U+2500–257F), Block Elements (U+2580–259F), Braille Patterns (U+2800–28FF), the Powerline separators U+E0B0–E0B7, and the sextants (U+1FB00–1FB3B) and octants (U+1CD00–1CDE5) of Symbols for Legacy Computing and its Supplement are drawn from code, never from the font. Each fills its whole cell, line spacing included, with its edges on device pixels, so that the lines and blocks of neighbouring cells join.

[`wolf_core::cell_shapes`](../crates/wolf-core/src/cell_shapes.rs) defines their shapes once, and each front-end draws them natively wherever it paints a cell. Text a front-end draws as one run, not cell by cell, keeps the font's glyphs.

### 3. Neovim is embedded as a child process over stdio

Core launches `nvim --embed` and speaks msgpack-RPC over its stdin and stdout. Neovim gets no socket of its own, and Wolf never attaches to a shared user Neovim instance. The launch flags, the isolation, and the supervision that owning a child process implies are core's own constraints — see [how core embeds Neovim](../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim).

### 4. Neovim owns the document model

Wolf has no document representation of its own. Opening a file is `edit <path>` and saving is `write` or `saveas`; because Markdown is plain text, Neovim's buffer is the document model. The grid is a projection of the visible viewport, never of the whole file.

### 5. Scrolling belongs to Neovim; the scrollbar is synthesized

The grid is sized to the visible viewport only, resized through `nvim_ui_try_resize` when the widget resizes. Scroll gestures are forwarded to Neovim as ordinary input; Neovim scrolls itself and emits `grid_scroll`. The editor widget is never placed inside a scrolled window that owns a tall child.

A scrollbar is therefore a projection, not a control. Its position and range come from the `win_viewport` event (`topline`, `botline`, `curline`, `linecount` — 0-based buffer line indices, with `botline` one past the last visible line). Whether a front-end draws one at all is its own decision, per decision 2.

An edit pane that edits in place is the exception while it shows its page ([Edit in place](pane-model.md#edit-in-place)): no scroll gesture over it reaches Neovim, one over the page scrolls it, and Neovim's refit pins its window's view to the active range.

### 6. Syntax highlighting is whatever Neovim produces

The front-ends are semantically dumb. A cell carries an `hl_id`, which resolves through the `hl_attr_define` and `default_colors_set` table into RGB plus attributes, which get painted. Treesitter, LSP semantic tokens, diagnostics, `Visual`, and `Search` are all decided inside Neovim and arrive pre-resolved. To change or extend highlighting you configure Neovim, never the renderer.

### 7. UI extensions: native command line / messages / completion (with `ext_multigrid` for native panes)

Core attaches with `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages`, and `rgb`. `ext_messages` implicitly enables `ext_cmdline` and forces `cmdheight=0`, so the outer grid 1 carries no command line: Neovim routes the command line, the completion menu, and messages off the grid into the `cmdline_*`, `popupmenu_*`, and `msg_*` events. Core folds those into `Snapshot.cmdline`, `Snapshot.pum`, and `Snapshot.toast` — see "The core↔front-end contract".

`ext_multigrid` moves window content onto per-window grids (id 2 and up), which is what lets a shell own a native split-pane layout instead of receiving Neovim's own splits drawn into a single grid.

How the three surfaces are presented is a front-end decision, per decision 2: each paints them from the snapshot fields with whatever native widget suits it, and both front-ends realize all three. The captive `init.lua` sets `wildoptions+=pum`, so cmdline completion arrives as a vertical popup rather than the horizontal wildmenu.

Two contract details bind any presentation. A `confirm()` dialog splits across two of the three fields — its question is a `confirm`-kind message in `toast` and its options line is `cmdline.prompt` — so a front-end that shows only one of them leaves the dialog unanswerable. And core, not the front-end, decides when a prompt toast goes ([why](../notes/crates/wolf-core/src/redraw/fold.rs.md#confirm-dialog-stash)).

The toast is also where a failure reaches the user. Neovim shows no error that an RPC request raised, so core logs every error Neovim answers an input event's request with, and echoes the Ex error in it as an `ErrorMsg`.

A front-end says why it refused a user action, or why one failed, through core's `echo_error` in the toast of the tab the user acted in, and logs it too. It echoes only while that tab's Neovim is alive: a stalled or dead Neovim is under the front-end's crash or stall overlay, which says why, and an echo queued to it would show after a restart. An action that reports every outcome in a dialog of its own reports a refusal there.

### 8. The captive Neovim is hermetic, pinned, and Markdown-only

Wolf ships its own Neovim, tuned for Markdown. It must not read the user's `~/.config/nvim`, plugins, or shada, and core locates the binary only through `WOLF_NVIM_BIN`, never through `PATH`. The isolation flags and the private state directories that enforce this belong to core — see [the decisions of wolf-core's `src/`](../notes/crates-wolf-core-src-decisions.md).

The captive `init.lua` lives in this repo at `runtime/nvim/init.lua` and is referenced by the build, so editor behavior is version-controlled alongside the code that depends on it. Swap files are deliberately left enabled, because they are what recovers unsaved edits after a crash restart.

Each platform pins the binary its own way: the Nix devShell on Linux, and a sha256-pinned Neovim tree bundled into the `.app` on macOS, alongside the vendored plugin, colorscheme, treesitter parsers, and fonts. [Building Wolf](../build.md) holds the pinned versions and how each asset is downloaded and assembled.

### 9. Commands: one canonical id → two faces; the captive nvim stays hermetic

A command is a no-parameter, no-return user action, invocable from inside Neovim, from the native menu, and from the command palette.

One canonical snake_case id in core's `COMMAND_SPECS` derives both faces, the `:Wolf*` Ex-command and its Lua function inside Neovim, and the native discriminant ([Command lifecycle](command-lifecycle.md#1-overview)).

The registry stays canonical in core, and the front-end maps a discriminant to an action. Only the `command_kind` byte crosses the FFI — the front-end never learns the ids — and the `Command` enum's variant order is the order of those bytes, append-only for the reason every discriminant table here is: a removed command's byte is retired, never reused. See [the bridge's decisions](../notes/crates-wolf-ffi-src-decisions.md#discriminant-tables-are-append-only), with the table itself in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs).

The captive Neovim stays hermetic, and that shapes what a command can be. The `wolf` Lua module and the `:Wolf*` Ex-commands exist for Wolf's own bundled configuration, not as a user keybinding hook. The captive Neovim's one user-config source is `init_user.lua` in `runtime_user/` under Wolf's state directory, which `init.lua` runs as its last statement ([`runtime/nvim/README.md`](../runtime/nvim/README.md#decisions)).

Because `--clean` means no clipboard integration, each front-end owns the system clipboard — `NSPasteboard` on macOS, `gdk::Clipboard` on Linux: Copy in an editor pane yanks the visual-mode selection over a blocking RPC so the shell can write it out, and Paste inserts through `nvim_paste`.

Not every user-visible menu item is a command. A path-parameterized action such as Open Recent does not fit the no-argument model, so it is no `Command`, and each front-end offers it its own way.

See [Command lifecycle](command-lifecycle.md) for the per-command inventory, the invocation-to-dispatch path, the three command flavors, and the checklist for adding one.

## The core↔front-end contract

The boundary is narrow and FFI-shaped (decision 1): only plain data crosses it, and no callback crosses it mid-stream. Everything below is delivered in one of three shapes.

- **A snapshot read under a wake.** Core folds state into a lock-guarded value and fires the front-end's wake callback; the front-end reads it on its UI thread and paints. Render state, the streaming sessions and the pane layout use this shape, the layout read once `sync_panes` has advanced it.
- **A drainable queue.** Core enqueues discrete requests — layout intents, commands — in arrival order, and the front-end drains them on each wake.
- **A blocking query.** A few calls need an answer from Neovim before the front-end can act. Each returns a neutral fallback (`""`, `0`, `None`, an empty `Vec`) on any error or timeout, so no error channel crosses the boundary and a wedged nvim is indistinguishable from an empty answer.

The API is `CoreApi`, and a `SessionClient` keeps the contract through its server. It reads the snapshot from a replica folded, with the same fold, from the notifications its server forwards, fills its drainable queue from what the server sends, and turns a blocking query into a request the server runs as core runs it, with the same neutral fallback on the client's own timeout too ([Sessions](sessions.md#requests)). What a client answers otherwise is in [Sessions](sessions.md#the-client).

One rule governs every wake: every change to the snapshot advances `Snapshot.generation`, and only a redraw `flush` advances `Snapshot.seq`.

A snapshot-facing out-of-band [`wolf_*` notification](init-lua-contract.md#setup-helpers) that changes its facet advances `generation` and fires the same wake but leaves `seq` alone, so a front-end that gates its repaint on `seq` alone still misses every buffer, theme and preview update ([`redraw.rs`](../crates/wolf-core/src/redraw.rs)). A wake that leaves `generation` where a front-end last read it, such as a terminal session's publish, changed nothing the snapshot holds.

A `wolf_*` notification wakes the front-end when it changes something a front-end reads: the snapshot, a drainable queue, or the state behind a `WolfCore` accessor such as `live_cwd`, `live_terminals` or `terminal_frame`. A new notification is checked against this condition rather than against a list. Its handler fires the wake once the change is in place, unless the change brings a later wake of its own, and fires none when it changes nothing a front-end reads.

The FFI-level shape of each contract — the Swift-facing signatures and the opaque handle types — is in [`crates/wolf-ffi/src/lib.rs`](../crates/wolf-ffi/src/lib.rs), and the discriminant tables that are the ABI are in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs). What follows is the language-neutral form both front-ends consume.

### Output: render state (core → front-end)

`Snapshot` holds only flushed redraw state. The redraw handler applies each `redraw` notification to a working copy that only it reads, and at `flush` publishes each changed grid as an immutable frame with a version per row and a stamp per grid, replaces the other painting fields with the copy's, and advances `seq` and `generation`, so a read never sees a screen update partly applied. The write lock is held only for that swap, so a reader can clone the grid frames it needs and drop the lock before painting. Its painting fields:

- `grids: HashMap<u64, Arc<GridFrame>>` — one immutable frame per Neovim grid id. A `GridFrame` derefs to its `Grid` of cells, row-major, each `Cell` one grapheme cluster plus an `hl_id`. Its `row_versions` hold the `seq` at which each row last changed and its `stamp` the `seq` at which anything in it did; a resize, a clear or new default colors set every row, and a flush that leaves a grid untouched keeps its frame. Editor window content lives on grids `>= 2`; grid 1 is the outer grid.
- `highlights: HighlightTable` — the `hl_id` table plus the editor defaults. `resolve` applies defaults and reverse video, so a front-end paints `fg`/`bg` verbatim.
- `cursor: Cursor` — `grid`, `row`, `col`, and `mode_idx` into `mode_infos: Vec<ModeInfo>` (`name`, `shape`, `cell_percentage`, `attr_id`).
- `windows: HashMap<u64, WinInfo>` — keyed by grid id: the window handle `win`, `start_row`/`start_col`/`width`/`height` in outer-grid cells, and a `viewport` (`topline`, `botline`, `curline`, `curcol`, `linecount`) for a synthesized scrollbar and for the cursor and top line a saved view captures.
- `in_place_frames: HashMap<i64, InPlaceFrame>` — each `in_place` window's frame, published with its rows.
- `seq: u64` — the frame counter.
- `generation: u64` — the change counter: every change to the snapshot advances it, a flush and each out-of-band facet alike.

The native widget surfaces are folded from the same notifications and published at the same `flush`:

- `cmdline: Cmdline` — `active`, `firstc`, `prompt`, `content` chunks, `pos` (a byte offset), `indent`, `level`.
- `pum: Pum` — `visible`, `items` (`word`/`kind`/`menu`/`info`), `selected`, and the anchor `grid`/`row`/`col`, where `grid == -1` anchors to the command line.
- `toast: Toast` — `visible` plus `messages`, each a `kind`, an `id` and styled `lines`.

The remaining facets arrive out-of-band from [`wolf_*` notifications](init-lua-contract.md#setup-helpers), each advancing `generation` and firing the wake when it changes the facet, without bumping `seq`:

- `current_file: Option<PathBuf>`, `current_filetype: String`, `current_is_preview: bool`, `current_is_full_width: bool` — the active buffer, all four from one notification. `is_markdown_active`, `is_preview_active` and `is_full_width_active` read them as command gates.
- `active_win: Option<i64>` — the focused window.
- `buffers: HashMap<i64, PathBuf>`, `win_buffers: HashMap<i64, WinBuffer>`, `full_width: HashMap<i64, bool>`, `previews: HashMap<i64, PreviewInfo>`, `in_place: HashMap<i64, InPlaceInfo>` — per-window state keyed by window handle, all from one notification, so they always describe the same windows. `buffers` omits unnamed windows; the parallel `win_buffers` keeps them and adds `bufnr`, plus the drawer flag and the session the window shows. A preview window is in `previews` and in neither buffer map, an `in_place` window is in both, and every window is in `full_width`.
- `markdown_ticks: HashMap<i64, u64>` — a `changedtick` per source buffer number.
- `preview_bodies: HashMap<i64, PreviewBody>` — the body core last rendered per buffer number that a preview or an `in_place` window shows. Core's own renderer writes it, not a notification, and each publish advances `generation` and fires the wake like a facet.
- `tab_cwd: Option<PathBuf>`, `open_files: Option<TabFiles>` — the tab's working directory and its open files, each `None` until Neovim first reports it.
- `theme: ThemeColors` — the optional `WolfCursor` / `WolfTitlebar` colors, `NormalFloat`'s, the groups a preview page's colours fall back through, and Neovim's `background` (see "Theming"); every channel is `Option`.

Each of these facets is replaced wholesale on its notification, `markdown_ticks` alone upserting, so a closed window vanishes rather than going stale. `wolf_markdown_cursor` also moves the cursor of an `in_place` entry.

Field-level detail is in [`render.rs`](../crates/wolf-core/src/render.rs).

### Output: file-search session (core → front-end)

`start_file_search(wake)` returns a `FileSearch` whose `read()` yields an owned guard over `entries: Vec<FileEntry>`, `complete`, `truncated`, a monotonic `version`, and `tree`, the tree index of `entries`, which core builds with each `version` so a front-end never builds one. In process the recent-files seed is present synchronously, and through a session client it arrives with the server's first update ([sessions.md](sessions.md#searches)); a background walk streams the rest in, bumping `version` and firing the same wake after each batch.

Dropping or cancelling the handle stops the traversal. A `FileEntry` carries an absolute `path`, a root-relative `display`, and an optional `mru_rank`.

A live session also tracks the filesystem: a change on disk, which core's filesystem watcher reports, or one made through the captive Neovim re-walks the session and swaps its entry list, bumping `version` and firing the same wake, so a long-lived session — the tree sidebar — follows the project. A change the watcher cannot see waits for the next event that re-walks the session ([`wolf-core/search.md`](../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).

A `truncated` session lacks files by design, so a new file, from a `:w` or made on disk, starts no re-walk: the re-walk would reproduce the same truncated list. The file appears at the next re-walk that a forced event starts, such as a delete, a rename or the app regaining focus ([which events force](../notes/crates-wolf-core-src-decisions.md#present-limitations)).

Ranking belongs to core, not the front-end: `rank_matches` decides which entries match a query and in what order ([`rank.rs`](../crates/wolf-core/src/rank.rs)), so both front-ends and the tests agree on the result. Selection feeds back as an `Open` input event, which core also records in the per-project recent-files cache.

Content search and the sidebar's file tree use this same session shape over their own wake channels, and a new streaming capability should adopt it rather than inventing another — see [the snapshot-and-wake session pattern](../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern). Both traversals root at Neovim's live working directory read from a tracked cell rather than an RPC, so opening a picker never blocks on a wedged nvim.

A content-search session also hands the front-ends the rows they draw. `SearchSession::projection(budget)` returns its current version capped and windowed: the matched files in display order, at most `SEARCH_MAX_ROWS` line rows across them, each line cut to `budget` characters, beside the counts, `complete`, `truncated` and the notice a panel shows when it does not show every match. Core builds it once per version and budget and every read shares it, so a front-end draws from it and never projects the matches itself, which on the UI thread costs work that grows with every batch.

### Output: intents (core → front-end)

An intent is something only the platform can do, requested abstractly. Layout is the realized channel: core parses the captive nvim's [`wolf_layout`](init-lua-contract.md#wolf_setup_layoutchan) notifications into `LayoutIntent::Split { orientation, from, win }`, `FocusDir { dir, from }`, and `DrawerOpen { win }`, queued until `sync_panes` or `drain_intents()` takes them. Core's pane model applies them and binds each pane to a Neovim window and its grid.

The asymmetry between the three is the load-bearing part. A split and a drawer-open are performed by nvim and also reported, so the window and its grid genuinely exist by the time the shell reacts; a focus move is a pure intent that nvim does not act on, leaving the pane model to resolve the neighbour; a close has no intent in either direction and is observed through the `win_close` redraw event. Reversing any of the three breaks the side that depends on the other behaviour ([`layout.rs`](../crates/wolf-core/src/layout.rs)).

Zoom Pane is pane-model state that never reaches Neovim; [Pane model](pane-model.md#zoom) owns what it does and every path that unzooms.

The non-layout intents — open and save dialogs, the window title, modified-versus-clean state — are designed and deferred.

Rebuilding a saved layout runs the other way and is a three-party contract rather than a two-party one. A front-end hands core a saved tree, core renders it to a JSON document, and `init.lua` decodes that document and recreates the windows, returning their handles in the same depth-first order the leaves were emitted in.

The document deliberately differs from the saved tree's own serde shape, so core's renderer is its only producer — no front-end renders it, macOS included, which hands core the saved tab back across the FFI — and the renderer and the Lua decoder must agree; changing it on one side silently breaks the other. Once the handles return, core starts a session for each terminal leaf and binds it into that leaf's window.

### Output: the pane layout (core → front-end)

Core keeps each tab's pane model: the tree of editor panes, each pane's window, grid and terminal session, each edit pane's mode, the active pane, the zoom, the drawer and its share, and the restore of a saved tab. `sync_panes`, called from a front-end's wake, advances it from the intents and the snapshot, and the front-end then reads the published `PaneLayout`, a snapshot under a wake. Operations reach it through `pane_op` (split, close, resize, focus, zoom and the drawer), `place_file`, `other_pane_window`, `restore_panes` and `toggle_edit_in_place`.

The front-end keeps painting, the pixel geometry of each pane from the weights, divider dragging, sizing each grid and session from its pane, keyboard focus and the pane area's size in cells, which it reports. Both front-ends read the layout. [Pane model](pane-model.md) is the contract.

### Output: commands (core → front-end)

Invoking a command's `:Wolf*` Ex-command or its Lua function `rpcnotify`s [`wolf_command`](init-lua-contract.md#wolf_setup_commandschan-commands), which core folds onto the queue behind `drain_commands()` (decision 9). A native menu keeps its own item list, while the command palette reads titles and groups from the registry through its own session. Where a command lands is a front-end decision, and [Command lifecycle](command-lifecycle.md) walks one end to end and lists what adding a command touches.

### Output: preview (core → front-end)

A preview pane is a real Neovim scratch buffer carrying [`b:wolf_preview_source`](init-lua-contract.md#wolf_ensure_preview_bufsource_buf-source_path), so the shell invents no document type of its own. Core reports one `PreviewInfo { source_bufnr, source_path, source_full_width }` per preview window in `Snapshot.previews`.

Core renders each previewed source's body itself whenever the source's `changedtick` or the code highlights' colours change, and publishes it in `Snapshot.preview_bodies`, keyed by `source_bufnr`, with a `version` that rises with every publish. Each body carries the unit table of the text it renders, `units`, and its page tags every unit as [Unit tags](markdown-stylesheet.md#unit-tags) specifies, so a reader of one body holds the table its tags name.

An edit pane that edits in place ([Edit in place](pane-model.md#edit-in-place)) shows its Markdown buffer as that same page, with the same head, colours and width rule. For each window of such a pane that shows a named buffer whose `filetype` is `markdown`, the test of the Preview command's gate applied to the window's own buffer, core reports one `InPlaceInfo { source_bufnr, source_path, source_full_width, cursor }` in `Snapshot.in_place`, keyed by window handle as `previews` is.

Each field but `cursor` is read from the buffer the window shows, as a `PreviewInfo`'s is from a preview's source. Its entry goes when the pane flips to plain, becomes a preview or a terminal, or closes, and when the window shows a buffer that is not Markdown, and it comes back with a Markdown buffer. A nameless buffer gets no entry and no body, as a preview of one is no preview pane.

Core renders an entry's buffer as it renders a previewed source, on the same triggers, into the same `preview_bodies` entry, which a preview shows and `preview_body` and `preview_page` answer for. A page shows a frame with the body it names, so a buffer both show has two bodies while a frame names an older one. A body goes once neither shows its buffer: a `wolf_windows` report that changes the windows drops the bodies of buffers no page shows, as each publish does.

For a buffer an `in_place` window shows, core gives Neovim the unit table of each body it publishes, unless Neovim holds that tick's table, and the current body's when a window first shows it in place, through [`wolf_set_unit_table`](init-lua-contract.md#wolf_set_unit_tablebuf-tick-units). Neovim holds it as extmarks, and its [refit](init-lua-contract.md#wolf_setup_previewchan) reports each window's frame from them, naming the active range by a body's `tick` and the lines its unit tags give it.

A frame names by `body_version` the newest body at its tick, whose table numbers its lines, which core holds while a frame names it.

A front-end joins `previews` or `in_place` to `preview_bodies` by `source_bufnr` and reloads when the version moves: it swaps the pushed body into the page it loaded, and for a full load loads core's page around the body it read, composed by `markdown::preview_page` with `root_style` on its `<html>` tag. Core builds the page's head once per theme, with CSS and fonts inlined, so every page shares it and a front-end may replace only the body.

The page logic of an edit pane that edits in place is core's `ACTIVE_RANGE_SCRIPT`, as [Active range](markdown-stylesheet.md#active-range) specifies: it hides the units under the cursor behind a slot, and applies the range again to each swapped body in the swap's JavaScript task. Both front-ends evaluate that one source in the page, and neither holds a copy.

Each front-end chooses the active range of an edit-in-place page: the unit that holds the line of the window's own `InPlaceInfo.cursor` in the unit table of the body the page shows, as core's `markdown::unit_at_line` finds it. It activates that unit whenever the unit changes and after every body swap, behind a slot whose height in CSS pixels is the unit's count of source lines times the height of one editor cell.

A front-end deactivates the range when its pane stops showing the page, so a preview's page never has one. An edit-in-place page scrolls only as [Page rules](markdown-stylesheet.md#page-rules) says, and follows no cursor.

What a previewed document may do — the content security policy in that head, page script off in both web views, the cancelling of every navigation a front-end did not issue, core's classification of a clicked link, and the `wolf-preview:` URL scheme through which core serves a page's images under its guard — is specified in [Preview trust](preview-trust.md).

Whether a pane previews or edits is derived, never stored: a pane is in preview mode iff its window appears in `Snapshot.previews`, and in edit mode otherwise. An edit pane's edit-in-place mode is [pane-model state](pane-model.md#edit-in-place). The Preview and Edit commands act in place on the active pane — `open_preview()` replaces its buffer with the preview scratch, and its inverse `edit_source()` replaces the preview with the source. Both return the resulting buffer number, or `0`, and the front-end learns the new bind on the next wake rather than from the return value.

Their other-pane flavors, `preview_in_other(target_win)` and `edit_in_other(target_win)`, split the decision across the boundary: the target window comes from the pane model's tree, as `other_pane_window` answers it, and is passed to core, with `0` requesting a split. The split and bind then happen atomically in the Lua helper, and a split surfaces to the shell as an ordinary vertical `Split` intent.

Pane mode also routes navigation: a preview-mode pane previews whatever a picker, an open dialog, or a sidebar row (the file tree, a search result) chooses, through `preview_file(win, path)` or `preview_buffer(win, bufnr)`. `preview_file` is also the link-follow entry, and its `path` must be absolute, because core does no relative resolution and Neovim would otherwise resolve it against its own working directory rather than the document's. Each returns the source bufnr or `0`, and on `0` the front-end falls back to a plain open or buffer switch, converting the pane to edit mode.

Two gotchas fall out of the scratch-buffer design. The path-based trackers skip preview scratch buffers, so a scratch name never surfaces as a real path in `current_file` or `buffers`. A preview scratch reports its source buffer's flags rather than its own, which is what keeps a menu gate or checkmark tracking the document instead of the pane.

**Content width.** A buffer's content area is capped and centered by default, in both the editor and its preview, and the Use full width for content command flips the buffer-local `b:wolf_full_width` for that one buffer. The cap is a column count each front-end names, `PaneContainerView.maxGridCols` on macOS and `editor_inset::MAX_GRID_COLS` on GTK. There is no global default-to-full-width setting; the per-buffer toggle is the only control.

The contract is the fields `full_width`, keyed by window handle, `PreviewInfo.source_full_width` for a preview pane, `InPlaceInfo.source_full_width` for the page of an edit pane that edits in place and `current_is_full_width` for the menu checkmark, and the event `InputEvent::ToggleFullWidth`.

Applying the flag is the front-end's job, and it caps the content, never the pane: an editor pane centres its capped grid, and an inline style on a page's root element, a preview's or an edit-in-place pane's, caps and centres its content, so the page's scrollbar sits at the pane's edge ([macOS](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width), [GTK](../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)).

For a full load core puts that style on the `<html>` tag of the page it composes, outside the head every page shares. Terminal panes, the drawer's included, default to full width because `init.lua` seeds the flag on their placeholders.

**Cursor position.** A third out-of-band notification closes the loop from the editor cursor to the preview's scroll position. `wolf_markdown_cursor` carries flat scalars `(source_bufnr, line, col, win)`, which core upserts into `Snapshot.markdown_cursors` keyed by the source buffer number — the same key space as `markdown_ticks` and `PreviewInfo.source_bufnr`, so a front-end joins all three on one key. An absent entry, or a `line` of `0`, is the cursor-unknown sentinel, and a front-end must not scroll for it.

The column semantics are the contract: `line` is a 1-based hard buffer line and `col` a 0-based character column, not a byte offset, so nothing on the path converts. They pair with the `wl-{L}-{C}` position markers in the body core renders.

An `in_place` entry's `cursor` has the same semantics but is its own window's, since two panes can show one buffer. Core takes it from each `wolf_windows` report and from each `wolf_markdown_cursor` whose `win` is the entry's window, so it is current from the window's first report and after every cursor move in the window, insert mode included, and a window that is not current keeps its own rather than taking another window's.

A front-end reads a preview's cursor through `Snapshot::followed_cursor`, which answers the source's entry only while an editor pane, a window of `win_buffers`, shows the source, and the sentinel otherwise. A preview whose source no editor pane shows therefore keeps its own scroll, on arrival and on every body push. Whether a front-end follows the cursor at all is its own decision, per decision 2.

A pane's history entry for a preview records the scroll its page last reported through `set_preview_scroll`, the fraction [§4](application-state.md#cursor-and-scroll-capture) saves, when the pane leaves the entry by a history move or a new navigation. A new entry for a preview takes the newest scroll recorded with an earlier entry of that preview still in the pane's stack, so Neovim's own `<C-o>` back into a preview, which core records as a new navigation, finds it too.

When a front-end's view loads a document it did not hold, its first load or a source switch with no fragment waiting, it restores the pane's recorded scroll, `history_preview_scroll`, once the page has rendered, and reports no scroll until then. That scroll wins over the cursor on arrival, and a later move of the cursor in an editor pane showing the source is followed. With nothing recorded, a front-end that follows the cursor follows it on arrival, and otherwise the page starts at its top.

### Output: terminal sessions (core → front-end)

Terminals emulated in core by libghostty-vt, with Neovim keeping the layout through a placeholder window per terminal pane, are specified in [Terminal panes](terminal-panes.md). A window whose `win_buffers` entry carries a session is a terminal pane: the front-end paints it from `terminal_frame` and sends its input to the session API, never to the input channel. A session's publish fires the wake without bumping `seq`.

### Input: open requests (outside → front-end)

Requests from the `wolf` command reach the app over the channel [cli-and-file-open.md](cli-and-file-open.md#2-the-channel) §2 specifies, but for the session commands and a file opened in a session's terminal, which `wolf` takes to the sessions' servers itself.

Core's listener answers each request that reaches the app. It answers a `list-` or `get-` command from the windows the front-end last submitted to its `AppStateStore` and the focused window it last reported there, and queues an `open-file` request, and a `new-`, `close-` or `focus-` command the front-end takes, for the front-end to drain on a wake, the drainable-queue shape above.

### Input: events (front-end → core)

The front-end pushes `InputEvent`s onto an ordered FIFO channel that a single consumer task translates into Neovim RPC. Delivery is fire-and-forget: the channel keeps keystrokes in order and fuses a run of consecutive `Key` events into one `nvim_input` call, so a burst produces one redraw flush.

- Input proper — `Key`, `Mouse`, `Scroll`. A mouse or scroll event carries its target grid with grid-local row and column, because under `ext_multigrid` each pane has its own window grid.
- Geometry — `Resize { cols, rows }` for the outer UI, `ResizeGrid { grid, cols, rows }` per pane, and `FocusWin { win }` for click-to-focus and resolved focus moves.
- Documents — `Open { path }`, `OpenAt { path, line, col }`, `Save`, `SaveAs { path, force }`, `SaveBufferAs { buf, path, force }`, `NewBuffer`, `Paste { text }`, `SwitchBuffer { win, bufnr }`, `ClosePane`. `SaveBufferAs` saves buffer `buf` rather than the current one. A restart renumbers buffers, so a front-end that pins `buf` reads `restart_generation` with it and sends the event through `send_input_pinned`, and core refuses the event when Neovim restarted after its buffer was pinned: it writes nothing, and the message toast says the save did not happen.
- Directory — `Chdir { path }`, which applies `:tcd`. Every tab runs its own Neovim, which holds one tabpage, so `:tcd` moves that tab alone.
- Toggles — `SetBackground { dark }`, `ToggleTerminal { id }`, `ToggleFullWidth`, `SetUiFocus { gained }`.
- Terminals — `BindTerminal { id, target }`, which shows a running session in a window behind the input queued before it.

Key translation happens in core, not the front-end: `key_to_notation` is the single source of Neovim notation, and a front-end delivers the already-shifted glyph for a printable character.

A `Key`, `Mouse` or `Scroll` also dismisses a showing message toast unless that toast is a `confirm` prompt, and so does the same deliberate action aimed at a terminal pane: a key, text, paste, mouse press or scroll sent to its session, a `ToggleTerminal` in either direction, or a `FocusWin` into a terminal pane. A `confirm` prompt is never dismissed this way. A dismissal by a terminal pane's action fires the wake without bumping `seq`, since no redraw flush need follow it. The exemption for a scroll gesture landing over the toast lives in the front-end, which never forwards that gesture.

Several variants delegate to [helpers](init-lua-contract.md#on-demand-helpers) in `runtime/nvim/init.lua`, so their behaviour is defined there rather than in core ([`input.rs`](../crates/wolf-core/src/input.rs)).

## Threading and event-loop model

`nvim-rs` is async on tokio; the platform UIs run their own event loops — glib on Linux, the AppKit run loop on macOS. Neither may block the other.

Core owns a tokio runtime on its own threads and updates the render-state snapshot there. On `flush` it invokes a front-end-registered wake callback. The callback marshals onto the UI thread — a glib idle source on Linux, dispatch-to-main on macOS — and triggers a paint that reads the snapshot. Input flows the other way as plain calls into core, which hands them to the tokio side to issue RPC.

The wake is the one piece each front-end implements. The snapshot and the RPC are entirely in core, and a session client folds its replica on a reader thread of its own and fires the same wake from it. Core's locking discipline around that snapshot is in [`wolf-core/threading.md`](../notes/wolf-core/threading.md#threading-and-locking).

On macOS the wake is routed rather than global, because one process-global callback per channel serves every tab's core. Each wake carries its core's token, which the front-end resolves to the owning tab ([why](../notes/crates-wolf-ffi-src-decisions.md#the-wake-is-a-registered-c-function-pointer-not-extern-swift)). `wolf-gnome` gives each tab's core a wake closure of its own, so its wakes need no routing.

## Theming

Theming goes through Neovim's highlight groups rather than through a parallel styling channel. Both front-ends realize the Neovim-to-chrome direction and the OS-appearance channel below.

**Front-end to Neovim, a present limitation.** Neither front-end reads live OS colours, such as `NSColor` or the accent colour, into Neovim's highlight groups. What crosses from the OS into Neovim is only the resolved appearance, as `background` ("OS appearance to Neovim" below).

**Neovim to app chrome.** A colorscheme drives two app-level colors through the optional highlight groups `WolfCursor` (background is the cursor fill, foreground the glyph color) and `WolfTitlebar` (background is the titlebar). These are never painted on the grid, so the redraw stream never carries them.

Core installs autocmds that notify [`wolf_theme`](init-lua-contract.md#wolf_setup_theme_trackingchan) with the groups' effective colors and `NormalFloat`'s at each `:colorscheme` and `background` change, folded into the snapshot's theme field. An unset `WolfCursor` falls back to the reverse-video logic, and the vendored Lighthouse colorscheme defines it.

On both front-ends the titlebar background is `WolfTitlebar`'s background when set, and otherwise the `Normal` background the grid fills with, so the two match; only before the first frame, when neither is known, does it keep the toolkit's own colour. It follows a live `:colorscheme` or `:set background`, and is the same whether or not the window is focused.

The message toast takes `NormalFloat`'s colors, as Neovim draws a message window, a float, in them. Its background is `NormalFloat`'s, and a chunk whose highlight sets no foreground is drawn in `NormalFloat`'s foreground, while one that sets its own, such as an error's `ErrorMsg` under Neovim's built-in colorscheme, keeps it. A channel `NormalFloat` leaves unset, as when a colorscheme clears the group, is `Normal`'s, and a linked `NormalFloat` takes its target's colors. The toast follows a live `:colorscheme` or `:set background` as the titlebar does.

The title text takes no colour from the colorscheme. It is drawn in the toolkit's title colours, focused or not, for the app's resolved appearance ("OS appearance to Neovim" below), not the OS's.

**OS appearance to Neovim.** The user-level `appearance` config key (`auto`, `dark`, `light`; default `auto`) is read in core's GUI-free config module. Both front-ends resolve it at launch and push the result as `:set background=dark|light`, which re-sources the colorscheme, so the existing theme notification repaints the grid, the chrome and an open preview with no new surface.

In `auto` a front-end also observes live OS appearance changes and re-pushes; `dark` and `light` force the value and also set the app's own chrome so it matches. The config value is read at startup, so only `auto`'s response is live.

A preview page takes every colour from the live colorscheme, its background the `Normal` the grid fills with, so it matches the editor beside it. Core resolves each colour from the groups `wolf_theme` reports and `Normal`'s, in one place, and one wolf-core function writes them as custom properties ([Colours](markdown-stylesheet.md#colours)): wolf-gnome calls it, and wolf-macos reaches it through wolf-ffi.

Each front-end puts those properties on the page's root element in the root style it already sends for the [content width](#output-preview-core--front-end), and gives its web view `Normal`'s background before and around the page. A live `:colorscheme` or `:set background` therefore restyles an open page without reloading it. The theme's own palettes, which follow the resolved appearance through `prefers-color-scheme`, show only before Neovim's first report.

## Build

See [Building Wolf](../build.md) for every command and workflow. In outline: on Linux, `wolf-core` and `wolf-gnome` build with Cargo under Nix. On macOS, `wolf-core`, `wolf-ffi` and the `wolf-macos` app all build with Bazel, with `rules_rust` and `crate_universe` consuming the same `Cargo.toml` and `Cargo.lock`.

Both platforms build libghostty-vt from its release tarball with a pinned Zig and link it statically ([Building libghostty-vt](terminal-panes.md#building-libghostty-vt)).

## Deferred and open

- Whether a shared portable renderer, rather than a native paint backend per platform, ever earns its keep. See decision 2.

### Split panes — present limitations

These are scoped deliberately, and each has a clear direction.

- **Only windows Wolf opens itself become panes.** A pane comes from a `Split` intent, which [`wolf_do_split`](init-lua-contract.md#wolf_setup_layoutchan) in `runtime/nvim/init.lua` reports, from the drawer's `drawer_open`, or from a window a core call hands back, as the whole-tab split and a restored layout are. A window created another way — `:help`, quickfix, a location list, `:pedit`, `:diffsplit` — still gets a grid and a `WinInfo` but no pane, so its content is not shown. The direction is to auto-pane any unbound window grid.
- **Floating and external windows are ignored**, so they never appear as panes.
