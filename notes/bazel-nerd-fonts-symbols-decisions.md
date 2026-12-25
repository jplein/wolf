# Decisions of `bazel/nerd-fonts-symbols/`

Last verified at commit `c387ce60d4a194641d655c5d0c540af52f60e883`.

The rationale for the decisions in [`bazel/nerd-fonts-symbols/README.md`](../bazel/nerd-fonts-symbols/README.md).

## The Mono face

Wolf's painters draw one glyph per cell, with no per-glyph scaling. Measured on the v3.5.1 files, in a 2048-unit em:

- Both faces map the same 10,624 code points, so the Mono face lacks nothing the proportional face has.
- Every Mono glyph advances 2048 units, one em. The proportional face has 852 distinct advances, up to 2729 units.
- 850 Mono outlines reach outside their advance on one side or the other, 162 of them by more than 20 units. The widest, 123 units, are the Powerline separators from U+E0B0, which bleed on purpose so adjacent separators join.

So one scale would fit the whole Mono face to a cell, since its cell is a square em, where the proportional face would need a scale per glyph. Neither painter applies a scale at all, a present limitation on [macOS](crates-wolf-macos-Sources-WolfMacOS-decisions-present-limitations.md#present-limitations) and on [GNOME](wolf-gnome/present-limitations.md).

With both faces present, fallback could pick the wider proportional face for the same code points, and the upstream `10-nerd-font-symbols.conf`'s aliases prefer the proportional family for every monospace family. So neither ships, and `flake.nix` installs the Mono face alone for the same reasons.

## The notices

The release's `README.md` has an "Icon sets" table that names each bundled glyph set's upstream, version and licence: CC BY 4.0, Apache 2.0, OFL 1.1, MIT, and one set marked unlicensed. The MIT `LICENSE` alone does not cover the face, so both files ship whole.

## The archive

v3.5.1 is v3.5.0 plus a bugfix release that adds the Devicons v3.5.0 promised and left out. The `.tar.xz` is pinned rather than the `.zip` because it is the smaller download and Nix's stdenv unpacks it without `unzip`.
