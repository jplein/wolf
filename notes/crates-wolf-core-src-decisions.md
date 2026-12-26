# wolf-core/src decisions

Last verified at commit `3fb021a297ae7f460cdb7d8247f805737617fb21`.

The rationale behind the decisions of [`crates/wolf-core/src/README.md`](../crates/wolf-core/src/README.md). The crate root's are in [wolf-core's decisions](crates-wolf-core-decisions.md), and those of `session/` in [its own](crates-wolf-core-src-session-decisions.md).

The parts under `notes/wolf-core/` hold the rest:

- [Threading](wolf-core/threading.md): liveness and restart, and threading and locking.
- [Terminal sessions](wolf-core/terminal-sessions.md): the decisions behind core's half of the terminal-pane contract.
- [Search](wolf-core/search.md): the content-search ceiling, the file-search rescan and the repository-state poll, publishing a file search, and what a project contains: reading a repository with gix, nested repositories, the fall to the walk, the uncapped git listing, and the walk's rules that `rg` shares.
- [Content search over the list](wolf-core/content-search-over-the-list.md): why a content search in a git working tree runs `rg` over the listed files, and what the pinned `rg` does with a path it is given.
- [FSEvents under disk churn](wolf-core/fsevents.md): what FSEvents delivers, and when, while other processes churn the volume, and what wolf's watcher waits on.
- [What a large list costs](wolf-core/large-lists.md): the cost of a file search of hundreds of thousands of files through a session server, by `file_list_session_probe`, and the changes those figures weigh.
- [One listing per search](wolf-core/one-listing-per-search.md): a watch's time to go live and the one listing per search.
- [Preview](wolf-core/preview.md): the preview position-marker contract, the licence notices in the document head, the code-block highlight cache, the pushed body and its render's budget, link classification, and the image root and its guard.
- [Layout and state](wolf-core/layout-and-state.md): the rebuild-layout wire format, saved views, the persisted zoom mark, the application-state store, the connection a core's stores share, the settings table, the recency records' transaction, and the heal guard.
- [Opening files](wolf-core/opening-files.md): the decisions behind the `wolf` command line and core's half of the channel and of opening files.
- [Pane model](wolf-core/pane-model.md): why core keeps the pane model and advances it on the caller's thread, how a pane closes, how a focus request ends, proportions and the smallest pane, the restore's phases, the restart, and how an edit pane takes its mode.

## How core embeds Neovim

- **Generic untyped RPC.** All calls go through `Neovim::call` with `rmpv::Value` arguments, and the `redraw` stream is consumed as raw `Vec<rmpv::Value>`. This insulates core from the mismatch between `nvim-rs` 0.9.2's older typed API and Neovim 0.12. Do not reach for the typed API.
- **UI attach options.** `nvim_ui_attach` sets `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages`, and `rgb`. `ext_multigrid` is what gives each Neovim window its own grid, so a shell can own a native split-pane layout. `ext_messages` implicitly enables `ext_cmdline`.
- **Binary discovery.** Core locates the nvim binary only through `WOLF_NVIM_BIN`, never `PATH` and never by scanning the Nix store. The `wolf` binary's session server sets that variable, when it is unset, from beside its own resolved path ([The binary finds its runtime](#the-binary-finds-its-runtime)).
- **Hermetic launch.** `nvim --embed --clean -u runtime/nvim/init.lua -i NONE`, with `NVIM_APPNAME=wolf` and isolated `XDG_{CONFIG,DATA,STATE,CACHE}_HOME` under a private temp directory, so the captive editor cannot read the user's config or state.
- **stderr is captured, not discarded.** It is piped and drained to the log by a background `BufReader::lines()` task. Redirecting it to `/dev/null` would hide a crashing nvim's diagnostics, and not draining it would deadlock on a full pipe buffer.
- **Swap files stay enabled.** The launch deliberately does not pass `-n`, which would zero `updatecount` and disable swap. Swap files are what recover unsaved edits after a crash restart. The one exception, a path too long for Neovim's swap name, is in [the runtime README](../runtime/nvim/README.md#decisions).
- **An unchecked close kills Neovim.** `WolfCore::shutdown` quits Neovim with `qa!`, which discards every buffer and deletes its swap file, and a Neovim that was only busy obeys it once free. So a close Neovim did not check takes `WolfCore::kill`, which force-kills it and leaves the swap files that recover its edits ([§9](../specs/application-state.md#9-closing-a-window-and-quitting)).

## The binary finds its runtime

A session server started by `ssh` has no application to hand it paths, so `wolf internal-server` resolves Neovim, `rg`, `init.lua`, the treesitter trees and the terminfo entry itself, by the table of [Finding the runtime](../specs/sessions.md#finding-the-runtime). The library still assumes no install layout, since its layout under `cargo test` and `bazel test` is a test binary's, so the resolution belongs to the binary, which knows where it was installed.

A variable that is set and not empty is used as given, unchecked, as an instruction, so a developer's export wins as it does over the package wrapper's `--set-default` and `TabCore.swift`'s bundle defaults. A path beside the binary is used only when it exists, as `wolf-gnome`'s `resolve_init_lua` does. Each value taken from beside the binary is named in `WOLF_LAUNCH_ENV`, so no terminal's shell inherits it, and the resolution runs before any thread exists, because setting a variable races `getenv` on another thread.

With no Neovim or no `init.lua` the server cannot serve, so it does not start; a missing `rg`, terminfo entry or treesitter tree only degrades the session, as it does in the app.

## The per-version copy

On macOS an upgrade replaces the bundle a running server reads Neovim's runtime files from, and a session must survive an upgrade. So a server started from a bundle executes the `wolf` of a copy of `Contents/Resources` under `state_dir()/versions/`, before it resolves any runtime, so no variable it sets can point back into the bundle.

- **A `clonefile`.** On Apple's file system the clone shares every block with the bundle until either is written, so a copy costs metadata, not data. A volume that cannot clone leaves the server running from the bundle, logged.
- **A fingerprint of metadata.** A copy is named for `FNV-1a` 64 over each entry's relative path, kind, size, inode, and modification and change times. A replaced or rewritten file changes its inode or change time, so it names a new copy, and a change of metadata alone costs a spare clone. Hashing the contents would read the whole bundle at every start.
- **A shared lock held across `exec`.** The starter takes `LOCK_SH` on `<fingerprint>.lock`, making the copy under `LOCK_EX` when it is missing, and hands the descriptor to the copy's `wolf` in `--version-lock`, so the lock is held from before the `exec` to the server's end with no gap a remover could take. The copy's process closes the descriptor on `exec` again, so no Neovim or shell inherits it.
- **The last server removes the copy.** At its end a server drops its lock and takes `LOCK_EX|LOCK_NB` on a fresh open of the lock file, which succeeds only when no server holds it. Each start also sweeps every other copy whose lock it can take, so a copy whose last server died goes at the next start.
- **Lock files stay.** A process may hold a lock on a file a remover just unlinked, and a later starter would then lock a different file, so two servers would hold one copy under two locks.

Linux makes no copy: a store path never changes. That a Nix garbage collection leaves the store path of a running server alone is a person's check, unmeasured ([Spikes 2 and 4](crates-wolf-core-src-session-decisions-spikes.md#spikes-2-and-4)).

## The bundle is Wolf's; `state_dir()` is the user's

The embedded runtime — nvim, `init.lua`, the vendored plugins and parsers — is Wolf's and is replaced wholesale on upgrade; nothing under it is user-writeable. Everything under `state_dir()` is the user's.

Wolf keeps its own state there, `wolf.sqlite`, `sessions/` and `versions/`, and deletes the files it replaces ([§1](../specs/application-state.md#files-wolf-removes)), but never modifies the user's `runtime_user/` and `parsers_user/`, with one exception: `seed_runtime_user_dir` writes the `init_user.lua` template into a missing or empty `runtime_user/`, and never again once the directory has anything in it — even when the template file itself is absent, because a non-empty directory is the user's and a deleted template may be a decision.

Core resolves the durable directories (`swap`, `spell`, `backup`, `runtime_user`, `parsers_user`) and hands them to `init.lua` as `WOLF_*` environment variables, so `init.lua` needs no platform knowledge. Seeding happens in `WolfCore::start`, not in `spawn`, so the crash-respawn path carries no new failure surface; a seed failure warns and startup continues.

## Private state

The directories Wolf creates under `state_dir()` are mode `0700`, and `wolf.sqlite` and its `-wal` and `-shm` sidecars `0600`, so on Linux no one who can traverse the home directory reads them. A directory or database file that grants its group or others anything is narrowed where Wolf would create it:

- `state_dir()` and its swap root at every core start (`keep_state_private`), `state_dir()` again at `OpenListener::bind`, and `sessions/` at each session server's bind, both through `socket.rs`'s `bind_private`.
- The project's swap directory and the spell and backup directories at every spawn.
- The database files at every connection, right after SQLite's open and before the pragmas: SQLite creates the database with the umask's mode, and its first write in `WAL` mode creates the sidecars with the database's.

`runtime_user/` and `parsers_user/` are created `0700` and never narrowed. They are the user's, and may be links into the user's own files; the private `state_dir()` already closes them to other users.

A failed narrowing is logged and never fatal, because a directory Wolf cannot chmod must not stop Neovim from starting. `bind_private` is the exception: it binds no socket in a directory it cannot make private.

## Naming the swap directories

A project's swap directory is `state_dir()/swap/<swap_dir_name(cwd)>`: `FNV-1a` 64 over the canonical cwd's bytes, as 16 hex digits. `DefaultHasher`'s algorithm is unspecified, so a toolchain change could rename every directory and orphan the swap files that recover a crash. `FNV-1a` is fixed by its published definition, needs no dependency, and its published vectors check the code independently of it. A collision is harmless: `'directory'` ends in `//`, so Neovim names each swap file by its file's full path, and two projects sharing a directory never share a swap name.

Existing installs carry the legacy name, what `DefaultHasher::new()` fed by `Path::hash` gives on rustc 1.85.0 and 1.99.1. `WolfCore::start` calls `migrate_legacy_swap_dir`, which renames the `legacy_swap_dir_name` directory to the new name, before spawn creates the new one. `legacy_swap_dir_name` reimplements SipHash-1-3 with zero keys rather than calling `DefaultHasher`, so it outlives the toolchain, and [`tests/state_unit.rs`](../crates/wolf-core/tests/state_unit.rs) pins vectors measured on both rustcs: never regenerate them from a later one.

The stream `Path::hash` feeds the hasher is not the path's bytes and their count. It is each component's bytes, `RootDir` skipped, then the 8 little-endian bytes of a `chunk_bits` word that mixes the component lengths.

The migration deletes nothing. A target that exists, or a rename that fails, leaves both directories and logs a warning at each start until one is removed by hand. The existence check comes first because `rename(2)` replaces an empty directory, which is what spawn's creation leaves; since `rename(2)` refuses a non-empty one, a concurrent start loses no swap file.

## The descriptor limit

`WolfCore::start` raises the soft `RLIMIT_NOFILE` once per process, to `DESCRIPTOR_SOFT_LIMIT` or the hard limit when that is lower, and never lowers it. Core raises it rather than each front-end for the reason it ignores `SIGPIPE` ([Liveness and restart](wolf-core/threading.md#liveness-and-restart)), so the apps and the test hosts all get it.

An app launchd starts on macOS gets a soft limit of 256, and each tab holds descriptors of its own: a core with one terminal session and a live file search holds 14, as [`many_cores.rs`](../crates/wolf-core/tests/many_cores.rs) measures, so a process holding 5 of its own, as that test's does, passes 256 at the 18th such tab. Past the limit, store opens fail silently and terminals fail to open.

`DESCRIPTOR_SOFT_LIMIT` is macOS's `OPEN_MAX`, the value setrlimit(2) tells a caller to use there. Linux takes the same cap rather than its hard limit, which can be hundreds of thousands, because Neovim, `rg` and the terminals' shells inherit the raised limit, and a program that loops over every descriptor number up to its limit, as some do to close them before an `exec`, slows in proportion. The cap is what many tabs need, and no more.

An accept loop, the open listener's or a session server's, waits `ACCEPT_BACKOFF` after a failed accept before it accepts again. On Linux an accept that finds the descriptor table full leaves the connection queued, so the listener stays readable and an immediate retry spins; macOS drops the connection instead. The loop waits by polling its stop end alone, so a drop still stops it at once.

## The snapshot-and-wake session pattern

The file picker, the content search, the redraw stream and the terminal frames all share one shape, and a new streaming capability should adopt it rather than inventing another: a worker streams results into shared state in batches, bumps a version, and fires the same wake callback the front-end already marshals onto its UI thread. The front-end then reads through an owned guard. No callback ever crosses the FFI boundary mid-stream.

Both search sessions resolve their root from the tracked live working directory cell rather than an RPC, so opening a picker never blocks on a wedged nvim.

Dropping or cancelling a session stops its traversal. For content search it also stops the listing that feeds a search of a git working tree, and kills the running `rg`, even one spawned after the cancel: the worker reads the flag under the child slot's lock as it publishes `rg`, and `cancel` takes that lock to kill a published one. `rg`'s exit ends the worker's read, so a search that has printed nothing stops too, and the worker reaps `rg`, so no zombie lingers.

## The redraw handler's decode, fold and effects

The fold is a pure function of the decoded event and its own state because a session client's replica runs it over the same events ([the redraw handler's records](crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)). An RPC, a lock or a clock inside it would tie the replica to a Neovim and a core it does not have.

The fold's state holds the out-of-band facets as well as the redraw fields, so a replica holds them too, and whether a facet publishes is decided against the fold's own state, never by reading the published snapshot ([across a restart](wolf-core/threading.md#threading-and-locking)).

Decode does the filesystem work, canonicalizing each path, so it runs beside Neovim, on the filesystem Neovim reads, and a session server sends a client every notification but `redraw` as core decoded it ([Editor events](../specs/sessions.md#editor-events)).

The effects run after the publish, so each session, drawer and navigation-history lock is taken with the snapshot lock dropped, and no other lock ever nests in it ([the drawer's case](wolf-core/terminal-sessions.md#terminal-sessions)). The wake comes last, once everything the outcome names is done.

## Row stamps on a colour change

`default_colors_set` marks every row of every grid changed, because Neovim leaves the repaint after new default colours to the UI. `hl_attr_define` marks none, because Neovim redraws the cells of an id it redefines.

## Ripgrep arguments

`rg` runs with `--no-config`, so results do not depend on the user's ripgrep config. The query follows `-e`, and the root or the listed paths follow `--`, so none of them is read as a flag when it starts with a dash, as a listed `-dash.md` measured.

## The session registry follows the current handle

The terminal session registry calls Neovim through the pump's handle cell, never a handle captured when a session started, because a restart replaces the handle while the sessions live on. A captured handle would send a restarted tab's terminal calls to the dead Neovim.

## Licence texts are plain text

The licence texts are committed as `.txt`, not `.md`, so prettier's Markdown gate cannot reformat a third party's licence.

## The `init.lua` name lists

A drift between the two sides of the `init.lua` contract shows the user nothing. A call of a helper `_G` lacks comes back as an error answer with no Ex error in it, measured on Neovim 0.12.6, so an input event's call of it is logged and echoes nothing, and a notification core does not decode is dropped.

So [`tests/lua_contract.rs`](../crates/wolf-core/tests/lua_contract.rs) checks both name lists, and takes core's from the code rather than from a list of its own. `LuaHelper` and its `ALL` come from one list, so a new call takes a variant `ALL` holds. Each name `from_name` decodes reaches an arm of a match with no wildcard, so a name the test passes always has a decoder.

The test reads the sends from `init.lua`'s source rather than recording them as Neovim sends them, so a send that only a rare path takes is checked too, and a send whose name it cannot read fails it.

## Cells drawn from code

A font draws `│`, `█` or a braille pattern within its own ascent and descent, which `DEFAULT_LINE_HEIGHT` centres in a much taller cell, so a box's lines and a logo's blocks break between rows. Where the configured face lacks a quadrant, a fallback face with other metrics draws it, offset sideways too. Ghostty draws these characters itself, and libghostty-vt leaves that renderer out, so Wolf draws [them](../specs/architecture.md#cells-drawn-from-code) as Ghostty does.

`cell_shapes` is pure and in core so that both front-ends draw from one definition. It takes and returns pixels because a stroke's width rounds to whole pixels and a rounded corner's radius depends on the cell's shape. It does not snap: snapping depends on the cell's absolute position, which only the front-end knows.

A light stroke is the font's underline thickness, rounded so that neighbouring cells' strokes are equally wide. The junction rules, the dashes and the diagonals follow Ghostty's `box.zig`, whose notice `LIBRARY_LICENSES` already ships for libghostty-vt.

The shades are the foreground at partial opacity, as in Ghostty, not a pattern. A pattern's phase restarts at each cell's origin, which is fractional on GNOME, so neighbouring shaded cells would show seams, and a pattern shimmers when a scaled window moves. Opacity reads alike on both platforms at any backing scale.

The sextant and octant tables are transcribed from the characters' Unicode names, never computed from the code point, because each block omits the combinations that exist elsewhere, such as the space, `█` and the halves. [`tests/cell_shapes.rs`](../crates/wolf-core/tests/cell_shapes.rs) checks every entry against the names in Unicode 16.0.0's character database. The wedges and the rest of Symbols for Legacy Computing stay with the font.

## Present limitations

- Content search skips a non-UTF-8 path or line, because `rg --json` sends those as a `bytes` payload and decoding it would add a base64 dependency.
- The file-search watcher does not cover a root it cannot watch, a session started with `WOLF_FS_WATCH=0` whose root no watched session shares, or any root when the watcher cannot start. A recursive inotify watch adds one watch per directory, ignored and skipped trees included, so a root as large as `$HOME` can exhaust `max_user_watches`. An FSEvents stream that fails to start is silent, because notify 8.2.0 ignores `FSEventStreamStart`'s result. An external change under such a root waits for an nvim trigger, such as the `FocusGained` of a tab regaining focus.
- On macOS, FSEvents can hold a watched root's events for many seconds, and drop them, with no flag, while other processes churn files on the volume, so a change made then waits for an nvim trigger too ([measured](wolf-core/fsevents.md)).
- A file search whose walk stopped at its entry cap or time budget takes in a file created after that walk only at the next forced event: a watcher remove or rename, a `.gitignore` edit the watcher judges, a `BufFilePost` or `BufDelete`, a `ShellCmdPost` or `FocusGained`, or a terminal pane losing focus ([why](wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- On Linux, in a git working tree, a file created or removed between a file search's first listing starting and its root's watch going live, with no change to the repository's state, shows at the next event or re-list. On Linux, in any session whose first listing started before a new watch, a change in the `OWN_OVERFLOW_GRACE` after that watch goes live, dropped by an unrelated inotify overflow taken for the watch's own, also shows at the next event or re-list ([why](wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- Under the walk rule, an edit to `.git/info/exclude`, to the global excludes file, or to a `.gitignore` above the session root changes what the walk lists without forcing a rescan. Under the git rule only the global excludes file goes unpolled. The watcher's filter can also go on judging events by the rules it read before such an edit until the root stops being watched.
- Under the git rule the watcher's filter still judges events by the walk's rules, so it drops the events of a tracked file that an ignore rule matches, which the git rule lists. That file's removal on disk, outside git, shows at the next forced event or change to the index ([the filter](crates/wolf-core/src/files.rs.md#the-gitignore-chain)).
- A git listing has no cap, so a working tree rooted at a home directory lists every file its ignore rules leave, however long that takes ([why](wolf-core/search.md#no-cap-on-a-git-listing)).
- In a git working tree, a content search that reads every file takes at least as long as listing the project. On Linux, a word in every thousandth file of a generated repository of 251,204 files took 930 ms to `complete`, where `rg`'s own walk took 157 ms ([why](wolf-core/content-search-over-the-list.md)).
- The repository-state poll stamps only sessions with `watch` set, so any other session takes a `git add` or an exclude edit in at its next forced event, such as an nvim trigger.
- A launched app that exits before it listens leaves the command polling until `LAUNCH_TIMEOUT`, then exiting `2` saying Wolf is not running.
- A highlight change that sends no `wolf_theme` and leaves the default colours alone, such as a plain `:hi`, or a parser added while Wolf runs, reaches a preview's code block only when that block's text changes ([why](wolf-core/preview.md#the-code-block-highlight-cache)).
- Programs the captive Neovim starts, such as `:!` commands, inherit the launcher's variables: Neovim keeps the app's environment, from which `init.lua` reads the treesitter directories.
