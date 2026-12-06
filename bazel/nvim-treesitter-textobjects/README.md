# bazel/nvim-treesitter-textobjects

Hermetic, pinned **nvim-treesitter-textobjects** plugin for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/nvim-treesitter-textobjects:nvim_treesitter_textobjects_tree` at `Contents/Resources/nvim-treesitter-textobjects/`. The plugin is bundled but inert. The captive `runtime/nvim/init.lua` prepends the tree to `runtimepath` when the sibling directory exists, so the `lua/` modules and the per-language `queries/<lang>/textobjects.scm` are resolvable, but nothing sources the plugin, calls its setup, or binds a textobject keymap, and Linux vendors no such tree.

The pin tracks the textobjects `main` branch, the one that targets the nvim-treesitter `main` that [`//bazel/nvim-treesitter`](../nvim-treesitter/README.md) pins. The plugin's files sit under an inner `nvim-treesitter-textobjects/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name. [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled and which layout of `main` it relies on.

## The pin

- Repo: `nvim-treesitter/nvim-treesitter-textobjects`, branch `main`
- Commit: `851e865342e5a4cb1ae23d31caf6e991e1c99f1e`
- Tarball: https://github.com/nvim-treesitter/nvim-treesitter-textobjects/archive/851e865342e5a4cb1ae23d31caf6e991e1c99f1e.tar.gz
- sha256: `8d5fd6d8f48021f941420053389c0b23ccbe136fb2deacc3872e42492fb8b9fa`
- Archive root dir: `nvim-treesitter-textobjects-851e865342e5a4cb1ae23d31caf6e991e1c99f1e`

## Bumping the pinned commit

1. Pick the new commit SHA on the `main` branch and update `_COMMIT` in `extensions.bzl`. The archive root name auto-follows.
2. Recompute the checksum: `curl -L https://github.com/nvim-treesitter/nvim-treesitter-textobjects/archive/<commit>.tar.gz -o txo.tar.gz && shasum -a 256 txo.tar.gz`. Update `_SHA256`.
3. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
4. Re-run `bazel test //bazel/nvim-treesitter-textobjects:nvim_treesitter_textobjects_tree_test`.
