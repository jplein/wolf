# bazel/rg

Hermetic, pinned ripgrep **15.2.0** for bundling into `Wolf.app`.

`//bazel/rg:rg_tree` selects the official macOS release for the host CPU, and `//crates/wolf-macos:Wolf` bundles it at `Contents/Resources/rg/`, so the packaged app runs its own ripgrep for the sidebar content search with no system `rg` required. The binary sits at `rg/rg` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name, and keeps its executable bit, which the bundle's nested ad-hoc signature needs. The package mirrors [`//bazel/nvim`](../nvim/README.md), and [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled.

## Bumping the pinned ripgrep version

1. Pick the new release tag (e.g. `15.2.1`) and download both tarballs: `ripgrep-<v>-aarch64-apple-darwin.tar.gz` and `ripgrep-<v>-x86_64-apple-darwin.tar.gz`.
2. Recompute the checksums: `shasum -a 256 ripgrep-<v>-aarch64-apple-darwin.tar.gz` (and the x86_64 one). Update `_VERSION`, `_ARM64_SHA256`, and `_X86_64_SHA256` in `extensions.bzl`.
3. If the tarball's top-level directory name pattern changes (it has been `ripgrep-<v>-<triple>` for these releases), update the `_build_file(...)` archive root arguments in `_rg_impl` accordingly.
4. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
5. Re-run `bazel test //bazel/rg:rg_version_test` and update its expected version (that lives in the test script, owned by the test author).
