# bazel/nvim

Hermetic, pinned Neovim for bundling into `Wolf.app`.

`//bazel/nvim:nvim_tree` selects the official macOS release for the host CPU, and `//crates/wolf-macos:Wolf` bundles it at `Contents/Resources/nvim/`, so the packaged app launches its own Neovim with no `WOLF_NVIM_BIN` required. Everything sits under an inner `nvim/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name, and `bin/nvim` and the parser `.so`s keep their executable bits, which the bundle's nested ad-hoc signature needs. [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled.

## Bumping the pinned Neovim version

**`_VERSION` tracks the Neovim in the Linux flake lock.** Both platforms load the same captive `init.lua`, and [`runtime/nvim/README.md`](../../runtime/nvim/README.md), [`specs/init-lua-contract.md`](../../specs/init-lua-contract.md), [`specs/edit-in-place.md`](../../specs/edit-in-place.md), [the init.lua notes](../../notes/runtime/nvim/init.lua.md) and the test comments state behaviour measured on one Neovim version, so a macOS pin that drifts from Linux leaves those claims true on one platform only.

Read the Linux version with `nix eval --raw --inputs-from . nixpkgs#legacyPackages.x86_64-linux.neovim-unwrapped.version`.

Only `_VERSION` in `extensions.bzl` and `EXPECTED_VERSION` in `nvim_version_test.sh` name the pin. Other labels say "the pinned Neovim", and a measured claim names the version it was measured on, so a bump changes those two strings and the checksums, and each measurement keeps stating where it came from.

1. Take the tag `v<version>` for the version that command prints and download both tarballs: `nvim-macos-arm64.tar.gz` and `nvim-macos-x86_64.tar.gz`.
2. Recompute the checksums: `shasum -a 256 nvim-macos-arm64.tar.gz` (and the x86_64 one). Update `_VERSION`, `_ARM64_SHA256`, and `_X86_64_SHA256` in `extensions.bzl`.
3. If the tarball's top-level directory name changes (it has been `nvim-macos-<arch>` for these releases), update the `_build_file(...)` archive root arguments in `_nvim_impl` accordingly.
4. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
5. Set `EXPECTED_VERSION` in `nvim_version_test.sh`, then re-run `bazel test //bazel/nvim:nvim_version_test` and `//bazel/treesitter-parsers:queries_compile_test`, which compiles the vendored queries with the new Neovim's query parser.
