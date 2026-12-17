# Terminal panes

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

[Terminal panes](../../specs/terminal-panes.md) owns the contract, and [`src/terminal/`](../../crates/wolf-gnome/src/terminal/README.md) the seams and the painter. These are the choices the GTK glue makes behind them, mostly in `pane_view.rs` and `window.rs`.

**Each terminal pane paints through a backing surface of its own.** A `gtk::DrawingArea` redraws its whole area on every draw, and each publish of its session redraws the pane. So a terminal pane keeps a `TerminalCanvas` of its painted cells, repaints only the rows the frame damaged, and blits the surface on every draw, as an editor pane does its `GridCanvas`: the GTK form of the macOS `TerminalPaneView` subview.

A wake redraws only the panes whose paint sample changed ([What a render wake redraws](../crates-wolf-gnome-src-decisions.md#what-a-render-wake-redraws)), so a busy terminal redraws no editor pane.

The cursor is drawn over the blit and never into the surface, so a cursor move damages no row. It draws steady, as blinking text does, because a blink needs the periodic timer [Threading and the wake](../crates-wolf-gnome-src-decisions.md#threading-and-the-wake) forbids.

**Input is routed at key time from the selected tab's active pane.** The overlay guard and the input-method precedence of [Window structure](window-structure.md) hold unchanged, so every press is offered to the window's `gtk::IMMulticontext` first; macOS bypasses its input context for Ctrl chords and named keys, and GTK's declining does that job here.

A declined press reaches `terminal_key` through `gdk_key`. A commit, cleaned of its C0 and DEL characters, goes to core's `terminal_text`, which routes one printable ASCII character as a key, so its `<C-w>` router sees a chord's second key, which GTK's simple context commits as text.

**The pane's gesture takes every button.** Over an editor pane a non-primary press returns before focusing anything or pinning, so editor panes stay primary-only. Over a terminal pane the primary, middle and secondary buttons each send a press, drag motion and a release, with the session and the button pinned at press, and only the primary press focuses the pane, as on macOS; core decides between the program's mouse tracking and a selection.

Buttonless motion is sent only while the frame's `mouse_tracking` is on, and a wheel goes through the editor pane's accumulator and then as one `terminal_scroll` carrying the whole step count.

**Each tab's wake sizes the sessions that tab shows**, after the published layout is read and the grids are synced. `geometry::sizer` picks one pane per session, the active pane before the last sizer, and `resize_terminal` goes out as [Sizing a session](../../specs/terminal-panes.md#sizing-a-session) says. An unallocated pane sends nothing, and a background tab's panes are unallocated, so only the selected tab sizes its sessions. A terminal shows in one pane at a time, so the sizer decides only while a move lands; `resize_grid` still sizes the placeholder's grid.

**A session holds focus while its pane is the active pane of the selected tab of an active window.** Each pane view remembers the session it last reported and sends the loss before the gain. `TabsHandle::sync_terminal_focus` drives every tab, the unselected ones first, so a tab switch reports the loss first; it runs after each painting wake's pass and from a `notify::is-active` handler. A restart reports its own tab's loss before that tab's panes are dropped, because core rescans the file tree on it.

The same focus picks the cursor's shape under [the render contract](../../specs/terminal-panes.md#the-render-contract). Each pane view keeps the `focused` of its last sync and redraws its panes when it changes, which is enough because the cursor is drawn over the blit. `draw_pane` passes `focused` to the canvas for the active pane alone. The painter decides rather than core, because focus belongs to a pane and a frame to a session, and core would learn of a focus change a wake late and publish a frame although no cell changed.

**`WOLF_SMOKE_TERMINAL` opens a terminal pane before the app reports ready**, test-only and off by default, so a smoke's first typed key reaches the shell; the drawer and a typed `:terminal` need keys of their own. `window::build` reads it once and hands the command to tab 0's pane view, which opens the session in the active pane's window on the first wake with a pane, before that wake reads pane state. Opening it inside that wake means the readiness file, which needs a later painted frame, cannot be written before the session is bound. A failure prints one `wolf-gnome:` line.

**Show Terminal, Kill Terminal and Rename Terminal are lists of their own behind one handle.** `terminal_picker.rs` builds one `OverlayList` per mode, its placeholder fixed at build, and `TerminalPickersHandle` opens one by closing the others, so the shell's one-overlay-at-a-time rule and `window::wire_keys`' open-overlay guard each hold a single handle for them all.

Kill Terminal and Rename Terminal are lists of their own for the reasons shared with macOS ([The terminal pickers](../crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#the-terminal-pickers)), and a list's placeholder is what tells it from the others on screen. Rename Terminal's choice returns `Activation::CloseThen`, so its name dialog opens once the list has closed.

**No terminal picker guards on Neovim's liveness, unlike the buffer picker.** `WolfCore::terminal_list` takes brief locks and issues no RPC, and `show_terminal`, `close_terminal` and `rename_terminal` never block, so an open never waits on Neovim. A tab with no running terminal refuses through `refusal::refuse` and opens nothing, since an empty list would say nothing the toast does not.

**Show Terminal's choice and New Terminal's terminal go to core with no `focus_win` first**, while Close Pane and the split commands go through core's operations, which focus the active pane's window first; macOS sends one for the active pane first. Core binds into Neovim's current window, which is the active pane behind every queued `focus_win`.

Core's pane model follows Neovim's current window unless a focus request holds ([Focus](../../specs/pane-model.md#focus)), and a click and a placed file are such requests.

**Show Terminal, Kill Terminal, Rename Terminal and New Terminal are reached from the palette and their `:Wolf…` Ex commands, not from the primary menu**, which leaves out Split and Zoom Pane too. No `ACTION_TABLE` row binds a chord to them.
