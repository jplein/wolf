# wolf-core decisions

Last verified at commit `1abfb83b013b22dd42b5e13ae533b4f0346c99cd`.

The durable constraints behind this crate. Read this before changing anything here. Per-file detail lives in [`src/README.md`](../crates/wolf-core/src/README.md).

## The one hard rule

> `wolf-core` must compile with no GUI toolkit in its dependency tree.

This is what lets one core serve both front-ends, and it is checked, not assumed. The `wolf-core-deps` gate of [`gates.sh`](../gates.sh) lists core's dependency graph on each platform, and fails on any entry that matches a pattern in [`tools/lint/wolf_core_forbidden_deps.txt`](../tools/lint/wolf_core_forbidden_deps.txt). How and why each platform lists the graph is in the gates notes, for [Linux](gates.sh.md#linux-gates) and [macOS](gates.sh.md#macos-gates).

The gate lists the graph of [`wolf-test-support`](../crates/wolf-test-support/README.md) too, though core does not depend on it. Every wolf-core and wolf-ffi Bazel test links it, so a GUI crate in its graph would enter the Bazel graph, which the GTK stack is kept out of.

The gate does not repin. After any dependency or feature change, repin `crate_universe`, because a feature change moves the Bazel lockfile even when no crate node is added.

`wolf-gnome` is given no Bazel target at all, which is how the GTK stack stays out of the Bazel graph.

Every dependency here was chosen partly because it is GUI-free:

| Need | Dependency | Note |
| --- | --- | --- |
| State database | `rusqlite` (`bundled`) | Vendors SQLite via `cc`, so no system SQLite to provision. Probe SQLite's behaviour through this vendored build, never the host's `sqlite3` or Python's: those are other builds, and macOS's own keeps a failed connection's `-wal` and `-shm` where the vendored one deletes them ([`tests/db.rs`](../crates/wolf-core/tests/README.md#dbrs)) |
| File traversal | `ignore` | ripgrep's pure-Rust walker |
| File watching | `notify` (`=8.2.0`) | FSEvents through `fsevent-sys` on macOS, inotify on Linux. Pinned exactly because 8.2.1 swaps in `objc2-core-*` bindings, which the `wolf-core-deps` gate rejects. |
| Config | `serde` (`derive`), `serde_yaml`, `dirs` |  |
| State | `serde_json` |  |
| Markdown preview | `pulldown-cmark`, `pulldown-cmark-escape` |  |
| Math preview | `pulldown-latex` | Adds only `bumpalo` |
| Terminal emulation | `wolf-vt` | The workspace binding over libghostty-vt, linked statically; [Building libghostty-vt](../specs/terminal-panes.md#building-libghostty-vt) owns the pin |
| Ptys and processes | `libc` | `openpty`, `setsid`, `TIOCSCTTY`, `TIOCSWINSZ`, `TIOCGWINSZ`, signals, `getpwuid_r` and `proc_pidinfo`, hand-rolled in place of a pty crate |
| Random tab IDs | `libc` | `getentropy`, in place of the `uuid` crate |
| The `wolf` command's channel | none | std Unix-domain sockets and `serde_json` |
| Content search | none | Shells out to a pinned `rg` subprocess located via `WOLF_RG_BIN` |
| Browser preview | none | Hand-rolled HTTP/1.1 on the existing tokio runtime, `net` and `time` features |

The last two are the pattern to follow when adding a capability: prefer a subprocess or a hand-rolled implementation over a crate that might drag a toolkit in.

## How core embeds Neovim

- **Generic untyped RPC.** All calls go through `Neovim::call` with `rmpv::Value` arguments, and the `redraw` stream is consumed as raw `Vec<rmpv::Value>`. This insulates core from the mismatch between `nvim-rs` 0.9.2's older typed API and Neovim 0.12. Do not reach for the typed API.
- **UI attach options.** `nvim_ui_attach` sets `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages`, and `rgb`. `ext_multigrid` is what gives each Neovim window its own grid, so a shell can own a native split-pane layout. `ext_messages` implicitly enables `ext_cmdline`.
- **Binary discovery.** The nvim binary is located only via `WOLF_NVIM_BIN`, never `PATH` and never by scanning the Nix store.
- **Hermetic launch.** `nvim --embed --clean -u runtime/nvim/init.lua -i NONE`, with `NVIM_APPNAME=wolf` and isolated `XDG_{CONFIG,DATA,STATE,CACHE}_HOME` under a private temp directory, so the captive editor cannot read the user's config or state.
- **stderr is captured, not discarded.** It is piped and drained to the log by a background `BufReader::lines()` task. Redirecting it to `/dev/null` would hide a crashing nvim's diagnostics, and not draining it would deadlock on a full pipe buffer.
- **Swap files stay enabled.** The launch deliberately does not pass `-n`, which would zero `updatecount` and disable swap. Swap files are what recover unsaved edits after a crash restart. The one exception, a path too long for Neovim's swap name, is in [the runtime README](../runtime/nvim/README.md#decisions).
- **An unchecked close kills Neovim.** `WolfCore::shutdown` quits Neovim with `qa!`, which discards every buffer and deletes its swap file, and a Neovim that was only busy obeys it once free. So a close Neovim did not check takes `WolfCore::kill`, which force-kills it and leaves the swap files that recover its edits ([§9](../specs/application-state.md#9-closing-a-window-and-quitting)).

## The bundle is Wolf's; `state_dir()` is the user's

The embedded runtime — nvim, `init.lua`, the vendored plugins and parsers — is Wolf's and is replaced wholesale on upgrade; nothing under it is user-writeable. Everything under `state_dir()` is the user's. Wolf keeps its own state there, `wolf.sqlite`, and deletes the files it replaces ([§1](../specs/application-state.md#files-wolf-removes)), but never modifies the user's `runtime_user/` and `parsers_user/`, with one exception: `seed_runtime_user_dir` writes the `init_user.lua` template into a missing or empty `runtime_user/`, and never again once the directory has anything in it — even when the template file itself is absent, because a non-empty directory is the user's and a deleted template may be a decision.

Core resolves the durable directories (`swap`, `spell`, `backup`, `runtime_user`, `parsers_user`) and hands them to `init.lua` as `WOLF_*` environment variables, so `init.lua` needs no platform knowledge. Seeding happens in `WolfCore::start`, not in `spawn`, so the crash-respawn path carries no new failure surface; a seed failure warns and startup continues.

## Private state

The directories Wolf creates under `state_dir()` are mode `0700`, and `wolf.sqlite` and its `-wal` and `-shm` sidecars `0600`, so on Linux no one who can traverse the home directory reads them. A directory or database file that grants its group or others anything is narrowed where Wolf would create it:

- `state_dir()` and its swap root at every core start (`keep_state_private`), and `state_dir()` again at `OpenListener::bind`.
- The project's swap directory and the spell and backup directories at every spawn.
- The database files at every connection, right after SQLite's open and before the pragmas: SQLite creates the database with the umask's mode, and its first write in `WAL` mode creates the sidecars with the database's.

`runtime_user/` and `parsers_user/` are created `0700` and never narrowed. They are the user's, and may be links into the user's own files; the private `state_dir()` already closes them to other users.

A failed narrowing is logged and never fatal, except at `bind`, because a directory Wolf cannot chmod must not stop Neovim from starting.

## Naming the swap directories

A project's swap directory is `state_dir()/swap/<swap_dir_name(cwd)>`: `FNV-1a` 64 over the canonical cwd's bytes, as 16 hex digits. `DefaultHasher`'s algorithm is unspecified, so a toolchain change could rename every directory and orphan the swap files that recover a crash. `FNV-1a` is fixed by its published definition, needs no dependency, and its published vectors check the code independently of it. A collision is harmless: `'directory'` ends in `//`, so Neovim names each swap file by its file's full path, and two projects sharing a directory never share a swap name.

Existing installs carry the legacy name, what `DefaultHasher::new()` fed by `Path::hash` gives on rustc 1.85.0 and 1.99.1. `WolfCore::start` calls `migrate_legacy_swap_dir`, which renames the `legacy_swap_dir_name` directory to the new name, before spawn creates the new one. `legacy_swap_dir_name` reimplements SipHash-1-3 with zero keys rather than calling `DefaultHasher`, so it outlives the toolchain, and [`tests/state_unit.rs`](../crates/wolf-core/tests/README.md#state_unitrs) pins vectors measured on both rustcs: never regenerate them from a later one.

The stream `Path::hash` feeds the hasher is not the path's bytes and their count. It is each component's bytes, `RootDir` skipped, then the 8 little-endian bytes of a `chunk_bits` word that mixes the component lengths.

The migration deletes nothing. A target that exists, or a rename that fails, leaves both directories and logs a warning at each start until one is removed by hand. The existence check comes first because `rename(2)` replaces an empty directory, which is what spawn's creation leaves; since `rename(2)` refuses a non-empty one, a concurrent start loses no swap file.

## Liveness and restart

Core keeps a lock-free `Arc<AtomicU8>` liveness cell (`Alive` / `NotResponding` / `Dead`) alongside a clone of the redraw wake, mutated only through [`liveness`](../crates/wolf-core/src/README.md)'s transition helpers so each real change fires the wake exactly once.

A supervisor task owns the io-loop join handle and marks the process `Dead` on stdout EOF, whether clean or a crash — unless the per-process `shutting_down` flag is set, so an intentional shutdown does not report a spurious crash.

`WolfCore::start` ignores `SIGPIPE` for the whole process. nvim-rs writes each call straight to Neovim's stdin, so the first write after Neovim dies meets a closed pipe: a pump batch, a blocking query, or a resize still queued at shutdown. Rust's runtime ignores `SIGPIPE` before `main`, so a Rust host gets `EPIPE` and the supervisor's `Dead`, but a Swift host keeps the default action, under which the same write kills Wolf.app or the XCTest runner.

Core sets the disposition rather than each host, because core is what writes the pipe, and the app and the test host would each need the call. `std::process::Command` restores the default in every child it spawns, so Neovim, `rg` and the terminal sessions' shells keep the usual `SIGPIPE`.

Stall detection has two sites, the blocking queries and the input pump, and both judge one call at a time. A call, or a query's wait for its turn, that outlasts the RPC budget escalates `Alive → NotResponding`, and an answer clears it, as does a query's probe or turn reporting a wait, both by `compare_exchange`, so neither can downgrade `Dead`. The pump keeps awaiting a stalled call rather than dropping it ([why](../crates/wolf-core/src/README.md#pumprs)). It marks and clears only while its batch's handle is still current, so a call sent to a replaced Neovim cannot report on the fresh one.

The pump's budget re-arms each time it elapses, and when a Neovim prompt is showing then, the pump clears rather than marks, because the user is late, not Neovim, and the overlay would cover the prompt. A probe answer that reads as waiting on the user clears it too. Any other answer clears nothing: a call that runs Neovim's event loop past the budget is a stall, and clearing it on each retry would flap the overlay.

A crashed core stays `Dead` until `restart_nvim`, which force-kills and reaps the dead child, respawns in the same working directory and config, and re-runs the full setup chain.

`start` and `restart_nvim` both run the attach and the setup chain through `nvim::launch`, within `NvimConfig::start_timeout`: `START_TIMEOUT_DEFAULT`, or `WOLF_START_TIMEOUT_MS`. `init.lua` sources the user's `init_user.lua` last, and a hang there is no error, so without the limit a looping user file would block the UI thread for good, and with session restore the app would never launch. The default is a judgment, not a measurement: it only has to tell a hang from a slow start, so it sits far above any start the gates run, and a hang costs the UI thread that long per tab.

A failed step or the end of the limit kills the process with `kill_in_place` before the error returns, so it is reaped and its supervisor, which shares the tab's liveness cell, cannot mark a later replacement `Dead`. The spawn sits outside the limit: nvim-rs 0.9.2's `new_child_cmd` only spawns the child and starts its io loop, never waiting on Neovim, so the timeout path always holds a process to kill.

`spawn` also sets `kill_on_drop`, for a drop that never reaches that kill, such as a `WolfCore` dropped without `shutdown`. Without it the dropped Neovim lives on, because nvim-rs's io loop holds a clone of the RPC writer, which keeps the child's stdin open.

Core decides whether a dead Neovim restarts automatically, and a front-end asks `may_auto_restart` and keeps no count, so both platforms obey one [limit](../crates/wolf-core/src/README.md#restart_budgetrs). It stops a Neovim that dies on what it reopens from restarting forever. The user's `restart_nvim` never asks, so it stops a loop and never a user.

Every `restart_nvim` past its `Ok(false)` no-ops counts, the user's and a failed respawn included, and counts before the respawn. A failed respawn re-marks `Dead` and wakes, so counting only successes would retry a respawn that keeps failing forever.

The answer is decided once per death and kept until the next restart, because a stopped tab keeps waking, from its terminal sessions and, on GNOME, each tab switch: an answer that changed as the window lapsed would restart the loop with nobody asking. Only a `Dead` reading is decided on, since GNOME asks on every wake, and a refusal pinned while alive would refuse an unrelated crash later.

A restart starts the render state over. A fresh Neovim numbers its windows from 1000 and its tabpages from 1 again, so anything keyed by the dead process's handles would be read as the fresh one's: the snapshot is reset, the layout intents and the navigation history are emptied, and every `wolf --wait` ends with `1`, its buffer gone. The commands queue is kept, because front-ends drain it in every liveness state. `kill_in_place` first waits for the killed process's supervisor, which resolves only once its io loop and handler loop are gone, so no notification from it lands after the reset.

The snapshot reset carries four fields. `seq` never goes back, because flush waiters key on it advancing. `open_files`, `tab_cwds` and `current_tabpage` are what a front-end captures before restarting, and a failed respawn must leave them for the next attempt; the fresh Neovim replaces each one wholesale during setup.

Terminal sessions live beside the Neovim process rather than in the snapshot, so neither a crash nor a restart touches them. A front-end puts them back after a respawn through `queue_bind_terminal`, which goes through the input queue ([When Neovim dies](../specs/terminal-panes.md#when-neovim-dies) says why).

The front-end reads liveness on each wake to drive its crash and stall overlay.

## Threading and locking

- Core owns a multi-thread tokio runtime of `RUNTIME_WORKER_THREADS` workers, every thread of it named `RUNTIME_THREAD_NAME`; the `nvim-rs` handler receives `redraw` notifications there. Each tab owns a core, so tokio's default of a worker per CPU core would multiply by the tabs.
- Few workers suffice because nothing holds one for long. Walks, rescans and `rg` run on the blocking pool; terminal sessions, the watcher, the open listener and the application-state writer on threads of their own; and a wake only hops to the UI thread. What a worker runs synchronously is short: the pump's and the redraw handler's recency records, and the preview server's file reads and renders.
- A single `parking_lot::RwLock` guards the snapshot. The redraw handler takes the write lock once per whole batch, never holds it across an `.await`, and fires the wake only after the lock is dropped, on `flush`.
- A flush can arrive with no input: Neovim's markdown ftplugin starts treesitter on every markdown buffer, and a parse that outlasts its budget finishes through `vim.schedule` and redraws later, so a test polls rather than reading once after a flush ([the shared harness](../crates/wolf-core/tests/README.md#the-shared-harness--commonmodrs)).
- That write lock is acquired cooperatively (a `try_write` retry loop that yields to the scheduler), so a front-end holding a read guard cannot pin a worker thread.
- `rebuild_layout` returns only once its windows are in the snapshot, and the barrier that guarantees it is an nvim→core request, `wolf_barrier`. nvim-rs answers an RPC response straight from its io loop but applies notifications in its handler loop, so a `wolf_buffers` emit sent before the response can still land after the caller wakes. The handler loop awaits each notification inline and spawns a request only after it, so the request's answer proves every earlier emit is applied. Folding the RPC's own copy of the list instead would overwrite a newer emit already applied.
- nvim-rs runs those two loops under one `try_join`, so when the io loop fails at a dying Neovim's stdout EOF, the handler loop is dropped with every notification still queued. The last redraw batches and emits before a death may never land, and nothing may rely on them. The restart's reset covers everything they feed but the commands queue, so a `wolf_command` sent in Neovim's last moment can be lost.
- Input is delivered through an ordered FIFO channel to a single consumer task, which fuses a run of consecutive `Key` events into one `nvim_input` call. This keeps keystrokes in order and makes a burst produce a single redraw flush.
- A pump call can wait on the user. Neovim answers a request only when its handler returns, and a prompt raised inside one holds it open: `:write` over a file changed on disk asks y/n, and `nvim_ui_set_focus` runs the `FocusGained` file check, whose W12 asks about a buffer changed on both sides. A request also waits in Neovim's queue behind a half-typed chord such as `<C-w>`. A pump that only awaited the call would hold back the key that answers it, a deadlock.
- So while a call is unanswered the pump keeps receiving, holds what arrives, and probes `nvim_get_mode`. An answer that reads as waiting, by `block_on_rpc`'s rule below, releases the oldest held key, mouse or scroll event through Neovim's fast input calls ([`pump.rs`](../crates/wolf-core/src/README.md#pumprs)).
- An answer alone does not mean waiting. A call that runs the event loop, such as `:sleep` or `vim.wait`, answers the probe at once with `blocking: false` and mode `n`, and a key released then lands ahead of every state event held behind the call, since Neovim runs typeahead before queued requests. So such an answer releases nothing, and the pump asks again after `PROBE_RETRY_DELAY`, since the call may still raise a prompt, as `:write` does after its `BufWritePre`. Measured on Neovim 0.12.6.
- W12 inside the focus call is intermittent: Neovim throttles its focus check to once per 2 s and defers a throttled one, like `WolfAutoRead`'s autocmd `:checktime`, to its main loop, where keys always flowed.
- `block_on_rpc` asks the same probe before its call and sends nothing while Neovim waits on the user, answering `NvimError::WaitingOnUser`. That is `blocking`, after `<C-w>`, a count or `"`, where a request waits for the next key, or a prompt mode, one beginning with `r`, at `:write`'s overwrite question, W12 or `confirm()`, where Neovim answers a request but runs it inside the prompt. An operator such as `d` is neither: Neovim reports `no` and answers requests. Measured on Neovim 0.12.6 over a channel attached as core attaches.
- The probe and the call share one budget, and a probe answered past it sends no call, so a check that timed out never runs once Neovim is free, where a late `wolf_close_tab` would close the tab. A key that reaches Neovim between the probe and the call still holds the call, which then times out like any stalled call.
- A blocking query takes its turn in the input channel. The pump holds input for `INPUT_COALESCE_DELAY` before it sends it, so a query written at once overtakes it: Copy would yank before the last selection key, Preview act on the window before a queued focus move, and a close check miss the last edit. `block_on_queued` queues a turn and sends the query only once the pump has applied everything ahead of it, within one budget for both. A probe that reads as waiting withdraws every queued turn, and its query returns `WaitingOnUser` unsent, since it would wait behind the call.
- History moves its cursor at the turn, not before it: input applied ahead of the turn is folded against the pane's history, and an `expected` armed before that input would make its opens push spurious entries.
- Four calls reach Neovim at once instead. `render_preview` runs on the per-wake render path, where a turn would hold the UI thread behind typing, and the next wake's render replaces one that missed pending input. `rebuild_layout` realizes a saved layout in the tab's starting window, whose `:edit`s would hide an `Open` applied ahead of it, while one applied behind it lands in the restored layout. `open_terminal` and `bind_terminal` overtake queued input as [When Neovim dies](../specs/terminal-panes.md#when-neovim-dies) says, and `queue_bind_terminal` is their ordered form.
- No query reads the snapshot instead, though `current_tabpage`, the cwd and `window_cursor` have snapshot counterparts. Notifications feed them, and nvim-rs applies a notification only after it answers the call the notification preceded, so the snapshot lags input further than an overtaking query.
- A snapshot read guard held across a queued query can cost the query its whole budget. The pump takes the write lock to clear a toast before it applies a key, mouse or scroll event, so a turn queued behind one waits on the guard.
- Quit asks each tab's Neovim rather than reading a "has a modified buffer" mirror fed by an autocmd. The mirror lags Neovim by a notification, so a Quit right after a keystroke could read the tab as clean and `qa!` the edit away. The ask cannot miss it: it takes its turn behind input still in the pump, and Neovim runs typeahead before a queued request. With the probe a waiting Neovim costs no round trip, and a busy one's mirror could not be trusted anyway.
- Each terminal session owns two threads, a reader `wolf-term-<id>` and a writer `wolf-term-<id>-w`. Everything a session waits on happens on its reader: the pty, the publish deadlines, the exit, and the hang-up's grace and reap. Every pty write happens on its writer, so no front-end or tokio thread waits on a shell, but for `shutdown`, which joins the readers.
- A session's terminal lock is never held across a pty write, an RPC, a wake or the frame lock. Neither the registry's map lock nor the snapshot lock is held while a session lock is taken: the registry clones a session's `Arc` out of its map first, and the redraw handler pushes the editor's colours to the sessions only after its write lock drops.
- A session's threads hold the session's `Arc` and only a `Weak` to the registry, so dropping a `WolfCore` without `shutdown` still drops the registry, whose `Drop` hangs every session up without waiting.
- Each `SearchRegistry` owns a `wolf-fs-watch` thread, which makes every `notify` watch and unwatch call. A recursive inotify watch walks the whole tree, so it never runs on a front-end's thread or under the registry's locks. notify's `watch` waits on the backend thread that runs the event callback, so the callback only forwards into the thread's channel and never blocks or locks.

## The descriptor limit

`WolfCore::start` raises the soft `RLIMIT_NOFILE` once per process, to `DESCRIPTOR_SOFT_LIMIT` or the hard limit when that is lower, and never lowers it. Core raises it rather than each front-end for the reason it ignores `SIGPIPE` ([Liveness and restart](#liveness-and-restart)), so the apps and the test hosts all get it.

An app launchd starts on macOS gets a soft limit of 256, and each tab holds descriptors of its own: a core with one terminal session and a live file search holds 14, as [`many_cores.rs`](../crates/wolf-core/tests/README.md#many_coresrs) measures, so a process holding 5 of its own, as that test's does, passes 256 at the 18th such tab. Past the limit, store opens fail silently and terminals fail to open.

`DESCRIPTOR_SOFT_LIMIT` is macOS's `OPEN_MAX`, the value setrlimit(2) tells a caller to use there. Linux takes the same cap rather than its hard limit, which can be hundreds of thousands, because Neovim, `rg` and the terminals' shells inherit the raised limit, and a program that loops over every descriptor number up to its limit, as some do to close them before an `exec`, slows in proportion. The cap is what many tabs need, and no more.

Both accept loops, the open listener's and the browser preview's, wait `ACCEPT_BACKOFF` after a failed accept before they accept again. On Linux an accept that finds the descriptor table full leaves the connection queued, so the listener stays readable and an immediate retry spins; macOS drops the connection instead. The open listener waits by polling its stop end alone, so a drop still stops it at once.

## Terminal sessions

[Terminal panes](../specs/terminal-panes.md) owns the contract. These are the decisions behind core's half of it.

- `KeyEvent` carries no physical key. libghostty-vt's key encoder derives control and modifier sequences from the key code, the modifiers and the unshifted text, and core maps a character to the US-layout key that types it. A new field would change every `KeyEvent` literal in both front-ends for nothing the encoder reads.
- A router split or close runs as a task on core's runtime, so `terminal_key`, called on a front-end thread, never waits on a wedged Neovim. A focus chord pushes its `FocusDir` intent directly. A split runs the origin session's program and arguments again rather than the default shell.
- The split commands decide the new pane's kind in Neovim, in `wolf_split_pane`, not from core's `active_win`, which trails a focus move: their `SplitPane` event applies after any `FocusWin` queued ahead of it. A terminal pane's split still needs core to start the session, so Neovim hands it back to the terminal router.
- A typed `:terminal` reaches core as the `wolf_terminal_open` notification, and a split command in a terminal pane as `wolf_terminal_split`. Each handler only hands the work to a runtime task, as a router split does. The bind ends with `wolf_sync_buffers`, whose `wolf_barrier` request nvim-rs answers only after the running notification handler returns, so awaiting the bind inline would deadlock.
- A shell's exit is published at once, and the reader then asks Neovim, through `wolf_terminal_exited`, to close every window showing the session. The resulting wipe removes it, so the exited frame stays readable while a pane still shows it. Core removes the session itself only when no window showed it or the call failed. A hidden drawer's placeholder has no window, so `wolf_terminal_exited` also deletes every buffer still tagged with the session, and that wipe removes it; the next toggle then starts a new shell.
- A message toast is dismissed by a `ToggleTerminal` whether it opens, focuses or hides the drawer: `wolf_toggle_terminal` decides which inside Neovim, and core's snapshot of the drawer may lag it. `terminal_focus` dismisses nothing: it also reports the window's activation, whose `FocusGained` runs `:checktime`, and a dismissal there could clear the reload message as it arrives.
- `close_terminal` hangs a running session up rather than removing it, so its panes close by that same exit path.
- A hang-up sends `SIGHUP` to the shell's group, closes the master, polls up to `TERMINAL_HANGUP_GRACE`, then sends `SIGKILL` and reaps. `shutdown` and `kill` hang every session up before joining any reader, so it takes one grace for all of them rather than one each.
- libghostty-vt's callbacks only push onto an effect queue the `wolf_vt::Terminal` owns. They run inside a library call under the session lock, where a pty write or a lock would stall or deadlock, so whoever holds the lock drains the queue after the call and hands any reply to the writer.
- A session queues replies only while their unwritten bytes fit under `TERMINAL_REPLY_QUEUE_MAX`, and drops whole replies past it, so a program that floods queries and never reads cannot grow the queue without bound. A reply's bytes count until the writer has written them, so the cap holds while a full pty blocks the writer. Typed input and pastes are never counted or dropped.
- Each spawn undoes the launcher's record, `WOLF_LAUNCH_ENV` ([Terminal sessions](../specs/terminal-panes.md#terminal-sessions)), from core's own environment, and sets core's variables after it, so they win. A binary wrapper's additions cannot be subtracted ([why](flake.nix.md#wrapper-environment)), so the launcher records names and prior values instead.
- An `OSC 7` host is compared with `gethostname` at each report, so a renamed host is seen. A rejected report changes nothing, and the last accepted directory stands. The reader checks that a newly reported directory exists before it builds the next frame, so `terminal_cwd`, which a front-end calls on its UI thread, touches no path; `router_split` checks the directory it starts the split in on the runtime.
- A publish is coalesced to one per `TERMINAL_PUBLISH_INTERVAL`, the exit's excepted. A synchronized update defers it for at most `TERMINAL_RENDER_HOLD_MAX`, after which the hold counts as released until the program sets mode 2026 again, so a program that never ends its update cannot freeze its pane.
- The `BufWipeout` notifier is silent while Neovim quits (`v:dying`, `v:exiting`), so quitting Neovim hangs up no session; core's own shutdown does.
- Core learns Wolf's terminfo directory from `CoreConfig.terminfo_dir`, never from its own environment or a path relative to the executable. A per-core field lets one test process run a core with the directory and another without it, where changing the environment per test would race `getenv` on libtest's other threads. Core assumes no install layout, which differs per platform and is a test binary's under `cargo test` and `bazel test`. The front-ends fill the field from `WOLF_TERMINFO_DIR`, which packaging sets only as a default, following the `WOLF_NVIM_BIN` rule, so a developer's export wins.

## The snapshot-and-wake session pattern

The file picker, the content search, the redraw stream and the terminal frames all share one shape, and a new streaming capability should adopt it rather than inventing another: a worker streams results into shared state in batches, bumps a version, and fires the same wake callback the front-end already marshals onto its UI thread. The front-end then reads through an owned guard. No callback ever crosses the FFI boundary mid-stream.

Both search sessions resolve their root from the tracked live working directory cell rather than an RPC, so opening a picker never blocks on a wedged nvim. Dropping or cancelling a session stops its traversal. For content search it also kills the `rg` subprocess once the worker has published it; a cancel before the publish is seen at `rg`'s next output line, so a search that finds nothing runs `rg` to its end. The worker reaps `rg` either way, so no zombie lingers.

## The content-search ceiling

Core holds every content-search match and projects them into the rows both front-ends draw, so core bounds the work:

- **The match cap.** Core kills `rg` at the first matching line past `SEARCH_MAX_MATCHES` and sets `SearchState::truncated`. That stop records no error, and a search of exactly the cap is not truncated. Core counts, rather than passing rg `--max-count`, because that flag caps each file and not the search. Which matches survive follows rg's emission order, which is not sorted across files.
- **The file-size limit.** rg gets `--max-filesize SEARCH_MAX_FILESIZE`, since the picker's walk has none to share. An `rg --json` event carries the whole matched line, so the limit bounds the longest line core reads, and it keeps a large generated file from filling the cap ahead of the files a person wrote. A skipped file does not set `truncated`, as depth pruning does not set `FileSearchState::truncated`.
- **The line window.** Each `SearchMatch` stores at most `SEARCH_LINE_CONTEXT` characters each side of its first match, which is itself cut to that many. The size comes from the sidebar: the widest macOS budget, at `EditorSplitViewController.maxThickness`, measured 102 characters, and GNOME's paned sets no maximum. For any budget below `SEARCH_LINE_CONTEXT`, `context_window` gives the same over the stored window as over the whole line, unless the first match is longer than that.
- **The range clamp.** `match_from_event` clamps every rg range to the stripped line and drops the empty ones: rg's range on a CRLF line can end past the stripped text, as `world.*` takes the `\r`, and a pattern like `^` reports an empty range. This runs before `line_window`, whose own clamp to its window does not replace it: a range with no text in the line, as a leading `^` or a CRLF line's `\r` gives, would otherwise place the window. A match left with no range is stored as the line's head.
- **The budget clamp.** `SearchProjectionCache::projection_for`, behind `SearchSession::projection`, clamps the budget to `SEARCH_MAX_BUDGET`, one below `SEARCH_LINE_CONTEXT`, since GNOME's budget has no maximum. A budget as wide as a stored line returns it whole with no ellipsis, though core cut it. The shortest window core stores for a line it cut is the head of a match with no range, exactly `SEARCH_LINE_CONTEXT` characters, so a budget of that many drops its ellipsis. Clamping in core rather than in GNOME's `char_budget` covers both front-ends.
- **The projection clamp.** `context_window` clamps ranges to its line too: its panic, inside a bridged call, aborts the macOS app.
- **The projection.** `SearchSession::projection` carries at most `SEARCH_MAX_ROWS` line rows, so what a version costs a front-end does not grow with the matches. The session, not the bridge, memoizes it on version and budget: macOS reads once per version, so a bridge memo never hits, while GNOME reads it for its rows, its status line and each collapse toggle.

## The file-search rescan: a watcher and nvim events, walk-then-swap

A live `FileSearch` session rescans on three sources: a `notify` filesystem watcher, which is the immediate path for any change on disk, the `wolf_fs_changed` notification from nvim, and a core terminal pane losing focus. All three feed `SearchRegistry::notify_fs_changed`, and the registry is the seam the watcher plugs into without touching the sessions. Its targeted invalidation spares the rescan both a refocus-edge dependency and a walk per refocus.

The watcher watches a root recursively while a live registry entry has it. The watched set is re-derived from the live entries on every register and every prune rather than counted separately, for the same reason the registry has no unregister handshake (below). When a root's watch goes live it forwards that root once, because the session's walk may have started before the watch existed and a change in that gap would be lost.

A watcher remove or rename forces a rescan, since it may take a listed file away. A create or modify relies on `needs_rescan`'s `seen` check, and a `.gitignore` edit forces, since it changes what the walk lists. Every event is first judged by the walk's own rules — the excluded names, the depth cap, `skip_dirs` and the gitignore chain ([how the filter replays it](crates/wolf-core/src/files.rs.md#the-gitignore-chain)). A `cargo build` under an ignored `target/` would otherwise cause a stream of re-walks, and judging by the walk's rules means a dropped event is never one the walk would list.

The nvim triggers are two classes. Path-carrying buffer events (`BufWritePost` conditional, `BufFilePost`/`BufDelete` force) cover changes nvim makes itself; path-less refocus-edge force events (`ShellCmdPost`/`FocusGained`) catch mutations that fire no buffer event — a `:!git mv`, an external terminal or Finder while the app is unfocused. Core adds a path-less force of its own, a terminal pane losing focus (`terminal_focus(id, false)`), which covers a command run in a terminal pane, the drawer's included: every exit from one passes a focus loss.

The refocus-edge triggers stay beside the watcher because the edges are human-paced and the debounce plus the equality skip bound each to at most one no-op walk, and because they are the only path when the watcher cannot run (see the limitations below).

A rescan is walk-then-swap, never streaming: a delete can only be expressed by wholesale replacement, so the re-walk collects into a local vec and replaces the session's list under one short write lock, bumping `version`. A result equal to the current listing skips both the swap and the version bump, so a no-op event — a `:bdelete` of a still-existing file — causes no UI churn.

The registry holds strong handles to each session's state; its liveness signal is the session's existing `cancel` flag, which `Drop` sets. Dead entries are pruned on every register and every notify, so a closed picker or sidebar stops costing walks after at most one more event. Do not add a separate unregister handshake — the flag is already the single cancellation truth, and a second signal could disagree with it.

## Browser preview security

The `browser_preview` server's guards each look removable and are not. [Preview trust](../specs/preview-trust.md#6-the-browser-preview-server) states its rules; these are the reasons.

- The listener binds `127.0.0.1:0`, loopback only. Never `0.0.0.0`.
- The `Host` check is what stops a rebound name. A page whose owner points its name at `127.0.0.1` reaches the loopback port through the user's own browser, so the bind alone does not stop it.
- The random first path segment is what stops another local process, which can find the port by scanning. It comes from `/dev/urandom`, so it cannot be worked out from the time the server started.
- Every request path is checked against the canonical root, and anything escaping it is refused. The bind being loopback-only is not a reason to drop the traversal guard.
- No root is `None`, never an empty path. `Path::starts_with` is true for an empty root, so an empty root would turn the traversal guard off, and `resolve_path` refuses any root that is not absolute for the same reason.
- Only Markdown and the image and font types are served, and no path with a dot segment, in the request or once canonical. Every file under the root shares the origin of a page that renders untrusted Markdown, so serving them all would put `.git/config` and `.env` one fetch away from any script that runs there.

The reload script reads the path segment from its page's location rather than from its text, so the text, and the hash `PREVIEW_CSP` admits it by, stays constant.

Each connection clones the current target under a short lock dropped before any `.await`, so no lock is held across an await. The `browser_preview` lock is never held across an nvim RPC.

## The preview position-marker contract

`render_html` seeds every rendered document with position markers — `<span class="wolf-src" id="wl-{L}-{C}" data-line="{L}" data-col="{C}"></span>` — one per hard source line at column zero, plus one every `MARKER_COLUMN_STRIDE` characters along a longer line. `L` is a 1-based hard buffer line and `C` a 0-based character column, matching what `wolf_markdown_cursor` reports, so nothing along the path converts between bytes and characters. pulldown-cmark is chosen for `Parser::into_offset_iter`, which pairs each event with its source byte range; the placement rules are built on those ranges, so a plain event iterator is not a substitute.

Placement has two tiers. A column-zero marker is flushed as a raw span before the opening tag of the block that claims it, which for a list is the outermost container rather than the item. A `col != 0` marker inside a paragraph, heading, blockquote, list or footnote definition is deferred to its true position in the rendered inline flow: it splits the `Event::Text` that contains it when there is one, and otherwise lands before the next `Text` or at the block's end rather than collapsing to the block top.

Three properties are load-bearing on consumers and must survive any rewrite. Every marker the rule predicts exists exactly once, because a marker is deferred rather than dropped. Only the column-zero markers are guaranteed to appear in ascending document order — a block's inline markers follow a later line's column-zero marker — so a consumer sweeping the document must filter on `data-col="0"`. And `MARKER_COLUMN_STRIDE` is mirrored in Swift as `PreviewScrollSeam.markerColumnStride`; neither side reads the other, so the Swift assertion pins only its own literal and a change here must be mirrored by hand.

A `Text` is split only when `source[range]` matches the payload byte for byte: a length check passes a same-length entity such as `&nvap;` and then corrupts it, and a failed match defers the marker instead of dropping it. The split point snaps to the nearest word boundary within `MARKER_SNAP_MAX_BYTES`, because an inline-box edge breaks glyph shaping across it and a mid-word cut loses a ligature or kern pair; with no boundary in the window it splits at the exact offset. The id and `data-*` attributes always name the exact `(L, C)`.

Injection is suppressed inside four regions: code blocks, HTML blocks, tables and image alt text. The three block-level regions keep the before-the-tag placement. An image is inline, so its alt-text marker stays deferred across the element and lands at the block's next placement point, after the `<img>` — the exclusion promises only that no marker enters the element, never a before-the-tag position.

A raw span between `<tbody>` and `<tr>` is foster-parented out of the table by the HTML parser. An `alt` attribute is built by pulldown-cmark's `raw_text`, which drops an `Event::Html` outright — which is also why a marker is emitted as `Event::Html` and never as `Event::InlineHtml`, so a leak loses one anchor instead of corrupting the attribute.

What the markers cost the stylesheet is in [`src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md); the granularity that remains out of reach is in [`architecture.md`](../specs/architecture.md).

## The rebuild-layout wire format

`app_state::tab_rebuild_spec` renders a saved tab into the JSON `_G.wolf_rebuild_layout` decodes, and the shared `runtime/nvim/init.lua` is its one decoder, so a change to the shape lands in `app_state.rs` and `init.lua` only. GNOME calls `tab_rebuild_spec` directly; macOS hands the restored `FfiAppTab` back across the FFI to `WolfCoreHandle::rebuild_tab`, which renders it in Rust, so no front-end can drift from the other. The shape is documented once, in [`runtime/nvim/README.md`](../runtime/nvim/README.md).

The document keeps `preview` and `terminal` booleans rather than the model's `kind`, because that is the shape `init.lua` decodes. An edit leaf's `cursor` and `top_line` are emitted only when set, and `"focused": true` only on the tab's focused leaf.

The wire document is deliberately not the model's serde shape, so nothing can be shared by serializing the type directly. A leaf path is arbitrary filesystem text, and one unescaped quote makes the Lua side's `pcall(vim.json.decode, …)` fail and abort the whole restore with no window handles at all — which is why the renderer does not hand-roll the JSON, and why it lives in core rather than once per front-end.

Leaf order is the other half of the contract. Children are emitted depth-first, the order `WolfCore::rebuild_layout` returns nvim window handles in, so a front-end zips those handles onto its own depth-first leaf list. Reordering either side transposes every restored pane while every count-based assertion stays green.

## A saved view is applied twice

The rebuild applies each edit leaf's saved cursor and top line at the size Neovim gives the window, and a front-end sizes each grid only afterwards. Under Neovim's default `splitkeep=cursor`, a change of a window's inner height re-scrolls it to keep the cursor's relative row, so a saved top line survives only when the cursor sat on the window's top row. A front-end that sizes its grids after the rebuild therefore applies each view again with `WolfCore::set_window_cursor` once they have settled, as GNOME's pane view does. The call is fire-and-forget on the ordered input channel, so it lands behind every resize queued before it, and the rebuild still applies the views so the first frames show the restored region.

`splitkeep=topline` in `init.lua` is rejected: it is global, changing how every split scrolls on both platforms, and under it Neovim moves the cursor when a window shrinks past it, so a restored cursor could be lost instead. Re-applying on a window's first `WinResized` is rejected too. It depends on the event firing, while `nvim_ui_try_resize_grid` changes only the inner size and `WinResized` compares the layout size, which was read in Neovim's source rather than measured; and only the front-end knows when its sizes are final.

## The persisted zoom mark

A tab's `zoomed` is a depth-first pane index, as [the spec's JSON](../specs/application-state.md#2-the-state-model) has it. The index is safe because `app_state::restored_tab` drops no pane: a pane it cannot restore becomes an empty edit pane in the same position, so no index shifts, and a zoom on that pane is dropped. A zoom is dropped for a replaced pane only, never because a pane was saved with an empty path, which restores as it was saved. A terminal pane restores whether or not its directory exists, so its zoom is kept.

The rebuild document carries `zoomed` on every leaf, and `wolf_rebuild_layout` ends with Neovim's current window on the first zoomed leaf, else on the focused one. Under the contract, Neovim reporting another pane is a focus move, which unzooms. A `focus_win` sent after the rebuild would leave a round trip in which a wake reads the last rebuilt window and unzooms the restore; making the window current inside the rebuild leaves no focus move in flight when `rebuild_layout` returns. A focused pane is made current inside the rebuild for the same reason, and a zoom wins over a focus, since the zoomed pane is the one shown.

## The application-state store

`AppStateStore` keeps [§1](../specs/application-state.md#1-storage)'s `window_state` and `project_state` tables on one `wolf.sqlite` connection and writes both in one immediate transaction per write, so no crash or failed statement leaves a window state beside project states from another write ([§4](../specs/application-state.md#one-transaction-per-write)). A failed write rolls back whole, and `flush` still returns: it reports that the write was attempted, never that it committed.

A failed write, one that cannot open `wolf.sqlite` included, clears the store's unchanged-tree baseline while its tree is still the latest, so the next `submit` writes even an identical tree, the one at quit included. Otherwise the failed write would be taken for saved state and every identical submit skipped. When a newer tree is pending, that tree is the baseline already, and the next pass writes it.

`submit` replaces each number that is not finite as [§4](../specs/application-state.md#4-saving) says, before it compares the tree with the baseline. `serde_json` writes such a number as `null`, which no `f64` parses, and `NaN` never equals itself, so an unsanitized tree would never match the baseline and every submit would write. A broken layout takes equal weights rather than a zero, because a zero weight collapses its pane and all-zero weights fail GNOME's `PaneTree::from_layout`.

`window_state` parses each window on its own and skips one that does not parse, so a bad value costs that window, not the session.

A state table at a newer version is frozen per `db::Table` handle. Its flag is set when `ensure_table` finds it, outlives every reopen and heal of that handle, and is checked by the store before each read and write. That makes the spec's "for the rest of the process" hold because each front-end opens one store per process, macOS through wolf-ffi's process-wide `SHARED_APP_STATE`. A second store would find the table newer again and leave it alone, but its unchanged-tree baseline is its own, so it would rewrite a tree the first had written.

## One connection for the recency stores

`WolfCore::start` opens `MruStore`, `RecentDirs` and `CommandMru` on one `db::Table` handle, so a core holds one connection to `wolf.sqlite`, not one per store. A heal through any of them reopens the connection for all of them, by [the heal guard](#the-heal-guard)'s rules. The cost is that their statements take turns on the handle's mutex, where separate `WAL` connections would let a read run beside a write; a statement touches a few rows, so a read waits about one record. Each store's `open` still opens a connection of its own, for a caller that needs one store alone.

## The heal guard

A heal deletes `wolf.sqlite` and its sidecars only while the path names the device and inode of the file the failing connection opened. Otherwise it removes nothing and opens the file the path names, and so does a failed open that carries no connection, since nothing records which file failed. Another handle's or process's heal may have replaced the file between the failing connection's check below and its fault, and the replacement holds every front-end's state ([§1](../specs/application-state.md#1-storage)).

- The id is read before SQLite opens the file, or just after the open when the open creates it. A swap between the read and the open then only skips a removal, where an id read after the open could name a replacement and delete it.
- The failing connection is dropped after the comparison, never before. Its descriptor keeps the inode allocated, so the replacement cannot reuse the number, which a filesystem such as ext4 may do once the inode is freed.
- Size is not compared. A healthy file grows after the connection opens it, so a recorded size would make a single process's `with_conn` heal skip the removal it needs.
- Dropping a stale connection beside a live replacement is safe. SQLite's close checks `SQLITE_FCNTL_HAS_MOVED` and then neither checkpoints nor deletes the path's sidecars (`databaseIsUnmoved` in the bundled 3.45.0).

Before each use, `Table::with_conn` compares the device and inode the path names with its connection's, and when they differ, or the path names no file, drops the connection and opens what the path names, removing nothing. The app-state store and every tab's core each hold a connection to `wolf.sqlite`, so a heal through one unlinks the file under the others. A connection that never met the fault would otherwise go on reading and writing the deleted file, where no new connection sees its writes. The cost is one `stat` per use.

Its limitations: the comparison and the unlink are separate calls, because POSIX has no unlink conditioned on an inode. The check and the use are separate calls too, so a heal between them loses that use's write, and the next use reopens.

## Opening files from outside Wolf

[The `wolf` command and opening files](../specs/cli-and-file-open.md) owns the contract. These are the decisions behind core's half of it.

- The `wolf` command is `src/bin/wolf.rs` in this crate, not a crate of its own. The client and the listener share one protocol module, so the two sides cannot drift, and the command links no GUI toolkit because core has none.
- One `OpenListener` serves an app process, on std threads rather than a core's tokio runtime, because every core belongs to a tab that can close.
- Each connection is served on a thread of its own, with the read timeout `OPEN_REQUEST_TIMEOUT` and the line cap `OPEN_REQUEST_MAX`, so a client that stalls or floods holds up no other and holds no thread for long.
- A plain request is queued and the wake fired before `Taken` is sent, so a command that exited `0` has its request in the queue. A wait is answered `Taken` first and queued after, because once queued it can end at any moment, and its end must never reach the command ahead of `Taken`.
- A wait lives in its tab's core, in a registry the redraw handler and the supervisor share, and `OpenWait`'s `Drop` answers `1`. Any route that loses a wait, a tab closed before placement, a dropped drain or the app quitting, therefore ends its command rather than leaving it hanging.
- `wait_on` queues its registration as input, behind the `:edit` that opened the file, so the buffer exists when `init.lua` looks it up by name. A direct RPC could overtake that queued `:edit` and find no buffer.
- The supervisor ends a crashed Neovim's waits itself, without waiting for `restart_nvim`, because the user may never restart, and the crashed Neovim's buffers are gone.
- A command's hang-up is checked only when a hide asks `wolf_wait_live`, with no watcher thread per wait; otherwise the wait's final write fails and is ignored. A hung-up wait matters only to the "still waiting" toast, which must not name a file nobody waits for.
- The socket is mode `0600`, because any process that can connect can make Wolf open a path. It is bound only once the state directory is `0700`, so no other user can reach it between `bind` and the chmod, and `bind` refuses a directory it cannot make private. A umask around `bind` is rejected: the umask is process-wide, and a Neovim or shell forked meanwhile would keep it.
- An existing socket file is probed before it is unlinked, and only a refused connect marks it as stale, left by a crashed app. Any other connect failure is returned and removes nothing, because it does not show the listener is gone: a socket of another kind, or one the user cannot connect to, may be live. A live listener's socket is `InUse`, and a file that is not a socket is never removed.
- `Drop` unlinks the socket only when its `(dev, ino)` is still the one it bound, read through the absolute path recorded at bind, so a listener never removes a successor's socket, whatever the working directory has become.
- The accept loop polls the listener beside one end of a socket pair that `Drop` closes, so a drop stops it at once rather than at the next connection.
- The 103-byte limit measures the socket path as given, so a relative state directory passes. The tests rely on it, because Bazel's test `TMPDIR` on macOS leaves no room for an absolute socket path.
- The wire is one JSON object per line, and unknown keys are ignored, so either side can gain a field. A path that is not UTF-8 has no JSON string, so the command refuses it.
- A linked worktree is recognised by reading `.git` and `commondir`, not by running `git`: a GUI app's `PATH` is minimal, and on macOS `/usr/bin/git` is an Xcode shim that can prompt.
- On macOS the command's `launcher` runs `/usr/bin/open -b` on Wolf's bundle identifier, which `crates/wolf-macos/Info.plist` also holds. Under a non-empty `WOLF_STATE_DIR` there is no launcher: an app started by Launch Services inherits no environment, so it listens in the default state directory and never in the override, and a launch could only wait out `LAUNCH_TIMEOUT`. This also keeps every test, which sets `WOLF_STATE_DIR`, from launching an installed Wolf.
- On Linux the `launcher` starts the `wolf-gnome` beside the executable, the package's `bin/` layout, and with none there is no launcher, which keeps a test's copied `wolf` from launching anything. The child inherits the environment, so it listens where the command connects and the `WOLF_STATE_DIR` rule does not apply; a relative `WOLF_STATE_DIR` is made absolute, since the child starts elsewhere.
- The Linux child starts in `/`, so its restore adds no window for the command's directory and a cold launch restores the session alone; the request carries its own absolute path. It gets no `WOLF_TAB_ID`, since the app belongs to no tab.
- The Linux child's stdout and stderr are nulled when they are a terminal, since writing to a closed terminal would fail every later `eprintln!`, and inherited otherwise, for the journal or a smoke's log. It runs in its own process group, so a terminal's hangup does not reach it.
- [§5.2](../specs/cli-and-file-open.md#52-choosing-the-pane) rule 4's whole-tab split is `WolfCore::open_split_left`, a `topleft vsplit` that answers the new window synchronously and emits no `Split` intent. A `Split` intent names the pane it split from, which a front-end splits, never the whole tab, so the front-end binds the window it is handed.

## Present limitations

- A browser-preview server spawned before a `restart_nvim` keeps the RPC handle it captured at spawn time, so its live render goes blank after a restart. Running the command again re-points that same server, so the render stays blank until the server stops idle and the next run starts another.
- Content search skips a non-UTF-8 path or line, because `rg --json` sends those as a `bytes` payload and decoding it would add a base64 dependency.
- Neither search panel reads `SearchState::truncated`, so a search stopped at the [match cap](#the-content-search-ceiling) looks complete.
- Linked Markdown pages in the browser preview are static snapshots rendered from disk. The tick endpoint tracks only the pinned buffer, so only that one page live-reloads.
- The Tier-1 open-file mirror reports the instance-global buflisted file set per tabpage rather than a genuinely per-tabpage set, which over-reopens on restore. The active path is genuinely per-tabpage.
- The file-search watcher does not cover a root it cannot watch, a session started with `WOLF_FS_WATCH=0` whose root no watched session shares, or any root when the watcher cannot start. A recursive inotify watch adds one watch per directory, ignored and skipped trees included, so a root as large as `$HOME` can exhaust `max_user_watches`. An FSEvents stream that fails to start is silent, because notify 8.2.0 ignores `FSEventStreamStart`'s result. An external change under such a root waits for an nvim trigger, and GNOME forwards no OS focus, so `FocusGained` never fires there.
- An edit to `.git/info/exclude`, to the global excludes file, or to a `.gitignore` above the session root changes what the walk lists without forcing a rescan. The watcher's filter can also go on judging events by the rules it read before such an edit until the root stops being watched.
- A launched app that exits before it listens leaves the command polling until `LAUNCH_TIMEOUT`, then exiting `2` saying Wolf is not running.
- Programs the captive Neovim starts, such as `:!` commands, inherit the launcher's variables: Neovim keeps the app's environment, from which `init.lua` reads the treesitter directories.

## Deferred

Full `wrapNeovim` plugin baking (`marksman` LSP, formatter), and the non-layout intents (open and save dialogs, window title).
