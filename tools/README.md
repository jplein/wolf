# tools

Build-time developer tooling (not part of any shipped artifact).

- [`doc-lint/`](doc-lint/README.md) — the comment-limit, doc-reference, `notes/` mirror and Markdown link checker; a standalone Rust workspace run by both platforms' gates.
- [`lint/`](lint/README.md) — the Bazel lint and format targets for the macOS host: clippy and rustfmt (Rust), swift-format (Swift), the markdown checker and the doc-lint comment check.
- [`wolf-pointer-inject/`](wolf-pointer-inject/README.md) — a long-lived Wayland `zwlr_virtual_pointer_v1` client that holds the seat's pointer capability open and injects motion / button / axis events; Linux-only, built by `flake.nix` into the devShell, used by the `wolf-gnome` cage pointer smokes.

## Files

#### `nvim-probe.sh`

Purpose: asks the pinned Neovim a question on either platform, in the dev shell, as [`build.md`](../build.md#running-the-pinned-neovim) shows. It takes Linux's `WOLF_NVIM_BIN` or builds `//bazel/nvim:nvim_tree` on macOS, and runs [`nvim-probe.lua`](#nvim-probelua) on it with Neovim's state, temporary files and socket in a scratch directory under `TMPDIR`, which it removes.

**Public API** — `nvim-probe.sh STEP...` runs the steps in order against one `nvim --embed --headless --clean` started in that directory:

- `--lua FILE` runs the file and prints its return value, unless that is nil. A relative `FILE` resolves against the caller's directory.
- `--ex CMD` runs an Ex command.
- `--keys KEYS` feeds keys in `<>` notation through `nvim_input`, as core does.
- `--eval EXPR` prints a Vimscript expression's value.
- `--mode` prints `mode(1)`.
- `--lines` prints the current buffer's lines.

Each read prints one line of JSON. It exits 0 when every step ran; 1 when Neovim answers a step with an error, does not answer within `STEP_TIMEOUT_MS`, or `nvim_input` takes fewer bytes than given; and 2 on a usage or setup error, such as a run outside the dev shell, no executable Neovim or a Bazel failure.

**Decisions** — on macOS the binary is always Bazel's, never an exported `WOLF_NVIM_BIN`: the pinned Neovim there is the one the app bundles. Every Bazel command passes `--lockfile_mode=error`, and the build `--symlink_prefix=/`, so a probe writes nothing in the checkout.

#### `nvim-probe.lua`

Purpose: the msgpack-RPC client `nvim-probe.sh` runs as `nvim --clean -l`, with the scratch directory and then the steps as its arguments. It is not run on its own.

**Decisions**

- It is Lua run by the pinned Neovim, whose `jobstart` with `rpc` needs no other runtime: neither dev shell's `python3` has `msgpack`, and the Darwin shell has no `cargo`, `lua` or `luajit`.
- Every read is a non-fast request, which Neovim answers only after it has consumed the keys fed before it, so no step sleeps. `--mode` reads `mode(1)` through `nvim_eval` for that reason: `nvim_get_mode` is `api-fast`, which Neovim may answer before the keys.
- It kills Neovim and waits for it before exiting, since `jobstop` returns without waiting, so nothing writes in the directory the wrapper removes.

**Gotchas**

- No UI is attached, so a behavior that rests on core's `ext_messages` UI can differ.
- A key that waits for another, such as a lone `g`, leaves the next read unanswered until the step timeout.
- A fed command that itself takes events, such as `:sleep`, lets a read be answered before the keys after it.

#### `wolf-macos-app-smoke.sh`

Purpose: the on-demand macOS entry point of the app-launch smoke. It refuses off macOS, inside a regina worker or a Bazel test, outside this user's unlocked GUI session, with no `bazel` or `python3` on `PATH`, and given any argument ([why](../notes/tools/wolf-macos-app-smoke.sh.md#why-these-refusals)); otherwise it builds `//crates/wolf-macos:Wolf` and `exec`s the harness on the resolved `Wolf.zip`. It has no Bazel target and no gate runs it; [`build.md`](../build.md#the-app-launch-smoke) says when and how to.

#### `wolf-macos-app-smoke.py`

Purpose: the stdlib-only harness behind `wolf-macos-app-smoke.sh`. It launches a private copy of the bundle twice against isolated state and config directories and drives it only through Neovim over a prelude socket. Its checks: `:WolfSplitVertical`, `:WolfZoomPane` and `:WolfTerminal` take effect through the drained Ex-command route (C3, C1, C2), `:WolfQuitApplication` exits cleanly (Q) and saves the zoom (R1), the relaunch reopens zoomed (R2), and Toggle Terminal from that zoom unzooms (C2z). Its module docstring holds the scenario and each check's falsifying edit, and [its notes](../notes/tools/wolf-macos-app-smoke.py.md) the launch, isolation and Neovim-driving decisions.

#### `wolf-package-smoke.sh`

Purpose: the packaged-artifact evidence run: it builds `.#wolf-gnome`, prints the store path it resolved, and drives every `#[ignore]`d test that reads or launches that path. The Linux gate's [package steps](../notes/gates.sh.md#package-gates) run the same tests; this script runs them alone, on any Linux host. Linux-only, run from anywhere, and never beside another `cargo test`, for the reason [`build.md`](../build.md#building-and-testing) gives.
