# Retrospective: drop tokio's `net` feature from wolf-core (polish task 6)

Last verified at commit `3b9e72df95f9c4a8523addf15ecd8fa983c03d2e`.

The task carried recommendation 1 of [prep-1](prep-1.md): remove `"net"` from the `[dependencies]` tokio features in `crates/wolf-core/Cargo.toml`, repin `crate_universe` and commit the lock. It ran once through: `architect-1`, `coder-1`, both gates, `technical-writer-1` with nothing to write, and `reviewer-1`, who approved with no notes for the retrospective. The landed change is two lines: the manifest edit and `Cargo.Bazel.lock`'s `checksum` line.

It cost $3.50 in all: `architect-1` $1.92 (47 turns, 5.3 min), `coder-1` $0.55 (17 turns, 4.9 min), `technical-writer-1` $0.38 and `reviewer-1` $0.65 (measured: each transcript's `result` record).

## What went well

- **The documented repin worked first time on the macOS worker.** `coder-1` ran the command in `build.md` § "Repinning Rust dependencies" through `nix develop` and it exited 0. A second repin left `git diff | shasum` unchanged, and neither `MODULE.bazel.lock` nor `Cargo.lock` moved (measured: coder report 1). The red, the repin, the green, the second repin, a Linux `cargo build --locked` and the macOS gate all fit in under five minutes.
- **The stale-lock check made the falsifier free.** With the manifest edited and the landed lock in place, `bazel build --lockfile_mode=error //crates/wolf-core:wolf_core` failed with exit 48 in crate_universe's `determine_repin`, before any Rust compiled (measured: coder report 1, confirmed by review 1 §4). No test had to be written or disabled to show the gate would catch a missing repin.
- **Reading a pinned crate's source on macOS took two fetches.** `architect-1` ran `bazel fetch --repo=@@rules_rust++crate+crates__nvim-rs-0.9.2` and the same for tokio, as `.claude/skills/regina/agents/architect.md` points to `build.md` § "Reading a crate's source". That is how plan 1 D3 found that nvim-rs turns `net` on itself (measured: its transcript). [review-2-1](review-2-1.md) reports four wasted Linux probes for the same kind of read.

## What did not go well

- **No rework.** There was no rejection, failed gate, discrepancy or resumption: every prompt header after the architect's reads `passed` or `zero`, and both gates passed on both workers on their first run.
- **The reason prep-1 gave for deferring this change was wrong.** prep-1 says its `plan-1` D7 kept the feature "because the change moves `Cargo.Bazel.lock`, which a macOS worker cannot produce". `coder-1` produced it on the macOS worker with the documented command (measured), and `notes/tools-doc-lint-decisions.md` says only macOS can repin. Folding the edit into prep would have cost one repin, not a $3.50 task. Why prep-1 believed otherwise is a guess: `architect.md` step 7 says a new crate moves all three lockfiles and macOS has no `cargo`, and says nothing of a feature change.
- **The change does not alter what is built.** nvim-rs 0.9.2's `use_tokio` feature, which wolf-core enables, declares tokio with `full` and `net`, so feature unification keeps `net` on, and the repinned `Cargo.Bazel.lock` still lists both for `"tokio 1.52.3"` (measured: plan 1 D3, review 1 §2). The manifest now declares only what wolf-core uses, which is what prep-1 asked for, but a cleanup planner should expect no build or dependency saving from recommendations of this kind.
- **The architect was 55% of the cost again.** Within its 5.3 minutes, about a minute went to five reads of crate_universe's Rust and Starlark source in the output base, to predict that only the `checksum` line moves and `MODULE.bazel.lock` does not (measured: transcript timestamps). Plan 1 D4 and D5 still marked both unmeasured, and `coder-1`'s repin measured them in one command. [polish-5](polish-5.md) and the reports it lists record the same share. Here the prediction cost little, and nothing in the repository invited it beyond the general habit, so there is no recommendation for it.

## Recommendations

1. **Say in `architect.md` that a feature change needs no task of its own.** In step 7 "Dependencies" of `.claude/skills/regina/agents/architect.md`, beside the sentence on a new crate, add that a feature change which toggles no optional dependency moves only `Cargo.Bazel.lock`, which the macOS worker repins with `build.md`'s command, and leaves `Cargo.lock` alone. This task measured exactly that. It would have let prep-1 make this two-line edit in place rather than defer it to a task that cost $3.50.
