# wolf-core/src/session decisions: spikes

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

A part of [the session decisions](crates-wolf-core-src-session-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md) that concern the spikes: what they measured, and what only a person checks.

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
- That an `ssh` started from `Wolf.app` or `wolf-gnome` finds the user's agent through `SSH_AUTH_SOCK`, and that the `ControlPersist` master holds none of the application's pipes once it quits. `wolf-gnome` opens no remote session until delivery d3.

## Checks only a person can run
