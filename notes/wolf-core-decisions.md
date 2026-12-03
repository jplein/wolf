# wolf-core decisions

Last verified at commit `1abfb83b013b22dd42b5e13ae533b4f0346c99cd`.

The durable constraints behind this crate. Read this before changing anything here. Per-file detail lives in [`src/README.md`](../crates/wolf-core/src/README.md).

Topic files under `notes/wolf-core/` hold the rest:

- [Threading](wolf-core/threading.md): liveness and restart, and threading and locking.
- [Terminal sessions](wolf-core/terminal-sessions.md): the decisions behind core's half of the terminal-pane contract.
- [Search](wolf-core/search.md): the content-search ceiling and the file-search rescan.
- [Preview](wolf-core/preview.md): browser preview security and the preview position-marker contract.
- [Layout and state](wolf-core/layout-and-state.md): the rebuild-layout wire format, saved views, the persisted zoom mark, the application-state store, the recency stores' connection and the heal guard.
- [Opening files](wolf-core/opening-files.md): the decisions behind core's half of the `wolf` command and opening files.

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

## The descriptor limit

`WolfCore::start` raises the soft `RLIMIT_NOFILE` once per process, to `DESCRIPTOR_SOFT_LIMIT` or the hard limit when that is lower, and never lowers it. Core raises it rather than each front-end for the reason it ignores `SIGPIPE` ([Liveness and restart](wolf-core/threading.md#liveness-and-restart)), so the apps and the test hosts all get it.

An app launchd starts on macOS gets a soft limit of 256, and each tab holds descriptors of its own: a core with one terminal session and a live file search holds 14, as [`many_cores.rs`](../crates/wolf-core/tests/README.md#many_coresrs) measures, so a process holding 5 of its own, as that test's does, passes 256 at the 18th such tab. Past the limit, store opens fail silently and terminals fail to open.

`DESCRIPTOR_SOFT_LIMIT` is macOS's `OPEN_MAX`, the value setrlimit(2) tells a caller to use there. Linux takes the same cap rather than its hard limit, which can be hundreds of thousands, because Neovim, `rg` and the terminals' shells inherit the raised limit, and a program that loops over every descriptor number up to its limit, as some do to close them before an `exec`, slows in proportion. The cap is what many tabs need, and no more.

Both accept loops, the open listener's and the browser preview's, wait `ACCEPT_BACKOFF` after a failed accept before they accept again. On Linux an accept that finds the descriptor table full leaves the connection queued, so the listener stays readable and an immediate retry spins; macOS drops the connection instead. The open listener waits by polling its stop end alone, so a drop still stops it at once.

## The snapshot-and-wake session pattern

The file picker, the content search, the redraw stream and the terminal frames all share one shape, and a new streaming capability should adopt it rather than inventing another: a worker streams results into shared state in batches, bumps a version, and fires the same wake callback the front-end already marshals onto its UI thread. The front-end then reads through an owned guard. No callback ever crosses the FFI boundary mid-stream.

Both search sessions resolve their root from the tracked live working directory cell rather than an RPC, so opening a picker never blocks on a wedged nvim. Dropping or cancelling a session stops its traversal. For content search it also kills the `rg` subprocess once the worker has published it; a cancel before the publish is seen at `rg`'s next output line, so a search that finds nothing runs `rg` to its end. The worker reaps `rg` either way, so no zombie lingers.

## Present limitations

- A browser-preview server spawned before a `restart_nvim` keeps the RPC handle it captured at spawn time, so its live render goes blank after a restart. Running the command again re-points that same server, so the render stays blank until the server stops idle and the next run starts another.
- Content search skips a non-UTF-8 path or line, because `rg --json` sends those as a `bytes` payload and decoding it would add a base64 dependency.
- Neither search panel reads `SearchState::truncated`, so a search stopped at the [match cap](wolf-core/search.md#the-content-search-ceiling) looks complete.
- Linked Markdown pages in the browser preview are static snapshots rendered from disk. The tick endpoint tracks only the pinned buffer, so only that one page live-reloads.
- The Tier-1 open-file mirror reports the instance-global buflisted file set per tabpage rather than a genuinely per-tabpage set, which over-reopens on restore. The active path is genuinely per-tabpage.
- The file-search watcher does not cover a root it cannot watch, a session started with `WOLF_FS_WATCH=0` whose root no watched session shares, or any root when the watcher cannot start. A recursive inotify watch adds one watch per directory, ignored and skipped trees included, so a root as large as `$HOME` can exhaust `max_user_watches`. An FSEvents stream that fails to start is silent, because notify 8.2.0 ignores `FSEventStreamStart`'s result. An external change under such a root waits for an nvim trigger, and GNOME forwards no OS focus, so `FocusGained` never fires there.
- An edit to `.git/info/exclude`, to the global excludes file, or to a `.gitignore` above the session root changes what the walk lists without forcing a rescan. The watcher's filter can also go on judging events by the rules it read before such an edit until the root stops being watched.
- A launched app that exits before it listens leaves the command polling until `LAUNCH_TIMEOUT`, then exiting `2` saying Wolf is not running.
- Programs the captive Neovim starts, such as `:!` commands, inherit the launcher's variables: Neovim keeps the app's environment, from which `init.lua` reads the treesitter directories.

## Deferred

Full `wrapNeovim` plugin baking (`marksman` LSP, formatter), and the non-layout intents (open and save dialogs, window title).
