# wolf-gnome/src decisions

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

The rationale behind the decisions of [`crates/wolf-gnome/src/README.md`](../crates/wolf-gnome/src/README.md). The crate root's are in [wolf-gnome's decisions](crates-wolf-gnome-decisions.md), and [`pane_view/`'s](crates-wolf-gnome-src-pane_view-decisions.md), [`preview/`'s](crates-wolf-gnome-src-preview-decisions.md) and [`sidebar/`'s](crates-wolf-gnome-src-sidebar-decisions.md) are files of their own.

Its parts hold the rest:

- [Closing tabs and windows](crates-wolf-gnome-src-decisions-closing.md)
- [Sessions](crates-wolf-gnome-src-decisions-sessions.md)
- [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md)
- [Window structure](wolf-gnome/window-structure.md)
- [Terminal panes](wolf-gnome/terminal-panes.md)
- [Pane weights and dividers](wolf-gnome/pane-weights-and-dividers.md)
- [The accelerator namespace](wolf-gnome/the-accelerator-namespace.md)
- [Application state](wolf-gnome/application-state.md)
- [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md)
- [Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md)

## Threading and the wake

Each tab's core fires its own wake closure when a frame is ready: a `WolfCore` from its own tokio runtime, and a session server's client from the thread that reads its connection. The wake runs on whichever thread made the change, a tokio worker for an editor flush, a terminal session's reader thread for its frames, and the main thread for a liveness change inside a blocking call, so it neither touches GTK nor runs the drain inline: it only `try_send`s onto that tab's `bounded(1)` `async-channel`, and a `glib::spawn_future_local` task per tab drains it on the main thread, so a wake carries no token: the channel it arrives on names the tab. The channel exists before the core starts, so the startup flush's wake is queued rather than lost, and closing the tab closes it, which ends the drain.

The single slot is deliberate. It coalesces a burst of flushes into one queued redraw, and a dropped send on a full channel is correct because a redraw is already pending. Sends ignore errors, so a late wake arriving after the channel closes is harmless.

A terminal session's publish fires the same wake. It advances no `Snapshot.generation`, so the tab's [`wake_pass`](../crates/wolf-gnome/src/wake_pass.rs) skips the editor pass and redraws only the terminal panes whose frame or status moved, and the terminal pane repaints only the rows its frame damaged ([Terminal panes](wolf-gnome/terminal-panes.md)). That pass also re-reads each terminal pane's status, because a rename moves no generation and only the full pass reads it otherwise. A `TabHandle::wake` or a layout change `sync_panes` reports forces the full pass, since neither moves the generation.

Coalescing is safe even for a signal that fires exactly once, such as a death. `async-channel` reports the channel full only while an item is queued, and the receiver frees the slot before its future resolves, so a dropped send always implies a later full handler run — and liveness is a level-triggered atomic read rather than a message, so that later run observes the death.

The drain order is fixed and every position is load-bearing. The tab's liveness read runs first, before any handler that can early-return, and reports whether painting this wake is worth anything; the pass `TabHandle::wake_pass` chooses for the tab runs only if it said yes, and the sidebar only when that pass is the full one and the tab is also the selected one. The UI-focus sync follows, ungated.

The shell runs last and ungated: for the selected tab it settles the sidebar's root and refreshes the window title, the header bar's and tab bar's colour and the navigation buttons, then it commits its window's application-state subtree, and only then drains the selected tab's commands, because a drained close tears every core down and a command queued in the instant before a crash must not be stranded behind an opaque overlay.

Every tab refreshes on its own wakes that move its generation or force the full pass, background tabs included, because each tab's Neovim holds one tabpage and its snapshot describes that tab alone. On its other wakes a background tab runs nothing, and its sessions are hidden, so they publish nothing but an exit. A background tab's panes are unallocated, so its wake sends no grid resize and moves no drawer divider. Commands drain from the selected tab alone, so a drained command acts on the tab whose Neovim queued it, unless a New Tab earlier in its batch selected another; a drained `close_tab` therefore closes its own tab by handle. A background tab's queue waits for its selection, and the switch wakes it.

Each tab's refresh titles it from its own Neovim's cwd, so a background `:cd` retitles that tab alone. The refresh runs before the shell's settle, so the settle retitles a tab it takes out of the empty state, which would otherwise lag its window's title until its next wake.

A tab's core is not `Send`. Each lives only on the main thread in its tab's `Rc<RefCell<Option<_>>>`, and of a core only its wake closure and the `SessionEnder` that End Session waits on cross a thread boundary.

The window-level widgets, the header bar, the overlays and the sidebar, hold no cell: they resolve the selected tab's at call time, so a switch retargets them with no setter to forget. Every core borrow is taken and dropped in its own statement, because closing a tab takes its core out and the window's close-request handler takes every tab's, each with a `borrow_mut().take()`, and an outstanding borrow on either path is a panic rather than a warning.

Nothing polls but a reconnecting tab. No timer is periodic and no timer drives a read but its retry: neither a redraw, a liveness read, nor a state snapshot is scheduled by the clock. A periodic liveness poll in particular is rejected — it would let a lossy wake transport still raise the crash overlay eventually, buying insurance by destroying the evidence the crash smoke exists to gather.

The frame-time instrument holds to the same property with its flag set, which is what shapes its cadence ([Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md)), and so does the [readiness probe](#the-readiness-file), which is checked on events the window already receives. The geometry log is the exception: with `WOLF_GEOMETRY_LOG` set, its tick keeps each window's frame clock running every frame, which is why it is a diagnostic that is off by default, and why a `WOLF_FRAME_STATS` measurement taken with it on is not of the shipped app ([`window.rs`](../crates/wolf-gnome/src/window.rs)).

The one-shot timers are not polls. Each is armed by an arriving event, fires once, and disarms: the deferred restart, which exists because the overlay must be presented before a synchronous respawn blocks the main loop; the sidebar's trailing refreshes, the file tree's and the search panel's, each collapsing a burst of batches into one rebuild; and the crash banner's auto-dismiss, `CrashOverlay::flash_banner`, armed by a successful restart of the selected tab. None re-arms itself, so no timer exists while the application is idle.

The reconnect retry is the exception ([Ended or lost](crates-wolf-gnome-src-decisions-sessions.md#ended-or-lost)). A wake that reads a lost connection arms it, and each firing probes `registry::running`, or a tab of another machine's broker listing on a thread of its own, and reattaches. `Coordinator::reconnect` re-arms it on the main loop after `session_ui::retry_delay` until the tab reattaches, its server is gone, its server speaks another version, `session_ui::gives_up` or the tab closes, so a timer exists while a tab reconnects.

The search panel's trailing refresh is also what lets the main loop paint and deliver Escape while `rg` streams: a drain that rebuilt the rows on every wake would never yield while `rg` outran it.

The sidebar's reveal scroll is a frame-clock tick rather than a timer: a reveal arms it, it removes itself on the second frame after the latest reveal, and it never keeps running while the tree is unmapped ([The sidebar reveal](crates-wolf-gnome-src-sidebar-decisions.md#the-sidebar-reveal)).

The asynchronous callbacks are not timers either. `gdk::Clipboard::read_text_async` resolves on the main thread some turns after the paste chord, and its closure holds a `Weak` to the shell and reads the core through the same `Option`, so a read landing after the close handler has taken the core out performs nothing rather than panicking. A call that waits on another process, the session picker's listing or a broker's answer over `ssh`, runs on a thread of its own and hands its answer to a main-loop task through a `bounded(1)` channel, and that task holds only `Weak`s, so an answer arriving after what it acts on has gone does nothing.

A `StyleManager` `dark` notification is neither a timer nor a poll either. It is a GObject property notification, armed once per tab as its core starts and in `auto` mode alone, fired only when libadwaita's own property changes. A closed tab's handler stays connected and does nothing, because its `Weak` to the core fails to upgrade. So nothing re-arms while the application is idle and the property above is intact.

The picker and the file tree each run a long-lived `FileSearch` on the same pattern, and the sidebar's search panel runs a transient `SearchSession` that is replaced on every run. Their drain tasks hold only a `Weak` reference, so dropping a handle ends the task instead of leaking a cycle, and closing any of them drops its search to cancel the work.

Dropping a `SearchSession` kills its `rg` child, which is the whole of what makes a new run, an empty-query Enter, closing the tab whose core runs it or closing the window safe mid-search. It is also why the live session is taken and dropped in a statement of its own before the next one starts, rather than being overwritten in place. Escape stops a running search through `SearchSession::cancel` instead, which kills `rg` and keeps the session, so the matches it found stay drawn and the status line says it was stopped.

## What a render wake redraws

A render wake queues a pane's draw only when the pane's paint sample differs from the one its last draw recorded ([`pane_view/paint.rs`](../crates/wolf-gnome/src/pane_view/paint.rs), by the pure [`pane_damage.rs`](../crates/wolf-gnome/src/pane_damage.rs)). The command-line strip, the toast and the popup are queued on every full pass. A rebuilt pane area, a zoom and a change of the tab's focus queue every pane, because no wake samples them.

The sample is everything the draw reads: the default colours, the strip's text and weight, the column cap, and below the strip a preview flag, a terminal frame's version and focus, or a grid frame's id and stamp, its viewport and the cursor. A facet the draw reads and the sample lacks leaves the pane stale until something else redraws it, so a new input to the draw belongs in the sample, as [`pane_view/`'s README](../crates/wolf-gnome/src/pane_view/README.md) requires.

- A cursor move stamps no grid, so the cursor is in the sample of a pane showing the cursor's grid alone, and a move between panes redraws those two.
- The draw records the sample, not the wake, since a frame can paint a flush newer than the wake that queued it, which would then redraw once more.
- A size needs no sample: GTK redraws a resized area with nothing queued, measured with two drawing areas in a `gtk::Paned`.
- Of the highlight table only the default colours are sampled, because Neovim re-sends every row of a window grid on any highlight change, a colorscheme or one `:hi`, which moves every row's version (measured on v0.12.6).

Within a pane that redraws, the grid paints through a [`GridCanvas`](../crates/wolf-gnome/src/grid_canvas.rs), a backing surface that repaints only the rows whose version moved and is blitted whole. GTK skips the draw func of an area nobody queued, and nothing finer: under `cage`, where it renders with `GskCairoRenderer`, a draw func records its whole area, which the renderer replays every frame.

A render node per row would need a custom widget with a `snapshot` vfunc in place of the `gtk::DrawingArea` that the pointer gesture, the resize handler and the focus regime are built on, and its nodes would still replay as recorded glyphs. So the canvas turns a pane's replay into one blit; [the measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading) has what each skip saves, and a desktop session's hardware renderer is unmeasured.

## The coordinator and its windows

Each process-scoped thing is there because a second copy would be wrong rather than wasteful: the one `AppStateStore`, the window stacking order, the config read, the `CellMetrics`, the `app.` actions, the launch plans, the readiness probe, the open channel's listener, the held `close-tab` commands, and the tab ids with the tabs moving between windows. [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md) gives each reason, why restore is positional, why it maps the windows backmost first, each after the one behind it, how a request from outside Wolf is routed, and how a window command is carried out.

## Moving a tab between windows

A tab dropped on another window's bar, or outside every bar into a new window, takes its Neovim, terminals, panes and unsaved buffers with it, and nothing restarts. Tab ids are process-wide and a moved tab keeps its id, rather than taking a fresh one in the window it joins, which every holder of its id would then have to re-key. [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md#moving-a-tab-between-windows) gives the reasons and the order of the move.

## Window structure

The widget tree, the pane area while a tab is zoomed, the overlay stacking order, how a press on a preview's page reaches its pane, and the focus regime that keeps GTK keyboard focus off every pane area, since a destroyed focus widget kills key dispatch. [Window structure](wolf-gnome/window-structure.md) records each, with why the pane chrome is painted rather than built from widgets.

## Terminal panes

Each terminal pane paints through a backing surface of its own, and its input, sizing and session focus follow the selected tab's active pane, as Show Terminal's and New Terminal's binds do with no `focus_win` first. The terminal pickers are lists of their own behind one handle. [Terminal panes](wolf-gnome/terminal-panes.md) records the GTK glue's choices behind the spec.

## Pane weights and dividers

A weight is a proportion of width everywhere it appears, and a divider drag moves the adjacent pair on a right-leaning chain of `gtk::Paned`. [Pane weights and dividers](wolf-gnome/pane-weights-and-dividers.md) gives the reasons and the two floors under a divider.

## The accelerator namespace

Every action lives in one table, and no Neovim key may become unreachable, so the namespace is `Ctrl+Shift+<letter>` with `Alt+Left` and `Alt+Right` the one exception. [The accelerator namespace](wolf-gnome/the-accelerator-namespace.md) states the invariant and what each chord costs.

## Typography

The shared `wolf-config.yaml` is read once per process, at activate, next to the state store and before any window exists — the same point macOS reads it at, through the same resolution `wolf_ffi_load_config` uses. A config edit therefore takes effect on the next launch. An unresolvable preferences directory degrades with one message to the built-in defaults, matching the state store's convention; `wolf_core::load_or_create` creates the file when it is absent, which is why every smoke pins `WOLF_CONFIG_DIR`.

**`WOLF_FONT_PT` wins over the configured `font-size`**, and that is parity rather than a Linux quirk: `CellMetrics.defaultPointSize` gives the override the same precedence on macOS, [the crate README](../crates/wolf-gnome/README.md) documents it, and the compositor smokes drive it — the one that must let the config decide the size removes it on purpose. The rule lives in a pure seam that takes the override as an argument, so it is testable without touching the process environment.

The cell height and baseline are a Rust port of `WolfKeyMap/CellMetricsMath.swift`, kept as pure `f64` arithmetic in a file named for its counterpart. Why the rule sits outside `CellMetrics::for_font`, its unit-agnosticism, and its guards are in [`cell_metrics_math.rs`](../crates/wolf-gnome/src/cell_metrics_math.rs)'s module doc. This crate has no HiDPI handling, so the two platforms' units coincide anyway. The advance width stays unrounded where macOS takes `ceil(advance)`, because rounding it would move every pointer smoke's pixel targets.

**A grid glyph comes from the configured face, then from Symbols Nerd Font Mono, then from fontconfig's substitutes.** `render::family_list` names the [symbols face](../bazel/nerd-fonts-symbols/README.md) after the configured family, and both painters take that list, so the icons prompts and plugins print render under any family. The configured face comes first so a family carrying its own icons keeps them: a patched Nerd Font, or JetBrains Mono's Powerline glyphs. The symbols face comes ahead of fontconfig's own sort, which on the pinned stack serves U+F401 from DejaVu Sans; [`symbols_fallback.rs`](../crates/wolf-gnome/tests/symbols_fallback.rs) checks that as a premise.

fontconfig comes last, so other scripts still fall back, and a configured family it cannot resolve stays first in the list and is substituted per lookup. macOS needs a substitute of its own because CoreText returns a different family rather than substituting; Pango always yields usable metrics, so a hand-rolled substitute could only override a better answer. A host without the symbols face matches nothing for that member and renders as the configured family alone would. The macOS counterpart is [Nerd Font icons](crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons).

**The cell is measured from the configured family alone**, and only the paint description names the list. Pango measures from the fontset's first font, which for an unresolvable family is the symbols face, and the cell must not move with it: the pointer smokes place their targets in cells.

**The pane statusbar strip takes its family from the desktop and its sizes from the editor.** The grid keeps the configured editor family, while the strip asks `GtkSettings` for `gtk-font-name` and paints wolf's own two sizes in that family — macOS parity rather than a Linux choice, since `PaneContainerView+Painting.swift` draws the same strip with `.boldSystemFont(ofSize:)` and `.systemFont(ofSize:)` at `statusbarPrimaryFontSize` and `statusbarSecondaryFontSize`. The desktop font's point size is parsed and discarded deliberately: `statusbar_layout` reserves the band's height from the two sizes alone, so adopting it would move the strip height, and with it the grid rect's origin, the pane content floor and every measured constant the compositor smokes carry.

## Cells drawn from code

The hook for [the characters drawn from code](../specs/architecture.md#cells-drawn-from-code) is at the top of `GlyphPainter::draw`, because every painted cell passes there: the grid rows, the terminal rows, the command line, toast and popup that `draw_cells` paints, and both cursors' glyphs. Core's rationale for drawing them at all is [its own](crates-wolf-core-src-decisions.md#cells-drawn-from-code).

The cell's size and underline thickness go to core in `render.rs`'s device units, which this crate takes for pixels under its 96-dpi assumption (`PANGO_DEFAULT_DPI`). The edges snap through the context's own `user_to_device` and back, so they land on device pixels whatever the transform. Each cell's drawing is clipped to its snapped rect, so a diagonal's overshoot cannot leak into a neighbour.

A shaped cell's underline and undercurl are Pango's, laid out over a space in the cell's face, and its strikethrough is a band filled at the face's own strikethrough metrics. Measured on the Linux worker against the pinned pangocairo, Pango 1.57.1: a lone space draws Pango's single underline and its error underline, but a strikethrough drew no pixel over a space, a no-break space, a figure space or U+2800, in DejaVu Sans Mono, iA Writer Mono S and JetBrains Mono. A cell the font draws keeps the Pango-attribute path.

The shapes are not cached: the call runs in process and costs less than the Pango layout it replaces.

## The preview's light and dark

A Markdown preview follows the configured appearance through a chain whose links are all in libadwaita and WebKitGTK rather than in this crate, and one version bump ends it. What the document itself carries — a dark palette, a `prefers-color-scheme: light` block, and one compile-time-constant stylesheet serving both appearances — belongs to [`wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md).

`appearance::apply_at_launch` calls `AdwStyleManager::set_color_scheme`; libadwaita sets `GtkSettings:gtk-application-prefer-dark-theme` from it; WebKitGTK reads exactly that property and reports it to the page as `prefers-color-scheme`; the theme's light block takes. `libwebkitgtk-6.0.so` carries exactly two GTK settings notifications — `notify::gtk-application-prefer-dark-theme` and `notify::gtk-theme-name` — and neither `gtk-interface-color-scheme` nor `org.freedesktop.appearance` appears in it at all, so those two properties are its whole idea of the system preference.

**libadwaita propagates that property only while the running GTK is older than 4.23.1.** The flake pins GTK 4.22, so the chain is live. Raising GTK past that version removes it, and the preview's palette stops following the configured appearance with nothing in this repository changed.

**The write is silent.** libadwaita carries a warning string for exactly this property and suppresses its own warning while it performs the write; zero occurrences reached stderr across six `cage` runs. Nothing logs it, so `preview_code_block_background_follows_the_configured_appearance_under_cage` in [`preview_render.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_render.rs), whose code block takes its palette's colour, is the only tripwire.

**Do not move the theme's `color-scheme` declaration to `:root`.** Measured and falsified: the declaration sits on `body.wolf-markdown`, `getComputedStyle(documentElement).colorScheme` computes `normal`, and dark takes anyway; injecting it on the root changed nothing in either direction.

## Application state

Each tab's core captures and posts its own tab, and every window names its tabs in page order on every render wake. Every tab restores at its own directory with its own sidebar preference and empty state. Its extras restore too: its focus, its sidebar page, query and toggles, its drawer and share, and each pane's cursor, top line or preview scroll, captured only when focus leaves a pane, a tab is switched away from, a window closes, and at quit. The window stacking order is kept from focus events and Wolf's own Minimize, and neither window position nor the content-width toggle is persisted. The active window is reported for the `wolf` command, unsaved, and a reorder wakes a tab to submit the order. [Application state](wolf-gnome/application-state.md) gives the reasons.

The stacking order ranks windows, not tabs as the macOS order does, because a GNOME window keeps its identity as tabs are dragged in or out, where a macOS tab group can change identity on a tear-off or a merge. So a torn-off tab's new window ranks only once it gains focus, and a window its last tab leaves drops out of the order.

## Crash and stall recovery

A dead Neovim is restarted automatically, within core's [restart limit](wolf-core/threading.md#liveness-and-restart), and a wedged one never is, each restart touches its own tab alone, no blocking RPC may run on the restart path, and every blocking call a running window issues is gated on `Alive`. [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) holds the inventory of those calls.

## Frame-time instrumentation

`WOLF_FRAME_STATS` arms an off-by-default measurement that keeps the no-timer property and matches the macOS report exactly. [Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md) records its design and [the measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading).

## The readiness file

`WOLF_READY_FILE=<path>` is a test-only hook, off by default: once a launch's windows accept keystrokes, the process writes its pid there, and the smoke harness types nothing until the file names the pid it launched. No fixed sleep is a sound budget for that moment, because launch-to-input is a few hundred milliseconds on an idle host — longer with a cold shader cache — and unbounded under load. The predicate is [`ready_seam.rs`](../crates/wolf-gnome/src/ready_seam.rs)'s; the coordinator gathers the readings and writes the file.

**A keyboard on the seat is the delivery precondition.** A headless `cage` seat has no keyboard until a virtual keyboard has existed, and, measured under `cage` 0.3.1 and GTK 4.22, `cage` activates a toplevel at its map only when the seat already has one: a window mapped first is never activated by a later key-free keyboard and receives no key. So the smoke prelude primes the seat with a key-free `wtype ""` before the scenario's first command, and the app waits until that virtual keyboard appears in its seat's device list, so no key is sent before the client can receive one. The window must also have a focus widget for the window-level key controller to receive from.

**`Seat::keyboard()` is a rejected reading, and `is_active` is not read.** Measured under `cage` 0.3.1 and GTK 4.22, a window is active exactly when keys reach it: about 3 ms after a map that follows the prime; never, when it maps before a later key-free keyboard; and from the moment a typing keyboard appears, when it maps before one, whose first key is lost. `Seat::keyboard()` answers GDK's logical "Core Keyboard", which exists on a seat with no keyboard at all, so testing it is vacuous. `seat.devices(KEYBOARD)` lists only non-logical devices, so it turns non-empty when the virtual keyboard appears and stays so after the `wtype` that created it exits.

**The input window is the last mapped.** All windows share one Wayland connection, so the ordinal of each window's first frame-clock `after-paint` is its map order. Only that window must also have every shown pane's requested grid applied by Neovim, which is what makes pointer targets and `winwidth` readbacks mean what they say. An older, covered window may never be redrawn — inferred from wlroots' occlusion handling, not measured — so requiring it to be sized could hang.

**While a tab is zoomed, only the zoomed pane counts.** A hidden pane is never allocated, so it never requests a grid, and counting it would leave a launch that restores a zoom never ready.

**Every launch window's selected tab must finish its restore.** Core rebuilds a pending saved tab on a later sync with a blocking RPC that would interleave with typed keys. A background tab's rebuild runs on its own Neovim, so it can delay a typed key but never lands between two of them in the Neovim they reach.

The selected tab also waits for a drawer its restore reopened to bind, and for every shown pane's restored view to be queued once its grid settles, so neither lands after a typed key ([Application state](wolf-gnome/application-state.md#restoring-the-extras)). Every window must also have a selected tab with a live core and a bound pane, and a painted frame.

**"Neovim is not at a prompt" is deliberately not a condition.** The file means keys are delivered, not that they are interpreted as intended, so a startup prompt stays visible as the bug it is.

**Triggers.** The predicate is checked at the end of each wake, on the seat's `device-added` and after each frame-clock paint, all wired only in a window built while the probe is pending; there is no timer. Each change of the unmet condition is reported on stderr as `wolf-ready: waiting on <condition>`, through the same never-panic write the frame-time instrument uses.

**Lifetime and format.** The probe fires once per process and is never re-armed, so a Neovim restart or a later New Window is not covered. The file holds the pid and a newline, written through a `.tmp` and a rename, so a reader never sees a partial pid and a scenario's two launches can share one path. There is no margin after the write: a keystroke still lost means a condition is missing, and a sleep would hide which.

## Stderr writes

Rust's runtime ignores `SIGPIPE` before `main`, and core ignores it for the whole process ([Liveness and restart](wolf-core/threading.md#liveness-and-restart)), so a write to a stderr whose reader is gone fails with `EPIPE` rather than killing the app. `eprintln!` and `println!` turn that failure into a panic. gtk4 0.11.3 runs a callback, such as a `set_draw_func` closure, behind an `extern "C"` trampoline with no `catch_unwind`, so a panic there aborts the process, and glib 0.22.7 catches one inside a future it polls and ends that future. A lost diagnostic costs less than either.

The rule is clippy's `print_stderr` and `print_stdout` rather than a script under `tools/lint/`, because they match the expanded macro: a comment or a string naming one passes, and `std::eprintln!` fails. They are attributes of the crate roots rather than a `[lints]` table in `Cargo.toml`, which would reach `tests/`, whose harness prints through libtest's capture.
