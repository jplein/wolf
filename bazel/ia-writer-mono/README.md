# bazel/ia-writer-mono

Hermetic, pinned **iA Writer Mono S** font for bundling into `Wolf.app`.

`//crates/wolf-macos:Wolf` bundles `//bazel/ia-writer-mono:ia_writer_mono_tree` at `Contents/Resources/fonts/`, where `FontRegistration.swift` registers the TTFs with CoreText (`CTFontManagerRegisterFontURLs`) so `"iA Writer Mono S"` resolves, and `CellMetrics.swift` measures it as the config-driven default font-family (`wolf_core::config::DEFAULT_FONT_FAMILY`). `Contents/Resources/fonts/` is shared with the other font trees; [the bundle inventory](../../crates/wolf-macos/README.md#bundle-contents) lists them.

The four static faces and the family's `LICENSE.md` sit under an inner `fonts/` in the tree, since `rules_apple` strips a bundled TreeArtifact's own top-level name. Upstream keeps them under `iA Writer Mono/`, spaces and all, so the overlay lists its files explicitly rather than globbing. [`extensions.bzl`](extensions.bzl)'s docstring says how the tree is assembled.

## The pin

- Commit: `f32c04c3058a75d7ce28919ce70fe8800817491b`
- Tarball: https://github.com/iaolo/iA-Fonts/archive/f32c04c3058a75d7ce28919ce70fe8800817491b.tar.gz
- sha256: `826767eaea4ce43ccb7ca71327a5c63ac31206b99df400699e6744df6104e1b5`
- Archive root dir: `iA-Fonts-f32c04c3058a75d7ce28919ce70fe8800817491b`. The extension does not set `http_archive`'s `strip_prefix`; every path in the overlay `BUILD` file is written relative to the repo root and therefore carries this archive-root prefix. The `iaolo/iA-Fonts` repo publishes no release assets, so — like `//bazel/orlando`, and unlike `//bazel/jetbrains-mono`'s flat release zip — this pins a commit source tarball wrapped in an `iA-Fonts-<commit>/` top dir.

## Bumping the pin

**Every copy of this asset moves with the pin.** `flake.nix`'s `iaWriterMono` derivation fetches the same URL at the same sha256, so the family resolves in the Linux devShell's repo-controlled fontconfig, and `crates/wolf-core/src/licenses/ia-writer-mono-LICENSE.txt` is the same archive's `LICENSE.md` committed verbatim and compiled into the binary.

`crates/wolf-core/src/markdown/assets/ia-writer-mono-s-*.woff2` are the archive's `iA Writer Mono/Webfonts/` files, which the Manuscript preview theme inlines from their `.woff2.b64` sidecars ([their source](../../notes/crates-wolf-core-src-markdown-decisions.md#the-text-faces)). `ia_writer_mono_tree_test` fails when one differs byte for byte from its file in the archive, which the overlay's `webfonts` filegroup stages for the test.

[`crates/wolf-gnome/tests/vendored_pins.rs`](../../crates/wolf-gnome/tests/vendored_pins.rs) fails under `cargo test` on Linux when the commit or sha256 differs between this pin and `flake.nix`. Nothing checks the committed licence copy against the archive.

1. Pick the new commit SHA and update `_COMMIT` in `extensions.bzl`. The archive root name (`iA-Fonts-<commit>`) auto-follows.
2. Recompute the checksum: `curl -L https://github.com/iaolo/iA-Fonts/archive/<commit>.tar.gz -o f.tgz && shasum -a 256 f.tgz`. Update `_SHA256`.
3. Confirm the (spaced) TTF paths in the new archive: `tar -tzf f.tgz | grep 'iA Writer Mono/Static'` (verify the exact `iA Writer Mono/Static/iAWriterMonoS-<Face>.ttf` filenames and `iA Writer Mono/LICENSE.md` — a wrong path makes the explicit `runtime_files` list fail to resolve). If a face is renamed or relocated, update the `runtime_files` filegroup and/or the `replace_prefixes` map accordingly.
4. Set the same `commit` and `sha256` on the `ia-writer-mono` entry of `flake.nix`'s `wolfVendoredPins`, which `iaWriterMono` reads, in the same change, and re-enter the devShell so the fontconfig template is regenerated.
5. Compare the new archive's `iA Writer Mono/LICENSE.md` against `crates/wolf-core/src/licenses/ia-writer-mono-LICENSE.txt` and replace it if the text moved; that committed copy is what the shipped binary and every rendered preview document carry.
6. Copy the new archive's `iA Writer Mono/Webfonts/iAWriterMonoS-{Regular,Italic,Bold,BoldItalic}.woff2` over `crates/wolf-core/src/markdown/assets/ia-writer-mono-s-{regular,italic,bold,bold-italic}.woff2`, regenerate each sidecar as [the sidecar decision](../../crates/wolf-core/src/markdown/README.md#decisions) says, and update the archive and its sha256 in the decisions' [text faces](../../notes/crates-wolf-core-src-markdown-decisions.md#the-text-faces) table.

   If the new archive renames or moves one of those webfonts, update the overlay's `webfonts` filegroup in `extensions.bzl` and the path `ia_writer_mono_tree_test.sh` looks it up under: a wrong path in the filegroup leaves the test's `data` unresolved.

7. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
8. Re-run `bazel test //bazel/ia-writer-mono:ia_writer_mono_tree_test`, which also compares step 6's webfonts with the new archive's.
