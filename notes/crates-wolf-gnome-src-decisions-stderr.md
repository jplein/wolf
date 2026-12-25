# wolf-gnome/src decisions: stderr writes

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md), the rationale behind the decisions of [`crates/wolf-gnome/src/README.md`](../crates/wolf-gnome/src/README.md) that concern writes to stderr.

## Stderr writes

Rust's runtime ignores `SIGPIPE` before `main`, and core ignores it for the whole process ([Liveness and restart](wolf-core/threading.md#liveness-and-restart)), so a write to a stderr whose reader is gone fails with `EPIPE` rather than killing the app. `eprintln!` and `println!` turn that failure into a panic. gtk4 0.11.3 runs a callback, such as a `set_draw_func` closure, behind an `extern "C"` trampoline with no `catch_unwind`, so a panic there aborts the process, and glib 0.22.7 catches one inside a future it polls and ends that future. A lost diagnostic costs less than either.

The rule is clippy's `print_stderr` and `print_stdout` rather than a script under `tools/lint/`, because they match the expanded macro: a comment or a string naming one passes, and `std::eprintln!` fails. They are attributes of the crate roots rather than a `[lints]` table in `Cargo.toml`, which would reach `tests/`, whose harness prints through libtest's capture.
