# `tools/` decisions

Last verified at commit `8c3f624d63304eac97982287295b4c69627d302a`.

The rationale for the decisions in [`tools/README.md`](../tools/README.md).

## The Neovim probe

On macOS the probe's binary is always Bazel's, never an exported `WOLF_NVIM_BIN`, because the pinned Neovim there is the one the app bundles.

The client is Lua run by the pinned Neovim, whose `jobstart` with `rpc` needs no other runtime: neither dev shell's `python3` has `msgpack`, and the Darwin shell has no `cargo`, `lua` or `luajit`.

Every read is a non-fast request, which Neovim answers only after it has consumed the keys fed before it, so no step sleeps. `--mode` reads `mode(1)` through `nvim_eval` for that reason: `nvim_get_mode` is `api-fast`, which Neovim may answer before the keys.

## The plan diff

`cut` takes each owner's paths from the architect rather than from `flow.yaml`'s write sets, which overlap: `README.md` is in the coder's set and the technical writer's, and `BUILD.bazel` in the test writer's and the coder's. Which owner edits a file is the plan's choice.

`cut` refuses a second block for an owner because `extract` prints the first, which a second cut would leave in force. `extract` prints nothing from a block with no closing line, so that its pipe into `git apply` never applies a truncated diff.
