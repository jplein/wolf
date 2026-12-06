# bazel/nvim-treesitter

Hermetic, pinned **nvim-treesitter** plugin for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/nvim-treesitter:nvim_treesitter_tree` at `Contents/Resources/nvim-treesitter/`.

The captive `runtime/nvim/init.lua` uses the tree as a `runtimepath` query provider and, when the user parser dir resolves, sources its `plugin/` loader and calls `setup` to give `:TSInstall` a durable `install_dir`. On Linux the devShell's `WOLF_NVIM_TREESITTER_DIR` supplies the same tree shape. [`runtime/nvim`](../../runtime/nvim/README.md) owns the resolution order and the activation.

The plugin's files sit under an inner `nvim-treesitter/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name, and `main`'s `runtime/queries/` is lifted back to `queries/`, where `init.lua`'s single `runtimepath` entry finds them. [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled.

## The pin

The pin tracks nvim-treesitter's `main` branch rather than `master`, whose markdown injections fail on the Neovim query loader; [`extensions.bzl`](extensions.bzl)'s docstring has the measurement. `//crates/wolf-ffi:treesitter_highlight` is the proof that fenced-code injection is live on `main`.

- Repo: `nvim-treesitter/nvim-treesitter`, branch `main`
- Commit: `e289100ff98969e118c702199d88b764ce9e7fdf`
- Tarball: https://github.com/nvim-treesitter/nvim-treesitter/archive/e289100ff98969e118c702199d88b764ce9e7fdf.tar.gz
- sha256: `f4b626bb41f5408c02dcbd7f40c0236d83248a0822fa872d7c16c0752672cb16`
- Archive root dir: `nvim-treesitter-e289100ff98969e118c702199d88b764ce9e7fdf`

The commit matches the nvim-treesitter the Linux flake lock builds, so both platforms ship the same queries; the match is kept by hand, and a `nix flake update` that moves it owes the bump below.

## Bumping the pinned nvim-treesitter commit

Bump this **together with** the parser revisions in [`bazel/treesitter-parsers`](../treesitter-parsers/README.md), which come from this commit's `lua/nvim-treesitter/parsers.lua`, so queries and parsers stay version-matched.

1. Take the commit the Linux lock's nvim-treesitter is built from and update `_COMMIT` in `extensions.bzl`. The archive root name (`nvim-treesitter-<commit>`) auto-follows.
2. Recompute the checksum: `curl -L https://github.com/nvim-treesitter/nvim-treesitter/archive/<commit>.tar.gz -o nvts.tar.gz && shasum -a 256 nvts.tar.gz`. Update `_SHA256`.
3. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
4. Re-run `bazel test //bazel/nvim-treesitter:nvim_treesitter_tree_test`, `//bazel/treesitter-parsers:queries_compile_test` (every vendored query compiles against its pinned grammar) and `//crates/wolf-ffi:treesitter_highlight` (the proof that fenced-code injection is live).
