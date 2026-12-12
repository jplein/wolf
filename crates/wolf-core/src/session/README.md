# wolf-core/src/session

The session protocol, its server and its client, the registry of the servers' sockets, the saved state, and a client's channels to another machine. [Sessions](../../../../specs/sessions.md) is the contract and names the types that carry it.

A `SessionServer` binds nothing: it is handed each connection, as `SessionServer::connect` hands it one end of a socket pair and the daemon's accept thread hands it each one it accepts. `wolf internal-server`, in [`src/bin/wolf/`](../README.md#opening-files-from-outside-wolf), finds the runtime, detaches and runs the daemon; this directory does neither, since a library never forks.

The rationale for the decisions below is in [the session decisions](../../../../notes/crates-wolf-core-src-session-decisions.md).

## The API

- `CoreApi` (`core_api.rs`) declares every public `WolfCore` method but `start`. `WolfCore` keeps each as an inherent method, which stays the contract, and its `impl CoreApi` only forwards ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#inherent-methods-beside-the-trait)).
- A new method goes into the trait, `WolfCore`'s impl and `SessionClient`'s, and, unless the client answers it alone, into `protocol::Call`, as a variant named for the method in `PascalCase` with its arguments owned under their names, into the server's dispatch, and into a class of `Call::driver_role` ([The driver](../../../../specs/sessions.md#the-driver)).

## Encoding

- Every body but a `redraw` record's and an image's goes through `wire::to_value` and `wire::from_value`, by way of `serde_json`'s value tree, and an image's reply carries its bytes as one msgpack binary ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#images-as-a-binary)). An `Arc` field takes one of `wire.rs`'s `#[serde(with)]` helpers, since serde's `rc` feature is off ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#serde-through-serde_jsons-tree)).
- The `wolf-vt` types a frame carries take serde through `#[serde(remote)]` definitions in `wire.rs`, and `wolf-vt` takes no serde dependency ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#wolf-vts-types)).

## Editor records

- The redraw handler takes the fold lock before it checks for an attached client and decodes (`redraw.rs`'s `handle_notify`), so no attach falls between the check and the record ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- A record carries the reset and the dismissals the server's fold took from outside it, and the replica takes none of its own ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- Every change to the published snapshot made outside the fold goes to the `Tap` under the write guard that makes it,. A new such change taps too ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#taps-under-their-guards)).
- An attach and a resync are one procedure, under the fold lock and the published snapshot's read guard, in the lock order `server.rs`'s module doc gives ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#attach-and-resync)).
- An attach queues the answer to its hello and its `attach` in the outbox's head, which `Outbox::take` hands out first and a resync never precedes ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-hello-and-attach-ahead-of-a-resync)).
- When an attach, a resync or `SessionServer::states` brings the fold up to date and that takes a reset or a dismissal, the server taps a record of an empty `redraw` carrying it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-catch-up-record)).
- A `digest` is queued as a record, under the fold lock and the read guard, and brings nothing up to date, so the two sides hash the same point of the stream; a client that disagrees asks a `resync` for itself alone ([Divergence](../../../../specs/sessions.md#divergence), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#divergence)).

## Frames and replies

- Terminal frames never enter a client's queue: its writer looks in the terminal registry after each pass for frames newer than those it sent ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#latest-wins-frames)).
- A reply waits in the queue behind a marker at which the writer first sends the newer frames ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#frames-ahead-of-a-reply)).

## The server process

- Find-or-create locks `sessions/<swap_dir_name(dir)>.lock`, and no lock file is deleted. `bind_private`, in `src/socket.rs`, makes the directory private, probes before it unlinks and binds, for the daemon and the open channel alike ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#socket-names-and-the-lock)).
- `SessionDaemon::start` starts the core before it binds, so a socket appears only once its server can answer ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-core-starts-before-the-bind)).
- `identify` sends a hello of version `0`, which no server speaks, so the server attaches nothing ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#identifying-attaches-nothing)).
- A connection whose hello attached nothing is answered `describe` and `open` beside `end`, which `Unattached` sends for the `wolf` command ([Unattached connections](../../../../specs/sessions.md#unattached-connections), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#unattached-connections)).
- A server gives its core its own session's ID before it restores, and a client's `set_session_id` gives the ID only to a server it owns, as `start_in_process` starts one, since a daemon's terminals are the daemon's ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-session-id-a-cores-terminals-carry)).
- A server touches its socket at each attach, and `registry::find` takes the matching session whose socket is newest ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#recency-is-the-sockets-modification-time)).
- `guarded` catches a panic in the handling of each event, each `send_state` and each call, logs it, and answers the interrupted request `nil` ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#panics-are-caught-per-message)).
- A server given `ServerOptions::state` posts each changed saved tab to its `SaveWriter`, whose thread writes it with its directory's project state, so no SQLite commit runs on the server's thread. `end` and `kill` stop the writer, dropping what is pending, and delete the row; a writer merely dropped writes what is pending and keeps it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-saved-state-writer)). `session_state` takes no cap ([§1](../../../../specs/application-state.md#size-limits-and-pruning), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#no-cap-on-saved-sessions)).
- `registry::start_server` undoes the starter's launch record in the server's environment, and `open_dir` and `ensure` take the directory's find-or-create lock, as `find_or_create` does ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#starting-a-server-from-an-application)).
- Once its session ends, the server waits up to `CLOSE_WAIT` for its writers, then shuts down each connection still writing and joins its writer ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-end-drains-every-writer)).

## Ending and the driver

- Every way the session ends, `end`, `kill` and an end from its Neovim, sends `ended` to each attached client before the connections close ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#ended-reaches-every-client)).
- A message for the window that shows the session, as `commands`, goes to the driver alone ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-driver)).
- The server makes a client that sends input the driver before it applies the input, and drops each size, the pane area among them, and the appearance that a client which does not drive sends. A client sends those it holds as it becomes the driver, before it reads itself the driver ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-driver)).
- The server keeps each connection's last `set_terminal_shown` of each terminal with the connection, and shows a terminal while any attached connection's shows it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#shown-while-any-client-shows-it)).
- The `:qa` family in a server's Neovim reaches the server as the end request `WolfCore::take_end_request` answers on each wake, never as a `Command`, and only a Neovim of `wolf internal-server` sends it, which `WOLF_SESSION_SERVER` in its environment marks ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#ending-from-neovim)).

## The client

- The searches, the recent files and the preview's images are the server's, which a client mirrors (`searches.rs`) or asks for, and the recent folders and commands stay its own ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#searches-run-in-the-server)).
- The replica publishes through `SharedSnapshot::write_unparked`, which never parks as a waiting writer. The reader thread holds the replica's mutex while it waits for that write lock, so a call made under a read guard must not take the replica's mutex, which is why `live_cwd` reads a lock of its own.
- A wait handed to the client reaches the server's core as an `OpenWait::relayed` ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#relayed-waits)).
- A client applies its own `Resize` and `ResizeDrawer` to the layout it presents at once, and sends each as a request it does not wait for, whose reply ends the echo ([The layout echo](../../../../specs/sessions.md#the-layout-echo), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-layout-echo)).

## Remote

- `Remote` runs the system `ssh`, or the program `WOLF_SSH_BIN` names, and never an ssh library, with Wolf's own control socket under the state directory it is given and the options of `remote.rs`'s `SSH_OPTIONS` ([Remote](../../../../specs/sessions.md#remote), [why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-system-ssh)).
- A channel's command line holds fixed words and a session ID alone. A typed path crosses inside a broker message, and reaches Neovim as its server's working directory or through `wolf_path_cmd` ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#no-typed-text-on-the-command-line)).
- The remote command runs `wolf` through the remote account's login shell, or, given the machine's `remote-wolf` path, runs that path with no login shell ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-login-shell-and-the-override)).
- Every remote command writes its ready line, ending in `READY`, before anything else, and the client writes nothing before it. `wolf internal-broker` and `wolf internal-attach` own their stdout, the ready line then frames alone, and write every diagnostic to stderr ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-ready-line)).
- A channel is this process's end of a `UnixStream::pair()`, whose other end is `ssh`'s stdin and stdout, and the `Command` is dropped right after the spawn ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-channel-is-a-socket-pair)).
- A front-end attaches a tab and restarts a session through `attach::Host` alone ([Versions](../../../../specs/sessions.md#versions)). `registry::restart` reads the session's saved row before it ends the session and writes it back before it starts the session again under its ID ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-restart-keeps-the-saved-tab)).
- A broker request whose channel fails, or whose answer is late or does not decode, closes `Remote`'s channel, and `Remotes::get` connects a new `Remote` in place of a closed one ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-failed-request-closes-the-channel), [one per machine](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#one-remote-per-machine)).
- The broker's `ensure` starts a session under its ID only when no server runs it, as `registry::ensure` does, and leaves a running one alone ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#ensure)).

## Testing

`SessionClient::start_in_process` starts a `SessionServer` and owns it. A test that needs the server itself, or a raw connection, starts one and calls `connect`. `SessionServer::states` and `SessionClient::replica_states` give each side's fold state and published snapshot, for a check that the replica holds the server's, `SessionServer::served_searches` counts the searches a server runs for its clients, and `Replica::new` with `Replica::apply` replays a recorded stream.

`ServerOptions::panic_on` makes one call's handling panic, and `ServerOptions::protocol` and `ClientOptions::protocol` make a server or a client speak another protocol version, seams no flag of the binary or front-end sets. `SessionClient::diverge` makes a replica disagree with its server, a seam no front-end calls.

[The tests' README](../../tests/README.md) has the tests.
