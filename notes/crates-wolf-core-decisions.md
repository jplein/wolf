# wolf-core decisions

Last verified at commit `14b2581c898a58ddc364628bb88535ebfcb8394a`.

The rationale behind the decisions of [`crates/wolf-core/README.md`](../crates/wolf-core/README.md). The decisions of the crate's modules are explained in [the `src/` decisions](crates-wolf-core-src-decisions.md).

## The one hard rule

> `wolf-core` must compile with no GUI toolkit in its dependency tree.

This is what lets one core serve both front-ends, and it is checked, not assumed. The `wolf-core-deps` gate of [`gates.sh`](../gates.sh) lists core's dependency graph on each platform, and fails on any entry that matches a pattern in [`tools/lint/wolf_core_forbidden_deps.txt`](../tools/lint/wolf_core_forbidden_deps.txt). How and why each platform lists the graph is in the gates notes, for [Linux](gates.sh.md#linux-gates) and [macOS](gates.sh.md#macos-gates).

The gate lists the graph of [`wolf-test-support`](../crates/wolf-test-support/README.md) too, though core does not depend on it. Every real-Neovim test of wolf-core and wolf-ffi, a `wolf_nvim_test`, links it, as does any other Bazel test that lists it in its `deps`, so a GUI crate in its graph would enter the Bazel graph, which the GTK stack is kept out of.

The gate does not repin. After any dependency or feature change, repin `crate_universe`, because a feature change moves the Bazel lockfile even when no crate node is added.

`wolf-gnome` is given no Bazel target at all, which is how the GTK stack stays out of the Bazel graph.

Every dependency here was chosen partly because it is GUI-free:

| Need | Dependency | Note |
| --- | --- | --- |
| State database | `rusqlite` (`bundled`) | Vendors SQLite via `cc`, so no system SQLite to provision. Probe SQLite's behaviour through this vendored build, never the host's `sqlite3` or Python's: those are other builds, and macOS's own keeps a failed connection's `-wal` and `-shm` where the vendored one deletes them ([`tests/db.rs`](../crates/wolf-core/tests/db.rs)) |
| File traversal | `ignore` | ripgrep's pure-Rust walker, for a root outside a git working tree |
| Project listing in a git repository | `gix` (`dirwalk`, `sha1`) | Reads the index and walks the untracked files in process, so no machine needs a `git` and macOS never opens the Command Line Tools' install dialog ([why](wolf-core/search.md#reading-a-repository-with-gix)) |
| File watching | `notify` (`=8.2.0`) | FSEvents through `fsevent-sys` on macOS, inotify on Linux. Pinned exactly because 8.2.1 swaps in `objc2-core-*` bindings, which the `wolf-core-deps` gate rejects. |
| Config | `serde` (`derive`), `serde_yaml`, `dirs` |  |
| State | `serde_json` |  |
| Markdown preview | `pulldown-cmark`, `pulldown-cmark-escape` |  |
| Math preview | `pulldown-latex` | Adds only `bumpalo` |
| Terminal emulation | `wolf-vt` | The workspace binding over libghostty-vt, linked statically; [Building libghostty-vt](../specs/terminal-panes.md#building-libghostty-vt) owns the pin |
| Ptys and processes | `libc` | `posix_openpt`, `grantpt`, `unlockpt`, `TIOCGPTPEER`, `TIOCPTYGNAME`, `pipe2` (from `libc` on Linux, from core's own declaration on macOS), `setsid`, `TIOCSCTTY`, `TIOCSWINSZ`, `TIOCGWINSZ`, signals, `getpwuid_r` and `proc_pidinfo`, hand-rolled in place of a pty crate |
| Random window and tab IDs | `libc` | `getentropy`, in place of the `uuid` crate, which would add a dependency for 16 bytes and two masks |
| The `wolf` command's channel | none | std Unix-domain sockets and `serde_json` |
| The session protocol | `rmpv`, `serde_json` | Length-prefixed msgpack frames over std Unix streams. A typed body goes through `serde_json`'s value tree, so the protocol adds no crate ([why](crates-wolf-core-src-session-decisions.md#serde-through-serde_jsons-tree)) |
| Content search | none | Shells out to a pinned `rg` subprocess located via `WOLF_RG_BIN`, which in a git working tree reads the files the gix listing gives |
| Remote sessions | none | Runs the system `ssh` as a subprocess ([why](crates-wolf-core-src-session-decisions-remote.md#the-system-ssh)) |

The `wolf` command's channel and content search are the pattern to follow when adding a capability: prefer a subprocess or a hand-rolled implementation over a crate that might drag a toolkit in. The project listing is the exception: no relocatable `git` exists to ship in the macOS bundle as `rg` ships, and the `wolf-core-deps` gate passes gix's graph.

## Re-exports at the crate root

`lib.rs` re-exports every public item at the crate root, so a consumer writes `wolf_core::Snapshot` and never needs to know which module owns a type. `app_state` is the exception, reached as `wolf_core::app_state::…`, because its `Cursor`, a saved pane's cursor, would collide with the root's `render::Cursor`. `session` is the other: its names, such as `Hello`, `Call` and `Attach`, mean something only inside the protocol, so only the client, the server, their options and `SessionError` are re-exported.

## The wolf command lives in this crate

The `wolf` command is `src/bin/wolf/main.rs` in this crate, not a crate of its own. The client and the listener share one protocol module, `open_channel.rs`, so the two sides cannot drift, and the command links no GUI toolkit because core has none. The same binary is the session server, as `wolf internal-server`, and the remote end of a client's channels, as `wolf internal-broker` and `wolf internal-attach`, since a remote machine needs only `wolf` on its `PATH` ([Processes](session-implementation-plan.md#processes)).

## The long document

One generator writes the long document, so that a reading of a test, a command or a platform and another's are of the same text, and a later reading compares with an earlier one. It writes the same bytes on every platform and at every run, from a word list and a SplitMix64 generator of its own, never a library's random numbers, whose sequence a new version can change, and `markdown_long_document.rs` pins the default document's byte count and hash.

It is generated and never committed, since the repository commits no generated file over 100,000 bytes, and its line count is an argument, so that a check times a cost on a short document and on a long one. Its shape is that of the user's file it stands for, which [Typing in a long document](edit-in-place-measurements-typing.md) compares.

It lives in wolf-core's library, beside `swap_metrics`, so that wolf-core's tests and examples and wolf-gnome's tests call it, and wolf-ffi can hand it to a Swift test as a free fn, as it hands `swap_metrics`' script. `wolf-test-support` could not hold it, since no shipped crate may depend on that one.
