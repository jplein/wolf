# wolf-gnome decisions

Last verified at commit `24af6404466d9cc099af52ccec8d7c89155bc6f5`.

The durable constraints behind this crate. Read this before changing anything here; most of it exists because a reasonable-looking simplification breaks something. Per-file detail lives in [`src/README.md`](../crates/wolf-gnome/src/README.md) and the READMEs of the subdirectories it lists. The large sections live in topic files under `notes/wolf-gnome/`, each verified on its own, and their entries here are short ones linking them.

## Scope

This is the GTK 4 / libadwaita front-end: a runnable multi-window application that consumes [`wolf-core`](../crates/wolf-core/README.md) as an ordinary Rust crate dependency. It renders Neovim natively rather than embedding a terminal, so every pixel outside a preview comes from a Cairo/Pango paint of a core `Snapshot`, or of a session's `TerminalFrame` in a terminal pane. One process holds N windows of N tabs and one captive Neovim per tab; [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md) owns that split.

Split, close, and focus move are driven by core's layout-intent channel; a divider drag is the `gtk::Paned` handle's own gesture, landing in the pure tree's weights, or for the terminal drawer's divider in the tab's drawer share. Menu items, accelerators, and commands drained from Neovim all resolve through one `gio` action namespace, except a drained `close_tab`, which closes the tab whose Neovim queued it by handle ([Closing a tab asks its Neovim](#closing-a-tab-asks-its-neovim)).

Files reach Neovim through `InputEvent::Open` and `InputEvent::OpenAt`, and a file from the `wolf` command, or one the picker, the sidebar or the open dialog opens while the drawer is the active pane, also through `WolfCore::open_split_left`; [`README.md`](../crates/wolf-gnome/README.md) states each. What is durable here is that `InputEvent::OpenAt`'s edit and cursor move happen inside one input-pump step, so no other event can interleave between them.

## Platform and build

Linux only, built with Cargo inside the Nix devShell. Run everything through `nix develop --command`, because after a `flake.nix` edit an already-loaded direnv environment is stale and has no GTK.

This crate deliberately has no Bazel target at all. That absence is what keeps the GTK stack out of `wolf-core`'s Bazel dependency graph, so the one hard rule in [wolf-core's decisions](crates-wolf-core-decisions.md#the-one-hard-rule) holds under the macOS Bazel build as well as under `cargo tree`. Adding a `BUILD.bazel` here breaks that guarantee.

The devShell supplies the toolchain that the gtk-rs and `webkit6` `-sys` crates probe for (gtk4, cairo, pango, glib, gdk-pixbuf, graphene, harfbuzz, webkitgtk and libsoup), exports `WOLF_NVIM_BIN` so the pinned Neovim is never taken from `PATH`, and pins the font stack through a generated `FONTCONFIG_FILE`; [`tests/README.md`](../crates/wolf-gnome/tests/README.md) owns what that file exposes and why it omits every host font directory.

The binary locates the captive `init.lua` in three branches, in order: the `WOLF_INIT_LUA` override, then `<exe dir>/../share/wolf/nvim/init.lua` when that file is there, then an `env!("CARGO_MANIFEST_DIR")` path into the checkout it was compiled in. The middle branch is what makes an installed binary work anywhere; the last is what keeps `cargo run` and every compositor smoke working, so it is passed unconditionally. The rule is a pure seam and only the two reads that feed it — the environment and `current_exe()` — belong to `app.rs`.

The override is deliberately not existence-checked while the executable-relative guess is, and the asymmetry is the point. A typed override is an instruction rather than a candidate: checking it would turn a typo into a silent fall-through to a different `init.lua`, where the failure that replaces the check is loud — Neovim launched with a missing `-u` never attaches, and the app prints `failed to start core` and opens no window.

This crate also has a package output, `packages.wolf-gnome` in `flake.nix`, whose install layout and the executable-relative constant are one contract rather than two. So are `bin/wolf` beside `bin/wolf-gnome` and the `wolf` command's launcher, which starts the app it finds beside its own executable. Its evidence comes from `#[ignore]`d tests that the Linux gate's package steps and a committed script run with the store path exported, not from the default suite, because a Nix builder can run none of them. [`build.md`](../build.md) owns the commands and [`tests/README.md`](../crates/wolf-gnome/tests/README.md) the claims.

## The GUI denylist does not apply here

`wolf-core`'s "no GUI toolkit in the dependency tree" rule constrains core, not this crate. GTK is allowed here because the dependency runs `wolf-gnome` to `wolf-core` and never the reverse, so nothing this crate adds can enter core's tree.

## gtk-rs versions

The gtk-rs crates form one coherent release set: `gtk4` 0.11.x, `gdk4` 0.11.x, `libadwaita` 0.9.x, with `cairo-rs`, `pango`, and `pangocairo` at 0.22.x. `webkit6` 0.6.x belongs to that set too, requiring `gtk4` and `gdk4` at ^0.11 and `glib` and `gio` at ^0.22 — exactly what this workspace already locks. In the gtk-rs ecosystem the gtk4-rs repo and the core repo release together but carry different minor numbers, so the invariant is one coherent release set rather than one identical minor. Mismatched `-sys` minors fail to link.

`libadwaita` enables `v1_7`, which `adw::ToggleGroup`, the header bar's sidebar control, requires. That raises the minimum system libadwaita to 1.7; the flake pins 1.9.3, and the feature is scoped to this crate. The set builds against the flake's GTK 4.22, cairo 1.18, and pango 1.57.

`gtk4` enables `v4_12`, which the sidebar's `ListView::scroll_to` requires and which `webkit6` silently depends on as well: it names `gtk::Accessible`, a type `gtk4` gates behind `v4_10` from 0.11.4 onward, so trimming the feature below that breaks the build with an error naming accessibility and pointing at neither the feature nor `webkit6`. That raises the minimum system GTK to 4.12; the flake satisfies it, and the feature is scoped to this crate. `cairo-rs` enables `png` for two consumers, and the second gates the suite: the ignored golden-regeneration dev aid writes a PNG with it, and the preview-appearance smoke decodes its `grim` captures with it.

## The pure seams

The crate is both a library and a binary, and the split is the most important structural fact about it. The binary is the window; the library holds every decision expressible as a function of values, so it can be unit-tested with no display server, no widget, and no Neovim.

Every seam is a free function or a plain value type. Each module's `//!` doc names its own pure seams, so the inventory sits beside the code and no cut to [`src/README.md`](../crates/wolf-gnome/src/README.md) can remove it.

The consequence is this crate's testing posture. Widget construction cannot be unit-tested at all, and is covered only by the smokes below. When you add behavior, put the decision in a seam and test it there: a rule left inside a widget closure is a rule the fast suite cannot execute, and on this platform that has repeatedly meant a rule nothing verified.

Several seams are deliberate ports of a macOS counterpart in [`WolfKeyMap`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), so the two front-ends can be compared as values rather than as prose. Where one diverges, the divergence is stated in that file's entry and pinned by a test. Only such a divergence names the macOS front-end in this crate's sources, and its comment links the counterpart's README entry; [the wording check](../tools/lint/README.md#what-wolf_gnome_wording-checks) enforces that against a closed allowlist.

## Threading and the wake

Each tab's `WolfCore` runs its Neovim on its own tokio runtime and fires its own wake closure when a frame is ready. The wake runs on whichever thread made the change, a tokio worker for an editor flush, a terminal session's reader thread for its frames, and the main thread for a liveness change inside a blocking call, so it neither touches GTK nor runs the drain inline: it only `try_send`s onto that tab's `bounded(1)` `async-channel`, and a `glib::spawn_future_local` task per tab drains it on the main thread, so a wake carries no token: the channel it arrives on names the tab. The channel exists before the core starts, so the startup flush's wake is queued rather than lost, and closing the tab closes it, which ends the drain.

The single slot is deliberate. It coalesces a burst of flushes into one queued redraw, and a dropped send on a full channel is correct because a redraw is already pending. Sends ignore errors, so a late wake arriving after the channel closes is harmless.

A terminal session's publish fires the same wake. It advances no `Snapshot.generation`, so the tab's [`wake_pass`](../crates/wolf-gnome/src/README.md#wake_passrs) skips the editor pass and redraws only the terminal panes whose frame moved, and the terminal pane repaints only the rows its frame damaged ([Terminal panes](wolf-gnome/terminal-panes.md)). A `TabHandle::wake`, a pending layout intent or a file open waiting on the pane view still forces the full pass, since none moves the generation: the opens wait for Neovim's return to `Alive`, whose wake moves none.

Coalescing is safe even for a signal that fires exactly once, such as a death. `async-channel` reports the channel full only while an item is queued, and the receiver frees the slot before its future resolves, so a dropped send always implies a later full handler run — and liveness is a level-triggered atomic read rather than a message, so that later run observes the death.

The drain order is fixed and every position is load-bearing. The tab's liveness read runs first, before any handler that can early-return, and reports whether painting this wake is worth anything; the pass `TabHandle::wake_pass` chooses for the tab runs only if it said yes, and the sidebar only when that pass is the full one and the tab is also the selected one. The UI-focus sync follows, ungated.

The shell runs last and ungated: for the selected tab it settles the sidebar's root and refreshes the window title, the header bar's and tab bar's colour and the navigation buttons, then it contributes its window's application-state subtree, and only then drains the selected tab's commands, because a drained close tears every core down and a command queued in the instant before a crash must not be stranded behind an opaque overlay.

Every tab refreshes on its own wakes that move its generation or force the full pass, background tabs included, because each tab's Neovim holds one tabpage and its snapshot describes that tab alone. On its other wakes a background tab runs nothing, and its sessions are hidden, so they publish nothing but an exit. A background tab's panes are unallocated, so its wake sends no grid resize and moves no drawer divider. Commands drain from the selected tab alone, so a drained command acts on the tab whose Neovim queued it, unless a New Tab earlier in its batch selected another; a drained `close_tab` therefore closes its own tab by handle. A background tab's queue waits for its selection, and the switch wakes it.

Each tab's refresh titles it from its own Neovim's cwd, so a background `:cd` retitles that tab alone. The refresh runs before the shell's settle, so the settle retitles a tab it takes out of the empty state, which would otherwise lag its window's title until its next wake.

`WolfCore` is not `Send`. Each lives only on the main thread in its tab's `Rc<RefCell<Option<_>>>`, and the wake closure is the only thing that crosses a thread boundary. The window-level widgets, the header bar, the overlays and the sidebar, hold no cell: they resolve the selected tab's at call time, so a switch retargets them with no setter to forget. Every core borrow is taken and dropped in its own statement, because closing a tab takes its core out and the window's close-request handler takes every tab's, each with a `borrow_mut().take()`, and an outstanding borrow on either path is a panic rather than a warning.

Nothing polls. No timer is periodic and no timer drives a read: neither a redraw, a liveness read, nor a state snapshot is scheduled by the clock. A periodic liveness poll in particular is rejected — it would let a lossy wake transport still raise the crash overlay eventually, buying insurance by destroying the evidence the crash smoke exists to gather.

The frame-time instrument holds to the same property with its flag set, which is what shapes its cadence ([Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md)), and so does the [readiness probe](#the-readiness-file), which is checked on events the window already receives. The geometry log is the exception: with `WOLF_GEOMETRY_LOG` set, its tick runs every frame, which is why it is a diagnostic that is off by default ([`window.rs`](../crates/wolf-gnome/src/README.md#windowrs)).

The one-shot timers are not polls. Each is armed by an arriving event, fires once, and disarms: the deferred restart, which exists because the overlay must be presented before a synchronous respawn blocks the main loop; the sidebar's trailing refreshes, the file tree's and the search panel's, each collapsing a burst of batches into one rebuild; the preview's trailing render, armed by an arriving edit ([The preview render's budget](#the-preview-renders-budget)); and the crash banner's auto-dismiss, `CrashOverlay::flash_banner`, armed by a successful restart of the selected tab. None re-arms itself, so no timer exists while the application is idle.

The search panel's trailing refresh is also what lets the main loop paint and deliver Escape while `rg` streams: a drain that rebuilt the rows on every wake would never yield while `rg` outran it.

The preview's is the one to read carefully, because a burst can leave several of them alive at once — bounded by `ceil(PREVIEW_TRAILING_DELAY / inter-key interval)`, and zero while the user is idle. Each fires once and performs nothing unless it carries the live generation, since an armed GLib source cannot be withdrawn without a warning. A reader who finds five queued has found the design rather than a leak.

The sidebar's reveal scroll is a frame-clock tick rather than a timer: a reveal arms it, it removes itself on the second frame after the latest reveal, and it never keeps running while the tree is unmapped ([The sidebar reveal](wolf-gnome/the-sidebar-reveal.md)).

One asynchronous callback exists and it is not a timer. `gdk::Clipboard::read_text_async` resolves on the main thread some turns after the paste chord, and its closure holds a `Weak` to the shell and reads the core through the same `Option`, so a read landing after the close handler has taken the core out performs nothing rather than panicking.

A `StyleManager` `dark` notification is neither a timer nor a poll either. It is a GObject property notification, armed once per tab as its core starts and in `auto` mode alone, fired only when libadwaita's own property changes. A closed tab's handler stays connected and does nothing, because its `Weak` to the core fails to upgrade. So nothing re-arms while the application is idle and the property above is intact.

The picker and the file tree each run a long-lived `FileSearch` on the same pattern, and the sidebar's search panel runs a transient `SearchSession` that is replaced on every run. Their drain tasks hold only a `Weak` reference, so dropping a handle ends the task instead of leaking a cycle, and closing any of them drops its search to cancel the work.

Dropping a `SearchSession` kills its `rg` child, which is the whole of what makes a new run, an empty-query Enter, closing the tab whose core runs it or closing the window safe mid-search. It is also why the live session is taken and dropped in a statement of its own before the next one starts, rather than being overwritten in place. Escape stops a running search through `SearchSession::cancel` instead, which kills `rg` and keeps the session, so the matches it found stay drawn and the status line says it was stopped.

## What a render wake redraws

A render wake queues a pane's draw only when the pane's paint sample differs from the one its last draw recorded ([`pane_view/paint.rs`](../crates/wolf-gnome/src/pane_view/README.md#paintrs), by the pure [`pane_damage.rs`](../crates/wolf-gnome/src/README.md#pane_damagers)). The command-line strip, the toast and the popup are queued on every full pass. A rebuilt pane area, a zoom and a change of the tab's focus queue every pane, because no wake samples them.

The sample is everything the draw reads: the default colours, the strip's text and weight, the column cap, and below the strip a preview flag, a terminal frame's version and focus, or a grid frame's id and stamp, its viewport and the cursor. A facet the draw reads and the sample lacks leaves the pane stale until something else redraws it, so a new input to the draw belongs in the sample.

- A cursor move stamps no grid, so the cursor is in the sample of a pane showing the cursor's grid alone, and a move between panes redraws those two.
- The draw records the sample, not the wake, since a frame can paint a flush newer than the wake that queued it, which would then redraw once more.
- A size needs no sample: GTK redraws a resized area with nothing queued, measured with two drawing areas in a `gtk::Paned`.
- Of the highlight table only the default colours are sampled, because Neovim re-sends every row of a window grid on any highlight change, a colorscheme or one `:hi`, which moves every row's version (measured on v0.12.6).

Within a pane that redraws, the grid paints through a [`GridCanvas`](../crates/wolf-gnome/src/README.md#grid_canvasrs), a backing surface that repaints only the rows whose version moved and is blitted whole. GTK skips the draw func of an area nobody queued, and nothing finer: under `cage`, where it renders with `GskCairoRenderer`, a draw func records its whole area, which the renderer replays every frame.

A render node per row would need a custom widget with a `snapshot` vfunc in place of the `gtk::DrawingArea` that the pointer gesture, the resize handler and the focus regime are built on, and its nodes would still replay as recorded glyphs. So the canvas turns a pane's replay into one blit; [the measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading) has what each skip saves, and a desktop session's hardware renderer is unmeasured.

## The preview render's budget

Typing beside a live Markdown preview would issue one blocking `render_preview` per keystroke, which [The measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading) records as the largest single cost on the typing path. A burst collapses instead into three kinds of render and no others: one on the first edit after a quiet gap, one whenever the burst has run `PREVIEW_MAX_STALENESS` unrendered, and one after the burst ends. The rule is a pure seam, [`preview_coalescer.rs`](../crates/wolf-gnome/src/preview/README.md#preview_coalescerrs), which owns why the leading edge needs both of its conjuncts and why nothing cancels an armed fire.

The leading edge is the half a reader feels: opening a preview, or touching a document after a pause, puts the change on screen at once rather than after a debounce nobody asked for. A pause qualifies only when it exceeds roughly `PREVIEW_TRAILING_DELAY` plus `PREVIEW_LEADING_IDLE`, measured from the last keystroke, because the idle threshold is measured from the last render and a burst's trailing fire lands one trailing delay after its last key.

The trailing edge is a timer rather than the next wake, and that is the sharp half of the design: after the last keystroke there may be no further wake at all, so a wake-driven trailing edge is precisely the droppable one. The cap covers what a trailing debounce structurally cannot, since a user who never pauses would otherwise see no render until they stopped.

Sustained typing therefore renders on a period of `PREVIEW_MAX_STALENESS` plus the interval to the next request, never the cap alone: the cap render fires once the burst has been pending that long, recording it clears the pending burst, and the clock restarts only at the next keystroke — about 535 ms at a 35 ms inter-key interval. Measured directly, an uninterrupted 300-key burst over 10.343 s paid twenty renders — one leading edge, eighteen cap renders and one trailing fire — and a 60-key burst over 2.704 s paid six.

`preview_ui::may_render` is read twice per render, alone among the gates [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) lists. The first read admits the request and touches no coalescer state; the second runs inside the pass itself, because a deferred blocking call can arrive at a Neovim that wedged after the arm. A refusal at fire time records no render, so the burst stays pending and the next due wake re-arms it at a zero delay.

The trailing edge is undroppable, and the cases that could drop it are answered rather than argued:

- The fire re-derives the pane set, the liveness reading and the document from live state, so a pane closed mid-burst is simply not due and there is no stale content to withdraw.
- A tab switched away mid-burst keeps its armed fire, which renders against that tab's own Neovim, so the render cannot land in another tab's document.
- A closing window is covered twice over: the armed closure holds a `Weak`, and the close handler's `core.borrow_mut().take()` leaves `may_render(None)` false — which is why that gate takes an `Option`.

## Closing a tab asks its Neovim

A user's close of a tab must not drop unsaved changes, and only the tab's own Neovim knows of them. So the `close-page` veto asks [`tabs_ui::close_page_now`](../crates/wolf-gnome/src/README.md#tabs_uirs) before it answers, and an unconfirmed close of a live tab refuses the page and asks through `WolfCore::request_close_tab`, which runs `:qa`'s check. The veto selects the page first: commands drain from the selected tab only, so a background tab's `close_tab` could not drain otherwise, and its E37 or E162 must show. `Closing` keeps the page too, since the tab closes on its drained `close_tab`.

A drained `close_tab` is Neovim's own verdict, sent only once its check passed or a `!` forced the quit, so the drain confirms the tab's close and the veto does not ask again. The drain closes that tab through `TabsHandle::close`, not `dispatch_command`, whose Close Tab closes the selected tab, which a New Tab earlier in the batch changes. The palette and the menu reach `UiAction::CloseTab` unconfirmed, so they ask. `TabsHandle::replace` confirms the tab it replaces, since a replacement is not a user's close.

A dead, stalled or gone core, or an ask with no answer within core's RPC timeout, closes unchecked, and `TabHandle::shutdown` kills its Neovim rather than quitting it with `qa!`, which a Neovim that was only busy would obey once free. A wedged tab must stay closable, and its swap files, which the kill leaves, keep its edits recoverable. A stalled core is not asked at all, since a call has already outlasted the timeout and asking again would stall the UI for another.

A Neovim that waits on the user, on a half-typed command or at a prompt, answers `Waiting` at once, unasked, and the veto keeps the page it selected, which shows what Neovim waits on. A drained `close_tab`, Neovim's own verdict, a `!` included, clears the unchecked mark, so that tab's Neovim quits with `qa!` rather than being killed.

## Closing a window and quitting ask every tab

Close Window and Quit refuse on a tab's unsaved changes ([§9](../specs/application-state.md#9-closing-a-window-and-quitting)), and each tab's Neovim is asked in turn. [`tabs_ui`](../crates/wolf-gnome/src/README.md#tabs_uirs)'s `tab_unsaved`, `window_close` and `quit` make the decision, and they pull the answers lazily, so no tab after the first unsaved one is asked, and a wedged one there costs no RPC timeout. A dead, stalled or gone core, or one with no answer, counts as clean, as for Close Tab, and `TabHandle::unsaved_answer` marks it so its shutdown kills its Neovim. A tab whose Neovim waits on the user refuses as an unsaved one does, selected without an echo, since core answers its `show_unsaved` with `false` at once.

The ask is silent, `WolfCore::request_unsaved`. Only the tab chosen is then selected and asked to echo, through `show_unsaved`, so the message shows in the tab it names, as Close Tab selects first. An echoing ask would echo in every unsaved tab, background ones included.

The window's check sits in its `close-request` handler, ahead of `on_window_closing`, so the close button, Close Window, `:WolfCloseWindow` and the last tab's close all take it. A refusal returns `Propagation::Stop` before anything is committed or any core taken. The check is skipped once `Coordinator::is_quitting`, because the quit asked every window before it latched.

While a tab moves between windows, Quit and the last window's close are refused and nothing is raised, through `tabs_ui::close_waits_for_move`. The tab is in no window, so no window's ask reaches it, and only a close that ends the app would take it along unasked. Another window's close is not refused: a tab that lands on a closing window is killed unasked, `Attached::ShutDown`, and keeps its swap files. `SharedTabs::kill_all` stays behind each as a backstop, killing any tab still in transit so its swap files survive.

A tab whose own close is confirmed counts as clean unasked, and keeps its unchecked mark. The last page's close confirms its tab before it closes the window, which spares that tab a second ask from the window's check; when the window refuses, the confirmation is cleared again, so the tab's next close asks. A tab that answered `NoAnswer` closes unchecked, as Close Tab closes it, and one whose check passed is not asked twice.

Quit asks the windows in stacking order, frontmost first, and each window's tabs in page order, which `TabsHandle::entries` is not. On a refusal it selects the tab, has it echo and presents its window, and latches nothing. `present()` is best effort, and `cage` declines it, so the raise is unobservable in the smokes. Every quit route reaches `Coordinator::quit`, and `AppShell::quit_application` without a coordinator closes its own window, which that window's check covers.

## The coordinator and its windows

Each process-scoped thing is there because a second copy would be wrong rather than wasteful: the one `AppStateStore`, the window stacking order, the config read, the `CellMetrics`, the `app.` actions, the launch plans, the readiness probe, the open channel's listener, and the tab ids with the tabs moving between windows. [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md) gives each reason, why restore is positional, why it maps the windows backmost first, each after the one behind it, and how a request from outside Wolf is routed.

## Moving a tab between windows

A tab dropped on another window's bar, or outside every bar into a new window, takes its Neovim, terminals, panes and unsaved buffers with it, and nothing restarts. Tab ids are process-wide and a moved tab keeps its id, rather than taking a fresh one in the window it joins, which every holder of its id would then have to re-key. [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md#moving-a-tab-between-windows) gives the reasons and the order of the move.

## Window structure

The widget tree, the pane area while a tab is zoomed, the overlay stacking order, how a press on a preview's page reaches its pane, and the focus regime that keeps GTK keyboard focus off every pane area, since a destroyed focus widget kills key dispatch. [Window structure](wolf-gnome/window-structure.md) records each, with why the pane chrome is painted rather than built from widgets.

## Terminal panes

Each terminal pane paints through a backing surface of its own, and its input, sizing and session focus follow the selected tab's active pane. [Terminal panes](wolf-gnome/terminal-panes.md) records the GTK glue's choices behind the spec.

## The command line, the message toast and the completion popup

`ext_messages` empties grid 1 and forces `cmdheight=0`, so all three arrive as folded snapshot fields. The strip at the window's bottom is one grid row and stays one grid row. **A strip that grew with its content would resize the Neovim grid on every message**, because its height is subtracted from the pane area — a buffer reflow triggered by an `:echo`, and a `resize_grid` issued on the message path. The toast and the popup are therefore children of the window's existing `gtk::Overlay`, which consumes no layout space at all, and each is sized to its own content so it never covers more than it draws.

**Both are painted, for the two reasons already recorded here**: each surface's background is the editor's own, a per-frame snapshot value a theme-owned widget background cannot be, and their text is `hl_id`-styled chunks, which a widget would need a second Pango layout builder for. Each box is sized in grid cells and its text drawn on those same cells through `render::draw_cells`, because a Pango run's rounded advance would outgrow it ([`render.rs`](../crates/wolf-gnome/src/README.md#renderrs)). `adw::Toast` fails on its own terms as well: it is a timed single-label banner whose timeout self-dismissal contradicts core's dismissal contract.

**"Scrollable" is a height budget plus an offset, moved by a scroll gesture that is consumed rather than forwarded.** `gtk::ScrolledWindow` is refused for the reason `gtk::Scrollbar` is. Key-driven paging is not refused but impossible: `InputEvent::is_toast_dismissing` makes every `Key` dismiss a non-prompt toast, so a paging key would destroy what it paged. The toast takes pointer input and the popup does not, which is what makes the scroll exemption `specs/architecture.md` records structural here — a gesture landing on the toast never reaches a pane's controller, so it never reaches core.

**Nothing on this path blocks.** Every read is `read_snapshot()`, so the blocking calls listed under "Crash and stall recovery" are still the whole inventory.

**Answering a `confirm` dialog needs both fields drawn at once.** Its question is a `confirm`-kind message and its options line is `Cmdline::prompt`; the strip draws the prompt and the toast draws the question, and a front-end showing only one of them leaves the dialog unanswerable. Dismissal belongs to core and must not be reproduced here — an invalid key re-prompts, so a front-end that hid the toast on the keypress would leave the user answering a question it had already erased.

## Pane weights and dividers

A weight is a proportion of width everywhere it appears, and a divider drag rescales the remainder of a right-leaning chain of `gtk::Paned` rather than the adjacent pair. [Pane weights and dividers](wolf-gnome/pane-weights-and-dividers.md) gives the reasons and the two floors under a divider.

## The accelerator namespace

Every action lives in one table, and no Neovim key may become unreachable, so the namespace is `Ctrl+Shift+<letter>` with `Alt+Left` and `Alt+Right` the one exception. [The accelerator namespace](wolf-gnome/the-accelerator-namespace.md) states the invariant and what each chord costs.

## Typography

The shared `wolf-config.yaml` is read once per process, at activate, next to the state store and before any window exists — the same point macOS reads it at, through the same resolution `wolf_ffi_load_config` uses. A config edit therefore takes effect on the next launch. An unresolvable preferences directory degrades with one message to the built-in defaults, matching the state store's convention; `wolf_core::load_or_create` creates the file when it is absent, which is why every smoke pins `WOLF_CONFIG_DIR`.

**`WOLF_FONT_PT` wins over the configured `font-size`**, and that is parity rather than a Linux quirk: `CellMetrics.defaultPointSize` gives the override the same precedence on macOS, the crate README documents it, and the compositor smokes drive it — the one that must let the config decide the size removes it on purpose. The rule lives in a pure seam that takes the override as an argument, so it is testable without touching the process environment.

The cell height and baseline are a Rust port of `WolfKeyMap/CellMetricsMath.swift`, kept as pure `f64` arithmetic in a file named for its counterpart. Why the rule sits outside `CellMetrics::for_font`, its unit-agnosticism, and its guards are in [`src/README.md`](../crates/wolf-gnome/src/README.md#cell_metrics_mathrs), per the delegation above. This crate has no HiDPI handling, so the two platforms' units coincide anyway. The advance width stays unrounded where macOS takes `ceil(advance)`, because rounding it would move every pointer smoke's pixel targets.

**A grid glyph comes from the configured face, then from Symbols Nerd Font Mono, then from fontconfig's substitutes.** `render::family_list` names the symbols face after the configured family, and both painters take that list, so the icons prompts and plugins print render under any family. The configured face comes first so a family carrying its own icons keeps them: a patched Nerd Font, or JetBrains Mono's Powerline glyphs. The symbols face comes ahead of fontconfig's own sort, which on the pinned stack serves U+F401 from DejaVu Sans; [`symbols_fallback.rs`](../crates/wolf-gnome/tests/README.md#symbols_fallbackrs) checks that as a premise.

fontconfig comes last, so other scripts still fall back, and a configured family it cannot resolve stays first in the list and is substituted per lookup. macOS needs a substitute of its own because CoreText returns a different family rather than substituting; Pango always yields usable metrics, so a hand-rolled substitute could only override a better answer. A host without the symbols face matches nothing for that member and renders as the configured family alone would. The macOS counterpart is [Nerd Font icons](crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons).

**The cell is measured from the configured family alone**, and only the paint description names the list. Pango measures from the fontset's first font, which for an unresolvable family is the symbols face, and the cell must not move with it: the pointer smokes place their targets in cells.

**The pane statusbar strip takes its family from the desktop and its sizes from the editor.** The grid keeps the configured editor family, while the strip asks `GtkSettings` for `gtk-font-name` and paints wolf's own two sizes in that family — macOS parity rather than a Linux choice, since `PaneContainerView+Painting.swift` draws the same strip with `.boldSystemFont(ofSize:)` and `.systemFont(ofSize:)` at `statusbarPrimaryFontSize` and `statusbarSecondaryFontSize`. The desktop font's point size is parsed and discarded deliberately: `statusbar_layout` reserves the band's height from the two sizes alone, so adopting it would move the strip height, and with it the grid rect's origin, the pane content floor and every measured constant the compositor smokes carry.

## The preview's light and dark

A Markdown preview follows the configured appearance through a chain whose links are all in libadwaita and WebKitGTK rather than in this crate, and one version bump ends it. What the document itself carries — a dark palette, a `prefers-color-scheme: light` block, and one compile-time-constant stylesheet serving both appearances — belongs to [`wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md).

`appearance::apply_at_launch` calls `AdwStyleManager::set_color_scheme`; libadwaita sets `GtkSettings:gtk-application-prefer-dark-theme` from it; WebKitGTK reads exactly that property and reports it to the page as `prefers-color-scheme`; the theme's light block takes. `libwebkitgtk-6.0.so` carries exactly two GTK settings notifications — `notify::gtk-application-prefer-dark-theme` and `notify::gtk-theme-name` — and neither `gtk-interface-color-scheme` nor `org.freedesktop.appearance` appears in it at all, so those two properties are its whole idea of the system preference.

**libadwaita propagates that property only while the running GTK is older than 4.23.1.** The flake pins GTK 4.22, so the chain is live. Raising GTK past that version removes it, and the preview stops following the configured appearance with nothing in this repository changed.

**The write is silent.** libadwaita carries a warning string for exactly this property and suppresses its own warning while it performs the write; zero occurrences reached stderr across six `cage` runs. Nothing logs it, so `preview_document_follows_the_configured_appearance_under_cage` in [`preview.rs`](../crates/wolf-gnome/tests/smoke_headless/README.md#previewrs) is the only tripwire.

**Do not move the theme's `color-scheme` declaration to `:root`.** Measured and falsified: the declaration sits on `body.wolf-markdown`, `getComputedStyle(documentElement).colorScheme` computes `normal`, and dark takes anyway; injecting it on the root changed nothing in either direction.

## The preview's content width

A preview's web view spans its pane below the statusbar strip, through its margins on the host overlay, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the drawing area, dead to the wheel. The page instead carries an inline style on its root element, [`preview_width.rs`](../crates/wolf-gnome/src/preview/README.md#preview_widthrs)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, under the same `pane_cap` an editor's grid takes.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. It reaches the page two ways. Every full load carries it in the document's `<html>` tag, so a load never paints uncapped, and a script sets it on each change and once more after each finished load, which lands a change made while that load was in flight. Core's render is untouched, so the head stays byte-identical and the in-place body swap stays sound.

The view reaches its pane's edges with no band kept clear for a divider, because a `gtk::Paned` handle is a widget of its own, allocated between the two children. The statusbar strip stays chrome rather than a margin: GTK has no public way to hand a scroll event to a WebKitGTK view, and a `scrollBy` script cannot reproduce WebKit's own wheel and kinetic scrolling. Content wider than the cap, such as a wide table, spills into the right margin, and scrolled content passes under the top padding gutter up to the strip.

## Following a link in the preview

Every link clicked in a preview is cancelled and acted on out of band, every other navigation the pane did not issue is cancelled, and a link reaches the launcher only for an allowed scheme and a user's click. [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) records the decision handler, the base URI and its security bound.

## Application state

Every tab is gathered from its own Neovim on every render wake behind a gate that prevents data loss, in page order, and restores at its own directory with its own sidebar preference and empty state. Its extras restore too: its focus, its sidebar page, query and toggles, its drawer and share, and each pane's cursor, top line or preview scroll, captured only when focus leaves a pane, a tab is switched away from, a window closes, and at quit. The window stacking order is kept from focus events and Wolf's own Minimize, and neither window position nor the content-width toggle is persisted. [Application state](wolf-gnome/application-state.md) gives the reasons.

## Crash and stall recovery

A dead Neovim is restarted automatically, within core's [restart limit](wolf-core/threading.md#liveness-and-restart), and a wedged one never is, each restart touches its own tab alone, no blocking RPC may run on the restart path, and every blocking call a running window issues is gated on `Alive`. [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) holds the inventory of those calls.

## The headless smoke test

The GTK glue is covered by end-to-end smokes that launch the real binary under `cage`, the headless wlroots compositor, drive it with `wtype` and [`wolf-pointer-inject`](../tools/wolf-pointer-inject/README.md), screenshot the live window with `grim`, read it back with `tesseract`, and resize it by resizing the headless output with `wlr-randr`. They prove the stack actually draws a window a human could see. They are not opt-in: they run in the ordinary `cargo test` suite, which is most of why it is slow. See [`tests/smoke_headless/README.md`](../crates/wolf-gnome/tests/smoke_headless/README.md) for the full list.

A missing precondition fails loud rather than skipping quietly, because absence means the smoke toolchain was not provisioned; the environment they need is [`build.md`](../build.md)'s.

Three further smokes at the end of the same file drive the installed store artifact through the same helper, scrubbing from the child every devShell export that artifact must supply for itself. They are `#[ignore]`d because their precondition is a built package, and they live in that file rather than one of their own because `cage` may be spawned in one place only, and the guard that enforces it reads only that file.

The following details are load-bearing. Every scenario runs under `dbus-run-session`, so each cage has exactly one session bus, private to it and gone when it exits. That is what stops a launch reaching the developer's own bus and handing off to their running `wolf-gnome`, which would make the smoke test the wrong process.

That bus activates nothing: its configuration is generated per cage with no service directory, so no desktop portal can answer on it. A bus built from an installed `session.conf` activates the host's portal through the inherited `XDG_DATA_DIRS`, and that portal supplies the `gtk-xft-dpi` whose absence blanks a preview created on a not-yet-allocated host, so it masks that defect on a NixOS host while every container shows it. The app pins that dpi itself ([`app.rs`](../crates/wolf-gnome/src/README.md#apprs)), and the smokes stay portal-less so the pin stays under test.

With no portal GTK also leaves its font and xft settings unset, which leaves host-dependent glyph residue in a capture. Each cage therefore gets a generated `gtk-4.0/settings.ini` as its only `XDG_CONFIG_DIRS` entry, pinning those keys and never the dpi, which would satisfy the app's pin and hide its removal; `XDG_CONFIG_HOME` points at the smoke home so no user-level file overrides it. `GSETTINGS_BACKEND=memory` keeps the backend the same on every host, off a dconf writer the bus cannot activate.

Every cage also gets a private mode-0700 `XDG_RUNTIME_DIR`, which separates its Wayland socket, WebKit's proxy sockets and its runtime files from every other cage's. It is defence in depth for the hand-off as well: the developer's own runtime directory holds their session `bus`, which GLib falls back to wherever no address is set.

Every smoke holds one of a bounded number of cage slots for its whole body, because load stretches the scenarios' fixed settles; [`build.md`](../build.md#building-and-testing) owns the count. Each scenario runs inside `cage` as a single shell command, since `cage` exports its `WAYLAND_DISPLAY` only to its own child process tree. And every smoke's environment comes from one helper, which is the only thing keeping a smoke run out of the developer's real state and configuration directories.

## Frame-time instrumentation

`WOLF_FRAME_STATS` arms an off-by-default measurement that keeps the no-timer property and matches the macOS report exactly. [Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md) records its design and [the measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading).

## The readiness file

`WOLF_READY_FILE=<path>` is a test-only hook, off by default: once a launch's windows accept keystrokes, the process writes its pid there, and the smoke harness types nothing until the file names the pid it launched. No fixed sleep is a sound budget for that moment, because launch-to-input is a few hundred milliseconds on an idle host — longer with a cold shader cache — and unbounded under load. The predicate is [`ready_seam.rs`](../crates/wolf-gnome/src/README.md#ready_seamrs)'s; the coordinator gathers the readings and writes the file.

**A keyboard on the seat is the delivery precondition.** A headless `cage` seat has no keyboard until a virtual keyboard has existed, and, measured under `cage` 0.3.1 and GTK 4.22, `cage` activates a toplevel at its map only when the seat already has one: a window mapped first is never activated by a later key-free keyboard and receives no key. So the smoke prelude primes the seat with a key-free `wtype ""` before the scenario's first command, and the app waits until that virtual keyboard appears in its seat's device list, so no key is sent before the client can receive one. The window must also have a focus widget for the window-level key controller to receive from.

**`Seat::keyboard()` is a rejected reading, and `is_active` is not read.** Measured under `cage` 0.3.1 and GTK 4.22, a window is active exactly when keys reach it: about 3 ms after a map that follows the prime; never, when it maps before a later key-free keyboard; and from the moment a typing keyboard appears, when it maps before one, whose first key is lost. `Seat::keyboard()` answers GDK's logical "Core Keyboard", which exists on a seat with no keyboard at all, so testing it is vacuous. `seat.devices(KEYBOARD)` lists only non-logical devices, so it turns non-empty when the virtual keyboard appears and stays so after the `wtype` that created it exits.

**The input window is the last mapped.** All windows share one Wayland connection, so the ordinal of each window's first frame-clock `after-paint` is its map order. Only that window must also have every shown pane's requested grid applied by Neovim, which is what makes pointer targets and `winwidth` readbacks mean what they say. An older, covered window may never be redrawn — inferred from wlroots' occlusion handling, not measured — so requiring it to be sized could hang.

**While a tab is zoomed, only the zoomed pane counts.** A hidden pane is never allocated, so it never requests a grid, and counting it would leave a launch that restores a zoom never ready.

**Every launch window's selected tab must finish its restore.** A pending saved layout is consumed on a later wake with a blocking RPC that would interleave with typed keys. A background tab's rebuild runs on its own Neovim, so it can delay a typed key but never lands between two of them in the Neovim they reach.

The selected tab also waits for a drawer its restore reopened to bind, and for every shown pane's restored view to be queued once its grid settles, so neither lands after a typed key ([Application state](wolf-gnome/application-state.md#restoring-the-extras)). Every window must also have a selected tab with a live core and a bound pane, and a painted frame.

**"Neovim is not at a prompt" is deliberately not a condition.** The file means keys are delivered, not that they are interpreted as intended, so a startup prompt stays visible as the bug it is.

**Triggers.** The predicate is checked at the end of each wake, on the seat's `device-added` and after each frame-clock paint, all wired only in a window built while the probe is pending; there is no timer. Each change of the unmet condition is reported on stderr as `wolf-ready: waiting on <condition>`, through the same never-panic write the frame-time instrument uses.

**Lifetime and format.** The probe fires once per process and is never re-armed, so a Neovim restart or a later New Window is not covered. The file holds the pid and a newline, written through a `.tmp` and a rename, so a reader never sees a partial pid and a scenario's two launches can share one path. There is no margin after the write: a keystroke still lost means a condition is missing, and a sleep would hide which.

## Present limitations

What this front-end does not do, and why each gap stays, is listed in [Present limitations](wolf-gnome/present-limitations.md).
