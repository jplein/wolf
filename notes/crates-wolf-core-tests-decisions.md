# wolf-core/tests decisions

Last verified at commit `2e4197b3774e62ac44d4d153434ebd9958069664`.

The rationale behind the conventions of [`crates/wolf-core/tests/README.md`](../crates/wolf-core/tests/README.md), and of those [`crates/wolf-ffi/tests/README.md`](../crates/wolf-ffi/tests/README.md) shares with it.

## Widening a bound that flakes

A settle, wedge or bound constant that flakes is widened, never tightened. Tightening it makes a false pass likelier, or brings back the race the case pins.

## FSEvents timing

On macOS, FSEvents can hold a watch's events for many seconds and deliver them out of order, and it can drop those of a watch that predates a churn of the volume ([measured](wolf-core/fsevents.md)). No wider window covers a dropped event, so on macOS no case's pass depends on a delivery.

A watcher case on macOS takes fed events instead, the ones notify's FSEvents backend gives for its change, so it still proves wolf's filter, force and version rules; on Linux, where inotify is deterministic, it keeps the real watcher. A case that asserts when the rescan debounce decides feeds the registry through Neovim with the watcher off, since a delivery would split a burst or stretch a bound.

## Canonical temp paths

macOS `/tmp` and `/var` are symlinks, and Neovim names buffers and swap files by the resolved path, so a temp path compared as written misses the one Neovim reports. Paths are canonicalized, or compared through `pwd -P`.

## Relative socket paths

An `OpenListener`'s socket path must fit `OPEN_SOCKET_PATH_MAX`. On regina's macOS worker no path under the temp dir is short enough, and `/tmp` is refused ([Temporary directory](gates.sh.md#temporary-directory)), so a test names its state dir relative to a dir its binary has entered. The working directory is process-global state, so a binary enters that dir once, before any case names a path in it ([Process-global state](#process-global-state)).

## In process and through a server, in one binary

A case runs in process and through a server as entries of one binary, so every platform runs it each way with no new target or gate, and a failure names its route by the entry's name. A case that holds for any client runs through a server too because the client is a second implementation of every `CoreApi` method it calls, and the in-process run beside it tells a regression of the client from one of core.

## Process-global state

libtest runs a binary's tests on parallel threads, so a case that sets process-global state races its neighbours unless it holds its file's lock or has the binary to itself. A case that counts the whole process's threads, descriptors or child processes owns its binary, because a neighbour's core would add its own. nextest gives each test a process of its own, where these rules guard nothing, but Bazel and plain `cargo test` run a binary's tests on threads of one process, so the rules stand.

## No server outlives a run

A `wolf internal-server` outlives whatever starts it unless it is ended, and one left running holds a Neovim and the state dir it was given. A foreground child is the test's own, so its handle kills it on drop, a panic's included, and its state dir is relative for the reason [Relative socket paths](#relative-socket-paths) gives.

A daemon detaches, so no handle owns it, and only an end through its socket stops it. A guard that lists its directory's sessions ends only those that listen. When `session_daemon.rs`'s `start_server` case was made to return before its daemon listened, the case panicked before the daemon bound, the guard's listing found nothing, and the daemon and its Neovim ran on after the test. So on a panic the guard also waits, up to `SERVER_START_WAIT`, for each session the case learned the ID of to accept a connect, and ends it.

## A stand-in for ssh

No `sshd` runs in the gates, and the Linux worker has no `ssh`. The stand-in takes `ssh`'s arguments and runs the command as `sshd` does: the machine's shell with `-c` and the command, in the machine's home. It runs it under `env -i` with `HOME`, `SHELL`, `PATH=/usr/bin:/bin`, its own `TMPDIR` or `/tmp`, a `WOLF_STATE_DIR` relative to the machine's home, and the test's `WOLF_NVIM_BIN` and `WOLF_INIT_LUA`. The login shell, the ready line, the broker, the relay and the servers then run for real.

The stand-in's argument loop is `wolf_test_support::ssh_stand_in`'s, which wolf-ffi's and wolf-gnome's stand-ins share, so a change to the options `channel` passes is made once. Each test supplies what the stand-in does before the loop and what a call does after it.

Because the stand-in hands the remote `wolf` its Neovim and `init.lua`, the remote `wolf` finding its own runtime is left to [a person's checks](crates-wolf-core-src-session-decisions-spikes.md#spikes-5-and-6), with the network and authentication.

Each case's machine is a directory of its own, holding its home, its profile, its remote state and the stand-in's call files, so cases running in parallel share none of them, and a case's guard ends only the sessions under its own machine. `remote_base` asserts that neither `/usr/bin` nor `/bin` holds a `wolf`, so a lookup that passes found the machine's `wolf` through its profile or its path, never a system one.

The stand-in writes each call's arguments to a file named for its pid, and every `exec` from the stand-in to `wolf` keeps that pid, as a probe on each worker measured for session-d task 1. A case then reads the options each channel passed, and kills the channels' `wolf` processes by those pids to drop a link.

## Git in a test

A developer's git configuration, such as hooks, commit signing or a default branch, would change what a case's `git` commands make, so each command shuts it out. It does so in the command's environment rather than the process's because a variable set in the process is [process-global state](#process-global-state), and the core under test reads the process's configuration as a person's Wolf would.

So the core's git listing still reads the developer's global excludes file, as the git rule does, and one that matches a fixture's file changes that case's set. The fixtures are not made hermetic against it, which would take a local `core.excludesFile` in every repository a case makes.

## Interrupting a job

A `^C` typed the moment a pty's foreground process group stops being the shell's can be lost, and the job runs on. On 2026-12-24, in flakes-and-followups task 4, a pty probe typed `sleep 1000` into `/bin/sh` and wrote `^C` as soon as `tcgetpgrp` stopped naming the shell: macOS's bash 3.2.57 lost 38 of 40, and the Linux worker's bash 5.3.9 lost 18 of 40. Written once the job `sh -c 'echo job-$((6*7)); exec sleep 1237'` had printed `job-42`, a `^C` lost 0 of 60 on macOS and 0 of 40 on Linux.

The terminal list reports a program running at that same change of group, since `running` compares the foreground group with the shell's pid. With the list made to wait for that change before it answered, a case that typed `^C` once the list reported `sleep 1000` running failed 5 of 10 runs on macOS and 3 of 20 on Linux, the list still reporting the job after the `^C`. Waiting for its job's `job-42` first, `terminal_list.rs`'s case passed 25 of 25 on Linux under the same change.

## Timing session output

`WolfCore::open_terminal` starts the session's program, then waits on Neovim to bind the session's window, so the program's output can show before `open_session` returns, by as long as that bind takes. An interval a case times from its own sight of that output then comes out short.

On 2026-12-24, with that bind delayed 0.9 s, render-hold cases that timed the hold from their sight of `pre`, with the program sleeping 0.2 s between `pre` and the hold, failed 10 of 10 runs on macOS and 5 of 5 on Linux. A program held on `read` until the case's key starts its timed output no sooner than that key, so the case times from the key.
