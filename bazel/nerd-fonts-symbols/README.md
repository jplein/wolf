# bazel/nerd-fonts-symbols

Hermetic, pinned **Symbols Nerd Font Mono** icon face for bundling into `Wolf.app`.

This package downloads the Nerd Fonts project's symbols-only release asset (sha256-pinned, fetched by Bazel — no system or `PATH` dependency), assembles its Mono face and the release's two notices into a `fonts/` directory artifact, and exposes it for bundling. The face carries the Private Use Area icons that shell prompts, `ls` replacements and Neovim plugins print, and no text, so it is never a configured family.

`//crates/wolf-macos:Wolf` bundles the result at `Contents/Resources/fonts/`, where `FontRegistration.swift` registers it with CoreText; [the bundle inventory](../../crates/wolf-macos/README.md#bundle-contents) owns that shared directory. On Linux, `flake.nix`'s `wolfNerdFontsSymbols` fetches the same archive at the same pin, the package installs the face under `share/fonts/truetype/`, and the devShell's [test fontconfig](../../crates/wolf-gnome/README.md#pinned-fonts) exposes it.

On macOS, `CellMetrics.swift` cascades the face behind every grid face ([why](../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)), and GNOME's [`render.rs`](../../crates/wolf-gnome/src/render.rs) names it after the configured family in every grid face's family list ([why](../../notes/crates-wolf-gnome-src-decisions.md#typography)).

## The pin

- Version: `3.5.1`
- Archive: https://github.com/ryanoasis/nerd-fonts/releases/download/v3.5.1/NerdFontsSymbolsOnly.tar.xz
- sha256: `01172f37db8543edb102e5cb5c64101c9f4686630804d49b419aa07b23a69996`, which matches upstream's `SHA-256.txt` release asset
- Archive layout: **flat, with no top directory.** It holds `LICENSE`, `README.md`, `SymbolsNerdFont-Regular.ttf`, `SymbolsNerdFontMono-Regular.ttf` and `10-nerd-font-symbols.conf`.

The `.tar.xz` is pinned rather than the `.zip` upstream offers beside it ([why](../../notes/bazel-nerd-fonts-symbols-decisions.md#the-archive)).

## What the tree holds

The tree holds the Mono face alone, without the proportional `SymbolsNerdFont-Regular.ttf` or the upstream `10-nerd-font-symbols.conf`, and `flake.nix` installs the Mono face alone too ([why](../../notes/bazel-nerd-fonts-symbols-decisions.md#the-mono-face)).

Beside it the tree holds the release's two notices whole: `LICENSE`, the project's MIT licence, and `README.md`, whose "Icon sets" table names each bundled glyph set's licence ([why](../../notes/bazel-nerd-fonts-symbols-decisions.md#the-notices)). In the shared `fonts/` they are named `nerd-fonts-symbols-LICENSE` and `nerd-fonts-symbols-README.md`, since a bare `LICENSE` or `README.md` names no font, and the Nix package installs the same two names under `share/licenses/`.

The text the About surfaces show is `crates/wolf-core/src/licenses/nerd-fonts-symbols-LICENSE.txt`, which [`licenses.rs`](../../crates/wolf-core/src/licenses.rs) compiles in.

The files sit under the inner `fonts/` every font tree uses, since `rules_apple` strips a bundled TreeArtifact's own top-level name. [`extensions.bzl`](extensions.bzl) says how the tree is assembled.

## Bumping the pin

**This asset has one pin and two consumers.** `flake.nix`'s `wolfNerdFontsSymbols` fetches the same archive at the same sha256, and `crates/wolf-core/src/licenses/nerd-fonts-symbols-LICENSE.txt` is derived from it. All three move together.

[`crates/wolf-gnome/tests/vendored_pins.rs`](../../crates/wolf-gnome/tests/vendored_pins.rs) fails under `cargo test` on Linux when the version or sha256 differs between `extensions.bzl` and `flake.nix`, and it reads each from a line of its own, so keep `_VERSION = "…"` and `_SHA256 = "…"` the only lines beginning with those names. Nothing checks the committed licence copy.

1. Update `_VERSION` in `extensions.bzl`; `_URL` follows it.
2. Recompute the checksum: `curl -L https://github.com/ryanoasis/nerd-fonts/releases/download/v<version>/NerdFontsSymbolsOnly.tar.xz -o f.tar.xz && shasum -a 256 f.tar.xz`, and check it against the release's `SHA-256.txt`. Update `_SHA256`.
3. Confirm the flat layout and the three file names with `tar -tJf f.tar.xz`. If one moved, update the `runtime_files` filegroup and the `replace_prefixes` map.
4. Set the same `version` and `sha256` on the `nerd-fonts-symbols` entry of `flake.nix`'s `wolfVendoredPins` in the same change, and re-enter the devShell so the fontconfig template is regenerated.
5. Regenerate the committed licence text with the commands below, from the repository root, and commit it if it moved. The row's `provenance` in `licenses.rs` names the version and the archive sha256, so it moves too.
6. Re-check [the measurements](../../notes/bazel-nerd-fonts-symbols-decisions.md#the-mono-face) against the new faces.
7. Regenerate the lockfile (a plain build does this with `--lockfile_mode=update`) and commit `MODULE.bazel.lock`.
8. Re-run `bazel test //bazel/nerd-fonts-symbols:nerd_fonts_symbols_tree_test`.

```sh
D=$(mktemp -d "${TMPDIR:-/tmp}/nf.XXXXXX")
curl -fsSL -o "$D/a.tar.xz" https://github.com/ryanoasis/nerd-fonts/releases/download/v<version>/NerdFontsSymbolsOnly.tar.xz
tar -xJf "$D/a.tar.xz" -C "$D" LICENSE README.md
{ cat "$D/LICENSE"; printf '\n'; awk '/^## Icon sets$/{p=1} /^## Which font/{exit} p' "$D/README.md" | sed '$d'; } > crates/wolf-core/src/licenses/nerd-fonts-symbols-LICENSE.txt
```
