# Crash and stall recovery

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

Core reports each tab's captive Neovim's health as `Alive`, `NotResponding`, or `Dead`, and this front-end reads it at the top of every one of that tab's wakes, before any painting. `Alive` paints. `Dead` skips the paint and, when the tab's core allows it, schedules one automatic in-place restart of that tab, and `NotResponding` does nothing else; on the selected tab, they show the opaque crash overlay and the stall overlay.

**A wedged Neovim is never restarted automatically.** A restart force-kills the process, so everything not already in a swap file is lost, and that decision belongs to the user's button press alone.

The overlay is opaque because its job is to hide the frozen last frame, so a user can tell "Neovim died" from "Neovim is idle". Its restart button is present in both modes and drives the same function the automatic path does, on the selected tab.

A tab on a session shows the modes of its link too, read from its connection ahead of its liveness, and paints nothing under any: `Reconnecting`, with no button, while the tab reattaches by itself, `ServerGone`, whose Start Again starts the session again under its ID, and `ReconnectFailed`, once the reconnect gave up, whose Start Again starts the session when no server runs it and attaches ([why](../crates-wolf-gnome-src-decisions-sessions.md#ended-or-lost)).

`OtherVersion` shows once the restart of a session of another version opened no tab, and its Start Again does as `ReconnectFailed`'s, restarting a server of another version on the way ([why](../crates-wolf-gnome-src-decisions-sessions.md#a-session-of-another-version)). `liveness_ui::overlay_button` gives each mode's button.

**Liveness, the restart and its limit are per tab, while the overlay is per window.** The overlay shows the selected tab's reading, and a switch re-applies it for the tab coming on screen. So a background tab's crash restarts that tab with no overlay and no banner, and no other tab is touched: the banner flashes only when the restarted tab is the selected one. The restart limit lives in each tab's own core, so one tab's refused restarts never refuse another tab's first automatic one.

**The automatic restart is deferred by a short timer rather than run inline, and the mechanism was measured rather than reasoned about.** The restart call is synchronous, so running it inside the wake handler blocks the main loop for the whole respawn with the overlay shown but never presented. A GLib idle does not fix that under GDK and Wayland — the frame clock has no ready paint source at the instant the handler returns, so the idle wins — while a real timer does.

**Core's restart limit stops a loop, never a user** ([why](../wolf-core/threading.md#liveness-and-restart)). The button asks core nothing, and its restart counts toward the limit like any other, so a failed press is followed by automatic attempts only while the window has room.

Only the open-file set comes back, which core reopens with the active file last, in the directory Neovim had moved to ([why](../wolf-core/threading.md#liveness-and-restart)). The pane topology is not restored across a restart, and neither is cursor or scroll position; do not confuse that with a quit and relaunch, which does restore the topology from the saved window state.

The terminals its tree's panes showed come back as well, through core's pane model, into the restarted tab, the only tab they belong to: each still running as a new vertical split, then the drawer if it was open, while a hidden terminal stays hidden ([how](../../specs/pane-model.md#after-a-neovim-restart)). That tab's pane view is reset first, which is load-bearing rather than cosmetic: a fresh Neovim re-attaches at the configured initial size, and only a widget allocation change tells core otherwise.

**Never issue a blocking RPC on the restart path.** Against a dead Neovim it freezes the main loop for the whole timeout budget on every crash. Core reads the open-file mirror out of the snapshot, and the restart path asks core for no capture.

Core marks a stall from a synchronous call's timeout arm and from its input pump, when one of its calls outlasts the budget with no Neovim prompt showing. The synchronous calls reachable from this crate are core's restore rebuild, which a tab restored at launch or by Open Folder runs on its first sync with a pane, against its own Neovim, and the calls a running window issues, below.

**A restore starts one core per tab** on the main thread before its window is presented. Served inside the app that is a session server's start, `SessionClient::start_in_process`, a spawn plus its setup calls and an attach, and each tab carrying a layout then issues one rebuild.

Attached, it is a socket connect, or a server's start for a session no server runs, each over `ssh` for a tab of another machine, and a tab its server restored issues no rebuild. No cap bounds the tabs ([why](../crates-wolf-gnome-src-decisions-sessions.md#launch-reattaches-every-tab)). None of these calls is reachable from the restart path.

Starting a tab's core stays outside the inventory, at restore, on New Tab, on New Window and on Open Folder alike: no liveness exists to gate it on until the start returns, and a failed start opens no tab.

A running window reaches these: the buffer picker's candidate snapshot on Ctrl+Shift+E; the Copy yank on Ctrl+Shift+C; opening a Markdown preview and returning from one to its source, by Edit or by Edit in Place, each reached from the command palette or from `:WolfPreview`, `:WolfEdit` or `:WolfEditInPlace`; repointing a bound preview at a file, from a link clicked in it or a search result activated over it. The preview's render is core's, on core's runtime, so no window issues it ([The pushed body](../wolf-core/preview.md#the-pushed-body)).

A file from the `wolf` command, or one the picker, the sidebar or the Open dialog opens while the drawer is the active pane, adds the whole-tab split core's placement takes on a sync when no pane suits it.

Paste adds none: `gdk::Clipboard::read_text_async` resolves on a later main-loop turn, and the insert is fire-and-forget on the ordered input channel. A terminal pane's session calls add none either, Copy's `terminal_selection_text` included, since none of them waits on Neovim.

`WolfCore::open_terminal` does block, and stays outside the inventory because only the test-only `WOLF_SMOKE_TERMINAL` hook issues it, once per window at launch ([Terminal panes](terminal-panes.md)). The sidebar's re-root adds none either: `WolfCore::live_cwd` is a `parking_lot` read of a tracked cell, taken once per wake and shared with the window title. Each tab's own title refresh reads it again, still with no RPC.

The calls a running window issues are gated in the same shape, each on the liveness of the core it calls into. `buffer_picker::open_decision` refuses to open unless the selected tab's core reads `Alive`; `clipboard_ui::copy_decision` refuses the yank on it too; `preview_ui`'s `preview_press`, `edit_press`, `edit_in_place_press` and `preview_file_press` refuse the preview calls on it, with `search_panel::activation_route`'s `Alive` arm gating a search result's repoint; and core's pane model holds a placed file, whichever placement it takes, until Neovim is `Alive`.

None can prevent a first stall, and none may be strengthened until it can — what they prevent is re-probing a Neovim already known to be wedged.

The palette's Open Recent rows add none: reading the candidates is a SQLite read plus a bounded `stat` walk over the store's capped contents, taken at open and never per keystroke, so the inventory is unchanged.

The search panel adds no call of its own. `start_search` resolves its root from the tracked-cwd cell and hands `rg` to a worker, `open_at` is fire-and-forget on the ordered input channel, `liveness` is an atomic read, and a result over a preview reaches the `preview_file` listed above. `WolfCore::ignorecase()` is a blocking call and is deliberately never issued: its entire product would be the seed for the case toggle, which starts off instead, and it would buy that with a further route into the state the paragraph below describes.

A navigation move on Alt+Left or Alt+Right adds none either: core queues it on the ordered input channel. Nor does a capture at a pane focus change, a tab switch, a window's close or quit, which reads an edit pane's cursor from core's snapshot ([Application state](application-state.md#capture-moments)). `nav_ui::nav_press` still refuses the move unless the core reads `Alive`, for the reason `clipboard_ui::paste_decision` refuses Paste: input queued behind a stall or a crash would land unseen once Neovim recovered.

Save and Save As add none either. Both ride the ordered input channel and the native dialog resolves on a later main-loop turn, so neither can time out. They are gated on `Alive` all the same, and not for the blocking reason. Save's is the paste path's. Core refuses a Save As pinned before a restart, so Save As's reason is its own: a native modal over the opaque overlay covers the Restart button, which the paragraph below records as the only route out of a stall.

**Nothing in this crate clears `NotResponding`.** Core's input pump clears a stall once Neovim answers a call it was waiting on, or a probe as waiting on the user, and the overlay never takes keyboard focus, so typing into a stalled window dismisses the stall once Neovim recovers, whichever call raised it. With no typing, a stall a blocking call raised stays: core's other clear rides the `Ok` arm of a later synchronous call, the timed-out one is detached, and every blocking call a running window issues refuses to run in that state.

Against a Neovim that never recovers, the route back is the stall overlay's Restart button, which force-kills. The honest fix for the untyped case, if that ever becomes a user problem, is a non-blocking liveness probe in core; there is none.
