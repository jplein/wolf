# wolf-core/src decisions: threading

Last verified at commit `1abfb83b013b22dd42b5e13ae533b4f0346c99cd`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## Liveness and restart

Core keeps a lock-free `Arc<AtomicU8>` liveness cell (`Alive` / `NotResponding` / `Dead`) alongside a clone of the redraw wake, mutated only through [`liveness`](../../crates/wolf-core/src/liveness.rs)'s transition helpers so each real change fires the wake exactly once.

A supervisor task owns the io-loop join handle and marks the process `Dead` on stdout EOF, whether clean or a crash — unless the per-process `shutting_down` flag is set, so an intentional shutdown does not report a spurious crash.

`WolfCore::start` ignores `SIGPIPE` for the whole process. nvim-rs writes each call straight to Neovim's stdin, so the first write after Neovim dies meets a closed pipe: a pump batch, a blocking query, or a resize still queued at shutdown. Rust's runtime ignores `SIGPIPE` before `main`, so a Rust host gets `EPIPE` and the supervisor's `Dead`, but a Swift host keeps the default action, under which the same write kills Wolf.app or the XCTest runner.

Core sets the disposition rather than each host, because core is what writes the pipe, and the app and the test host would each need the call. `std::process::Command` restores the default in every child it spawns, so Neovim, `rg` and the terminal sessions' shells keep the usual `SIGPIPE`.

Stall detection has two sites, the blocking queries and the input pump, and both judge one call at a time. A call, or a query's wait for its turn, that outlasts the RPC budget escalates `Alive → NotResponding`, and an answer clears it, as does a query's probe or turn reporting a wait, both by `compare_exchange`, so neither can downgrade `Dead`. The pump keeps awaiting a stalled call rather than dropping it ([why](../../crates/wolf-core/src/pump.rs)). It marks and clears only while its batch's handle is still current, so a call sent to a replaced Neovim cannot report on the fresh one.

The pump's budget re-arms each time it elapses, and when a Neovim prompt is showing then, the pump clears rather than marks, because the user is late, not Neovim, and the overlay would cover the prompt. A probe answer that reads as waiting on the user clears it too. Any other answer clears nothing: a call that runs Neovim's event loop past the budget is a stall, and clearing it on each retry would flap the overlay.

A crashed core stays `Dead` until `restart_nvim`, which force-kills and reaps the dead child, respawns in the same working directory and config, and re-runs the full setup chain.

`start` and `restart_nvim` both run the attach and the setup chain through `nvim::launch`, within `NvimConfig::start_timeout`: `START_TIMEOUT_DEFAULT`, or `WOLF_START_TIMEOUT_MS`. `init.lua` sources the user's `init_user.lua` last, and a hang there is no error, so without the limit a looping user file would block the UI thread for good, and with session restore the app would never launch. The default is a judgment, not a measurement: it only has to tell a hang from a slow start, so it sits far above any start the gates run, and a hang costs the UI thread that long per tab.

A failed step or the end of the limit kills the process with `kill_in_place` before the error returns, so it is reaped and its supervisor, which shares the tab's liveness cell, cannot mark a later replacement `Dead`. The spawn sits outside the limit: nvim-rs 0.9.2's `new_child_cmd` only spawns the child and starts its io loop, never waiting on Neovim, so the timeout path always holds a process to kill.

`spawn` also sets `kill_on_drop`, for a drop that never reaches that kill, such as a `WolfCore` dropped without `shutdown`. Without it the dropped Neovim lives on, because nvim-rs's io loop holds a clone of the RPC writer, which keeps the child's stdin open.

Core decides whether a dead Neovim restarts automatically, and a front-end asks `may_auto_restart` and keeps no count, so both platforms obey one [limit](../../crates/wolf-core/src/restart_budget.rs). It stops a Neovim that dies on what it reopens from restarting forever. The user's `restart_nvim` never asks, so it stops a loop and never a user.

Every `restart_nvim` past its `Ok(false)` no-ops counts, the user's and a failed respawn included, and counts before the respawn. A failed respawn re-marks `Dead` and wakes, so counting only successes would retry a respawn that keeps failing forever.

The answer is decided once per death and kept until the next restart, because a stopped tab keeps waking, from its terminal sessions and, on GNOME, each tab switch: an answer that changed as the window lapsed would restart the loop with nobody asking. Only a `Dead` reading is decided on, since GNOME asks on every wake, and a refusal pinned while alive would refuse an unrelated crash later.

A restart starts the render state over. A fresh Neovim numbers its windows from 1000 again, so anything keyed by the dead process's handles would be read as the fresh one's: the snapshot is reset, the layout intents and the navigation history are emptied, and every `wolf --wait` ends with `1`, its buffer gone. The commands queue is kept, because front-ends drain it in every liveness state. `kill_in_place` first waits for the killed process's supervisor, which resolves only once its io loop and handler loop are gone, so no notification from it lands after the reset.

The snapshot reset carries `seq`, `generation`, `open_files` and `tab_cwd`. `seq` and `generation` never go back, because flush waiters and front-ends key on them advancing, and the reset's own write advances `generation`. `open_files` and `tab_cwd` describe the tab rather than the dead process, so a restart after a failed respawn still reopens the files, and a terminal started then still finds the directory; the fresh Neovim replaces both during setup.

`restart_nvim` puts the tab back itself, from `live_cwd` and `open_files` read before the kill. Once the respawn succeeds it queues an `InputEvent::Chdir` when the directory differs from the canonical launch one, then an `InputEvent::Open` per file, every file but the active one in order and the active one last, since the input channel is ordered and the last open is current. They are queued before anything else, so the reopened files land ahead of any terminal's rebind, as [When Neovim dies](../../specs/terminal-panes.md#when-neovim-dies) requires.

Reopening in core, rather than in each front-end, keeps both platforms on one rule, the moved directory included.

Terminal sessions live beside the Neovim process rather than in the snapshot, so neither a crash nor a restart touches them. Core's pane model puts them back after a respawn through `queue_bind_terminal`, which goes through the input queue ([When Neovim dies](../../specs/terminal-panes.md#when-neovim-dies) says why).

The front-end reads liveness on each wake to drive its crash and stall overlay.

## Threading and locking

- Core owns a multi-thread tokio runtime of `RUNTIME_WORKER_THREADS` workers, every thread of it named `RUNTIME_THREAD_NAME`; the `nvim-rs` handler receives `redraw` notifications there. Each tab owns a core, so tokio's default of a worker per CPU core would multiply by the tabs.
- Few workers suffice because nothing holds one for long. Walks, rescans, `rg` and the recency records run on the blocking pool; terminal sessions, the watcher, the open listener and the application-state writer on threads of their own; and a wake only hops to the UI thread.
- The redraw handler and the input pump never make a recency record themselves. Each hands it to the core's recency writer in `recency.rs`, a task that makes the records one at a time on the blocking pool, in the order they were sent, so the last `:cd` stays on top. A record can wait up to `db.rs`'s `BUSY_TIMEOUT_MS` while another connection writes `wolf.sqlite`. nvim-rs applies notifications one at a time and the pump forwards input in order, so a record made on either would hold back the next redraw flush or keystroke for as long.
- The writer is a task rather than a thread, so an idle core adds no thread, and the runtime's shutdown drops any record still queued. `WolfCore::record_recent_dir` and `CommandMru::record` record on their caller's thread, so a read right after either sees its record.
- A single `parking_lot::RwLock` guards the snapshot. The redraw handler's fold holds the redraw state and the out-of-band facets in a copy that only it reads. Its effects take the write lock only to publish a `flush` or a facet the fold found changed, never hold it across an `.await`, and fire the wake only after the lock is dropped. A reader can clone the grid frames it needs and drop the lock before painting.
- Every write guard advances `Snapshot.generation` as it drops, so a writer that changes nothing must take none. The fold therefore compares the facet a notification carries with its own copy and names it for publishing only on a change. Nothing else writes a facet, a toast dismissal touching none, and a restart resets the snapshot, or leaves the reset pending, only after the dead handler loop has ended and before the fresh one starts.
- A respawn's reset reaches the fold before it applies the fresh Neovim's first notification, so that notification is compared with a fresh copy. A compare against the published snapshot would skip a value equal to the dead Neovim's, which a fresh Neovim reusing the same handles often sends, and the pending reset would then wipe it. The publish's write applies the pending reset before it writes the facet.
- A flush can arrive with no input: Neovim's markdown ftplugin starts treesitter on every markdown buffer, and a parse that outlasts its budget finishes through `vim.schedule` and redraws later, so a test polls rather than reading once after a flush ([the shared harness](../../crates/wolf-core/tests/README.md#the-shared-harness--commonmodrs)).
- `SharedSnapshot::write_async` sleeps `WRITE_RETRY_INTERVAL` while the lock is held and tries again, so a front-end's read guard costs it no worker and no CPU. It never parks as a waiting writer: parking_lot 0.12.5's writer takes its writer bit before it waits for readers, and no new reader passes that bit, so a second read on the guard's thread would deadlock. Nor does it give up, since a publish, a notification's field or a dismissal it dropped would never land.

  `reset_for_respawn` does park, for at most `RESET_LOCK_WAIT`, then leaves the reset to the next writer, so a re-entrant read can wait that long during a restart.

- A dismissal takes the write lock only while the published toast holds something it would remove, which each write guard records in a flag as it drops. With nothing to remove, a key, mouse or scroll event, or a terminal pane's input, takes no lock and records nothing, so it reaches Neovim or its session while a front-end paints. A message whose batch had not published when such input arrived therefore shows after it, as one arriving a moment later would.
- A toast dismissal, by the pump or by a terminal pane's input, changes the published snapshot and records itself under the same write lock. The fold applies it to its copy when its next notification arrives or, if sooner, under its next publish's write lock, so no later flush shows the dismissed toast.

  One recorded before a batch precedes the batch's events, so a message the dismissing input brings survives it, and one recorded during a batch follows them, so a `confirm` prompt they bring still shows. A respawn's reset reaches the copy at the fold's next notification, since nothing but the fold touches it.

- `rebuild_layout` and `open_split_left` return only once their windows are in the snapshot, and the barrier that guarantees it is an nvim→core request, `wolf_barrier`. nvim-rs answers an RPC response straight from its io loop but applies notifications in its handler loop, so a `wolf_windows` emit sent before the response can still land after the caller wakes.

  The handler loop awaits each notification inline and spawns a request only after it, so the request's answer proves every earlier emit is applied. Folding the RPC's own copy of the list instead would overwrite a newer emit already applied.

- nvim-rs runs those two loops under one `try_join`, so when the io loop fails at a dying Neovim's stdout EOF, the handler loop is dropped with every notification still queued. The last redraw batches and emits before a death may never land, and nothing may rely on them. The restart's reset covers everything they feed but the commands queue, so a `wolf_command` sent in Neovim's last moment can be lost.
- Input is delivered through an ordered FIFO channel to a single consumer task, which fuses a run of consecutive `Key` events into one `nvim_input` call. This keeps keystrokes in order and makes a burst produce a single redraw flush.
- A pump call can wait on the user. Neovim answers a request only when its handler returns, and a prompt raised inside one holds it open: `:write` over a file changed on disk asks y/n, and `nvim_ui_set_focus` runs the `FocusGained` file check, whose W12 asks about a buffer changed on both sides. A request also waits in Neovim's queue behind a half-typed chord such as `<C-w>`. A pump that only awaited the call would hold back the key that answers it, a deadlock.
- So while a call is unanswered the pump keeps receiving, holds what arrives, and probes `nvim_get_mode`. An answer that reads as waiting, by `block_on_rpc`'s rule below, releases the oldest held key, mouse or scroll event through Neovim's fast input calls ([`pump.rs`](../../crates/wolf-core/src/pump.rs)).
- An answer alone does not mean waiting. A call that runs the event loop, such as `:sleep` or `vim.wait`, answers the probe at once with `blocking: false` and mode `n`, and a key released then lands ahead of every state event held behind the call, since Neovim runs typeahead before queued requests. So such an answer releases nothing, and the pump asks again after `PROBE_RETRY_DELAY`, since the call may still raise a prompt, as `:write` does after its `BufWritePre`. Measured on Neovim 0.12.6.
- W12 inside the focus call is intermittent: Neovim throttles its focus check to once per 2 s and defers a throttled one, like `WolfAutoRead`'s autocmd `:checktime`, to its main loop, where keys always flowed.
- `block_on_rpc` asks the same probe before its call and sends nothing while Neovim waits on the user, answering `NvimError::WaitingOnUser`. That is `blocking`, after `<C-w>`, a count or `"`, where a request waits for the next key, or a prompt mode, one beginning with `r`, at `:write`'s overwrite question, W12 or `confirm()`, where Neovim answers a request but runs it inside the prompt. An operator such as `d` is neither: Neovim reports `no` and answers requests. Measured on Neovim 0.12.6 over a channel attached as core attaches.
- The probe and the call share one budget, and a probe answered past it sends no call, so a check that timed out never runs once Neovim is free, where a late `wolf_close_tab` would close the tab. A key that reaches Neovim between the probe and the call still holds the call, which then times out like any stalled call.
- A blocking query takes its turn in the input channel. The pump holds input for `INPUT_COALESCE_DELAY` before it sends it, so a query written at once overtakes it: Copy would yank before the last selection key, Preview act on the window before a queued focus move, and a close check miss the last edit. `block_on_queued` queues a turn and sends the query only once the pump has applied everything ahead of it, within one budget for both. A probe that reads as waiting withdraws every queued turn, and its query returns `WaitingOnUser` unsent, since it would wait behind the call.
- A history move is queued, and the pump moves the history cursor at the move's turn, not before it: input applied ahead of the turn is folded against the pane's history, and an `expected` armed before that input would make its opens push spurious entries. The pump reverts the cursor when the helper answers `0` or an error, and never times the move out, so behind a stalled Neovim it lands once Neovim answers.
- A move that lands is followed by `wolf_sync_windows`, whose `wolf_barrier` returns only once its emit is folded. The history helpers emit through `vim.schedule`, after their answer, so a next move that stepped before that emit was folded would read it as a navigation, push a spurious entry and truncate the entries ahead.
- `rebuild_layout`, `open_terminal` and `bind_terminal` reach Neovim at once instead. `rebuild_layout` realizes a saved layout in the tab's starting window, whose `:edit`s would hide an `Open` applied ahead of it, while one applied behind it lands in the restored layout. `open_terminal` and `bind_terminal` overtake queued input as [When Neovim dies](../../specs/terminal-panes.md#when-neovim-dies) says, and `queue_bind_terminal` is their ordered form.
- Core's preview renderer reads Neovim from core's runtime, outside the pump, so it holds no front-end thread; the input a render missed moves the source's tick, and the source renders again ([The pushed body](preview.md#the-pushed-body)).
- `window_cursor` reads the snapshot's viewport and accepts its lag ([Which calls block](#which-calls-block)). Every other blocking query asks Neovim: notifications feed the snapshot, and nvim-rs applies a notification only after it answers the call the notification preceded, so the snapshot lags input further than a query that takes its turn behind it.
- A snapshot read guard held across a queued query can cost the query its whole budget while a toast shows. The pump then takes the write lock to clear it before it applies a key, mouse or scroll event, so a turn queued behind one waits on the guard.
- Quit asks each tab's Neovim rather than reading a "has a modified buffer" mirror fed by an autocmd. The mirror lags Neovim by a notification, so a Quit right after a keystroke could read the tab as clean and `qa!` the edit away. The ask cannot miss it: it takes its turn behind input still in the pump, and Neovim runs typeahead before a queued request. With the probe a waiting Neovim costs no round trip, and a busy one's mirror could not be trusted anyway.
- Each terminal session owns two threads, a reader `wolf-term-<id>` and a writer `wolf-term-<id>-w`. Everything a session waits on happens on its reader: the pty, the publish deadlines, the exit, and the hang-up's grace and reap. Every pty write happens on its writer, so no front-end or tokio thread waits on a shell, but for `shutdown`, which joins the readers.
- A session's terminal lock is never held across a pty write, an RPC, a wake or the frame lock. Neither the registry's map lock nor the snapshot lock is held while a session lock is taken: the registry clones a session's `Arc` out of its map first, and the redraw handler pushes the editor's colours to the sessions only after its write lock drops.
- A session's threads hold the session's `Arc` and only a `Weak` to the registry, so dropping a `WolfCore` without `shutdown` still drops the registry, whose `Drop` hangs every session up without waiting.
- Each `SearchRegistry` owns a `wolf-fs-watch` thread, which makes every `notify` watch and unwatch call, and a `wolf-repo-poll` thread, which polls the repository-state files and makes no `notify` call, so a watch call that waits on FSEvents never holds the poll. A recursive inotify watch walks the whole tree, so it never runs on a front-end's thread or under the registry's locks. notify's `watch` waits on the backend thread that runs the event callback, so the callback only forwards into the thread's channel and never blocks or locks.

## Which calls block

Each `WolfCore` method that would wait on Neovim through `block_on_queued` or `block_on_rpc` takes one of these forms. A method whose answer the snapshot carries reads it, as `full_width_for_win` does. One on a hot path rides the ordered input channel and answers nothing, as `resize_grid` and `set_background` do. Every other one stays a request, made once per user action.

The first class reads the snapshot, which a session client reads from its replica ([Sessions](../../specs/sessions.md#the-client)).

**Reads the snapshot: `window_cursor`.** It is the read a saved tab's capture makes at every pane focus change, through `sync_panes`, `pane_op` and `place_file`, so a focus change waits on nothing. The snapshot's viewport keeps each window's `win_viewport` cursor line, byte column and top line.

On Neovim 0.12.6, a UI client attached with `ext_linegrid` and `ext_multigrid` found each window's last `win_viewport` equal to `nvim_win_get_cursor` and `line('w0', win)` in every case tried: horizontal-only moves, each of which sent a `win_viewport`; a multibyte line; insert mode; `zt`, `zb` and `<C-e>`; a wrapped line, before and after `gj`; a cursor set, or scrolled by `nvim_win_call`, in a window that is not current; and a split's other window after the current one moved.

The cost is the snapshot's lag of a flush: a capture misses movement Neovim has not yet flushed. nvim-rs applies a notification only after it answers the call that preceded it, so even a quit's capture, after its unsaved check, can miss the last flush.

**Rides the input channel: `history_back`, `history_forward` and `history_jump`.** A user holds or repeats their key bindings, and no front-end needs their answer. The pump makes the move at its turn, by the history bullets under [Threading and locking](#threading-and-locking).

**Stays a request**, each once per user action:

- `copy_visual_selection`: Copy writes the yanked text to the clipboard.
- `ignorecase`: the search panel's case-toggle seed, which only macOS reads.
- `list_buffers`: the buffer picker's candidates. The snapshot holds no listed buffers, `lastused` or modified flags.
- `open_preview`, `edit_source`, `preview_in_other`, `edit_in_other`, `preview_file` and `preview_buffer`: a front-end turns a `0` into a refusal or a fallback.
- `request_close_tab`, `request_unsaved` and `show_unsaved`: the close and quit checks must see the last edit, so they take their turn behind queued input. `show_unsaved`'s answer is unused, but it runs only on a refused close.
- `open_split_left` and `rebuild_layout`: their window handles go into the pane model.
- `open_terminal` and `bind_terminal`: the session id and whether the bind took. `queue_bind_terminal`, `show_terminal` and `new_terminal` are the queued forms.

`capture_views` and `pane_op` wait on Neovim through none of these, and `sync_panes` and `place_file` only through the pane model's rebuild and whole-tab split. `start`, `restart_nvim`, `shutdown` and `kill` bound their own waits outside both, and the preview renderer reads Neovim on core's runtime.
