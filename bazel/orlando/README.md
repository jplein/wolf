# bazel/orlando

Hermetic, pinned **orlando** Neovim plugin for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/orlando:orlando_tree` at `Contents/Resources/orlando/`, and the captive `runtime/nvim/init.lua` conditionally prepends it to `runtimepath` and sources `plugin/orlando.lua`. The wolf-gnome package installs the same tree under `share/wolf/nvim/orlando/`. The load is a strict no-op when the tree is absent, as in a checkout.

The plugin's files sit under an inner `orlando/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name. [`extensions.bzl`](extensions.bzl) says how the tree is assembled and which upstream files it leaves out.

## The pin

- Commit: `c960cf3e1c24fbdd2e6fb30ab9c8022cdc7b2bf9`
- Tarball: https://github.com/jplein/orlando/archive/c960cf3e1c24fbdd2e6fb30ab9c8022cdc7b2bf9.tar.gz
- sha256: `794911361108eb509ab00ec64ed03c229418be32f45ad7a385b6d2d6b057f3c5`
- Archive root dir: `orlando-c960cf3e1c24fbdd2e6fb30ab9c8022cdc7b2bf9`

## Bumping the pinned orlando commit

1. Pick the new commit SHA and update `_COMMIT` in `extensions.bzl`. The archive root name (`orlando-<commit>`) auto-follows.
2. Recompute the checksum: `curl -L https://github.com/jplein/orlando/archive/<commit>.tar.gz -o orlando.tar.gz && shasum -a 256 orlando.tar.gz`. Update `_SHA256`.
3. Set the same `commit` and `sha256` on the `orlando` entry of `flake.nix`'s `wolfVendoredPins`, in the same change, or [`crates/wolf-gnome/tests/vendored_pins.rs`](../../crates/wolf-gnome/tests/vendored_pins.rs) fails on Linux.
4. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
5. Re-run `bazel test //bazel/orlando:orlando_tree_test`.
