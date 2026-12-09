# Code review recommendations, 2026-11-27: races and scale

Last verified at commit `b00f5da940051b119d4fae91be2760529115ade1`.

A part of the [code review of 2026-11-27](../recommendations-2026-11-27.md), whose opening says what each status means and how a file or line is cited.

## Races

No reviewer found a data race, a lock-order cycle, or a guard held across an `.await`, and the documented locking rules match the code everywhere they were traced. The races that exist are logical: two things that should happen in one order can happen in the other.

### R1. A paint can read half of a redraw

Done: split-frames task 13.

**Medium. Verified for the mechanism; visible tearing is suspected.**

`apply_redraw` takes the snapshot's write lock once per `redraw` notification and releases it whether or not that notification carried `flush` (`crates/wolf-core/src/redraw.rs:512`). Neovim's own documentation says several batches may precede the `flush`, and that the user should see only the final state. Between batches the lock is free and the snapshot is mid-frame.

Core wakes only on `flush`, but other things paint: a terminal publish every 8 ms, any `wolf_*` notification, the macOS scrollbar fade timer, a live resize. Any of them can read a scrolled grid whose new rows have not arrived. GNOME also takes one read guard per pane, so one frame can paint two panes from two states. [`architecture.md`](../../specs/architecture.md) calls the snapshot "a complete, paint-ready frame", which does not hold between batches.

**Change.** See A1: commit a frame at `flush`.

### R2. The snapshot's writer spins, and every keystroke takes the write lock

Done: split-frames task 14.

**Medium. Verified.**

`write_async` is a loop of `try_write` and `yield_now` (`crates/wolf-core/src/render.rs:1416`). It never registers as a waiting writer, so while any reader holds the snapshot a tokio worker runs at full load, and a writer can wait out a whole paint pass. GNOME holds a read guard for each pane's entire paint (`crates/wolf-gnome/src/pane_view.rs:3214`).

`clear_dismissable_toast` takes that write lock for every key, mouse or scroll batch, toast or no toast (`crates/wolf-core/src/pump.rs:163`). So a keystroke is not forwarded to Neovim until an in-progress paint ends. A terminal pane does the same per input event, through a spawned task.

**Change.** Check for a toast under a read lock, or an atomic flag, before taking the write lock. Replace the bare retry with a bounded parked attempt. A1 shortens the read side to a pointer swap.

### R3. A click's focus is undone by the next unrelated wake

Done: pre-session task 1.

**Medium to low. Verified for the logic on both platforms; frequency not measured.**

A click sets the active pane at once and queues `FocusWin`, which the pump sends at least 8 ms later. Any wake that lands first re-derives the active pane from Neovim's still-old `active_win` and sets it back; the next wake flips it again (`PaneContainerView.swift:2922`, `crates/wolf-gnome/src/pane_view.rs:3394` and `:2099`).

Keys typed in that window go to the wrong pane when one side is a terminal. Each flip also runs a blocking cursor capture and reports a terminal focus loss, which forces a file-tree rescan. With a busy terminal in the tab there is a wake every 8 ms, so this happens on most clicks. GNOME already has the guard, `pending_focus`, but only a placed file sets it.

**Change.** Hold the requested window in a small seam and ignore an `active_win` that predates the request. On GNOME, set `pending_focus` from the click.

### R4. Smaller races

Done: the `Done` column gives each row.

| Race | Where | Status | Done |
| --- | --- | --- | --- |
| **A cancelled search can leave ripgrep running.** `cancel` kills only a child already published; the worker checks the flag only after ripgrep emits a line. A session dropped during spawn, with a query that matches nothing, runs to completion on every core. | `crates/wolf-core/src/search.rs:191`, `:286` | Verified | pre-session task 15 |
| **A blocking query overtakes queued input.** Input reaches Neovim at least 8 ms late; a blocking query is written at once. Copy can yank before the last selection key lands, and `open_preview` after a queued focus move acts on the previous window. `wait_on` and `bind_terminal` were already moved onto the queue for this reason. | `crates/wolf-core/src/api.rs`, 25 `block_on_rpc` sites | Reported | review-1 task 3 |
| **A session that exits before its placeholder binds leaves a dead pane,** in which even `<C-w>c` does nothing. The queued bind neither rechecks liveness nor reads its result. | `crates/wolf-core/src/terminal.rs:662`, `input.rs:866` | Reported | session-a task 1 |
| **A colour change during a terminal spawn is lost** for the new session, and the equality guard stops a later identical push from repairing it. | `crates/wolf-core/src/terminal.rs:324` | Reported | session-a task 1 |
| **Close-on-exec is set after `openpty` and `pipe`,** so another thread's fork in between inherits the pair. Linux has atomic forms. | `crates/wolf-core/src/terminal/pty.rs:78`, `:327` | Verified | pre-session task 15 and prep task 2 |
| **The pump's probe ignores `blocking`.** Any reply to `nvim_get_mode` is read as "waiting on a key", so a call that pumps the event loop without waiting releases a key past held state events. | `crates/wolf-core/src/pump.rs:306` | Verified (code), Suspected (effect) | review-1 task 3 |
| **The recency stores document one transaction and run three statements,** so two connections can stamp the same sequence number. | `crates/wolf-core/src/recent_dirs.rs:84`, `command_mru.rs:87` | Verified | pre-session task 9 |
| **Closing a window that is not current leaves a stale preview entry,** and a `:bd`-ed file stays in the open-file mirror, because both emits fire before the state changes. | `runtime/nvim/init.lua:2245`, `:1639` | Tested by a reviewer | session-b task 2 |

## Scale: windows, tabs and panes

Every tab owns a Neovim, a core and a runtime. That choice is documented and sound, but several costs around it were sized for one tab. They fall into three groups: what a tab costs while idle, what a wake costs, and what runs serially on the UI thread once per tab.

### P1. What one tab costs

Partly done: the three small steps by review-2 task 1. The process-wide services (A3): Superseded: session plan, a session is a process.

**Medium to high. Verified for the counts; the descriptor limit is suspected.**

| Resource           | Per tab                                                                                | Why                                                                                            |
| ------------------ | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Threads            | One tokio worker per CPU core, plus a file-watch thread, plus two per terminal session | `Builder::new_multi_thread()` with the default worker count, `crates/wolf-core/src/api.rs:343` |
| SQLite connections | Three, on the one `wolf.sqlite`                                                        | `RecentDirs`, `CommandMru` and `MruStore` each open their own, `api.rs:369`                    |
| Watches            | One recursive watch of the project root                                                | One `SearchRegistry` per core, `api.rs:386`                                                    |
| File listings      | One full listing per tab, and one more per open picker                                 | Sessions share nothing across cores                                                            |
| File descriptors   | About 11 for the core, plus 5 per terminal session                                     | Pipes, SQLite, the runtime, pty and wake pipes                                                 |
| Web processes      | One per preview pane, kept for background tabs                                         | No shared process or session                                                                   |

Twenty tabs on a ten-core machine is about 240 idle threads, 60 connections to one database and 20 watchers on what is often the same directory. On Linux those are 20 inotify instances with a watch per directory each.

Nothing raises the descriptor limit: there is no `setrlimit` anywhere. A reviewer observed a soft limit of 256 on this Mac, which a few tens of tabs with terminals would reach. Past it, store opens fail silently, terminals fail to open, and two accept loops spin (`crates/wolf-core/src/open_channel.rs:482`, `browser_preview.rs:150`).

**Change.** Three small steps first: `.worker_threads(2)` on the per-tab runtime, raise `RLIMIT_NOFILE` once in `WolfCore::start` beside the `SIGPIPE` call, and open the three stores on one connection. Then make the stores, the watcher and the walked listing process-wide services keyed by root, as `AppStateStore` and the open listener already are.

### P2. On macOS every wake repaints every cell, through the bridge, one cell at a time

Done: split-frames tasks 15 and 16.

**High. Verified for the calls; timings are the project's own measurement and a reviewer's extrapolation.**

- **Scalars are read by packing whole grids.** The bridge has no accessor for a grid's size, the default colours, the cursor's grid or the viewport, so Swift calls `read_frame_for_grid`, which resolves and copies every cell (`crates/wolf-ffi/src/lib.rs:6356`). Per wake that is grid 1, the largest, about four times, and each pane's grid two or three times (`PaneContainerView.swift:1372`, `:1384`, `:1661`, `:2732`, `:2960`, `:3291`).
- **Each painted cell is copied three times** (the pack, `cells()` at `crates/wolf-ffi/src/lib.rs:6281`, `text()` at `:4327`) and costs five to nine bridge calls. The cursor draw clones the whole vector again for one cell (`PaneContainerView.swift:3070`).
- **Each non-empty cell builds a dictionary, an attributed string and a `CTLine`** with no cache (`GlyphPainter.swift:52`). A blank cell holds a space, so it pays too.
- **Nothing is skipped.** `draw` ignores its dirty rectangle and every wake sets `needsDisplay` on the whole view (`PaneContainerView.swift:1570`). One changed cell costs the whole window.

The project's own note measures 22 ms for one grid of a 46 ms draw. A reviewer extrapolates 60 to 100 ms per frame for six panes on a large display. Terminal frames already have the right shape: a shared immutable frame, a version per row, a fetch per row.

**Change.** Cheapest first: reuse the cell vector for the cursor; add scalar accessors; skip the `CTLine` for a plain space and the fill for a default background. Then A1.

### P3. Wakes are too many, and each one does everything

Done: split-frames tasks 16 to 19.

**Medium to high. Verified for the mechanisms; the per-keystroke counts are a reviewer's.**

- **macOS does not coalesce.** Each wake is its own `DispatchQueue.main.async` block running the full pass (`WakeBridge.swift:17`). GNOME's one-slot channel collapses a burst (`crates/wolf-gnome/src/tab_view.rs:102`). When the main thread is busy, macOS replays identical passes against the same snapshot.
- **Terminal publishes ride the render wake.** A session publishes up to 125 times a second, and the front-end cannot tell that wake from an editor flush. `yes` in the drawer repaints every unchanged editor pane on both platforms, which defeats the terminal's own row damage.
- **Hidden things keep waking.** A closed drawer, a zoomed-away pane and a background tab's terminal all keep building frames and firing wakes, and a background tab runs its whole reconciliation for each one.
- **Core wakes whether or not anything changed.** Every `wolf_*` handler ends in the wake (`crates/wolf-core/src/redraw.rs:344`). One insert-mode keystroke in a Markdown buffer costs four write locks and three wakes, two of which matter only when a preview shows that buffer. One `:edit` sends three identical `wolf_current_file` notifications.
- **GNOME repaints all panes per wake** (`crates/wolf-gnome/src/pane_view.rs:2152`), at a measured 9.5 ms for one 90 by 34 pane, so two panes already miss a 60 Hz frame.

**Change.** Coalesce at the bridge with a pending bit per core. Give the snapshot a generation that every writer bumps and a per-grid stamp, and expose both, so a front-end can skip the editor pass on a terminal publish and skip an untouched pane. Compare before assigning a wholesale map and skip the wake when equal. Emit the Markdown cursor and dirty notifications only when a preview of that buffer exists. Add a per-session "shown" flag so a hidden terminal feeds its emulator but builds no frame.

### P4. A terminal publish rebuilds the whole grid, twice

Done: pre-session task 4.

**Medium. Verified.**

`screen()` walks every row and cell on each publish, allocating a 32-byte buffer per cell (`crates/wolf-vt/src/lib.rs:1092`, `:1244`), and `build_frame` then clones every cell again (`crates/wolf-core/src/terminal/session.rs:617`). Row dirtiness is read only to stamp versions, never to skip work, and any byte from the pty marks the session dirty. A reviewer counts seven library calls per cell and estimates 1 to 3 ms per frame for a 200 by 50 pane, all under the session lock that key input waits on.

libghostty-vt offers a dirty-row iterator that Wolf does not use. Scrollback is the library's default, which a reviewer reads as about one page; Wolf never sets it and no document records the choice.

**Change.** Read only dirty rows, share clean rows between frames, drop the intermediate copy, and skip the publish when nothing changed. Set scrollback from a named constant and record the memory bound it implies.

### P5. Everything per tab is serial on the UI thread

Superseded: session plan, attaching is asynchronous.

**Medium. Verified.**

| Path               | What runs, once per tab, in series                                                                                                                                                            |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Start              | A spawn, an attach and 13 setup steps, 26 round trips in all. Twelve of them fetch Neovim's whole API description to read one channel id (`nvim_get_api_info` appears 35 times in `nvim.rs`). |
| Launch             | Every saved tab's start, before the first frame. Unbounded on macOS (C3). macOS also starts a full directory walk for every folder tab, sidebar shown or not.                                 |
| Close Window, Quit | One unsaved check per tab, one cursor capture per edit pane, then one shutdown per tab.                                                                                                       |
| Shutdown           | `qa!` bounded by 2 s, a wait bounded by 5 s, a kill, and up to 1 s for terminals.                                                                                                             |

Each blocking call is bounded by the 5 s timeout, so the worst case multiplies: a reviewer puts Quit with 30 unresponsive tabs at about four minutes of frozen UI, and closing one wedged tab at 12 s. The exits are independent, so the sum could be a maximum. Closing a window of K tabs also captures K(K+1)/2 times on macOS, because each close re-captures every tab still open.

**Change.** Split shutdown into a non-blocking "begin" sent to every core and one bounded join with a shared deadline. Fetch the channel id once and run setup as one Lua call. Capture a tab group once per burst. With C1's change, a non-`Alive` tab is killed without the `qa!` wait.

### P6. Content search has no ceiling at any layer

Done: review-2 task 2 and review-2 task 3. Neither panel shows `truncated`, a limitation recorded in [`wolf-core-decisions.md`](../crates-wolf-core-src-decisions.md#present-limitations).

**Medium to high. Verified on macOS; reported for core and GNOME.**

Core passes ripgrep no match or file-size limit and appends every match, keeping the whole matched line. Each batch of 128 matches bumps the version.

On macOS each bump re-projects every match so far across the bridge, about 15 calls per match, rebuilds every row object and calls `reloadData` (`SearchView.swift:174`). The total work is quadratic in the number of matches, on the main thread, and the Rust-side cache meant to prevent it is never asked twice for one key. On GNOME each bump re-projects everything too, and the drain loop never yields to GTK, so the window does not paint and Escape cannot be delivered while ripgrep outruns it. GNOME caps the rows it draws at 200; neither caps the work.

Regex is on by default, so `.` with all files on is enough to hang the window.

**Change.** Cap matches in core: stop ripgrep and set a `truncated` flag the panel can show. Pass ripgrep the walk's limits. Store a bounded window of each line. Give both front-ends one capped projection from core, and delete the bridge-side cache.

### P7. The file listing is walked, held and re-derived more than once

Done: pre-session task 8.

**Medium. Reported, with the rescan rule verified.**

- **A truncated listing re-walks for ever.** `needs_rescan` reads "absent from the listing" as "new file" and never consults `truncated` (`crates/wolf-core/src/files.rs:478`). When a walk stopped at the 50,000-entry cap or the time budget, every create or modify of an unlisted file triggers a full walk that produces the same truncated list. A home-directory root on macOS sees constant such writes.
- **Each streamed batch re-derives the whole view on the UI thread.** A 50,000-file walk is about 196 version bumps. Each rebuilds the sidebar's tree index, which a reviewer puts at about two million allocations at the cap.
- **The GNOME picker ranks with the unbounded ranker,** cloning and sorting every match per keystroke, though core has `rank_matches_top_n` for exactly this.
- **The macOS picker resolves 200 Finder icons per refresh** for about nine visible rows (`PickerView.swift:227`).
- **A burst such as `git checkout` re-walks back to back,** once per tab, because the debounce fires on a fixed leading edge.

**Change.** Rescan a truncated session only on a forced event. Flush on a timer, not a fixed count. Build the tree index on the worker and publish it with the version. Use the bounded ranker. Resolve icons per visible row and cache by type.

### P8. The Markdown preview

Partly done: the renderer loops and the highlight cache by pre-session task 10. The cadence, the bridge copy and the slow render: session-b task 7. The web process per preview pane: Open; post-session cleanup, since the push changes what crosses into a web view, not how many web views a tab keeps.

**Medium. Verified for the cadence and the loop; the rest reported.**

- **macOS renders about once per keystroke.** The blocking `render_preview` is throttled to 33 ms (`PickerRefreshCoalescer.swift:19`). GNOME measured that call as the largest single cost on its typing path and moved to about two renders a second. The two platforms now make opposite trade-offs, and nothing records the difference.
- **Each macOS render copies the whole document across the bridge,** about 1 MB of it constant inlined fonts, then discards everything but the body (`PaneContainerView.swift:1915`).
- **Two loops in the renderer are quadratic.** Marker placement restarts from the line start for every 100-column marker (`crates/wolf-core/src/markdown.rs:636`), so a line holding an inline base64 image costs seconds. A long fenced block filters all spans per row.
- **A slow render is reported as a hung Neovim.** The render runs inside the RPC timeout, so one over 5 s marks the tab `NotResponding`, and the timed-out task keeps running while each further edit starts another.
- **Code-block highlighting is uncached:** a reviewer measured 33 ms inside Neovim for a 1,000-line block on every render.
- **Each preview pane is its own web process,** kept alive for background tabs.

**Change.** Return the head once and the body per render from core (A2), and put one render coalescer in core for both front-ends. Walk each line once. Run the render under `spawn_blocking`, outside the liveness accounting. Cache highlights by language and text.

### P9. Per-wake work that grows with tabs or buffers

Partly done: the core rows by pre-session task 9. The GNOME resize row: session-b task 5. The GNOME re-gather row: session-b task 6. The macOS title row: Open; folded into the session plan's c4.

| Cost | Grows with | Where | Status |
| --- | --- | --- | --- |
| macOS rewrites the title and proxy icon of every tab in the group on every wake of any tab. | Tabs in the group | `WolfWindowController.swift:371`, `AppDelegate.swift:1068` | Verified. Open; folded into the session plan's c4. |
| GNOME re-gathers every tab of the window on every wake, with a `stat` per terminal pane on the main thread. A shell whose directory sits on a dead network mount freezes every window. | Tabs, terminal panes | `crates/wolf-gnome/src/shell.rs:1807`, `crates/wolf-core/src/terminal/session.rs:430` | Reported. The `stat`: done by review-2 task 12. The re-gather: done by session-b task 6. |
| Each focus or buffer event resolves the real path of every listed buffer on core's notification loop, twice. A reviewer measured 68 ms per switch in Neovim alone at 2,000 buffers. | Buffers ever opened in the tab | `crates/wolf-core/src/redraw.rs:923`, `runtime/nvim/init.lua:1639` | Measured by a reviewer. Done: pre-session task 9; the emitter's own sweep of the listed buffers in Neovim stays per event |
| GNOME sends an undeduplicated global resize for every pane's resize signal, so a divider drag queues at least two per frame ahead of the next keystrokes. | Panes | `crates/wolf-gnome/src/pane_view.rs:3352` | Verified. Done: session-b task 5. |
| Recency writes run synchronously on the redraw handler and the input pump, each able to wait 2 s on a busy database. | Tabs writing at once | `crates/wolf-core/src/redraw.rs:1132`, `pump.rs:154` | Reported. Done: pre-session task 9 |
