# wolf-core/src/session decisions: remote

Last verified at commit `d5264a1c281c2b5e13e489c622180c2f8461eab9`.

A part of [the session decisions](crates-wolf-core-src-session-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md) that concern `Remote`, the broker and the relay.

## The system ssh

`Remote` runs the system `ssh` rather than an ssh library for the reason core runs `rg` as a subprocess ([The one hard rule](crates-wolf-core-decisions.md#the-one-hard-rule)), and because the system client is the one that reads the user's `~/.ssh/config`, keys and agent ([Remote](session-implementation-plan.md#remote)). A channel relays stdio through `wolf internal-attach` rather than forwarding the session's socket, which a hardened `sshd` may refuse.

Wolf's own control socket, rather than the user's `ControlPath`, makes every channel to a machine ride one authenticated connection whether or not the user's configuration multiplexes, so attaching a second session does not authenticate again. It is named by `swap_dir_name` of the machine's name, so a name of any length, or one holding a `/`, names one file of a fixed length in the private `ssh` directory.

`BatchMode` makes a connection that would prompt fail with `ssh`'s own message, since no channel has a terminal to prompt on. The keep-alives end a link that stops answering, which a client then reads as a dropped connection rather than a session that hangs.

## No typed text on the command line

`sshd` hands the command line to the remote account's shell, which parses it, so a typed path on it would be shell text, and a quote or a `$` in it would change the command. The command line holds fixed words and a session ID, and a path crosses inside a broker message, which no shell parses. A server takes it as its working directory, and Neovim takes a path through `wolf_path_cmd` as an argument, never as Ex text ([Remote](session-implementation-plan.md#remote)'s trust paragraph). `session_remote.rs` opens a directory named `it's $HOME` to hold the broker to it.

## The login shell and the override

A non-interactive ssh command gets a minimal `PATH`, which on macOS lacks `/usr/local/bin` and on a Nix machine can lack the user's profile, so the command runs `wolf` through the account's login shell. Under `env -i` with only `HOME`, `SHELL` and `PATH=/usr/bin:/bin`, macOS's `/bin/zsh` and `/bin/bash` 3.2 found a `wolf` that `~/.zprofile` and `~/.bash_profile` put on `PATH` with `-l` and not without it, and so did the Linux worker's bash 5.3; [Spikes 5 and 6](crates-wolf-core-src-session-decisions-spikes.md#spikes-5-and-6) has the tests that hold it.

The `remote-wolf` path skips the login shell rather than running the path through it. macOS's `/bin/tcsh -l -c 'echo login-ok'` printed ``Unknown option: `-l'``, while `/bin/tcsh -c "exec '/bin/echo' via-path"` ran, and a broken profile is the other reason to override, so the override is a whole escape hatch. The path is quoted in POSIX single quotes, a `'` as `'\''`.

## The ready line

A login profile may write to stdout before `wolf` runs, and those bytes would read as the start of a frame. So every remote command writes a line ending in `READY` first, and the client discards what precedes the first such line, up to `PREAMBLE_MAX` bytes. A line that ends in it, rather than one that equals it, takes a profile's last output written with no newline: with an exact match, `session_remote.rs`'s `a_login_profiles_output_before_the_ready_line_is_skipped` failed after `CHANNEL_TIMEOUT`.

The client writes nothing before the ready line, so a profile that reads stdin takes none of its frames. Stdout is the protocol from the ready line on, so the broker and the relay write every diagnostic to stderr, which `ssh` carries back, and `RemoteError::Unreachable` reports its tail.

## A channel is a socket pair

With one end of a socket pair as `ssh`'s stdin and stdout, `Remote::attach` returns a `UnixStream` that `SessionClient::connect` takes as it takes a session's socket, so a client has one transport. A `Command` holds the `Stdio` it was given until it is dropped, so a `Command` kept alive holds a second copy of `ssh`'s end, and a channel whose `ssh` died would never read an end of file. With the `Command` kept by `std::mem::forget`, `a_client_reattaches_after_the_link_drops` timed out waiting for the client's `connected()` to read false once the broker and the relay were killed.

## A restart keeps the saved tab

A client cannot attach to a server of another protocol version. Ending the session and starting it again under its ID gives it a server of the broker's own version, and keeps every tab's reference to the session valid. `end` deletes the session's `session_state` row, so `restart` reads the row first and writes it back before `ensure` starts the session, which then restores the tab with fresh shells. It ends the session through `Unattached`, since `end` is frozen and a server of any version answers it.

It waits until no server answers on the socket before it starts the session, since `ensure` starts nothing while a server answers there, and the ending server would then exit and take the session with it.

Both front-ends attach and restart through `attach::Host`, whose `Local` and `Remote` hide which of `registry::restart` and the broker's `restart` runs, and whose `AttachError::other_version` tells a mismatch from every other failure. So a route of either platform, of either machine, meets another version the same way, and wolf-ffi and wolf-gnome keep no attach code of their own to drift apart.

## A failed request closes the channel

The broker answers its requests in turn on one channel, so a late answer to a request that timed out would be read as the answer to the next one. A request ID would change every later frame of the broker's protocol. Closing the channel instead makes the `Remote` read unreachable, and its caller connects a new one through `Remotes`. A `failed` answer is a whole answer read in turn, so it keeps the channel in step and leaves it open.

## One Remote per machine

Every caller of a machine shares one broker channel through `Remotes`, as every channel to it shares one control connection ([The system ssh](#the-system-ssh)). `get` connects outside its lock, so a machine that waits on `ssh` holds up no other machine's callers, and of two connects that race, the later is kept.

## Ensure

A front-end's Start Again and its launch start a tab's session under its ID without ending a running one. `restart` would end it ([A restart keeps the saved tab](#a-restart-keeps-the-saved-tab)), and `open_dir` finds the session of the directory a client attached to last, which can be another session than the tab's.

## Describe

`wolf get-session --host` and `delete-session --host` report a session's clients, programs and `unsaved`, which only its server's hello and an unattached `describe` give, and `list` carries none of them. The broker answers `describe` with what `session::describe_session` reads on its machine, and the local `get-session` reads the same function, so the two report a session alike. A relay through `internal-attach` would open a channel of its own for each such command.

`describe` is a broker request the version 4 broker does not know, and that broker answers an unknown request `failed` with a decoding error. So a broker that knows `describe` speaks a later `PROTOCOL_VERSION` than one that does not, and a `wolf` that meets an older broker fails at its `broker` message with `RemoteError::Version`, which names the mismatch.

A body that changes takes a new version too. `described` carries `protocol`, which no broker before version 8 sends, so a `wolf` that meets such a broker fails at its `broker` message rather than reading `null` for a running session.
