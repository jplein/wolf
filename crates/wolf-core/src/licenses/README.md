# wolf-core/src/licenses

The verbatim third-party licence texts that [`licenses.rs`](../README.md#licensesrs) compiles in, except the two preview fonts', which are in [`markdown/assets/`](../markdown/README.md). Each text's archive, its path inside the archive, the pinned sha256 and any rename are in its row's `provenance` string, so a bumped text is re-derived from the pin and never edited by hand. The bump steps are in the README of each pinned asset: [`ghostty-vt`](../../../../bazel/ghostty-vt/README.md), [`ia-writer-mono`](../../../../bazel/ia-writer-mono/README.md), [`jetbrains-mono`](../../../../bazel/jetbrains-mono/README.md) and [`nerd-fonts-symbols`](../../../../bazel/nerd-fonts-symbols/README.md).

**Decisions**

- The texts are committed as `.txt`, not `.md`, so prettier's Markdown gate cannot reformat a third party's licence.
