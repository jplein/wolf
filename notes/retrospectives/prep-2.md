# Retrospective: the macOS self-pipe close-on-exec from creation (prep task 2)

Last verified at commit `326b6664b64aaaa814f8145185fe1441c6bfc229`.

The task replaced the macOS `pipe` plus `fcntl` in `crates/wolf-core/src/terminal/pty.rs` with a `pipe2` that core declares itself, and added `crates/wolf-core/tests/terminal_self_pipe.rs`. It took five invocations, one each of architect, test writer, coder, technical writer and reviewer, for $8.90 and about 24 minutes in all. There was no round trip: both gates passed on their first run on both workers, and review 1 approved with no note for a notes pass.

## What went well

- **The plan's three diffs landed byte for byte.** `plan-1` carried a `test-writer`, a `coder` and a `technical-writer` diff, each checked with `git apply --check` against the tree as found (measured: `architect-1`'s transcript). Review 1 compared each with the landed diff and found them identical, and the later invocations cost $0.61, $0.81 and $0.60. This is the hand-off [room-3](room-3.md) recommendation 1 asks the definitions to require, come up again.
- **`build.md`'s "Reading a crate's source" made the `libc` check one command.** `architect-1` fetched `libc` 0.2.186 and grepped it for `pipe2` on its first try, which became `plan-1` M4. This came up in [pre-session-15](pre-session-15.md) and earlier: keep that section.
- **`terminal_cloexec.rs` was a template the new test could copy.** Its own-binary rule, its `FD_DIR` per platform and its `BUILD.bazel` comment gave `terminal_self_pipe` its shape, and `crates/wolf-core/tests/README.md` already said why such a case owns its binary. `test-writer-1` applied the diff and ran it green on both platforms in 17 turns.
- **`regina on linux` let the architect measure the Linux premise before hand-off.** `plan-1` M5 measured the `S_IFIFO` and access-mode premise on the Linux worker, and both falsifiers then failed at the assertion the plan named (measured: `coder-1`'s report and review 1 §4).

## What did not go well

- **`architect-1` was 61% of the task's cost.** It cost $5.43 over 104 turns and 14 minutes. Measured from its transcript, most of it went on two C probes, a Rust probe, `clippy-driver` harnesses for both drafts and a scratch tree for the diffs, which is what made every later step cheap. Nothing in the repository invited extra work here beyond the item below.
- **Finding the Bazel `rustc` for a probe took four commands again.** `architect-1` guessed the repository `rules_rust++rust+rust_darwin_aarch64__…_stable_tools`, whose fetch failed, then queried `@rust_toolchains//:all` to find `rust_macos_aarch64` (measured: its Bash calls 30 to 34, about 70 s). [room-3](room-3.md) found the same gap: no document gives that path for a standalone compile.
- **The macOS minimum now binds wolf-core, and only a doc comment says so.** Review 1's first note: `pty.rs` links `pipe2` strongly, which macOS has from 27.0, and a lower `minimum_os_version` would still link (`plan-1` M2 and M3 linked at 11.0) but fail at launch. The [platform and build](../crates-wolf-macos-decisions.md#platform-and-build) decision says the two minimum settings change together and names no code that depends on them.
- **One row of `notes/crates-wolf-core-decisions.md` is loose.** Review 1's second note: its `libc` row lists `pipe2`, which on macOS is now core's own declaration. The plan and the review both judged the row still true, so it is optional.
- **The notes pass did not run.** Review 1 approved with no note for the coder, the test writer or the technical writer, so each owner's notes cost was $0, and neither `check-implementation-notes` nor `check-documentation-notes` ran.

## Recommendations

1. **Record that wolf-core depends on the macOS minimum.** Review 1's note: in `notes/crates-wolf-macos-decisions.md` under "Platform and build", or in `crates/wolf-macos/README.md` beside the minimum, name the `pipe2` declaration in `crates/wolf-core/src/terminal/pty.rs` as a reason the minimum cannot drop below 27.0. Whether it belongs in `specs/architecture.md` instead is a design call. Without it, a person lowering `minimum_os_version` gets a build that passes and an app that fails at launch on the older system.
2. **Give the Bazel `rustc` path for scratch probes in `build.md`.** This is the gap [room-3](room-3.md) recorded, come up again: beside "Reading a crate's source", give the `bazel fetch` of `@@rules_rust++rust+rust_macos_aarch64__aarch64-apple-darwin__stable_tools` and its `bin/rustc` and `bin/clippy-driver`. Here it would have saved a failed fetch and two queries, about 70 s.
3. **Optionally reword the `libc` row of `notes/crates-wolf-core-decisions.md`.** Review 1's note: say that `pipe2` comes from the `libc` crate on Linux and from core's own declaration on macOS. Any task that next edits that file can carry it.
