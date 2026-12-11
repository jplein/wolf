# wolf-core/src/session decisions

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

The rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md). [Sessions](../specs/sessions.md) gives the reasons for the contract itself, such as why a `redraw` record carries Neovim's arguments untouched.

## Inherent methods beside the trait

`WolfCore`'s methods are spread over `api.rs` and its children `api/panes.rs` and `api/saved_tab.rs`, and a trait impl is one block, so the methods stay inherent and the impl forwards to them. Inherent methods also leave every caller compiling with no import, which matters for wolf-gnome, whose sources and tests compile only on Linux. A caller that holds a client imports the trait. `shutdown` and `kill` carry `where Self: Sized`, so `dyn CoreApi` stays possible.

## Serde through `serde_json`'s tree

A typed body is serialized to a `serde_json::Value` and converted to `rmpv::Value`, so the protocol adds no crate: core already has `serde_json`, and `rmpv` for Neovim's messages. The cost is two tree conversions per typed message, which the hot path skips, since a `redraw` record carries Neovim's `rmpv::Value` as it came.

The tree is also why a map's keys are strings, an integer key its decimal string, and why a float that is not finite is nil. serde's `rc` feature stays off, so the protocol moves no lockfile, and `wire.rs`'s helpers serialize the `Arc` fields instead.

## wolf-vt's types

`wolf-vt` has no serde dependency, and adding one would move the lockfiles for a binding that has no other use for it. `#[serde(remote)]` definitions in `wire.rs` give serde to `Underline`, `CellWidth` and `CursorStyle` from outside.

## The redraw handler's records

A record carries the reset and the dismissals the server's fold took from outside the notification, because the server's fold takes a dismissal at the next notification or under the publish's lock. A replica that took its own, at its own moments, would order a dismissal and a `msg_show` differently, and its fold state would leave the server's.

The handler takes the fold lock before it checks whether a client is attached and decodes. An attach takes the fold lock too, so with the check outside it, a client could attach between a check that found none and the fold's apply: its attach would lack the notification, and no record would carry it. The cost is that decode's filesystem work runs under the fold lock, which an attach, a resync and `SessionServer::states` wait on.

## The catch-up record

An attach brings the fold up to date as the next notification would, so its states hold a pending reset or dismissal. That takes it from the fold's pending cells, so the next notification's record carries nothing of it, and the clients attached already would never apply it. The record of an empty `redraw` carries it to them.

## Taps under their guards

A change tapped under the write guard that makes it takes its place in the stream in the order the published snapshot took it. Tapped after the guard drops, it could follow a record tapped under a later guard, and a replica would apply the two in the other order.

The tap is a cell every clone of a core's `SharedSnapshot` shares, which the server fills, so the code that makes a change taps without knowing a server exists. With no client attached the check is one atomic load and nothing is cloned.

## Attach and resync

Under the fold lock no notification applies, and under the published snapshot's read guard no change outside the fold publishes, so the states an attach clones sit between two records. Registering the client's queue there puts the attach ahead of every record tapped after it.

Editor events cannot be skipped, so a client past the backlog needs a new base, and an attach is one. A resync drops only the records and published changes it replaces, and goes ahead of what is left: the state, the replies, the commands and the wait ends keep their order and their meaning, and a dropped reply would hold its request to the timeout.

## Latest-wins frames

A busy terminal publishes a frame every `TERMINAL_PUBLISH_INTERVAL`, and only the newest matters. A queued frame would wait behind every frame before it, so a slow client would fall further behind on a flood; read from the registry when the client can take more, each frame costs the link the rows changed since the last one sent.

## Frames ahead of a reply

`open_terminal`'s contract holds the terminal's first frame when it returns. A writer sends frames after each pass, so a reply queued plainly would reach the client before the frame its call published, and `poll_frame` right after `open_terminal` would find none. The marker sends the newer frames at the reply's place.

## The client's own machine

The searches and the recency stores are handles and stores a front-end reads in process, by snapshot and wake, which the protocol does not carry; while a client and its server share a machine, they read the same files. Running them in the client departs from [Where each thing lives](session-implementation-plan.md#where-each-thing-lives), which puts the walk, `rg` and the images in the server. A remote session needs them carried, which the session plan's group D owns.

## Relayed waits

The server's core keeps a client's wait in its wait registry as it keeps a `wolf --wait` command's, so the rules that end a wait run unchanged. The relayed `OpenWait` ends by queueing `wait_ended` for the client, and counts as connected while the client's queue is open, so a client that leaves frees its waits as a command that hangs up does.

## The handshake's read timeout

`connect` reads the answer to its hello and the attach under a read timeout, then clears it for the reader thread. macOS refuses that `setsockopt` with `EINVAL` on a socket whose peer has closed, which `session_sigpipe.rs` meets. The reader then reads the end of the connection, which ends the client as any lost connection does.

## The hello and attach ahead of a resync

An attaching client's queue is registered before the answer to its hello and its `attach` are queued, so that no record tapped after the attach's states is missed. A record tapped in between can then pass the backlog and mark the queue, and a writer that sent the resync first would put it ahead of the hello's answer, which `SessionClient::connect` refuses. The outbox's head holds those two, and `take` hands it out before anything else, the marked branch included.

## Socket names and the lock

A socket path must fit `OPEN_SOCKET_PATH_MAX`, and on macOS the state directory alone takes about half of it, so a socket is named for the first `SOCKET_NAME_LEN` hex digits of its ID rather than all of them. Two live sessions sharing that prefix would meet at the bind, where the second is refused as the socket's live owner's, never replacing it.

The find-or-create lock is named by `swap_dir_name`, the hash the swap directories use, so its name fits a file name whatever the directory's length and is the same in every process. A lock file stays once made: a starter that removed one while another waited on it would let a third lock a new file of the same name, and two starters would hold the lock at once.

The open channel and the daemon bind through one `bind_private` and accept through one `accept_until_stopped`, in `src/socket.rs`, so the private directory, the probe before an unlink, the unlink of only its own socket and the backoff after a failed accept cannot drift between them.

## The core starts before the bind

A socket appears only once its server can answer, so a starter's readiness means a client can connect at once, and a listing never meets a server still starting Neovim. The cost is that a socket a live server holds is found only after the core has started, and the refused server then exits.

By then the refused server has restored its session's saved row and started its writer, and dropping the writer may write back the tab it restored; the live server's next write supersedes it. No probe runs before the core starts to narrow this, since the bind's own refusal is what `session_server.rs` covers, and an earlier probe would catch the live socket first, leaving that refusal untested.

## Identifying attaches nothing

An attach encodes the session's whole fold state and published snapshot, and marks the session used. A listing identifies every server, so `identify` sends a hello of version `0`, which no server speaks: the server answers it on its mismatched-version path, which attaches nothing. A listing then costs each server one small answer, and leaves each socket's modification time alone.

## Unattached connections

The `wolf` command asks a session questions and opens files in it, and neither may change the session. An attach would make `wolf` the driver, veiling the tab of the user who typed the command, touch the socket, changing which session Open Folder picks next, and encode the whole fold state and snapshot for a client that reads none of it. So `Unattached` sends the hello of version `0` that [identifying](#identifying-attaches-nothing) sends, and the server answers `describe` and `open` on its mismatched-version path, as it answers `end`.

`describe` and `open` are not frozen, so a server of another build may not know them, and one that does not closes the connection. `wolf` sends them only when the hello's answer names its own `PROTOCOL_VERSION`: otherwise a file goes to the application and `get-session` reports `unsaved` as unknown.

## The session ID a core's terminals carry

A terminal carries its session's ID rather than its tab's, because a shell outlives the tab that started it and a session can show in several tabs or none ([Saved state](session-implementation-plan.md#saved-state)). A server gives its core its own session's ID before it restores, so a terminal the restore starts carries it too. A daemon's client's `set_session_id` does nothing, since its terminals are its server's.

A client that owns its server, as the client of a tab served inside its application does, gives that server's core the session its tab is saved under, `AppStateStore::session_of`, minted and recorded when the tab has none. Such a tab's session has no server process of its own, and its row is its store's, so the ID its terminals carry must be the one its store saves it under: `file_open.rs` and `tab_move.rs` route by that ID, and the default GNOME smokes serve their tabs inside the app.

## Recency is the socket's modification time

A directory's session is the one a client attached to last. The socket is already one file per live session, removed when the session ends, so its modification time keeps that order with no store and nothing to clean up. `utimes` sets a bound socket file's modification time on both platforms, as a probe on each worker measured for session-c task 2.

## Panics are caught per message

A server holds the user's Neovim and shells, and a server that dies hangs up every one of them, where a core panic inside a bridged call on macOS takes down only its tab ([Failures](session-implementation-plan.md#failures)). So the server catches a panic in each event's handling and each call, and goes on serving. A request whose call panicked is answered `nil` at once, which its client takes as its fallback, rather than waiting out the client's timeout.

The release profile unwinds (`panic = "unwind"` in the workspace `Cargo.toml`), so this holds in a packaged server too. The seam that makes a handler panic is `ServerOptions::panic_on`, which no flag of the binary sets, so no fault injection ships, and the test that uses it runs a server in process.

## The saved-state writer

The server's thread carries every client's traffic, and a commit to the `wolf.sqlite` several servers share can wait on its busy timeout. Where a session's isolation and its latency conflict, latency wins ([Decisions taken](session-implementation-plan.md#decisions-taken)), so the server posts each changed tab to a writer thread, which lets a burst coalesce for `SAVE_COALESCE_DELAY` and writes the last.

`end` and `kill` drop what is pending and delete the row, so a row outlives only a server that died, which is what lists a session that lost its server as saved ([Saved state](session-implementation-plan.md#saved-state)). A writer dropped without either writes what is pending and keeps the row, since nothing ended the session.

The write holds the row and its directory's project state in one transaction, so the project state Open Folder reads is the tab a session wrote last, whether a server or a front-end's store wrote it ([Saved state](session-implementation-plan.md#saved-state)). A frame is a client's, and a server knows no window, so it keeps the frame the project state holds, and writes none when the row held none. `ProjectState.frame` is optional for that, and `project_state` keeps its version: a build that requires a frame reads a frameless row as no project state and opens a fresh tab there, where a new version would freeze the whole table for that build.

A tab served inside its application has a row its store writes and no server process, so `list_sessions` lists its session as saved while the app runs, and `delete-session` deletes that row only until the store's next write.

## No cap on saved sessions

`project_state` keeps at most `PROJECT_STATE_LIMIT` rows, and `session_state` keeps every row. A row is a saved session, which the user may attach to again, and [Decisions taken](session-implementation-plan.md#decisions-taken) reaps nothing automatically, so a cap would delete sessions the user never ended. A row goes when its session ends, or, for a tab served inside its application, when its store's next write no longer holds the tab.

## The end drains every writer

`ended` must reach its client before the process exits, so once its loop ends the server closes every queue and waits for each writer to send what is left. A client that reads nothing must not keep its session from ending, so after `CLOSE_WAIT` the server shuts down each connection still writing, which wakes a writer blocked on a full socket with an error. `wolf` ignores `SIGPIPE` (`WolfCore::start`), so that error is `EPIPE` returned to the writer, not a signal that kills the server. `CLOSE_WAIT` sits well inside the tests' `FLUSH_TIMEOUT`, within which they expect a server to exit.

| Premise | Command and result |
| --- | --- |
| `shutdown(SHUT_RDWR)` from another thread wakes a thread blocked writing to an `AF_UNIX` stream socket | Measured for session-c task 2 on both workers, with the flake's `python3`: a `socketpair`, a thread `sendall`ing 8 MiB the peer never reads, and the main thread's `shutdown(SHUT_RDWR)` after 0.5 s. Both print `writer alive before shutdown: True`, then `writer alive 3s after shutdown: False {'r': 'error 32 Broken pipe', 't': 0.51}` |

`session_server.rs`'s `a_client_that_reads_nothing_does_not_hold_the_end` holds the server to it: on macOS its client's writer blocks, and the server exits about 2.8 s after the end, just past `CLOSE_WAIT`. Without the shutdown it never exits.

## Ended reaches every client

A client whose connection drops cannot tell from the drop whether the session ended or its server died, and a front-end must close the tab on the first and reconnect on the second ([Failures](session-implementation-plan.md#failures)). So the server sends `ended` to every attached client whenever the session ends, by `end`, `kill` or a quit in its Neovim, before it closes the connections, and the client records it before the drop. `end` answers its sender through its reply, which carries the reasons a refusal gives, so `announce_end` passes over the sender; `kill` has no reply, and announces to every client, the killer included. A refused `end` answers its sender alone, since nothing ended for the others.

## The driver

The commands a core queues act on a window: Close Tab closes it, Open File puts up a dialog over it. Sent to every client, one `:q` would close the tab in each window showing the session, so the server sends them to one client, the driver, and to every client only while none is attached as one. The driver is the client the user turned to last, by attaching or by `drive`, which a veiled tab's Take Back sends, so each claim takes a number and a driver's detach hands over to the remaining client with the highest.

`drop_conn` hands the driver over even for a connection already removed, as `message`'s fallback arm removes one that sent a message out of turn, so a connection that left that way never stays the driver.

## Ending from Neovim

The `:qa` family in a session server's Neovim ends the session rather than closing one client's tab, so `do_quit` must know it runs in a server. `wolf internal-server` sets `WOLF_SESSION_SERVER` in its own environment, which its Neovim inherits, and names it in the launch record so no terminal's shell does. It is an environment marker rather than a `CoreConfig` field, because a session server inside an application, an empty macOS tab's, runs the same core and must keep `:q`'s unsaved check and `close_tab`, since its session ends with the tab.

Neovim's `wolf_end_session` becomes an end request the server takes on its wake, not a `Command`, because the server acts on it and no client should: a `Command` would go to the driver. The server ends the session as `end` does with the same force, so `:qa` refuses as End Session does. Its refusal for a running program is Wolf's own text, echoed as an error, because on the pinned Neovim neither `:help E948` nor `:qa` over a running `:terminal` job gave a message to copy.

## Starting a server from an application

An application sets launch defaults in its own environment, such as `WOLF_NVIM_BIN` at its bundled Neovim, and records them in `WOLF_LAUNCH_ENV`, so a terminal's shell takes them out. A server it starts must find the runtime of its own binary, which [Finding the runtime](../specs/sessions.md#finding-the-runtime) resolves from the environment first: inheriting them, it would take Neovim from the bundle and defeat [the per-version copy](crates-wolf-core-src-decisions.md#the-per-version-copy). So `registry::start_server` undoes the record as a terminal's spawn does, through the same `launch_env_undo`.

`open_dir` and `ensure` take the directory's find-or-create lock, so two clients opening a folder, or a launch's cold start racing an Open Folder, start one server, and `ensure` probes the socket again under it.

## The system ssh

`Remote` runs the system `ssh` rather than an ssh library for the reason core runs `rg` as a subprocess ([The one hard rule](crates-wolf-core-decisions.md#the-one-hard-rule)), and because the system client is the one that reads the user's `~/.ssh/config`, keys and agent ([Remote](session-implementation-plan.md#remote)). A channel relays stdio through `wolf internal-attach` rather than forwarding the session's socket, which a hardened `sshd` may refuse.

Wolf's own control socket, rather than the user's `ControlPath`, makes every channel to a machine ride one authenticated connection whether or not the user's configuration multiplexes, so attaching a second session does not authenticate again. It is named by `swap_dir_name` of the machine's name, so a name of any length, or one holding a `/`, names one file of a fixed length in the private `ssh` directory.

`BatchMode` makes a connection that would prompt fail with `ssh`'s own message, since no channel has a terminal to prompt on. The keep-alives end a link that stops answering, which a client then reads as a dropped connection rather than a session that hangs.

## No typed text on the command line

`sshd` hands the command line to the remote account's shell, which parses it, so a typed path on it would be shell text, and a quote or a `$` in it would change the command. The command line holds fixed words and a session ID, and a path crosses inside a broker message, which no shell parses. A server takes it as its working directory, and Neovim takes a path through `wolf_path_cmd` as an argument, never as Ex text ([Remote](session-implementation-plan.md#remote)'s trust paragraph). `session_remote.rs` opens a directory named `it's $HOME` to hold the broker to it.

## The login shell and the override

A non-interactive ssh command gets a minimal `PATH`, which on macOS lacks `/usr/local/bin` and on a Nix machine can lack the user's profile, so the command runs `wolf` through the account's login shell. Under `env -i` with only `HOME`, `SHELL` and `PATH=/usr/bin:/bin`, macOS's `/bin/zsh` and `/bin/bash` 3.2 found a `wolf` that `~/.zprofile` and `~/.bash_profile` put on `PATH` with `-l` and not without it, and so did the Linux worker's bash 5.3; [Spikes 5 and 6](#spikes-5-and-6) has the tests that hold it.

The `remote-wolf` path skips the login shell rather than running the path through it. macOS's `/bin/tcsh -l -c 'echo login-ok'` printed ``Unknown option: `-l'``, while `/bin/tcsh -c "exec '/bin/echo' via-path"` ran, and a broken profile is the other reason to override, so the override is a whole escape hatch. The path is quoted in POSIX single quotes, a `'` as `'\''`.

## The ready line

A login profile may write to stdout before `wolf` runs, and those bytes would read as the start of a frame. So every remote command writes a line ending in `READY` first, and the client discards what precedes the first such line, up to `PREAMBLE_MAX` bytes. A line that ends in it, rather than one that equals it, takes a profile's last output written with no newline: with an exact match, `session_remote.rs`'s `a_login_profiles_output_before_the_ready_line_is_skipped` failed after `CHANNEL_TIMEOUT`.

The client writes nothing before the ready line, so a profile that reads stdin takes none of its frames. Stdout is the protocol from the ready line on, so the broker and the relay write every diagnostic to stderr, which `ssh` carries back, and `RemoteError::Unreachable` reports its tail.

## A channel is a socket pair

With one end of a socket pair as `ssh`'s stdin and stdout, `Remote::attach` returns a `UnixStream` that `SessionClient::connect` takes as it takes a session's socket, so a client has one transport. A `Command` holds the `Stdio` it was given until it is dropped, so a `Command` kept alive holds a second copy of `ssh`'s end, and a channel whose `ssh` died would never read an end of file. With the `Command` kept by `std::mem::forget`, `a_client_reattaches_after_the_link_drops` timed out waiting for the client's `connected()` to read false once the broker and the relay were killed.

## A restart keeps the saved tab

A client cannot attach to a server of another protocol version. Ending the session and starting it again under its ID gives it a server of the broker's own version, and keeps every tab's reference to the session valid. `end` deletes the session's `session_state` row, so `restart` reads the row first and writes it back before `ensure` starts the session, which then restores the tab with fresh shells. It ends the session through `Unattached`, since `end` is frozen and a server of any version answers it.

It waits until no server answers on the socket before it starts the session, since `ensure` starts nothing while a server answers there, and the ending server would then exit and take the session with it.

## Spike 1: the local hop

`local_hop` times keystroke to flush in process and through a server on one machine. At commit `fadb191c11952ffcadeb513ae1cf76a08eafd55c` plus session-c task 1, optimized, with 400 timed keys after 50 warm-up keys per route, in microseconds:

| Worker | Build                                                           | Route            | Median | p90   |
| ------ | --------------------------------------------------------------- | ---------------- | ------ | ----- |
| macOS  | `bazel run -c opt //crates/wolf-core:local_hop`                 | in process       | 11861  | 12294 |
| macOS  | same                                                            | through a server | 12142  | 12585 |
| Linux  | `cargo run --release --locked -p wolf-core --example local_hop` | in process       | 11224  | 11629 |
| Linux  | same                                                            | through a server | 11801  | 12721 |

The hop, the difference of the medians, is 282 µs on macOS and 576 µs on Linux. The input pump's `INPUT_COALESCE_DELAY` is most of each route's time. The gates' `local-hop` step runs the benchmark ([why](gates.sh.md#local-hop)).

## Spikes 2 and 4

Measured by `session_daemon.rs` and `session_server.rs` on the tree of session-c task 2 over commit `f2e6971be2d7118386f3e62d29607611d8fa2293`:

- **Spike 2**, on both workers. A daemon started by `wolf internal-server` from a `/bin/sh` in its own process group answers `identify` after that group is sent `SIGHUP`, `SIGTERM` and `SIGKILL` and the shell is reaped. Without its `setsid`, it dies with the group.
- **Spike 4**, on macOS. Two servers started from one bundle run from one per-version copy. After the bundle is removed and replaced by one whose Neovim exits at once, a Neovim restart in the first server succeeds and its liveness returns to `Alive`. Ending the first server keeps the copy, and ending the second removes it.

These are a person's checks, unmeasured:

- A server outliving an `ssh` logout, on both platforms, and on a Linux host whose `logind.conf` sets `KillUserProcesses=yes`, where logind ends every process of the login's scope and a server has no scope of its own.
- Spike 3: which process a macOS privacy prompt names for a server whose directory is under `~/Documents`, started from a terminal, over `ssh`, and from the app once c4 starts servers, and what the `ssh`-started one can read.
- Reinstalling `Wolf.app` with `bazel run //crates/wolf-macos:InstallWolf` under a running server, and `nix-collect-garbage` under a server running from the `wolf` package with no root left on its store path. Neovim's restart and a new terminal must still work in each.
- A bundle on a volume that cannot clone, whose server logs the failed clone and runs from the bundle, and whether Gatekeeper blocks a quarantined bundle's copied `wolf`.

## Spikes 5 and 6

Spike 5 is measured by `session_remote.rs`, through its stand-in for `ssh` ([why](crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh)). A login `/bin/bash` 3.2 and `/bin/zsh` on macOS, and the dev shell's bash 5.3 on Linux, each find `wolf` through the login profile alone: with `-l` removed, `wolf_is_found_through_a_bash_login_shell` failed `exec: wolf: not found` on both workers, and `wolf_is_found_through_a_zsh_login_shell` failed `command not found: wolf`.

These are a person's checks, each run with [`remote_probe`](../crates/wolf-core/examples/remote_probe.rs), whose doc gives its commands, unmeasured:

- Spike 5 for the shells no worker has: fish as the login shell on a Linux host and on a Mac, and zsh on a Linux host, with `wolf` put on `PATH` by the login profile alone (`config.fish` under `status is-login`, `~/.zprofile`).
- Spike 6: two runs in a row against a host with key or agent authentication. The second run's `connect` and both runs' `attach` time a channel on the control connection the first opened; record them here.
- A run each way between the Mac and the Linux machine that attaches and detaches, after which `ssh <host> wolf list-sessions` lists the session running. It also checks Linux's OpenSSH against `SSH_OPTIONS`, which only macOS's `ssh -G` has parsed, and that the remote `wolf` finds its own Neovim and `init.lua`, which the stand-in hands it.
- That an `ssh` started from `Wolf.app` or `wolf-gnome` finds the user's agent through `SSH_AUTH_SOCK`, and that the `ControlPersist` master holds none of the application's pipes once it quits. No front-end opens a remote session before deliveries d2 and d3.
