# `tools/` decisions

Last verified at commit `d907e0667ac5ac1fb8aac4de038f9feececceb4c`.

The rationale for the decisions in [`tools/README.md`](../tools/README.md).

## The Neovim probe

On macOS the probe's binary is always Bazel's, never an exported `WOLF_NVIM_BIN`, because the pinned Neovim there is the one the app bundles.

The client is Lua run by the pinned Neovim, whose `jobstart` with `rpc` needs no other runtime: neither dev shell's `python3` has `msgpack`, and the Darwin shell has no `cargo`, `lua` or `luajit`.

Every read is a non-fast request, which Neovim answers only after it has consumed the keys fed before it, so no step sleeps. `--mode` reads `mode(1)` through `nvim_eval` for that reason: `nvim_get_mode` is `api-fast`, which Neovim may answer before the keys.
