# tools

Build-time developer tooling, part of no shipped artifact. The rationale for the decisions below is in [the decisions of `tools/`](../notes/tools-decisions.md).

- [`doc-lint/`](doc-lint/README.md) — the comment-limit, doc-reference, `notes/` mirror and Markdown link checker; a standalone Rust workspace run by both platforms' gates.
- [`lint/`](lint/README.md) — the Bazel lint and format targets for the macOS host, and the checks `gates.sh` runs on both platforms.
- [`wolf-pointer-inject/`](wolf-pointer-inject/README.md) — a long-lived Wayland `zwlr_virtual_pointer_v1` client that holds the seat's pointer capability open and injects motion / button / axis events; Linux-only, built by `flake.nix` into the devShell, used by the `wolf-gnome` cage pointer smokes.

Of the scripts here only `refresh-xcode.sh` has a Bazel target, [`//:refresh_xcode`](../build.md#after-an-xcode-update), and no gate runs the smokes among them. `wolf-macos-app-smoke.sh` runs [the app-launch smoke](../build.md#the-app-launch-smoke) on macOS through its stdlib-only Python harness, whose module docstring holds the scenario and each check. `wolf-package-smoke.sh` runs [the packaged artifact's tests](../build.md#the-nix-package) on any Linux host.

## The Neovim probe

`nvim-probe.sh STEP...` asks the pinned Neovim a question on either platform, in the dev shell, as [`build.md`](../build.md#running-the-pinned-neovim) shows. It runs the steps in order against one `nvim --embed --headless --clean`, started in a scratch directory under `TMPDIR` that holds Neovim's state, temporary files and socket, and that it removes:

- `--lua FILE` runs the file and prints its return value, unless that is nil. A relative `FILE` resolves against the caller's directory.
- `--ex CMD` runs an Ex command.
- `--keys KEYS` feeds keys in `<>` notation through `nvim_input`, as core does.
- `--eval EXPR` prints a Vimscript expression's value.
- `--mode` prints `mode(1)`.
- `--lines` prints the current buffer's lines.

Each read prints one line of JSON. It exits 0 when every step ran; 1 when Neovim answers a step with an error, does not answer within `STEP_TIMEOUT_MS`, or `nvim_input` takes fewer bytes than given; and 2 on a usage or setup error, such as a run outside the dev shell, no executable Neovim or a Bazel failure.

It takes Linux's `WOLF_NVIM_BIN`, and on macOS always builds `//bazel/nvim:nvim_tree`, never reading an exported `WOLF_NVIM_BIN`. It writes nothing in the checkout. Its client, `nvim-probe.lua`, is Lua that the pinned Neovim runs as `nvim --clean -l`, and every read, `--mode` included, is a request Neovim answers only after the keys fed before it, so no step sleeps ([why](../notes/tools-decisions.md#the-neovim-probe)). [`lint/nvim_probe_test.sh`](lint/nvim_probe_test.sh) tests it in both platforms' gates.

What a probe cannot show:

- No UI is attached, so a behavior that rests on core's `ext_messages` UI can differ.
- A key that waits for another, such as a lone `g`, leaves the next read unanswered until the step timeout.
- A fed command that itself takes events, such as `:sleep`, lets a read be answered before the keys after it.

## The plan diff

`plan-diff.sh` carries the edits a regina plan hands an owner as a diff, as [the architect's definition](../.claude/skills/regina/agents/architect.md#before-you-plan) and the owners' say. The form of a plan's diff block is this script's alone.

- `extract PLAN AGENT` prints the diff in `PLAN`'s first block for `AGENT`, for `git apply`. It prints nothing and exits 1 when `PLAN` holds no closed block for `AGENT`.
- `cut TREE PLAN AGENT PATH...`, run from the checkout, cuts `AGENT`'s diff from `TREE` by the `PATH`s, checks it with `git apply --check` against the checkout, prints its diffstat and appends its block to `PLAN`, after a `## Diffs` heading it adds when `PLAN` has none. It appends nothing and exits 1 when a `PATH` has no change in `TREE`, the diff does not apply, or `PLAN` already holds a block for `AGENT`.
- `replace FILE OLD NEW`, with which the architect drafts each edit in `TREE`, replaces the text the file `OLD` holds with the text the file `NEW` holds, in `FILE`. Each text drops its trailing newlines first, so that one a heredoc wrote matches mid-line, and `FILE` is written in place, so that it keeps its mode. It changes nothing and exits 1 unless `FILE` holds `OLD`'s text exactly once, an overlapping match counted.

`TREE` is a copy of the checkout made a git repository of its own, with everything staged before any draft goes in. `cut` diffs `TREE` against that index, so an edit to the checkout since the copy can fail the check, and it writes the index, so `TREE` lies outside the checkout. The plan names each owner's `PATH`s ([why](../notes/tools-decisions.md#the-plan-diff)).

Every mode exits 2, with an `ERROR:` line, on a usage error; `extract` and `cut` too on a `PLAN` that does not exist, `cut` on a `TREE` inside the checkout, and `replace` on a `FILE`, `OLD` or `NEW` that does not exist or an `OLD` with no text. The script runs under macOS `/bin/bash` 3.2 and BSD awk as well as the dev shell's tools, and [`lint/plan_diff_test.sh`](lint/plan_diff_test.sh) tests it in both platforms' gates.
