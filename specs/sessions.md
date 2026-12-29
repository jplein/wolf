# Sessions

A session is everything a tab holds: one Neovim, its terminals, its pane layout and one working directory. A session server owns the session's core and serves it to clients; a client shows the session. A session has none, one or several clients, and a client may run on another machine than its server.

"Session" also names a terminal session and the snapshot-and-wake pattern elsewhere in this repository. Here it names the tab-level unit alone, and a core terminal is a terminal.

The code is [`crates/wolf-core/src/session/`](../crates/wolf-core/src/session/README.md): the protocol; an in-process server endpoint, `SessionServer`; the registry of the sessions' sockets; `SessionDaemon`, which serves a session on its socket for `wolf internal-server`; the saved-state store, `SessionStore`; `Unattached`, a connection that attaches nothing, for the `wolf` command; the client, `SessionClient`; and `remote::Remote`, a client's channels to another machine, with `remote::Remotes`, which keeps one per machine.

Both `WolfCore` and `SessionClient` satisfy `CoreApi`: a front-end drives a session through its client, and core's tests drive a `WolfCore` through the same calls.

## Why the editor goes through the server

A client reaches Neovim only through its session's server, for these reasons.

1. **Routing.** Neovim merges every client's input into one queue, so it cannot say whose key raised a command such as the file picker. The server can, and sends the command to that client alone.
2. **The layout is session state.** The pane tree sits in the server beside Neovim, which applies split intents and closes to it, and a client that attaches later receives the tree. No client can rebuild a tree from a running Neovim.
3. **Ordering.** Core's ordering rules span Neovim and the terminals: a terminal bind queued behind earlier opens, the `wolf_barrier` request, and the input pump holding typing behind a stalled call. They hold because one process orders both sides.
4. **One supervisor.** Liveness, crash detection and restart stay in the server, and a restart serves every client.

The cost is one socket hop each way and a second fold of each redraw batch, in the client's replica. The `local_hop` example measures it, and the session directory's decisions file records the figures.

## The connection

Each client has one stream per session, which carries everything below in both directions. A server process listens on its session's socket ([The registry](#the-registry)) and hands its endpoint each connection it accepts, as `SessionServer::connect` hands it one end of a socket pair.

A frame is a 4-byte big-endian unsigned length `N`, then `N` bytes holding one msgpack value. A reader refuses a length over `MAX_FRAME` before it reads or allocates the body.

A message is a msgpack array of two: its name, a string, and its body. A redraw record carries Neovim's arguments untouched. Every other body is a serde value in msgpack, whose maps are keyed by field name, an integer key as its decimal string, and in which a float that is not finite is nil.

## The frozen messages

These messages keep their names and bodies across every protocol version, so any client can identify and end any server. Each body is a map; an encoder writes its keys in ascending byte order, which a decoder does not rely on, and a decoder ignores a key it does not know and reads a missing optional key as nil.

| Message                | Name    | Body                                                                                                                                                    |
| ---------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Client's hello         | `hello` | `machine` (string), `protocol` (unsigned), `tab` (a tab ID string, or nil)                                                                              |
| Server's answer        | `hello` | `clients` (array of maps of `machine` and `tab`), `dir` (string), `programs` (array of strings), `protocol` (unsigned), `session` (a session ID string) |
| End                    | `end`   | `force` (boolean)                                                                                                                                       |
| Server's answer to end | `ended` | `ended`, `programs`, `unsaved`, `waiting`                                                                                                               |

A client's first message is its hello, and the server answers it with its own version, `PROTOCOL_VERSION`. When the versions match, the server goes on to attach the client. When they differ, it attaches nothing, answers `end` as [the server endpoint](#the-server-endpoint) says and the messages of [an unattached connection](#unattached-connections), and closes the connection on any other message. No server speaks version 0, so a hello of version 0 is answered and attaches nothing.

The answer's `dir` is the session's configured working directory, canonical, `clients` the clients attached when it answered, and `programs` the program each terminal runs in its foreground other than its shell. A program is named by the basename of the path its terminal's foreground process group leader was executed by, which Linux cuts to 15 bytes, else by the terminal's own program when that cannot be read.

`session::identify` sends a hello of version 0 and returns the answer. `session::end_session` sends the same hello and `end`, reads past every other message, and returns `ended`, so it attaches nothing and claims no [driver](#the-driver).

A server answers a refused `end` to its sender alone. When the session ends, by `end`, `kill` or a quit in its Neovim ([Ending from Neovim](#ending-from-neovim)), it sends `ended` to every attached client before it closes the connections, so a client tells a session that ended from a connection that dropped.

## The traffic

| Traffic                     | Direction        | Messages                                  | Delivery                                                                    |
| --------------------------- | ---------------- | ----------------------------------------- | --------------------------------------------------------------------------- |
| Editor events               | server to client | `attach`, `resync`, `editor`, `published` | Every notification the fold applies, in order, as Neovim sent it            |
| Terminal frames             | server to client | `frame`, `frame_gone`                     | The newest frame only, with the rows changed since the last sent            |
| Session state               | server to client | `state`                                   | Replaced whole on each change                                               |
| Input and layout operations | client to server | `op`                                      | Ordered, fire-and-forget                                                    |
| Requests                    | client to server | `request`, answered by `reply`            | A reply each, with the neutral fallback on timeout                          |
| Searches                    | server to client | `file_search`, `search`                   | What each search the client started changed since the last update, in order |

The server also sends `commands`, the commands its core queues, to the driver alone ([The driver](#the-driver)), `wait_ended`, the end of a wait a client handed it, `driver`, and `digest` ([Divergence](#divergence)). A client also sends `drive`, `end_search` and `resync`.

### Editor events

At attach the server sends `attach`: its fold's state and its published snapshot, taken between two notifications, with the fold's size, Neovim's tracked working directory and the session state. From then on it sends an `editor` record of each notification its fold applies: a `redraw` notification's arguments as Neovim sent them, so a scroll stays one `grid_scroll`, and any other notification as core decoded it, its paths already canonical. A record also carries what the fold took from outside it: a respawn reset and a toast dismissal before the event, and the dismissal its publish took.

A change made to the published snapshot outside the fold, a toast dismissal, a respawn reset, a body pushed for a page or a unit table Neovim took, is sent as `published` under the lock that makes it, so the stream holds the published snapshot's changes in the order they were made. The client folds each record with the same pure fold and publishes with the same code, so its replica's fold state and published snapshot are the server's, `generation` aside: the `in_place` entries the fold takes from `wolf_windows`, the bodies a publish drops and the body each frame names included.

Editor events cannot be skipped. When the records and published changes queued for a client pass the server's backlog bound, `ServerOptions::backlog`, it drops them and sends a `resync`, `attach`'s body taken anew, ahead of everything else still queued for that client but the answer to its hello and its `attach`, which a resync never precedes. The attach and the resync are one procedure. A client that sends `resync` is sent one the same way, and no other client is.

### Divergence

A server sends each attached client `digest` every `ServerOptions::digest`, which is `DIGEST_INTERVAL` by default in a build with debug assertions and unset otherwise. Its body is the 64-bit `FNV-1a` hash of the JSON of the fold state, then of the published snapshot, each without `generation` and with its map keys in order. It is queued under the fold lock and the published snapshot's read guard, as an editor record is, so it follows every record and published change the two hold.

A client hashes its replica's fold state and published snapshot the same way when it takes a `digest`. When the two hashes differ it logs both, counts the divergence in `SessionClient::divergences` and sends `resync`, and it checks no `digest` until a resync arrives.

### Terminal frames

The server keeps the version of each terminal's frame it last sent each client. Each time the client can take more, it sends a `frame` of every terminal whose frame is newer: the frame's fields, with only the rows whose version is past the one sent, or every row after a resize. A frame never waits in a queue, so a flood of output costs the link one frame at a time, and `frame_gone` follows once a terminal has no frame.

### Session state

The pane layout with each edit pane's mode, the liveness and restart generation, the drawer's terminal, the running terminals and their names, every pane's navigation history and the saved tab are sent whole as `state` whenever they differ from what was last sent. The client answers its accessors of each from the last state it took, and its layout as [the layout echo](#the-layout-echo) says.

### Operations

An `op` is one call of a `CoreApi` method that returns nothing and blocks on nothing: input, focus and resizes, a `pane_op` of `SetArea`, the navigation-history moves, the terminal input, focus, size and visibility calls, the preview scroll and a held view, and the starts of the file and content searches, which return a handle at once ([Searches](#searches)). The server applies operations in the order they arrive, behind every earlier operation and request of the same client.

A terminal's `terminal_mouse` and `terminal_scroll` operations carry the cell size, in pixels, that the client last gave that terminal through `resize_terminal`, or zero when it gave none, and `terminal_scroll_to`, whose offset names a row of the scrollback and no pointer, carries none. The server's core reads the pointer's position at that cell size, so the event lands on the cell its sender showed under the pointer, whichever client sized the terminal last.

The server keeps each attached client's last `set_terminal_shown` of each terminal and shows the terminal while any of them shows it. It leaves a terminal that no attached client has sent one of as it is, and drops a client's at its detach, so a client whose tab hides a terminal stops no other client's frames.

### Requests

A `request` is a call that answers, or one that must be applied before its caller goes on, such as a `pane_op` other than `SetArea`. The server runs the `WolfCore` method of its name, with that method's own budget and fallback, so a wedged Neovim or one waiting on the user answers as it does in process. It then sends the session state if it changed, then the terminal frames newer than those sent, then the `reply`; every record tapped before the call returned precedes the reply.

`toggle_edit_in_place` and `is_edit_in_place_active` are requests, which the server's core answers from its pane model and the edit-in-place setting of the machine it runs on ([application-state.md §1](application-state.md#1-storage)).

The client blocks the calling thread for the reply up to `ClientOptions::request_timeout`, but for a resize it echoes ([The layout echo](#the-layout-echo)). A timeout, a lost connection or a value that does not decode answers the fallback the `WolfCore` method gives on an error, and a late reply is dropped. A method that returns nothing returns once the server applied it, but for a resize, which returns at once, and `restart_nvim`'s error is `SessionError::Remote`.

### Searches

A client starts a file or content search with an operation of the method's name, carrying an ID it gives the search in place of the wake. The server starts its core's search of that name, rooted at its Neovim's working directory, a file search seeded with its machine's recent files. It sends `file_search` or `search` under the ID at once and each time the search publishes.

A content search's update carries the matches past those last sent, with `complete`, `truncated` and its `error`. A file search's update carries the changes to its list since the last update, in order, with `complete` and `truncated`, and the ranks of its recently-opened entries, each by the entry's position in the list, when they differ from those last sent. A change holds the positions, in the list before it, of the entries it removes, and the entries it adds, each placed by the list's path order ([Project files §5](project-files.md#5-one-list-for-the-picker-and-the-sidebar)).

The first listing's batches are additions, the first of them holding the recent-files seed. A re-list sends the files it removed and added against the current list, so a re-list of the same files sends no change, and only the ranks when they differ.

The server splits a file search's update whose frame would pass `ServerOptions::search_frame` bytes, which is never more than `MAX_FRAME`, across `file_search` messages, each but the last marked `more`, and cuts a change too large for one message into changes applied in order. The client holds the changes of a message marked `more` and applies them with those of the message that ends the update, so no list makes a frame past `MAX_FRAME`, and no reader sees part of an update.

The client applies each update in order, so its list equals the server's after each one, builds a file search's tree index from its list, and fires the wake it was handed. Dropping or cancelling the client's handle sends `end_search`, which ends the server's search, and a connection's end ends each of its searches.

### The driver

The driver is the attached client that last attached, sent `drive` or sent input, and when it detaches, the remaining client that did one of these last becomes the driver. Input is a key, text, a paste, or a mouse or scroll event, for Neovim, a terminal or a page that edits in place. The server makes the sender of input the driver before it applies the input, so a command it raises, such as the file picker's, reaches the client that typed it. An `end` claims nothing, and neither does a connection whose hello attached nothing.

The server sends `driver` with `true` to a client that becomes the driver and with `false` to one that stops being it, and a client reads itself the driver until told otherwise.

The session takes its sizes and appearance from the driver: the server drops those another client sends, by `resize`, `resize_grid`, `resize_terminal`, `set_background`, a `pane_op` of `SetArea` or the matching `send_input` event. A client keeps the last of each its front-end gave it, sends each while it drives, and sends them again as it becomes the driver, those of closed grids and ended terminals aside, before it reads itself the driver.

The server drops a page's view, the `send_input` of a `PageView`, from a client that does not drive too, since a page sends its view with no act of the user's, which must not take the drive. A client keeps no view to send again as it becomes the driver, so Neovim holds the view the last driver's page sent until the new driver's page sends one ([The slice](edit-in-place.md#the-slice)).

A page's answer about the text of its raw-markup blocks, the `send_input` of a `RawText`, claims nothing and is applied from any client, so the client's page answers and the server's core holds the text, the first answer for a block's text standing ([Front-ends](raw-markup-text.md#front-ends)).

A tab whose client does not drive paints the session at the driver's sizes, clipped or padded, and its client sends `drive` when the tab gains focus, its window main in the active application on macOS and active on GNOME.

## The client

`SessionClient::connect` sends the hello, reads the answer and the attach, and starts a reader thread that applies everything the server sends and fires the front-end's wake as an in-process core does. It fails with `SessionError::Version` when the server speaks another version. It ignores `SIGPIPE` for the process, as `WolfCore::start` does, so a write to a server that has gone fails rather than kills the host.

| Route                    | Methods                                                                                                                                                                                                          |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The replica              | `read_snapshot` and the reads of it, `window_cursor`, `open_files`, `preview_body`, `preview_page`, `pane_status`, `display_path`, and `live_cwd` from the records                                               |
| The session state        | `restart_generation`, `liveness`, `pane_layout`, `sync_panes`, `drawer_terminal`, `live_terminals`, the navigation-history reads, `saved_tab`                                                                    |
| Terminal frames          | `terminal_frame`                                                                                                                                                                                                 |
| Queues                   | `drain_commands`; `drain_intents` answers none and `has_pending_intents` `false`, since the server's pane model takes every intent                                                                               |
| The client's own machine | `recent_dirs`, `record_recent_dir`, `command_mru`                                                                                                                                                                |
| Searches                 | `start_file_search`, `start_search`, an operation each, then the server's updates ([Searches](#searches))                                                                                                        |
| Operations               | Every method that returns nothing and blocks on nothing                                                                                                                                                          |
| Requests                 | Every blocking query, `mru_recent`, `preview_asset`, the terminal opens and binds, `terminal_list`, `rename_terminal`, the restart calls, the pane-model calls but `SetArea` and the saved-tab calls, and `kill` |
| `end`, forced            | `shutdown`, which is `Ok` when the server has already gone                                                                                                                                                       |

A terminal pane's `pane_status` names the terminal by the session state's names, or by the program its frame reports while the state names no such terminal. `sync_panes` answers whether the layout the client presents differs from what its last call saw.

The recent folders and the command palette's recency are the client's own machine's, by the functions `WolfCore`'s methods use, and a front-end's tab on another machine's session records a folder it opens with that machine ([application-state.md §1](application-state.md#1-storage)). The searches, the recent files and the preview's images are the server's machine's. `preview_asset`'s answer carries the image's bytes as one msgpack binary beside its `mime`, not as a serde body.

The client holds each wait it is handed under an id of its own and sends the id; the server holds a wait that ends by sending `wait_ended`, and that counts as connected while the client is attached. `save_tab_to` makes the server's core carry the given tab ID, and the client posts the session state's tab to its own store whenever it changes, under that ID, which it sets as the tab's `id`, since the server's core carries the ID of the client that set it last. It forgets the tab there on `shutdown`, `kill` and `detach`.

For a client of a server it does not own, a daemon's, `set_session_id` does nothing, and `session_id` answers the hello's `session`, since the client's terminals are its server's, which carry their session's ID. A client that `start_in_process` started owns its server, so its `set_session_id` gives that server's core the ID, which its `session_id` then answers: the terminals of a tab whose server runs inside its application carry the session the tab is saved under ([cli-and-file-open.md §3](cli-and-file-open.md#wolf_session_id)).

`SessionClient::end` sends `end` on the client's own connection and returns the server's `ended`, and `detach` closes the connection, which leaves the session running. `ender` returns a `SessionEnder`, which does what `end` does from any thread, so a front-end can wait for the answer off its main thread. `ended` reads whether the server sent `ended` with `ended` true, and `connected` whether the connection stands. `is_driver` reads the last `driver` the server sent, and `take_driver` sends `drive`.

When the connection ends, the client's liveness is `Dead`, every pending request answers its fallback at once, every held wait answers `1`, and the front-end wakes. A read guard held across a request holds the replica's publish, and so the reply behind it, until the request times out.

A front-end closes the tab of a session that ended, and reattaches the tab of a connection that dropped to its session under the same tab ID, showing an overlay meanwhile and waiting before each attempt a delay that doubles up to a cap. It stops once no server runs the session, or after a bounded number of failed attempts, each front-end's own, and then offers Start Again, which starts the session under its ID when no server runs it and attaches the tab.

A tab on another machine's session asks that machine's broker whether a server runs it, and a machine that cannot be reached fails the attempt.

An attempt that meets a server of another protocol version is no dropped link, so the front-end does not retry it: it restarts the session once, as [Versions](#versions) gives, and offers Start Again when that opens no tab.

### The layout echo

A `pane_op` of `Resize` or `ResizeDrawer` changes the layout the client presents at once, as the pane model would over the pane area the client last gave, and goes to the server as a request the client does not wait for. Until the reply to its latest such request, the client keeps presenting its own layout and takes the rest of each `state`. At that reply, which follows the `state` the request caused, it presents the server's layout again, so a divider drag never fights its own echo, and another client's change shows once the drag's last resize is answered.

The layout's `version` rises by one from the attach's with each layout the client presents, its own resizes among them, so it is the client's own and not the server's.

## Unattached connections

A connection whose hello attached nothing carries the `wolf` command's questions to a server ([wolf-command.md §3](wolf-command.md#3-commands)), and `session::Unattached` opens one with a hello of version `0`. Besides `end`, the server answers two messages on it. They are not frozen, so a client sends them only to a server whose answer to its hello names the client's own version.

- `describe`, whose body is nil, is answered `described`, whose `unsaved` says whether the session's Neovim answers that it holds a modified buffer, as `end` asks it, and is nil when Neovim gives no answer, as while it waits on the user.
- `open`, whose body holds `path`, an absolute path, and `wait`, is answered at once by `opened`, whose body is nil. The server then places the path in its pane model as [cli-and-file-open.md §5.2](cli-and-file-open.md#52-choosing-the-pane) places a file, and with `wait` holds the wait as a core holds a front-end's, sending `wait_ended` with `id` `0` and the wait's status on the connection when it ends.

## The server endpoint

`SessionServer::start` starts a `WolfCore` on a thread of its own, gives it `ServerOptions::session` as the ID its terminals carry in `WOLF_SESSION_ID` ([cli-and-file-open.md §3](cli-and-file-open.md#wolf_session_id)) before it restores anything, and returns once the core has started; `connect` makes a socket pair, hands one end to the server and returns the other. Each connection has a reader thread, which posts what it decodes to the server's thread, and, once attached, a writer thread, which sends what is queued for the client and the terminal frames.

On its core's wake the server's thread advances the pane model with `sync_panes`, sends the driver the commands its core queued and every client the session state when it changed, and has every writer look for newer terminal frames.

`end` without `force` refuses while Neovim waits on the user (`waiting`), while a buffer is unsaved (`unsaved`) or while a terminal runs a program (`programs`). A Neovim that is not `Alive` is not asked, and it and one that gives no answer are killed, keeping their swap files, and the session ends; otherwise `WolfCore::shutdown` ends it, as it does for a forced `end`.

After `ended` the server closes every connection once what is queued for it is sent, and shuts down one whose client has not read it all within a bounded wait, so a client that reads nothing cannot keep its session from ending. The server's thread ends once each connection is closed, and the request `kill` ends it the same way.

A panic while the server handles a message is caught and logged, and the server goes on serving. A request the panic interrupted answers `nil`, which its client takes as its fallback.

### Ending from Neovim

The `:qa` family in a Neovim of `wolf internal-server` notifies `wolf_end_session` with whether it was forced ([the contract](init-lua-contract.md#wolf_setup_layoutchan)), which the server's core queues for the server. The server ends the session as an `end` with that `force` does, and echoes a refusal in Neovim as an error that names the programs that refused it.

`:WolfEndSession` is no quit of that family. It queues a command, which the server sends its driver as it sends every command, and that client's front-end runs End Session as [Ending a session](application-state.md#ending-a-session) gives.

## The server process

`wolf internal-server --dir DIR [--session ID] [--foreground]` runs the server of a session in the directory `DIR`, under the session ID given or a fresh one. It is outside [the command line's grammar](wolf-command.md#1-grammar) and its help, since no user runs it.

It sets `WOLF_SESSION_SERVER` to `1` in its environment and names it in `WOLF_LAUNCH_ENV`, so its Neovim's `:q` on the tab's last pane detaches unasked and its `:qa` family ends the session ([Ending from Neovim](#ending-from-neovim)), while no terminal's shell inherits it. It starts the session's core, then binds the session's socket, and prints the session ID on one line of stdout once a client can connect. A server that cannot start, as when its socket is another live server's, exits `2` with a message on stderr.

Without `--foreground` it detaches first, leaving the starter's session and process group, and the starter prints the ID and exits `0` once the server listens. The detached server has `/dev/null` as its stdin and stdout and its log as its stderr, and closes every other descriptor it inherited but the lock of [the per-version copy](#the-per-version-copy), so a starter that waits for a pipe it handed down to close, as `cage` waits on its client's, does not wait on the server.

The server exits once its session ends, by `end` or `kill`, removing its socket and its log. A server that dies another way leaves both: the next listing removes the socket as stale, and the log stays for a person to read.

## The registry

The sockets are in `sessions/` under `wolf_core::state_dir()`, a directory of mode `0700`, rather than under `XDG_RUNTIME_DIR`, which a logout removes while a session outlives it. Each socket has mode `0600` and is named for the first 12 hex digits of its session ID, and its log, `<name>.log`, sits beside it. A socket path over 103 bytes is an error, for the reason [cli-and-file-open.md §2](cli-and-file-open.md#2-the-channel) gives.

Listing the sessions connects to each socket and identifies its server, waiting `IDENTIFY_TIMEOUT` for each answer. A socket whose connect is refused is stale, and is removed, as the open channel removes its own; any other file is left alone.

A server sets its socket's modification time as each client attaches, and identifying it attaches nothing, so a directory's most recently used session is the one whose hello names that directory, canonical, and whose socket was modified last. Finding a directory's session, or starting one when it has none, runs under an exclusive lock on a lock file in `sessions/` named for the directory, so two clients opening one folder at once start one server.

`registry::start_server` starts a server with the starter's launch record undone in its environment, as a terminal's shell takes it ([Terminal sessions](terminal-panes.md#terminal-sessions)), so a server an application starts finds its runtime beside its own binary.

Under a directory's lock, `registry::open_dir` finds Open Folder's session: the directory's running session a client attached to last, else its saved session saved last, which it starts under its ID, else a new one, and says whether it is new. `registry::ensure` starts a session under its ID when no server answers on its socket, under the lock of the directory it is given.

## Saved state

A server started by `wolf internal-server` keeps its session's saved tab in the `session_state` table of its machine's `wolf.sqlite` ([application-state.md §1](application-state.md#1-storage)), keyed by session ID, with the session's directory. Whenever its core's capture of the tab changes, it writes the row and its directory's project state in one transaction, keeping the frame that project state holds ([§4](application-state.md#4-saving)). Several servers and an application write one `wolf.sqlite` at once, as [§1](application-state.md#versioning-and-recovery) says.

A server started under an ID with a row restores that row's tab as a front-end restores a saved one. The row is deleted when the session ends, by `end` or `kill`, so a row outlives only a server that died. A session with a row and no running server is a saved session, and so is the session of a tab whose server runs inside its application, whose row the application's store writes. `session::list_sessions` lists every running session and every saved one, each with its directory and whether it runs.

## Finding the runtime

A server started by `ssh` has no application to hand it paths, so `wolf internal-server` finds Neovim, `rg`, the captive `init.lua`, the treesitter trees and the terminfo entry itself. Each comes from its variable when that is set and not empty, else from the path relative to the `wolf` binary's resolved path that the table gives, when that path exists:

| Variable                   | macOS, from `Contents/Resources/bin/wolf` | Linux packages, from `bin/wolf` |
| -------------------------- | ----------------------------------------- | ------------------------------- |
| `WOLF_NVIM_BIN`            | `../nvim/bin/nvim`                        | `../libexec/wolf/nvim`          |
| `WOLF_RG_BIN`              | `../rg/rg`                                | `../libexec/wolf/rg`            |
| `WOLF_INIT_LUA`            | `../init.lua`                             | `../share/wolf/nvim/init.lua`   |
| `WOLF_TERMINFO_DIR`        | `../terminfo`                             | `../share/wolf/terminfo`        |
| `WOLF_NVIM_TREESITTER_DIR` | none: `init.lua` finds its sibling        | `../share/wolf/nvim-treesitter` |
| `WOLF_PARSERS_DIR`         | none: `init.lua` finds its sibling        | `../share/wolf/parsers`         |

With no Neovim or no `init.lua` the server does not start. It sets each value it takes from beside the binary in its own environment and names it in `WOLF_LAUNCH_ENV`, so no terminal's shell inherits it ([Terminal sessions](terminal-panes.md#terminal-sessions)).

### The per-version copy

On macOS a server started from an application bundle runs from a copy of the bundle's `Contents/Resources`, so that replacing the bundle, as an upgrade does, leaves the files a running server reads in place. The copy is `versions/<fingerprint>` under `state_dir()`, named for the state of every file of those resources, so a changed or replaced file names another copy. It is made on first use with a copy-on-write clone, and a server whose bundle is on a volume that cannot clone runs from the bundle itself.

The bundle's `wolf` makes the copy, or finds it made, and executes the copy's `wolf` with its own arguments, which then finds its runtime beside itself. Each server holds a shared lock on `versions/<fingerprint>.lock` while it runs. The server that ends last removes the copy, and each start from a bundle removes every other copy no server holds.

Linux makes no copy, since a Nix store path never changes.

## Remote

A client reaches a session on another machine through the system `ssh` and the `wolf` on that machine's `PATH`, and uploads nothing. `session::remote::Remote` runs `ssh`, or the program `WOLF_SSH_BIN` names when it is set and not empty, with Wolf's own control socket: `ssh/<name>` under the state directory it is given, in a directory of mode `0700`, where `<name>` is `state::swap_dir_name` of the machine's name.

Every run passes `ControlMaster=auto` and `ControlPersist`, so one authenticated connection per machine carries every channel and the user's `~/.ssh/config` applies, and `BatchMode=yes`, so a connection that would prompt fails with `ssh`'s own message. It also passes `ConnectTimeout`, `ServerAliveInterval` and `ServerAliveCountMax`, so a link that stops answering ends, and `-T`, since no channel needs a terminal.

Each channel runs one remote command, `wolf internal-broker` or `wolf internal-attach --session ID`, which `sshd` hands the remote account's shell. A non-interactive command's `PATH` can lack `wolf`, so the command runs `wolf` through that account's login shell, as `exec "$SHELL" -l -c 'exec wolf …'`, but given the path of the machine's `wolf`, which `wolf-config.yaml`'s `remote-wolf` holds per machine, it runs that path, with no login shell.

The command line holds no text a user typed: a path crosses the link inside a [broker](#the-broker) message, and reaches Neovim as its server's working directory or through [`wolf_path_cmd`](init-lua-helpers.md#wolf_path_cmdcmd-path-bang-mods), never as Ex text.

Each remote command writes a line ending in `wolf-ready` on stdout before anything else, and then only frames, as [The connection](#the-connection) has them. A client discards what precedes that line, such as a login profile's output, and a channel that ends first, or sends no such line within `CHANNEL_TIMEOUT`, fails with `RemoteError::Unreachable`, carrying what `ssh` and the remote shell wrote on stderr.

### The broker

`wolf internal-broker` answers what a client on the broker's machine finds in its state directory. After its ready line it sends `broker`, whose body holds `protocol`, its `PROTOCOL_VERSION`. That message is frozen, and a client of another version fails with `RemoteError::Version` and closes the channel. The broker then answers each request, which `Remote` sends through the method of its name, in turn until its stdin closes:

| Request     | Body               | Answer                                                                                                                                                                         |
| ----------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `list`      | nil                | `listed`: `sessions`, maps of `id`, `dir` and `running`, as `session::list_sessions` lists them                                                                                |
| `open_dir`  | `dir`              | `opened_dir`: `session` and `fresh`, as `registry::open_dir` finds or starts the session                                                                                       |
| `end`       | `session`, `force` | `ended`, as the session's server answers `end`; of a saved session, `ended` set once its row is deleted                                                                        |
| `check_dir` | `path`             | `checked_dir`: `dir`, the path canonical when it names a directory, else nil                                                                                                   |
| `restart`   | `session`, `force` | `ended`, as `registry::restart` answers ([Versions](#versions))                                                                                                                |
| `ensure`    | `session`, `dir`   | `ensured`: `started`, whether it started the session's server, as `registry::ensure` starts one under the session's ID when none runs it                                       |
| `describe`  | `session`          | `described`: nil when no server runs the session and no row saves it, else what `get-session` reports of it: `dir`, `running`, `protocol`, `unsaved`, `programs` and `clients` |

A relative `dir` or `path` is relative to the remote account's home directory, where `sshd` starts the command, and `check_dir` takes a leading `~` for that directory. A request that fails, or that names no session, is answered `failed`, whose `message` says why.

A request whose channel fails, or whose answer is late or does not decode, closes `Remote`'s channel to the broker: `Remote::is_open` then reads false, and a later request fails at once with `RemoteError::Unreachable` rather than read an answer meant for an earlier one. A `failed` answer leaves the channel open. `Remotes` hands every caller the one `Remote` of a machine while it is open, and connects a new one once it has closed.

### The relay

`wolf internal-attach --session ID` connects to the session's socket, then relays its stdin to the server and what the server sends to its stdout, so a client attaches over the channel as over the socket: `Remote::attach` returns the channel's local end, which `SessionClient::connect` takes. When its stdin closes it shuts the socket down for writing, which detaches the client, and it exits once the server closes the connection. With no server on the socket it writes no ready line and exits `2` with a message on stderr.

### Versions

A client meets its server's own protocol version over the session's socket and through the relay alike, and `SessionClient::connect` fails with `SessionError::Version` when it is not the client's. `registry::restart`, which the broker's `restart` runs on the server's machine, ends such a session and starts it again under its ID. `session::attach::Host` attaches a front-end's client and restarts its session, through the registry on this machine and through `Remote` on another.

It reads the session's saved row, sends `end`, which a server of any version answers ([The frozen messages](#the-frozen-messages)), and waits until no server answers on the socket. It then writes the row back and starts the session with `registry::ensure`, which restores that tab with fresh shells. An `end` refused without `force` is its answer, and a session no server runs is started from its row.

A front-end whose attach fails with `SessionError::Version` restarts the session without asking, unforced and off its main thread, then attaches the tab to it once, so the tab shows its saved tab with fresh shells. Every route that attaches a tab does so: Open Folder and Open Recent, Open Remote Folder, the session picker, a window or tab command, the launch's restore ([application-state.md §5](application-state.md#5-restoring-at-launch)), the reconnect and its Start Again.

The person is asked only when the restart would lose work. An unforced `end` refuses an unsaved buffer and a running program, and a restart ends both, so that refusal shows End Session's prompt worded for a restart: it names the folder, says another version of Wolf started the session, and lists what the server reported. Restart Session restarts it with `force` and attaches the tab, and Cancel opens nothing; a refusal while Neovim waits on the user asks nothing, since only a client of the server's own version can answer it.

A route that opens no tab says why in the toast of the tab the person acted in: that the session runs another version of Wolf, when the person cancelled or its Neovim waits, else the restart's or the attach's error. A `wolf` command whose tab so opens nothing answers `refused` ([wolf-command.md §5](wolf-command.md#5-exit-statuses-and-error-codes)).

### What a remote session has

A tab of another machine's session has, through its server and that machine's disk:

- its panes, terminals and Neovim;
- the file tree, the file picker with that machine's recent files, and content search;
- the preview, and the page of an edit pane that edits in place, with their images;
- the edit-in-place setting of that machine's `wolf.sqlite`, which a new pane there takes and Toggle Edit in Place flips ([Edit in place](pane-model.md#edit-in-place));
- a file `wolf FILE` opens from one of its terminals ([cli-and-file-open.md §5](cli-and-file-open.md#5-opening-a-file));
- a title naming the machine, and an Open File, and on GNOME a Save As, that take a typed path.

It lacks what needs this machine's desktop or that machine's application:

- a folder browser of that machine: Open Remote Folder takes a typed or pasted path;
- a request from outside Wolf for a file of this machine, which never opens in it;
- `wolf DIR`, a bare `wolf` and the window and tab commands typed in its terminals reach the application on that machine, as [wolf-command.md §3](wolf-command.md#3-commands)'s "Where a command goes" sends them, never this one;
- the recent folders and the command palette's recency are this machine's;
- on macOS, a server that a login over `ssh` started keeps that login's security context, attached from either machine, so its Neovim and terminals have only what macOS grants a remote login ([the person's checks](../notes/crates-wolf-core-src-session-decisions-spikes.md#checks-only-a-person-can-run)).
