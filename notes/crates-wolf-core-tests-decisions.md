# wolf-core/tests decisions

Last verified at commit `81292dd42c91866f7616e4e19cdab1ed7a8456a9`.

The rationale behind the conventions of [`crates/wolf-core/tests/README.md`](../crates/wolf-core/tests/README.md), and of those [`crates/wolf-ffi/tests/README.md`](../crates/wolf-ffi/tests/README.md) shares with it.

## Widening a bound that flakes

A settle, wedge or bound constant that flakes is widened, never tightened. Tightening it makes a false pass likelier, or brings back the race the case pins.

## Canonical temp paths

macOS `/tmp` and `/var` are symlinks, and Neovim names buffers and swap files by the resolved path, so a temp path compared as written misses the one Neovim reports. Paths are canonicalized, or compared through `pwd -P`.

## Relative socket paths

An `OpenListener`'s socket path must fit `OPEN_SOCKET_PATH_MAX`. On regina's macOS worker no path under the temp dir is short enough, and `/tmp` is refused ([Temporary directory](gates.sh.md#temporary-directory)), so a test names its state dir relative to a dir its binary has entered. The working directory is process-global state, so a binary enters that dir once, before any case names a path in it ([Process-global state](#process-global-state)).

## In process and through a server, in one binary

A case runs in process and through a server as entries of one binary, so every platform runs it each way with no new target or gate, and a failure names its route by the entry's name. A case that holds for any client runs through a server too because the client is a second implementation of every `CoreApi` method it calls, and the in-process run beside it tells a regression of the client from one of core.

## Process-global state

libtest runs a binary's tests on parallel threads, so a case that sets process-global state races its neighbours unless it holds its file's lock or has the binary to itself. A case that counts the whole process's threads, descriptors or child processes owns its binary, because a neighbour's core would add its own.
