# `tools/` decisions

Last verified at commit `d7482036c4f1aaf81c61cd08c3901bd11c8146d3`.

The rationale for the decisions in [`tools/README.md`](../tools/README.md).

## The Neovim probe

On macOS the probe's binary is always Bazel's, never an exported `WOLF_NVIM_BIN`, because the pinned Neovim there is the one the app bundles.

The client is Lua run by the pinned Neovim, which needs no other runtime: neither dev shell's `python3` has `msgpack`, and the Darwin shell has no `cargo`, `lua` or `luajit`. It speaks msgpack-rpc itself, over the pipes of a `vim.uv.spawn` child, with `vim.mpack`'s unpacker, which keeps a message cut between two reads. `jobstart` with `rpc` cannot carry a UI: measured on the pinned Neovim, an `nvim_ui_attach` over it fails with an empty error and the child exits 1.

Every read is a non-fast request, which Neovim answers only after it has consumed the keys fed before it, so no step sleeps. `--mode` reads `mode(1)` through `nvim_eval` for that reason: `nvim_get_mode` is `api-fast`, which Neovim may answer before the keys. A read prints from its request's handler, which runs where the answer arrives among Neovim's messages, so it keeps its place among the events.

With `--ui`, each step ends with an `nvim_exec_lua` of `nvim__redraw({ flush = true })`, which sends what Neovim drew before it answers. Measured on the pinned Neovim, a request that redraws, such as an `nvim_command` that sets a line, is answered before its `flush`, and without that request the last step's `flush` was lost in 20 runs of 20, the probe having killed Neovim first. With nothing drawn since the last `flush` it sends nothing, so it adds no `flush` of its own.

`--ui` starts Neovim without `--headless`, as core does, so that it reads its configuration only once the UI is attached: measured with `init.lua`, `_G.wolf_setup_layout` is nil before the attach and defined after it. `--wolf` needs `--ui` for that reason. Each request Neovim sends is answered with nil, since `init.lua`'s `wolf_sync_windows` waits on its `wolf_barrier` until core answers.

The probe holds its own copies of `ui_attach`'s options, `spawn`'s arguments and environment and `set_up`'s helpers, which `nvim_probe_test.sh` compares with `nvim.rs`, rather than reading `nvim.rs` as it runs. A change to how core starts Neovim then fails the gate of the change that makes it, and no probe run depends on the form of Rust source.

## The plan diff

`cut` takes each owner's paths from the architect rather than from `flow.yaml`'s write sets, which overlap: `README.md` is in the coder's set and the technical writer's, and `BUILD.bazel` in the test writer's and the coder's. Which owner edits a file is the plan's choice.

`cut` refuses a second block for an owner because `extract` prints the first, which a second cut would leave in force. `extract` prints nothing from a block with no closing line, so that its pipe into `git apply` never applies a truncated diff.
