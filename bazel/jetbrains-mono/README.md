# bazel/jetbrains-mono

Hermetic, pinned **JetBrains Mono** font for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/jetbrains-mono:jetbrains_mono_tree` at `Contents/Resources/fonts/`, the directory the other font trees share, where `FontRegistration.swift` registers its four static TTF faces with CoreText (`CTFontManagerRegisterFontURLs`) so `"JetBrains Mono"` resolves in `CellMetrics.swift`. JetBrains Mono is bundled and registered but is not the config default font-family; iA Writer Mono S is (see [`bazel/ia-writer-mono/README.md`](../ia-writer-mono/README.md)).

The faces and `OFL.txt` sit under an inner `fonts/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name. [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled.

On Linux the same family comes from `pkgs.jetbrains-mono` in `flake.nix`, which resolves to `jetbrains-mono-2.304` at the pinned nixpkgs — the same version this package pins. The two are pinned independently and neither follows the other, so a bump here has to be checked against the flake's nixpkgs rather than assumed to move with it. Unlike [`//bazel/ia-writer-mono`](../ia-writer-mono/README.md), there is no shared URL or sha256 to keep in step.

## The pin

- Version: `2.304`
- Zip: https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip
- sha256: `6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf`
- Archive layout: **flat — the zip has no wrapping top directory.** Its contents are `fonts/ttf/JetBrainsMono-<Face>.ttf`, `fonts/webfonts/...`, `fonts/variable/...`, `OFL.txt`, `AUTHORS.txt`. (This differs from `//bazel/orlando`, whose GitHub _source_ tarball is wrapped in an `orlando-<commit>/` top dir.)

## Bumping the pinned version

1. Pick the new version and update `_VERSION` in `extensions.bzl`. The `_URL` (and the archive's inner filenames) auto-follow.
2. Recompute the checksum: `curl -L https://github.com/JetBrains/JetBrainsMono/releases/download/v<version>/JetBrainsMono-<version>.zip -o f.zip && shasum -a 256 f.zip`. Update `_SHA256`.
3. Confirm the TTF paths in the new archive with `unzip -l f.zip` (verify the flat layout and the exact `fonts/ttf/JetBrainsMono-<Face>.ttf` filenames — a wrong path makes the explicit `runtime_files` list fail to resolve). If a face is renamed or relocated, update the `runtime_files` filegroup and/or the `replace_prefixes` map accordingly.
4. Check what version `pkgs.jetbrains-mono` resolves to at the flake's pinned nixpkgs, and record the divergence in this file if the two disagree.
5. Compare the new archive's `OFL.txt` against `crates/wolf-core/src/licenses/jetbrains-mono-OFL.txt` and replace it if the text moved; that committed copy is what the shipped binary and every rendered preview document carry.
6. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
7. Re-run `bazel test //bazel/jetbrains-mono:jetbrains_mono_tree_test`.
