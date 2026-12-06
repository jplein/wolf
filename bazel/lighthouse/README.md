# bazel/lighthouse

Hermetic, pinned **lighthouse.nvim** colorscheme for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/lighthouse:lighthouse_tree` at `Contents/Resources/lighthouse/`, and the captive `runtime/nvim/init.lua` conditionally prepends it to `runtimepath` and activates it, as [the runtime's decisions](../../runtime/nvim/README.md#decisions) say. The wolf-gnome package installs the same tree under `share/wolf/nvim/lighthouse/`. The load is a strict no-op when the tree is absent, as in a checkout.

The colorscheme's files sit under an inner `lighthouse/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name. [`extensions.bzl`](extensions.bzl) says how the tree is assembled and which upstream files it leaves out.

## The pin

- Commit: `431d3f6c4034af4155a9b2a9a810faa28f92be70`
- Tarball: https://github.com/jplein/lighthouse.nvim/archive/431d3f6c4034af4155a9b2a9a810faa28f92be70.tar.gz
- sha256: `55a4c72e071a2dcab60a4d69b0b8a0051bb6176ac0001581f7866598081ed1d5`
- Archive root dir: `lighthouse.nvim-431d3f6c4034af4155a9b2a9a810faa28f92be70` (the upstream repo name includes `.nvim`)

Of the two optional Wolf app-theme highlight groups that core tracks through the `wolf_theme` notification ([`wolf_setup_theme_tracking`](../../specs/init-lua-contract.md#wolf_setup_theme_trackingchan)), this pin defines `WolfCursor` and leaves `WolfTitlebar` unset, so the titlebar takes its `Normal` background on both front-ends. It sets `g:terminal_color_0` to `g:terminal_color_15` for both backgrounds, which become a terminal pane's 16 ANSI colours. It defines `OrlandoCodeBlock` itself, from its palette's `slightHighlightBG`, so orlando's `default = true` link to `CursorLine` does not apply under it.

On macOS the pinned file is at `$(bazel info output_base)/external/+lighthouse+lighthouse/lighthouse.nvim-<commit>/colors/lighthouse.lua` once a build or `bazel fetch --repo=@@+lighthouse+lighthouse` has fetched it. In the Linux dev shell it is at `$WOLF_TEST_LIGHTHOUSE_DIR/colors/lighthouse.lua`.

The tests that check these colours read their expected values from the pinned `colors/lighthouse.lua` rather than from constants, so a bump needs no test edit unless it changes the shapes they parse: the `local dark = {` and `local light = {` palette tables of `key = "#rrggbb",` lines, and the `local ansi = {` list of `p.<key>,` lines, each closed by a line that is exactly `}`. The Swift reader also needs the lines that set `Normal` to the palette's `foreground` on its `background`. A bump that changes a shape fails those tests naming the missing piece.

The readers are `Lighthouse` in [wolf-test-support](../../crates/wolf-test-support/src/lighthouse.rs), which the wolf-ffi tests and the GNOME smokes share, and [`LighthouseColours.swift`](../../crates/wolf-macos/Tests/WolfMacOSTests/LighthouseColours.swift).

## Bumping the pinned lighthouse commit

1. Pick the new commit SHA and update `_COMMIT` in `extensions.bzl`. The archive root name (`lighthouse.nvim-<commit>`) auto-follows.
2. Recompute the checksum: `curl -L https://github.com/jplein/lighthouse.nvim/archive/<commit>.tar.gz -o lighthouse.tar.gz && shasum -a 256 lighthouse.tar.gz`. Update `_SHA256`.
3. Set the same `commit` and `sha256` on the `lighthouse` entry of `flake.nix`'s `wolfVendoredPins`, in the same change, or [`crates/wolf-gnome/tests/vendored_pins.rs`](../../crates/wolf-gnome/tests/vendored_pins.rs) fails on Linux.
4. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
5. Re-run `bazel test //bazel/lighthouse:lighthouse_tree_test`.
