# Session implementation plan

Last verified at commit `122412ea2cc62a0599769b43150c146933df9b33`.

A plan for four linked pieces of work: a terminal in any pane, sessions that outlive the application, sessions on another machine over ssh, and a command line that manages sessions, windows and tabs. It is a planning report. No source file changes with it, and each claim about the code was checked against the tree at the commit above.

The plan assumes both cleanup requests are merged before work starts, so it names modules and not line numbers. It names the specs to write and writes none.

## Terms

- **Session**: everything a tab holds today: one Neovim, its terminals, its pane layout and one working directory.
- **Session server**: the background process that owns one session. There is one per session.
- **Client**: a Wolf application showing a session in a tab. A session has none, one or several.
- **Driver**: the client that most recently took input. It sets the session's sizes and appearance.
- **Cold start**: starting a session from saved state with fresh shells, because no server is running.
- **Machine**: a computer a session server runs on. The command line's `--host` names a machine, never a session server.

"Session" already names two other things in this repo: a terminal session, and the snapshot-and-wake session pattern. The specs this plan leads to should call a core terminal a terminal, and keep "session" for the tab-level unit.

## Decisions taken

These were settled in the planning conversations of 2026-11-27 and 2026-11-28 and are the plan's requirements.

**Sessions**

- A session is everything in a tab. A window is a client-side grouping of sessions.
- Close Tab, Close Window and Quit detach. So does `:q` on the last pane.
- Only End Session and the `:qa` family end a session. Ending refuses when a buffer is unsaved or a terminal still runs a program, unless forced.
- A directory can have more than one session. Open Folder reconnects to the most recently used one.
- With no running server, the saved-layout restore with fresh shells remains the fallback.
- Nothing is reaped automatically. Sessions and terminals each get a picker.

**Servers**

- One server process per session, so a fault in one session cannot take another down. Where that isolation and latency conflict, latency wins.
- A session survives an application upgrade. The protocol is versioned, and an incompatible client offers to end and restart the session.
- A server starts on demand, with no launchd or systemd unit.
- A local session uses the same server path as a remote one. The applications have no in-process mode.

**Terminals**

- A terminal outlives its pane. Closing the pane hides the terminal and leaves it running.
- A terminal shows in one pane at a time. Asking another pane for it moves it there.
- The drawer is a slot that shows a terminal.

**Remote**

- The remote machine has `wolf` on its `PATH` at a compatible protocol version. Nothing is uploaded.
- A session server runs on Linux and on macOS, including a Linux machine with no desktop.
- Wolf runs the system `ssh`, with key or agent authentication only.
- In scope: the tree, the pickers, content search, the preview with images, and `wolf FILE` typed in a remote session's terminal.
- Out of scope: Open in Browser, `wolf DIR` in a remote session's terminal, `wolf` run outside a session reaching a client on another machine, and a remote folder browser. A field for typing or pasting a remote path stands in for the browser.

**Several clients**

- Two clients on one session mirror each other live.
- What a saved tab holds today is session state and is shared: the pane tree, weights, focus, zoom, sidebar and drawer. Window frames, the arrangement of tabs in windows, and font size are per client.
- The session takes the driver's appearance. A client set to the other appearance looks wrong until it takes input, which is accepted.

**The command line**

- `wolf PATH` stays as it is. Every other command is a `VERB-NOUN` subcommand whose parameters are all flags, and `help` is the one bare word.
- The nouns are session, window, tab and file. The verbs are get, list, new, delete, open, close and focus. Only the commands in [The command line](#the-command-line) exist.
- Text output is for people and can be empty. JSON output is for automation: it is never empty, and is indented by two spaces.
- `--host` names the machine a session is on. Windows and tabs always belong to the application on the machine that runs the command.
- Session, window and tab ids are UUIDs. Window and tab ids are saved and survive a relaunch, and a terminal carries `WOLF_SESSION_ID`.
- A command that acts on an existing window or tab must name it. Nothing defaults to the frontmost one.
- `list-sessions` includes a saved session whose server is not running.
- A window reports both whether it is frontmost and whether it holds the keyboard focus.

## What the server is

The planning question was whether a server could start and stop the processes without carrying their traffic. The answer has three parts.

**There is no central server.** Each session's server is its own daemon, listening on its own socket. Listing sessions is listing a directory of sockets and asking each one what it is, so "which sessions run in this directory" needs no daemon to answer it. Starting a session is starting a server, which the client or the `wolf` command does directly.

**A server must sit between a client and its terminals.** A program blocks once the kernel's pty buffer fills, so something must keep reading while no client is attached. The screen and scrollback live in the process that parses the bytes, so an emulator in the client loses them when the client quits. And a file descriptor cannot cross ssh. The client therefore never gets a pty or a process id: it gets the session's socket.

**The server should also sit between a client and Neovim.** This is the one place the plan goes against the original hope, and the reasons are in [Why the editor goes through the server](#why-the-editor-goes-through-the-server). A direct connection to Neovim is possible and is kept as the fallback if the latency measurement fails.

## Architecture

### Processes

```text
Wolf.app or wolf-gnome            client: paints, takes input, holds a replica
        |
        |  one Unix socket per session
        |  (remote: the same stream through ssh)
        v
wolf internal-server              session server: headless wolf-core
        |-- nvim --embed          child over stdio, as today
        |-- pty + shell           one per terminal, as today
        `-- file walk, watcher, rg, preview render, saved state
```

The server is `wolf-core` running without a front-end. It keeps everything core does today, so architecture decision 3 stands: Neovim stays a child over stdio, with no socket of its own. The `wolf` binary gains the server mode, since the remote requirement is that `wolf` alone is on the `PATH`.

The server and the two relays of [Remote](#remote) are internal subcommands: `internal-server`, `internal-broker` and `internal-attach`. They sit outside the grammar of [The command line](#the-command-line) and outside `help`, because no user runs them. A machine with no desktop needs `wolf`, the pinned Neovim, `rg`, the runtime tree and the terminfo entry, and no GTK.

### Finding and starting a session

Each server binds a socket named for its session id in a directory under `state_dir()`. The directory is not `XDG_RUNTIME_DIR`, which is removed at logout while a session on a remote machine must outlive the ssh login. The name uses a short form of the id, because a socket path over 103 bytes is refused on both platforms, macOS's limit being the reason ([cli-and-file-open.md](../specs/cli-and-file-open.md#2-the-channel)).

A server answers a hello with its id, directory, protocol version, attached clients and the programs its terminals run. A socket nothing answers on is stale and is removed by the probe-before-unlink rule `open_channel.rs` already follows. Finding or creating a directory's session runs under a file lock, so two clients opening one folder at once do not start two servers.

### The session protocol

One connection per client per session carries five kinds of traffic.

| Traffic                     | Direction        | Delivery                                                        |
| --------------------------- | ---------------- | --------------------------------------------------------------- |
| Editor events               | server to client | Every Neovim notification, in order, as Neovim sent it          |
| Terminal frames             | server to client | The latest frame only; changed rows since the last one sent     |
| Session state               | server to client | The pane layout and shared state, replaced whole on each change |
| Input and layout operations | client to server | Ordered, fire-and-forget                                        |
| Requests                    | client to server | A reply each, with the neutral fallback on timeout              |

**Editor events are replicated, not re-encoded.** At attach the server sends its whole snapshot, taken under the write lock, and from that point forwards each notification its handler folds. The client folds the same events with the same code into a replica snapshot, and the front-end reads the replica through the accessors it uses today. Neovim's own encoding is kept because it is compact where it matters: a scroll is one `grid_scroll` event, while a row-diff protocol would resend the screen.

**Terminal frames are state, not a byte stream.** The server keeps publishing a `TerminalFrame` per terminal ([terminal-panes.md](../specs/terminal-panes.md#the-render-contract)). For each client it remembers the version last sent and, when the connection can take more, sends the rows newer than that. A flood of output therefore costs the link one frame at a time, and a key pressed during it is not queued behind megabytes of text.

**A slow client is resynchronized, not fed a backlog.** Editor events cannot be skipped, so a client that falls behind a set bound is sent a fresh snapshot. A late-joining client and a reconnecting one take the same path, so there is one attach procedure.

**Requests keep the blocking-query contract.** About thirty `WolfCore` methods block on Neovim today, behind `block_on_rpc` and its 5 s budget. Each becomes a request the server runs as core runs it today, and a timeout returns the same neutral value. Over a remote link a request costs a round trip on the client's main thread, which [the blocking-call audit](#b-core-owns-the-pane-model) addresses.

The wire is length-prefixed msgpack, so a Neovim notification passes through as the `rmpv` value `nvim-rs` already produced. The hello and the end-session message are frozen across versions, so any client can identify and end any server.

### Why the editor goes through the server

1. **Routing.** Neovim merges every client's input into one queue, so it cannot say whose key raised a command such as the file picker. The server knows the driver and sends the command to that client alone. Two clients each attached to Neovim would both open the picker.
2. **The layout is session state.** The pane tree sits in the server beside Neovim, and the server applies split intents and closes to it. A client attaching later receives the tree. Neither front-end can rebuild a tree from a running Neovim today: they build one only from intents or from a saved tab.
3. **Ordering.** Core's ordering rules span Neovim and the terminals: a terminal bind queued behind earlier opens, the `wolf_barrier` request, and the pump holding typing behind a stalled call ([wolf-core-decisions.md](wolf-core-decisions.md#threading-and-locking)). They hold because one process orders both sides. A client talking to Neovim and to a server separately would put a network between the two halves.
4. **One supervisor.** Liveness, crash detection and restart stay where they are, and a restart serves every client.

The cost is one local socket hop in each direction and a second fold of each redraw batch. That should add well under a millisecond to a keystroke on one machine, but it is not measured. Spike 1 measures it, and a benchmark in the gates holds it. A remote session pays nothing extra, because the same single stream crosses ssh either way.

If the measurement fails, the fallback is for clients to attach to Neovim's own socket for redraw and input while the server keeps the rest. That gives up reasons 1 to 3, each of which then needs its own mechanism.

### Where each thing lives

| Thing                                                          | Lives in                                              |
| -------------------------------------------------------------- | ----------------------------------------------------- |
| Neovim, its supervision and restart                            | Server                                                |
| Terminals: pty, shell, emulator state, scrollback, selection   | Server                                                |
| Pane tree, weights, focus, zoom, drawer, sidebar state         | Server, shared by every client                        |
| File walk, watcher, `rg`, recent files                         | Server, with the listing replicated to the client     |
| Ranking a query, the tree and search projections               | Client, over the replicated lists                     |
| Preview rendering and code highlights                          | Server: the head once, the body per change            |
| Preview images                                                 | Server, asked through a URL scheme                    |
| Snapshot fold                                                  | Both: the server is authoritative, the client replays |
| Painting, input translation, input methods, clipboard, pickers | Client                                                |
| Fonts, appearance, key options (`wolf-config.yaml`)            | Client                                                |
| `runtime_user`, spell, user parsers, swap files                | Server                                                |
| A session's saved state                                        | Server's `wolf.sqlite`                                |
| Windows, tabs, frames, recent folders, command recency         | Client's `wolf.sqlite`                                |

Ranking runs on the client so that typing in a picker costs no round trip.

### Finding the runtime

A server started by `ssh` has no application to hand it paths. Today the front-ends supply them: `wolf-gnome`'s wrapper sets `WOLF_NVIM_BIN` and its siblings, `TabCore.swift` sets them from the bundle, and `bin/wolf` is deliberately unwrapped. The `wolf` binary must resolve the runtime itself: an exported variable first, then a default relative to its own resolved path. That revises the rule that core assumes no install layout ([wolf-core-decisions.md](wolf-core-decisions.md#terminal-sessions)), and the revision belongs to the binary and not to the library.

A session must survive an upgrade, and on macOS an upgrade replaces the bundle a running server loads Neovim's runtime files from. Servers should therefore run from a per-version copy outside the bundle, made on first use with a copy-on-write clone and removed once no server uses it. Nix store paths are immutable and in-use paths are garbage-collection roots, so Linux should need nothing. Spike 4 confirms both.

## Terminals in any pane

This part needs neither a server nor a protocol, and ships first on today's architecture. Nothing in it is redone later, because the terminal registry moves into the server with the rest of core.

**Lifetime.** A terminal lives until its shell exits, it is killed, or its session ends. Today a split terminal lives as long as its placeholder buffer, which is wiped when hidden. Every placeholder becomes one that hides, as the drawer's already is, and the wipe stops being the signal that hangs a terminal up.

**Showing and moving.** A new helper shows terminal `T` in window `W`. If `T` is visible in another window, that window first falls back to its alternate buffer, or to an empty one. The same rule guards the routes that bypass the helper, such as `:buffer` on a placeholder: a `BufWinEnter` check moves the terminal to the newest window. The rule replaces the spec's "sized by the most recently focused of its panes", which exists for a case this plan removes.

**The reason for one pane.** A pty has one size, so two panes of different sizes cannot both be right. Two clients on one session are the same problem and get the driver rule in [Several clients](#several-clients).

**The drawer.** The drawer window shows whichever terminal was put in it. Toggle Terminal reopens the terminal the drawer last showed when it is alive and hidden, and starts a new one otherwise. Show Terminal invoked with the drawer active puts the choice in the drawer. Moving the drawer's terminal to a pane closes the drawer.

**Commands.** New Terminal exists as `:terminal`. Show Terminal opens a picker of the session's terminals, by program, directory and whether a program is running. Kill Terminal hangs one up. Close Pane on a terminal pane closes the window and leaves the terminal hidden.

**A running program.** A terminal runs a program when the pty's foreground process group is not the shell's. The pickers show it, and ending a session checks it.

**Saved state.** A cold start restores visible terminal panes and an open drawer with fresh shells, as today. A hidden terminal is not in the tree and is not restored.

## Sessions

### Attach, detach and end

| Action                                               | Effect                                                                                     |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| New Tab, New Window                                  | An empty tab on a server that ends when its tab closes                                     |
| Open Folder                                          | Focus a tab already on the folder; else attach to its most recent session; else cold start |
| Close Tab, Close Window, Quit, `:q` on the last pane | Detach. Nothing is asked, because nothing is lost                                          |
| End Session, `:qa`, `:wqa`, `:xa`                    | Refuse on an unsaved buffer or a running program; else end the server                      |
| `:qa!`, a confirmed End Session                      | End the server                                                                             |
| A session ended from elsewhere                       | Its tab closes on every client                                                             |
| Launch                                               | Reattach each saved tab to its session, or cold start it                                   |

Open Folder keeps its three steps ([application-state.md](../specs/application-state.md#6-opening-a-folder)), with "attach to a running session" placed between focusing an open tab and restoring saved state. An empty tab keeps a server so that it has a Neovim to take its colours from, as today. Opening a folder in it either turns that server into the folder's session or replaces it with the folder's existing one.

The unsaved-changes refusal of [§9](../specs/application-state.md#9-closing-a-window-and-quitting) moves from closing and quitting to ending. Review finding C1, that Close and Quit can discard unsaved work while Neovim is busy, stops applying to close and quit and applies to End Session alone.

### Failures

| Failure                     | Effect                                                                 | Recovery                                               |
| --------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------ |
| The client quits or crashes | None on the session                                                    | The next launch reattaches                             |
| Neovim crashes              | The server marks it dead; terminals keep running                       | Restart from the overlay, as today                     |
| The server crashes          | Neovim exits and the shells are hung up; swap files keep unsaved edits | The client offers a cold start                         |
| The connection drops        | None on the session                                                    | An overlay, then automatic reattach                    |
| The machine restarts        | Every session is gone                                                  | Cold start                                             |
| The application is upgraded | Servers keep running the version that started them                     | Compatible: attach. Otherwise offer to end and restart |

A server crash is the new failure. A core panic today takes the whole application down, so the server is no worse placed. It should still catch a panic at its message loop where it can, since it holds the user's shells.

### Saved state

State splits by who owns it. The server writes its session's saved tab to a `session_state` table, keyed by session id, in its own machine's `wolf.sqlite`. It also writes `project_state` for its directory, which Open Folder reads when the directory has no session, running or saved. The client's `window_state` keeps windows, frames, each window's and tab's id and, per tab, a reference: the machine, the session id, the directory and a title to show while connecting.

Keeping the tab on the server is what makes two clients agree, and what lets a cold start restore the layout the last client left. Keeping it per session, and not only per directory, is what lets two tabs on one directory come back differently after a restart, as they do today.

A session id is durable. A terminal carries it as `WOLF_SESSION_ID`, which replaces the `WOLF_TAB_ID` of [cli-and-file-open.md](../specs/cli-and-file-open.md#3-tab-ids) §3: a shell outlives the tab that started it, and its session can have several tabs or none. Several servers write one database, which `db.rs` allows through its busy timeout and immediate transactions. Its heal of a corrupt file unlinks the database under every other live connection, a gotcha its README records, and c3 must settle that for many processes.

A session's row outlives its server and is deleted when the session ends. A session that lost its server, as in a restart, is therefore a saved session: it is listed, it keeps its id, and Open Folder cold-starts the directory's most recent one.

Existing state migrates in place: each saved tab becomes a `session_state` row with a new id, and its `window_state` entry becomes a reference.

### The `wolf` command

The application keeps its listener for requests from outside any session: Finder, GNOME Files and `wolf` in another terminal. A `wolf FILE` typed in a session's terminal goes to that session's server instead, found through `WOLF_SESSION_ID`. The server places the file with its own pane model, and `--wait` waits in the server, where the wait registry already lives.

`wolf DIR` and a bare `wolf` in a session's terminal go to the application's listener on the same machine. A remote session has none there, so they fail with a message, which is the agreed scope. The commands that manage sessions, windows and tabs are in [The command line](#the-command-line).

## Remote

**Transport.** Wolf runs the system `ssh` with its own control socket, so one authenticated connection per machine carries every channel and the user's `~/.ssh/config` applies. `BatchMode` is set, so a connection that would prompt fails with ssh's own message. Keep-alive options detect a dead link.

**Two remote commands.** `wolf internal-broker` speaks on stdio and answers the questions a local client answers by reading the socket directory: list sessions, find or create one for a directory, end one, and check that a typed path is a directory. `wolf internal-attach --session ID` relays stdio to that session's socket. Each is a channel on the control connection, so attaching a second session does not authenticate again.

The stdio relay is preferred to ssh's own socket forwarding, which a hardened `sshd` may refuse. An ssh library is rejected for the reason core prefers `rg` as a subprocess, and because the system client is what reads the user's configuration.

**Finding `wolf`.** A non-interactive ssh command gets a minimal `PATH`, which on macOS lacks `/usr/local/bin` and on a Nix machine can lack the user's profile. The remote command therefore runs through the user's login shell, with a per-machine override for the path in `wolf-config.yaml`. Spike 5 checks this on both platforms.

**The interface.** Open Remote Folder takes a machine name and a path. Recent folders carry the machine. The titlebar or tab title shows the machine, and nothing else differs. In a remote tab, Open and Save As take a typed path, Open in Browser is absent, and a file dropped from the local machine is refused.

**Preview images.** Both front-ends load a preview with a `file://` base today, so images come from the local disk. A remote session's images are on the other machine. Each front-end registers a URL scheme whose handler asks the server for the file, and the server answers under the traversal guard the browser preview already applies. Local sessions use the scheme too, which also takes `file://` access away from a previewed document.

**Disconnects.** A dropped link shows an overlay like the crash overlay, retries with a backoff, and reattaches with a fresh snapshot. Nothing in the session noticed.

**Latency.** A keystroke costs one round trip, with no local prediction. Ranking in a picker is local. A terminal under heavy output stays responsive because frames are latest-wins. What remains is the blocking requests, which the audit in group B reduces.

**Trust.** Nothing listens on a network port. A session's socket is mode `0600` in a `0700` directory, so reaching a server means being that user, locally or through ssh. Review finding S1, a file name that becomes an Ex command, should be fixed before remote ships, since a remote path is typed text.

**macOS as the remote machine.** A server started from an ssh login runs in that login's security context. It has the file access macOS grants remote logins, and its shells cannot reach the pasteboard or `open` a window. A session started that way and later attached locally keeps those limits. Spike 3 measures what they are.

## Several clients

A server accepts any number of clients from its first delivery. What changes between deliveries is what a client that is not the driver shows.

**The driver.** A client becomes the driver when its window becomes active or it sends input. The new driver sends its pane sizes and its appearance. The others stop sending sizes and paint the session at the driver's sizes, clipped or padded, which is what the terminal spec already says of one terminal in two panes.

**Before the mirror delivery**, a client that is not the driver shows a veil with a button to take the session back. That is the take-over model, and it is correct on its own. The mirror delivery replaces the veil with live painting.

**Shared and local.** The layout, focus, zoom, drawer, sidebar state, command line, completion menu and messages are the session's and appear on every client. Pickers, the palette, tree expansion, preview scroll, the crash overlay and font size are each client's own.

**Layout operations.** A divider drag is applied locally at once and sent to the server, which broadcasts the new layout. A client ignores a broadcast older than its own latest operation, so a drag does not fight its echo.

**Pointer positions.** Terminal mouse and scroll events arrive in pixels and are converted at the cell size of the last resize. With two clients of different cell sizes, each event must carry the sender's cell size.

**Divergence.** The replica is correct only if both sides fold identically. In debug builds the server sends a hash of its snapshot at intervals, and a client that disagrees logs it and resynchronizes.

## The command line

`wolf` becomes the way to script sessions, windows and tabs. `wolf [--wait] PATH` stays as [cli-and-file-open.md](../specs/cli-and-file-open.md#1-the-command) has it, because that form is what people expect of an editor. Every other command follows one grammar.

### Grammar

```text
wolf [FLAGS] [PATH]
wolf VERB-NOUN [FLAGS]
wolf [VERB-NOUN] help
```

- **Parameters are flags.** Nothing bare follows a subcommand, so `wolf get-tab ID` is refused. Each flag has a long form and a one-letter form, and a letter means one thing in every command, so `--force` is `-F` beside `-f` for `--file`.
- **`help`** is the one bare word. It is valid after `wolf` or after any subcommand, and always prints help.
- **Global flags** are accepted by every command: `--help` (`-h`), `--output json|text` (`-o`, `text` when absent) and `--host MACHINE` (`-H`).
- **Reserved words.** Every verb joined to every noun, singular or plural, is either a command or a usage error, so a mistyped `wolf list-tab` does not open a new file of that name. `wolf ./list-tabs` opens the file.

### Ids

Session, window and tab ids are version-4 UUIDs, always written in full: no command accepts a prefix. They must be unique across machines, because a session server lists the tabs attached to it and those come from several applications.

Tab ids exist today but are random per launch, and windows have none. Both are saved in the window state, so a restored window or tab keeps its id, as does a tab moved to another window. The spec's reason for never saving a tab id, a stale `WOLF_TAB_ID` in a shell that outlived its tab, goes away with `WOLF_SESSION_ID`. A client's hello carries its tab id and its machine's name, which is what `get-session` reports.

`--session` defaults to `WOLF_SESSION_ID` when the command runs in a Wolf terminal. `--window` and `--tab` never default on a command that acts on an existing window or tab, because outside a Wolf terminal nothing says which one is meant.

### Commands

| Command          | Flags                              | Effect                                                            |
| ---------------- | ---------------------------------- | ----------------------------------------------------------------- |
| `list-sessions`  |                                    | The machine's sessions, running or saved, with their directories  |
| `new-session`    | `--dir`                            | A new session with no window or tab, whatever the directory has   |
| `get-session`    | `--session`                        | Its directory, unsaved files, running programs, and attached tabs |
| `delete-session` | `--session`, `--force`             | End the session                                                   |
| `list-windows`   |                                    | Every window, frontmost first                                     |
| `get-window`     | `--window`                         | Frontmost, focused, and its tabs with the active one marked       |
| `new-window`     | `--session` or `--dir`             | A window with one tab, empty or attached                          |
| `close-window`   | `--window`                         | Close Window                                                      |
| `focus-window`   | `--window`                         | Raise the window and make it active                               |
| `list-tabs`      | `--window`                         | Every tab, or one window's                                        |
| `get-tab`        | `--tab`                            | Its session if it has one, its window, and whether it is active   |
| `new-tab`        | `--window`, `--session` or `--dir` | A tab in the named window, or else the most recently active one   |
| `close-tab`      | `--tab`                            | Close Tab                                                         |
| `focus-tab`      | `--tab`, `--no-focus-window`       | Select the tab and focus its window, unless told not to           |
| `open-file`      | `--file`, `--wait`                 | What `wolf [--wait] PATH` does                                    |

**Attaching.** `--session` attaches to that session. `--dir` attaches to the directory's most recently used session, or cold-starts one, as Open Folder does. Neither focuses a tab already open on the session, since the command asked for a new one, so one application can hold two tabs on a session, which the server sees as two clients. An empty tab has no session: `get-tab` reports none, and `list-sessions` omits its server.

**Deleting.** `delete-session` refuses on an unsaved file, a running program or an attached tab. `--force` overrides all three and closes the attached tabs. The third check is the command's own, since End Session and `:qa` come from a tab. A tab closed a moment ago can still count as attached until its detach arrives, so the refusal names the tabs.

**Saved sessions.** `list-sessions` also lists a session whose server is gone and whose saved state remains, with `running` false. Attaching to one cold-starts it under the same id, and `delete-session` on one removes the saved state. The session picker shows the same list.

**Frontmost and focused.** A window is frontmost when it is first in Wolf's own stacking order, which the state spec calls the active window. Exactly one is, whatever application is in front. A window is focused when it holds the keyboard now, so none is while another application is in front, as when the command is typed in another terminal. Reporting both lets a script find the window to name.

**Reading focus.** On macOS a window is focused when the application is active and the window is main, the rule `TabFocusSeam` applies so that a picker panel changes nothing. On GNOME it is `GtkWindow`'s `is-active`, which `window.rs` already watches. GTK 4 sets that from `wl_keyboard` enter and leave, so Mutter, niri and wlroots compositors need no code of their own. The xdg `activated` state would not do: niri keeps it on the windows of unfocused workspaces, and sway sets it on every view of a focused container.

Each front-end tells core the focused window on every change, through a setter beside `submit` that saves nothing. The reading of GTK and the compositors comes from their sources and has not been run, so spike 7 checks it.

**Asking for focus.** A Wayland client cannot raise itself, so `focus-window` and `focus-tab` make a request the compositor may decline, as `Coordinator::raise` records. `wolf` should pass on an `XDG_ACTIVATION_TOKEN` it was started with, which is how a launcher hands over the right to take focus. The command reports that it asked, and a script reads `focused` to learn whether focus arrived.

### Where a command goes

- **Session commands** are answered by `wolf` itself, which reads the socket directory and asks the servers. No application need run, which makes them usable on a machine with no desktop. With `--host`, `wolf` asks `internal-broker` on that machine, over the application's control connection when one is open.
- **Window and tab commands** go to the application's listener on the machine that runs the command. They are never relayed through a session to its clients, so they fail in a remote session's terminal. `--host` is refused on those that name only local things, such as `focus-tab`.
- **With `--host`, `new-window`, `new-tab`, `open-file` and `wolf PATH`** go to the local application with the machine's name, and it attaches as Open Remote Folder does. A relative path then resolves against the remote home directory, as `scp`'s does. The local working directory means nothing there, and the local shell has already expanded `~` to the local home.
- **Launching.** `new-window`, `new-tab` and `open-file` launch the application as `wolf PATH` does today. `list-` and `get-` never launch it and report no windows, and `close-` and `focus-` fail.

The listener takes one kind of request today. It becomes a request-and-reply protocol: a request names a command, and the reply carries a result or an error. Core answers `list-` and `get-` from the window state the front-end last gave `AppStateStore::submit`, once that tree carries ids. Only `new-`, `close-` and `focus-` reach a front-end, as typed requests on the queue open requests use today.

That holds only if each front-end submits on every window and tab change, which f3 checks.

### Output

- **Text** is for people and is not a contract. A `new-` command prints the new id, `list-` and `get-` print lines, and the rest print nothing.
- **JSON** is a contract that changes only by adding keys. It is one object, printed on every success and every failure and indented by two spaces. Every key is always present, with `false` or `null` where a value is absent.
- **Exit status** is `0` on success, `1` when a check refuses or an id names nothing, and `2` for a usage error or an application or machine that cannot be reached. A JSON failure is an `error` object with a `code` and a `message`, and a refused `delete-session` adds what refused it.

The JSON keys of each command:

- `list-sessions`: `sessions`, rows of `id`, `dir` and `running`.
- `get-session`: `id`, `dir`, `running`, `unsaved`, `programs`, and `tabs`, rows of `id`, `remote` and `machine`.
- `new-session`, `delete-session`: `session`.
- `list-windows`: `windows`, rows of `id`, `frontmost` and `focused`.
- `get-window`: `id`, `frontmost`, `focused`, and `tabs`, rows of `id` and `active`.
- `list-tabs`: `tabs`, rows of `id`.
- `get-tab`: `id`, `session`, `window` and `active`.
- `new-window`, `new-tab`, `open-file`: `session`, `window` and `tab`.
- `close-window`, `focus-window`: `window`.
- `close-tab`, `focus-tab`: `window` and `tab`.

`window` and `tab` name the local application's tab on the session. They are `null` when there is none, as when `open-file` runs in a session's terminal on a machine with no desktop.

## The cleanup and the review

**The queued cleanup.** Tasks t08 and t09 split `PaneContainerView.swift` and `pane_view.rs` by concern. Group B below moves much of what those files hold into core. The splits are still worth running first: they are moves, group A edits both files before group B, and a file per concern makes it plain what group B takes.

**Review items this plan needs.**

| Item                                                | Role here                                                                       |
| --------------------------------------------------- | ------------------------------------------------------------------------------- |
| A5, one pane model                                  | Required. The server cannot share a layout that each front-end owns             |
| A2, front-end knowledge core should hold            | Required for the preview cluster and the restore rules                          |
| A4, split `redraw.rs` into decode, fold and effects | Required. The client runs the fold without the effects                          |
| A8, delete the multi-tabpage model                  | Wanted first. It removes several methods and two input events from the protocol |
| S1, file names as Ex commands                       | Before remote                                                                   |

**Review items this plan changes.**

- **A3, process-wide services.** Superseded. A session is a process, so sessions cannot share a watcher or a listing in memory. The three small steps of P1 matter more than before, since each server is a process: two runtime workers, a raised descriptor limit, and one database connection for the three stores.
- **A1, published editor frames.** Still worth doing, and local to the client. It is not a prerequisite, and the wire does not use it.
- **C3 and C4, restore rules that differ by platform.** Resolved by group B, since one pane model restores for both.
- **P5, per-tab work serial on the main thread.** Attaching is asynchronous, so a launch with many tabs stops blocking on each in turn.

## Deliveries

Each delivery leaves the gates green on both platforms and is sized as one regina task. Sizes are relative.

### A. Terminals in any pane

| Id  | Delivery                                                                                                                     | Size   |
| --- | ---------------------------------------------------------------------------------------------------------------------------- | ------ |
| a1  | Core and `init.lua`: lifetime, show and move, the guard, kill, the drawer slot, the running-program query, the terminal list | Medium |
| a2  | macOS: the picker, the three commands, the bridge                                                                            | Medium |
| a3  | GNOME: the same                                                                                                              | Medium |

a1 also rewrites the terminal spec's lifetime, drawer and restore sections.

### B. Core owns the pane model

| Id  | Delivery                                                                                                                 | Size   |
| --- | ------------------------------------------------------------------------------------------------------------------------ | ------ |
| b1  | Delete the multi-tabpage model                                                                                           | Small  |
| b2  | Split `redraw.rs` into decode, a pure fold and effects                                                                   | Medium |
| b3  | The pane model in core, publishing a layout and taking operations                                                        | Large  |
| b4  | macOS renders the published layout                                                                                       | Large  |
| b5  | GNOME renders the published layout                                                                                       | Large  |
| b6  | Core captures and writes the saved tab; the front-ends stop gathering it                                                 | Medium |
| b7  | Preview as a push: the head once, the body per change, links classified in core, the image URL scheme on both front-ends | Large  |
| b8  | The blocking-call audit                                                                                                  | Medium |

b3 covers the tree, bindings, focus, zoom, the drawer, intents, restore as an explicit state machine, restart rebinding, and the other-pane and file-open targets. Its tests are headless, on a real Neovim.

b8 sorts the blocking methods into three classes. Those whose answer the snapshot already carries read the replica, and `full_width_for_win` is a candidate. Those on a hot path, `resize_grid` and `set_background`, become fire-and-forget. The rest stay requests, being one per user action.

Group B is the largest part of the plan and the riskiest, because it rewrites the glue the review found untested on both platforms. It is done in process, before any server exists, so that a regression is a pane bug and not a protocol bug.

### C. The session server, on one machine

| Id  | Delivery                                                                                                                    | Size   |
| --- | --------------------------------------------------------------------------------------------------------------------------- | ------ |
| c1  | The protocol module, the client replica, and one API both the in-process core and the client satisfy                        | Large  |
| c2  | `wolf internal-server`: the daemon, the socket directory, find-or-create, the hello, end, saved state, runtime resolution   | Large  |
| c3  | The state model and its migration                                                                                           | Medium |
| c4  | macOS on the client: attach and detach, the overlays, the session picker, End Session, Open Folder, launch                  | Large  |
| c5  | GNOME: the same                                                                                                             | Large  |
| c6  | `WOLF_SESSION_ID`, `wolf` inside a session, the session commands, and `--session` and `--dir` on `new-window` and `new-tab` | Medium |
| c7  | The latency benchmark in the gates; remove the in-process mode from both applications                                       | Small  |

c2 includes the per-version copy on macOS and a package with no GTK.

### D. Remote

| Id  | Delivery                                                                                                               | Size   |
| --- | ---------------------------------------------------------------------------------------------------------------------- | ------ |
| d1  | The ssh transport, `internal-broker` and `internal-attach`, the login-shell lookup, the version check                  | Medium |
| d2  | macOS: Open Remote Folder, typed paths for Open and Save As, titles, the disconnect overlay, recents with a machine    | Medium |
| d3  | GNOME: the same                                                                                                        | Medium |
| d4  | Parity checks: tree, search and preview images on a machine with no desktop, and a manual run with a Mac as the remote | Small  |
| d5  | `--host` on the command line, for session commands and for the commands that open                                      | Small  |

### E. Live mirror

| Id  | Delivery                                                                                         | Size   |
| --- | ------------------------------------------------------------------------------------------------ | ------ |
| e1  | The server: the driver rule, per-client resynchronization, command routing, the divergence check | Medium |
| e2  | macOS: paint at the driver's sizes, claim on activation and input, the layout echo rule          | Medium |
| e3  | GNOME: the same                                                                                  | Medium |

### F. The command line

| Id  | Delivery                                                                                                                   | Size   |
| --- | -------------------------------------------------------------------------------------------------------------------------- | ------ |
| f1  | Window and tab ids: UUIDs saved in the window state and kept across a relaunch, on both front-ends                         | Small  |
| f2  | `wolf`: the grammar, `help`, reserved words, both outputs, exit statuses, `open-file`, the listener's requests and replies | Medium |
| f3  | `list-` and `get-` for windows and tabs, answered in core, with the focus setter; `new-`, `close-` and `focus-` on macOS   | Medium |
| f4  | GNOME: the focus setter, `new-`, `close-` and `focus-`, the activation token                                               | Small  |

Group F needs no server. It touches each front-end's window and tab code and not the pane files group B rewrites, so it can run beside A or B. Until c6, `new-window` and `new-tab` open empty tabs only. c6 adds the session commands and the two attaching flags, and d5 adds `--host`.

The order is A, B, C, D, E, with F beside A or B. A is useful alone. C delivers the first two scenarios, D the remote one, and E the last.

### Tests

Core's tests keep constructing a `WolfCore` directly, since that is what a server wraps. c1 adds a mode that runs the same tests through a real server process and its socket, with a real Neovim, as [`CLAUDE.md`](../CLAUDE.md) asks. A test starts its server in the foreground as a child, under the throwaway `WOLF_STATE_DIR` every test binary already has, so no daemon outlives a test run.

Remote tests point a `WOLF_SSH_BIN` override at a stand-in that runs the remote command on the same machine. That exercises the broker, the relay and the reconnect path without an `sshd` in the gates. One manual run in each direction between the Mac and the Linux machine covers the real client.

The command line's grammar, its JSON and its `list-` and `get-` answers are tested in core with no display, against a stand-in for the application's side of the listener. Session commands run against real servers. `new-`, `close-` and `focus-` need a running application and get a manual pass on each platform.

## Spikes

Each is a measurement to take before the delivery that depends on it.

1. **The local hop.** Keystroke to flush at the client, in process and through a server. Before c1. The budget it sets becomes c7's gate.
2. **Daemon survival.** A server outliving the application's quit, and an ssh logout, on both platforms. On Linux this includes a machine with `KillUserProcesses` set. Before c2.
3. **macOS privacy prompts.** Which process a file-access prompt names for a server started by the application, and what a server started by ssh can read. Before c2.
4. **Upgrade under a running server.** Replacing the bundle on macOS, and a Nix garbage collection on Linux. Before c2.
5. **The remote `PATH`.** Finding `wolf` through a login shell from a non-interactive ssh command, for zsh, bash and fish. Before d1.
6. **Channel reuse.** The time to open a second channel on the control connection. Before d1.
7. **Focus on Wayland.** What `is-active` reads, and whether a requested focus arrives, on Mutter, niri and sway, with the command run from a compositor key binding. The cases are Wolf focused, another application focused, Wolf on another workspace, a launcher holding the keyboard, and a Wolf popover open. Before f4.

## Open questions

- **A server with no client and no work.** Nothing reaps a session. A list that shows age and running programs may be enough, or an idle session may need marking.
- **Compression.** Redraw traffic compresses well, and ssh's compression costs time on a fast link. The plan leaves it to the user's ssh configuration.
- **Search results at scale.** A re-walk resends a session's whole file listing. That is a few megabytes for a large project over a remote link, and may need a delta.

## Specs and docs to write

- A new `specs/sessions.md`: the server, the registry, the protocol's contract, attach and end, the driver, and remote.
- [`application-state.md`](../specs/application-state.md): the state split, sections 4 to 6, and section 9's move to End Session.
- [`terminal-panes.md`](../specs/terminal-panes.md): lifetime, the one-pane rule, the drawer, restore, and what a Neovim crash does.
- A new `specs/wolf-command.md`: the grammar, each command, its JSON keys and the exit statuses.
- [`cli-and-file-open.md`](../specs/cli-and-file-open.md): `WOLF_SESSION_ID` and the saved ids in section 3, the in-session route, and the listener's requests and replies.
- [`architecture.md`](../specs/architecture.md): a client component, the contract as the client presents it, and the pane model as core's.
- [`wolf-core-decisions.md`](wolf-core-decisions.md): the install-layout revision and the decisions each delivery makes.
