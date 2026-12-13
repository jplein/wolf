# Retrospective: bump lighthouse.nvim from `431d3f6` to `d3dc28f`

Last verified at commit `7fccd8bcbbe16d4c8a9473616e161a178695b76b`.

The task moved the vendored lighthouse.nvim pin on both platforms: `_COMMIT` and `_SHA256` in `bazel/lighthouse/extensions.bzl`, the `lighthouse` entry of `flake.nix`'s `wolfVendoredPins`, a regenerated `MODULE.bazel.lock` (commit `aab5dee9`) and the pin lines of `bazel/lighthouse/README.md` (commit `7fccd8bc`). The upstream change was three light-palette values in `colors/lighthouse.lua`, so no test changed.

It went smoothly. Four invocations ran once each, with no rejection, failed gate, discrepancy or resume, and review 1 approved with no notes. They cost about $4.54 (measured, from each transcript's `result` record): `architect-1` $2.70 (55 turns, 7.2 minutes), `coder-1` $0.69 (8.3 minutes), `reviewer-1` $0.65 and `technical-writer-1` $0.49. The run took about 33 minutes, of which about 15 were Regina's implementation gate (measured: the gap between `coder-1`'s last call and `technical-writer-1`'s first).

## What went well

- **`bazel/lighthouse/README.md` § Bumping the pinned lighthouse commit, and the task file that followed it, named every site.** Plan 1 listed four files, predicted which entry of `MODULE.bazel.lock` would move, and predicted the leftover `git grep` hits after the coder (README lines 11 to 14). `coder-1`'s report says every prediction held, and review 1 §1 found the change matched the plan exactly.
- **The shared Lighthouse oracle made the bump a no-test change.** The colour tests read their expected values from the pinned `colors/lighthouse.lua` through `crates/wolf-test-support/src/lighthouse.rs` and `LighthouseColours.swift`. That consolidation is recommendation 4 of [regina-land-terminfo-2](regina-land-terminfo-2.md), carried out since. Review 1 §3 confirmed the light-palette tests ran against the new values on both platforms with no edit.
- **`crates/wolf-gnome/tests/vendored_pins.rs` guarded the two-sided pin again.** `coder-1` took its red by reverting `_COMMIT` in the remote snapshot only, and it failed naming `lighthouse commit` with both values (review 1 §4). [nerd-font-1](nerd-font-1.md) lists the tasks before this one that leaned on it.
- **The Linux gate runs the packaged tests.** `gates.sh`'s `package`, `package-layout` and `package-smokes` steps, recommendation 2 of [regina-land-terminfo-2](regina-land-terminfo-2.md), ran `packaged::the_packaged_binary_loads_the_vendored_lighthouse_and_orlando_under_cage` against the new tree. So plan 1 could leave those two checks to the gate, and `coder-1` ran nothing for them (implementation gate's Linux log).
- **The README states which highlight groups the pin defines.** Its paragraph on `WolfCursor`, `WolfTitlebar`, the terminal colours and `OrlandoCodeBlock`, recommendation 1 of [regina-land-terminfo-2](regina-land-terminfo-2.md), gave `architect-1` and `technical-writer-1` a short checklist to verify at the new commit, by line number in the fetched `lighthouse.lua`.
- **Both plan diffs applied unchanged.** `tools/plan-diff.sh extract … | git apply` exited 0 for `coder-1` and for `technical-writer-1`, each in its first call after reading the plan (their transcripts).

## What did not go well

- **The pin is written out in a fourth place that nothing checks.** The commit and sha256 sit in `extensions.bzl`, in `flake.nix` and in four lines under `## The pin` in `bazel/lighthouse/README.md`; `vendored_pins.rs` compares only the first two. So plan 1 split a hex swap across two agents' diffs, and `coder-1` had to expect leftover hits on the README. It cost little here, since the task's `git grep` done condition caught the README, and the technical writer runs after every implementation gate anyway (`flow.yaml`).
- **The architect was 60% of a mechanical task's cost**, $2.70 of $4.54 (measured). Calls 8 to 36 (18:45 to 18:48) swept the tests for hard-coded light colours in hex, `0x`, decimal and float forms, as the task asked, and found none to change. The sweep was the task's own check, so nothing here is recommended for it.
- **The architect's context grew to about 130,000 tokens** on whole reads of `.claude/skills/regina/agents/coder.md` (twice, 26 KB) and `vendored_pins.rs` (33 KB), and a scratch copy of the checkout to run `doc_lint --root` on a README edit that adds no link, as `architect.md` asks (measured from its transcript; which part drove the cost is a guess).

## Recommendations

1. **Drop the restated pin from `bazel/lighthouse/README.md`.** Replace the Commit, sha256 and Archive root dir lines under `## The pin` with one sentence naming `_COMMIT` and `_SHA256` in `extensions.bzl` as the pin, and keep the Tarball line as a pattern with `<commit>`, as the bump steps already write it. A bump then touches only code files and needs no technical-writer diff. The `ia-writer-mono`, `jetbrains-mono`, `nerd-fonts-symbols`, `nvim-treesitter`, `nvim-treesitter-textobjects` and `orlando` READMEs under `bazel/` restate their pins the same way.
