# wolf-core/tests decisions

Last verified at commit `81292dd42c91866f7616e4e19cdab1ed7a8456a9`.

The rationale behind the conventions of [`crates/wolf-core/tests/README.md`](../crates/wolf-core/tests/README.md), and of those [`crates/wolf-ffi/tests/README.md`](../crates/wolf-ffi/tests/README.md) shares with it.

## Widening a bound that flakes

A settle, wedge or bound constant that flakes is widened, never tightened. Tightening it makes a false pass likelier, or brings back the race the case pins.

## Canonical temp paths

macOS `/tmp` and `/var` are symlinks, and Neovim names buffers and swap files by the resolved path, so a temp path compared as written misses the one Neovim reports. Paths are canonicalized, or compared through `pwd -P`.

## Process-global state

libtest runs a binary's tests on parallel threads, so a case that sets process-global state races its neighbours unless it holds its file's lock or has the binary to itself. A case that counts the whole process's threads, descriptors or child processes owns its binary, because a neighbour's core would add its own.
