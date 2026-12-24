//! The compiled-in licence registries: the verbatim licence texts of the bundled fonts
//! and of the linked libraries, each with the plain-text block built from it.
//!
//! Each preview theme's faces ship inside its rendered preview documents as base64
//! `@font-face` payloads ([`crate::markdown`]), iA Writer Mono S inside Manuscript's as well
//! as in the editor; the other editor faces and the icon face ship in the same distribution.
//! Every one is redistributed, so every one owes attribution, and the only way to discharge
//! that from a self-contained binary is to compile the texts in. Every front-end and every
//! rendered preview document carries [`FONT_LICENSE_NOTICES`].
//!
//! [`LIBRARY_LICENSES`] lists libghostty-vt and the third-party code compiled into its
//! static archive, which Wolf links, so their notices travel with the binary too. Both
//! front-ends' About surfaces carry [`LIBRARY_LICENSE_NOTICES`] after the font block; the
//! preview document does not, since it embeds none of that code.
//!
//! ## Why [`FONT_LICENSE_NOTICES`] is a `const` and not a function
//!
//! [`crate::markdown::preview_head`] builds it into the one `<head>` that every preview
//! page of a theme shares, and a front-end's typing path swaps only the body under that
//! head, so the head must be the same on every page. A compile-time constant satisfies
//! that by construction.
//!
//! ## Why the notices are separated with explicit newlines
//!
//! `licenses/ia-writer-mono-LICENSE.txt` carries no trailing newline, and neither do
//! `licenses/highway-LICENSE-BSD3.txt` and `licenses/unicode-LICENSE-V3.txt`. A `concat!`
//! that abuts the texts and trusts them to end in one welds the last line onto the
//! next row's header. Most of the texts do end in a newline, which is exactly what
//! would make the others' omission invisible, so every row in both blocks is followed
//! by an explicit `"\n"` here.

/// One bundled font's licence: what it is, where its text came from, and the text.
///
/// `provenance` is the field that makes a later bump checkable: it records the
/// archive, the path inside it, and the sha256 the archive was pinned at, so the
/// committed text can be re-derived rather than trusted.
pub struct FontLicense {
    /// The font family as a reader knows it, e.g. `"iA Writer Mono S"`.
    pub font: &'static str,
    /// The licence's name, e.g. `"SIL Open Font License 1.1"`.
    pub license: &'static str,
    /// Where the text came from: archive, in-archive path, pinned sha256, and any
    /// rename applied on the way in.
    pub provenance: &'static str,
    /// The verbatim licence text, `include_str!`'d from the committed copy.
    pub text: &'static str,
}

// Each text is `include_str!`'d twice because `concat!` takes only literals, not the constant;
// the tests comparing a row's `text` against the block keep the two paths in sync.

/// Source Serif 4's licence text.
const SOURCE_SERIF_TEXT: &str = include_str!("markdown/assets/source-serif-4-OFL.txt");
/// Source Sans 3's licence text, CRLF throughout.
const SOURCE_SANS_TEXT: &str = include_str!("markdown/assets/source-sans-3-OFL.txt");
/// Source Code Pro's licence text, CRLF throughout.
const SOURCE_CODE_TEXT: &str = include_str!("markdown/assets/source-code-pro-OFL.txt");
/// Latin Modern Math's licence text. CRLF throughout, and it ends `\r\n\r\n`; the
/// block is therefore mixed-EOL, which is harmless inside an HTML comment and is
/// noted so nobody "fixes" a third party's file.
const LATIN_MODERN_TEXT: &str =
    include_str!("markdown/assets/latinmodern-math-GUST-FONT-LICENSE.txt");
/// JetBrains Mono's licence text.
const JETBRAINS_TEXT: &str = include_str!("licenses/jetbrains-mono-OFL.txt");
/// iA Writer Mono S's licence text, which ends with no trailing newline: see the module docs.
const IA_WRITER_TEXT: &str = include_str!("licenses/ia-writer-mono-LICENSE.txt");
/// Symbols Nerd Font Mono's licence text: the project's MIT licence followed by the
/// release README's table of the icon sets it bundles and each set's licence.
const NERD_FONTS_TEXT: &str = include_str!("licenses/nerd-fonts-symbols-LICENSE.txt");

/// The SIL Open Font License 1.1, which most of the fonts ship under.
const OFL_1_1: &str = "SIL Open Font License 1.1";
/// The GUST Font License, which Latin Modern Math ships under.
const GUST_1_0: &str = "GUST Font License 1.0 (LPPL 1.3c)";

/// Every bundled font's licence, in the order [`FONT_LICENSE_NOTICES`] renders
/// them: the Source families and Latin Modern Math first, then the editor faces, then the icon
/// face.
pub const FONT_LICENSES: &[FontLicense] = &[
    FontLicense {
        font: "Source Serif 4",
        license: OFL_1_1,
        provenance: "LICENSE.md at tag 4.005R of github.com/adobe-fonts/source-serif, sha256 \
                     75784a295293a8992f5a8d99210566e0064a012e6dab6731305e3787f15896c7, committed \
                     as src/markdown/assets/source-serif-4-OFL.txt, .txt so prettier's **/*.md \
                     gate cannot reformat it. The faces are \
                     source-serif-4.005_WOFF2/VAR/SourceSerif4Variable-Roman.ttf.woff2 and \
                     -Italic.ttf.woff2 inside source-serif-4.005_WOFF2.zip, archive sha256 \
                     af10e80dcd2296748b04cb9917db9f7ba0ae65101165fd2f0c16b9812d9abd28",
        text: SOURCE_SERIF_TEXT,
    },
    FontLicense {
        font: "Source Sans 3",
        license: OFL_1_1,
        provenance: "LICENSE.md at tag 3.052R of github.com/adobe-fonts/source-sans, sha256 \
                     89ad2c4f66dd29127527493e729c31e731f111cf10faf5774c3db9275ed0c22c, committed \
                     as src/markdown/assets/source-sans-3-OFL.txt, .txt so prettier's **/*.md \
                     gate cannot reformat it. The faces are \
                     WOFF2/VF/SourceSans3VF-Upright.ttf.woff2 and -Italic.ttf.woff2 inside \
                     WOFF2-source-sans-3.052R.zip, archive sha256 \
                     d7f6724027fe5ca0bab44d6121284f1fa8f66dec5f2864aa969aed347041ac95",
        text: SOURCE_SANS_TEXT,
    },
    FontLicense {
        font: "Source Code Pro",
        license: OFL_1_1,
        provenance: "LICENSE.md at tag 2.042R-u/1.062R-i/1.026R-vf of \
                     github.com/adobe-fonts/source-code-pro, sha256 \
                     7c940e28a5388e9bba866cf0e408edda45fe0899ba98665b8f6ab31dc5e4b8ff, committed \
                     as src/markdown/assets/source-code-pro-OFL.txt, .txt so prettier's **/*.md \
                     gate cannot reformat it. The faces are WOFF2/VF/SourceCodeVF-Upright.ttf.woff2 \
                     and -Italic.ttf.woff2 inside \
                     WOFF2-source-code-pro-2.042R-u_1.062R-i_1.026Rvf.zip, archive sha256 \
                     2184c1f2bac48f4f7d952b0147dc0e48069fd1fb4a8c31b869b708efc978d365",
        text: SOURCE_CODE_TEXT,
    },
    FontLicense {
        font: "Latin Modern Math",
        license: GUST_1_0,
        provenance: "src/markdown/assets/latinmodern-math-GUST-FONT-LICENSE.txt, committed \
                     alongside the woff2 subset the preview document inlines. The file names no \
                     copyright holder; GUST, the Polish TeX Users Group, is named in its second \
                     line",
        text: LATIN_MODERN_TEXT,
    },
    FontLicense {
        font: "JetBrains Mono",
        license: OFL_1_1,
        provenance: "OFL.txt at the root of JetBrainsMono-2.304.zip, archive sha256 \
                     6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf — the pin \
                     in bazel/jetbrains-mono/extensions.bzl",
        text: JETBRAINS_TEXT,
    },
    FontLicense {
        font: "iA Writer Mono S",
        license: OFL_1_1,
        provenance: "\"iA Writer Mono/LICENSE.md\" inside \
                     iA-Fonts-f32c04c3058a75d7ce28919ce70fe8800817491b.tar.gz, archive sha256 \
                     826767eaea4ce43ccb7ca71327a5c63ac31206b99df400699e6744df6104e1b5 — the pin \
                     in bazel/ia-writer-mono/extensions.bzl. Committed as .txt rather than .md so \
                     prettier's **/*.md gate cannot reformat a verbatim third-party licence. The \
                     face derives from IBM Plex, so the text carries a second copyright line for \
                     IBM Corp",
        text: IA_WRITER_TEXT,
    },
    FontLicense {
        font: "Symbols Nerd Font Mono",
        license: "MIT License (icon sets under the licences listed)",
        provenance: "LICENSE, then README.md's \"Icon sets\" section through its last table row, \
                     joined by one empty line; both at the root of NerdFontsSymbolsOnly.tar.xz \
                     v3.5.1, archive sha256 \
                     01172f37db8543edb102e5cb5c64101c9f4686630804d49b419aa07b23a69996 — the pin \
                     in bazel/nerd-fonts-symbols/extensions.bzl and flake.nix",
        text: NERD_FONTS_TEXT,
    },
];

/// Every registered licence rendered as one plain-text block, in
/// [`FONT_LICENSES`] order.
///
/// Built with `concat!` so it is a compile-time constant — see the module docs for
/// why that is a requirement rather than a convenience, and for why every row
/// carries an explicit trailing newline. The row headers here restate each row's
/// `font` and `license`; `licenses.rs`'s tests are what stop the two copies
/// drifting.
///
/// It deliberately starts with a letter: [`crate::markdown`] emits it inside an
/// HTML comment, and `<!--` followed by `>` or `->` closes the comment
/// immediately.
pub const FONT_LICENSE_NOTICES: &str = concat!(
    "Wolf bundles the following fonts. Each is redistributed under the licence\n",
    "reproduced beneath its name.\n",
    "\n",
    "================================================================\n",
    "Source Serif 4 — SIL Open Font License 1.1\n",
    "================================================================\n",
    include_str!("markdown/assets/source-serif-4-OFL.txt"),
    "\n",
    "================================================================\n",
    "Source Sans 3 — SIL Open Font License 1.1\n",
    "================================================================\n",
    include_str!("markdown/assets/source-sans-3-OFL.txt"),
    "\n",
    "================================================================\n",
    "Source Code Pro — SIL Open Font License 1.1\n",
    "================================================================\n",
    include_str!("markdown/assets/source-code-pro-OFL.txt"),
    "\n",
    "================================================================\n",
    "Latin Modern Math — GUST Font License 1.0 (LPPL 1.3c)\n",
    "================================================================\n",
    include_str!("markdown/assets/latinmodern-math-GUST-FONT-LICENSE.txt"),
    "\n",
    "================================================================\n",
    "JetBrains Mono — SIL Open Font License 1.1\n",
    "================================================================\n",
    include_str!("licenses/jetbrains-mono-OFL.txt"),
    "\n",
    "================================================================\n",
    "iA Writer Mono S — SIL Open Font License 1.1\n",
    "================================================================\n",
    include_str!("licenses/ia-writer-mono-LICENSE.txt"),
    "\n",
    "================================================================\n",
    "Symbols Nerd Font Mono — MIT License (icon sets under the licences listed)\n",
    "================================================================\n",
    include_str!("licenses/nerd-fonts-symbols-LICENSE.txt"),
    "\n",
);

/// One linked library's licence: what it is, where its text came from, and the text.
///
/// `provenance` records the tarball, the path inside it, the tarball's pinned sha256 and
/// any rename on the way in, so the committed text can be re-derived from the pin.
pub struct LibraryLicense {
    /// The library as a reader knows it, e.g. `"libghostty-vt"`.
    pub library: &'static str,
    /// The licence the text grants, e.g. `"MIT License"`. For a library offered under a
    /// choice of licences, it names the one Wolf takes and the choice.
    pub license: &'static str,
    /// Where the text came from: tarball, in-tarball path, pinned sha256, and any rename.
    pub provenance: &'static str,
    /// The verbatim licence text, `include_str!`'d from the committed copy.
    pub text: &'static str,
}

/// The MIT License, which most of the linked libraries are offered under.
const MIT: &str = "MIT License";

/// Every library linked into Wolf's binaries whose licence asks for its notice, in the
/// order [`LIBRARY_LICENSE_NOTICES`] renders them: libghostty-vt, then the third-party
/// code its static archive compiles in, as its `deps/libghostty-vt-third-party.json`
/// lists with `"use": "linked"`.
pub const LIBRARY_LICENSES: &[LibraryLicense] = &[
    LibraryLicense {
        library: "libghostty-vt",
        license: MIT,
        provenance: "LICENSE at the root of libghostty-vt-1.0.0.tar.gz, tarball sha256 \
                     4a6ef758be721923e1969e7b81b443dcc92d8dd3fb5a39600c03a8817a753676 — the pin \
                     in bazel/ghostty-vt/extensions.bzl and flake.nix",
        text: include_str!("licenses/libghostty-vt-LICENSE.txt"),
    },
    LibraryLicense {
        library: "Highway",
        license: "BSD 3-Clause License (Highway is offered under Apache-2.0 OR BSD-3-Clause)",
        provenance: "N-V-__8AAGmZhABbsPJLfbqrh6JTHsXhY6qCaLAQyx25e0XE/LICENSE-BSD3 inside \
                     libghostty-vt-1.0.0-deps.tar.gz, tarball sha256 \
                     4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29, renamed to \
                     highway-LICENSE-BSD3.txt. It has no trailing newline",
        text: include_str!("licenses/highway-LICENSE-BSD3.txt"),
    },
    LibraryLicense {
        library: "simdutf",
        license: "MIT License (offered under Apache-2.0 OR MIT)",
        provenance: "libghostty-vt-1.0.0/pkg/simdutf/vendor/LICENSE-MIT inside \
                     libghostty-vt-1.0.0.tar.gz, tarball sha256 \
                     4a6ef758be721923e1969e7b81b443dcc92d8dd3fb5a39600c03a8817a753676, renamed to \
                     simdutf-LICENSE-MIT.txt",
        text: include_str!("licenses/simdutf-LICENSE-MIT.txt"),
    },
    LibraryLicense {
        library: "translate-c",
        license: MIT,
        provenance: "translate_c-2.0.0-Q_BUWltOBwBYABF84EUL208pIFeUIwbBs29FmVBaafN5/LICENSE inside \
                     libghostty-vt-1.0.0-deps.tar.gz, tarball sha256 \
                     4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29, renamed to \
                     translate-c-LICENSE.txt",
        text: include_str!("licenses/translate-c-LICENSE.txt"),
    },
    LibraryLicense {
        library: "uucode",
        license: MIT,
        provenance: "uucode-0.2.0-ZZjBPm6FVgBcY-79AHV8ckQj86z0JwOyVyj89VeZrEiv/LICENSE.md inside \
                     libghostty-vt-1.0.0-deps.tar.gz, tarball sha256 \
                     4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29, committed as \
                     uucode-LICENSE.txt so prettier's **/*.md gate cannot reformat it",
        text: include_str!("licenses/uucode-LICENSE.txt"),
    },
    LibraryLicense {
        library: "Unicode Character Database",
        license: "Unicode License V3",
        provenance: "uucode compiles Unicode Character Database data in, and its package carries \
                     no copy of the Unicode licence. The text is the copy aro ships: \
                     aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa/LICENSE-UNICODE inside \
                     libghostty-vt-1.0.0-deps.tar.gz, tarball sha256 \
                     4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29, renamed to \
                     unicode-LICENSE-V3.txt. It has no trailing newline",
        text: include_str!("licenses/unicode-LICENSE-V3.txt"),
    },
    LibraryLicense {
        library: "Wuffs",
        license: "MIT License (offered under Apache-2.0 OR MIT)",
        provenance: "N-V-__8AAP5JWgCGP_AD0teWpa4krRvE9VPZzvviGdbmN4jI/LICENSE-MIT inside \
                     libghostty-vt-1.0.0-deps.tar.gz, tarball sha256 \
                     4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29, renamed to \
                     wuffs-LICENSE-MIT.txt",
        text: include_str!("licenses/wuffs-LICENSE-MIT.txt"),
    },
];

/// Every [`LIBRARY_LICENSES`] row rendered as one plain-text block, in registry order,
/// with the same header blocks as [`FONT_LICENSE_NOTICES`].
///
/// A `concat!` constant like the font block, with an explicit newline after every text
/// for the reason the module docs give. The headers restate each row's `library` and
/// `license`; `tests/library_licenses.rs` stops the two copies drifting.
pub const LIBRARY_LICENSE_NOTICES: &str = concat!(
    "Wolf includes the following libraries. Each is redistributed under the licence\n",
    "reproduced beneath its name.\n",
    "\n",
    "================================================================\n",
    "libghostty-vt — MIT License\n",
    "================================================================\n",
    include_str!("licenses/libghostty-vt-LICENSE.txt"),
    "\n",
    "================================================================\n",
    "Highway — BSD 3-Clause License (Highway is offered under Apache-2.0 OR BSD-3-Clause)\n",
    "================================================================\n",
    include_str!("licenses/highway-LICENSE-BSD3.txt"),
    "\n",
    "================================================================\n",
    "simdutf — MIT License (offered under Apache-2.0 OR MIT)\n",
    "================================================================\n",
    include_str!("licenses/simdutf-LICENSE-MIT.txt"),
    "\n",
    "================================================================\n",
    "translate-c — MIT License\n",
    "================================================================\n",
    include_str!("licenses/translate-c-LICENSE.txt"),
    "\n",
    "================================================================\n",
    "uucode — MIT License\n",
    "================================================================\n",
    include_str!("licenses/uucode-LICENSE.txt"),
    "\n",
    "================================================================\n",
    "Unicode Character Database — Unicode License V3\n",
    "================================================================\n",
    include_str!("licenses/unicode-LICENSE-V3.txt"),
    "\n",
    "================================================================\n",
    "Wuffs — MIT License (offered under Apache-2.0 OR MIT)\n",
    "================================================================\n",
    include_str!("licenses/wuffs-LICENSE-MIT.txt"),
    "\n",
);

#[cfg(test)]
mod tests {
    use super::*;

    /// How many fonts this crate bundles, stated as a literal.
    ///
    /// `FONT_LICENSES.len()` compared against itself would accept any number,
    /// including zero — at which point every "for each row" check below passes
    /// vacuously while the shipped binary carries no attribution at all.
    const EXPECT_FONT_COUNT: usize = 7;

    /// The shortest a real licence text can plausibly be, in bytes.
    ///
    /// The smallest is Latin Modern Math's GUST licence at 1417 bytes, then Symbols
    /// Nerd Font Mono's at 2937. The OFL texts are larger still: 4399 (JetBrains Mono),
    /// 4492 (Source Serif 4), 4506 (iA Writer Mono S), 4566 (Source Code Pro) and 4579
    /// (Source Sans 3). This floor
    /// therefore clears every one of them by a wide margin while still failing an
    /// `include_str!` pointed at an empty or truncated file — which otherwise
    /// produces a row that satisfies every other check here.
    const MIN_LICENCE_BYTES: usize = 500;

    /// The distinctive phrase from each font's licence, RE-TYPED here as local
    /// literals.
    ///
    /// Each is taken from its file's copyright line rather than from the shared
    /// OFL boilerplate. Several of the texts are the same OFL, so a phrase
    /// drawn from the boilerplate would be found in whichever text a mis-wired
    /// `include_str!` happened to load and this table would prove nothing. Each
    /// phrase was verified to occur in exactly one of the texts and in none of the
    /// others, which is what
    /// [`each_licence_text_carries_its_distinctive_phrase`] re-checks from both
    /// sides.
    ///
    /// The iA Writer Mono S phrase deliberately omits the copyright glyph and the
    /// quoted reserved font name: a literal that has to match bytes exactly is
    /// safer with no non-ASCII character and no escaped quote in it. The Latin
    /// Modern Math phrase is shaped unlike the others because the GUST file
    /// carries no copyright line at all — line 2 is the only line naming the rights
    /// holder. The Source Code Pro phrase runs on to its reserved font name because
    /// Source Serif 4's copyright line shares its year and holder; only the ASCII-quoted
    /// `'Source'` tells the two apart, Source Serif 4's quoting it with curly quotes.
    const PHRASES: [(&str, &str); EXPECT_FONT_COUNT] = [
        ("Source Serif 4", "Copyright 2014 - 2023 Adobe"),
        ("Source Sans 3", "Copyright 2010-2022 Adobe"),
        (
            "Source Code Pro",
            "2023 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'",
        ),
        ("Latin Modern Math", "GUST is the Polish TeX Users Group"),
        ("JetBrains Mono", "The JetBrains Mono Project Authors"),
        ("iA Writer Mono S", "Information Architects Inc."),
        ("Symbols Nerd Font Mono", "Ryan L McIntyre"),
    ];

    /// Looks a registered row up by font name.
    fn row_for(font: &str) -> &'static FontLicense {
        FONT_LICENSES
            .iter()
            .find(|row| row.font == font)
            .unwrap_or_else(|| {
                let registered: Vec<&str> = FONT_LICENSES.iter().map(|row| row.font).collect();
                panic!(
                    "no row in FONT_LICENSES names the font {font:?}. Registered fonts are \
                     {registered:?}. Either a bundled font lost its licence row — which is the \
                     compliance defect this module exists to prevent — or the row was renamed and \
                     the local phrase table above was not."
                )
            })
    }

    /// Every bundled font has a non-empty licence text, and there are
    /// [`EXPECT_FONT_COUNT`] of them.
    ///
    /// The length floor is what catches the silent failure mode: an `include_str!`
    /// pointed at the wrong path, or at a file that was truncated to nothing by a
    /// bad extraction, still compiles and still yields a row whose every field is
    /// present.
    #[test]
    fn every_bundled_font_has_a_non_empty_licence_text() {
        assert_eq!(
            FONT_LICENSES.len(),
            EXPECT_FONT_COUNT,
            "FONT_LICENSES must carry exactly {EXPECT_FONT_COUNT} rows — one per bundled font \
             (Source Serif 4, Source Sans 3, Source Code Pro and Latin Modern Math ship inside \
             the rendered preview documents of the themes that set them; JetBrains \
             Mono and iA Writer Mono S ship as editor faces, and iA Writer Mono S inside \
             Manuscript's preview documents too; Symbols Nerd Font Mono ships as the \
             icon face). Fewer means a font is distributed \
             with no licence text compiled in beside it; more means a row was added without a \
             phrase in this file's table."
        );

        for row in FONT_LICENSES {
            let font = row.font;
            assert!(
                !font.is_empty(),
                "a FONT_LICENSES row has an empty `font` name, so nothing downstream can say which \
                 licence it is showing."
            );
            assert!(
                !row.license.is_empty(),
                "the {font} row has an empty `license`, so the notices block would name the font \
                 without naming the terms it is licensed under."
            );
            assert!(
                !row.provenance.is_empty(),
                "the {font} row has an empty `provenance`. That field is where the archive, the \
                 in-archive path and the pinned sha256 the text came from are recorded; without it \
                 a later bump cannot be checked against anything."
            );
            assert!(
                row.text.len() > MIN_LICENCE_BYTES,
                "the {font} row's licence text is {} bytes, which is not more than the \
                 {MIN_LICENCE_BYTES}-byte floor. A real licence is thousands of bytes, so this \
                 means the `include_str!` points at an empty, truncated or wrong file — a row that \
                 looks complete and discharges nothing.",
                row.text.len()
            );
        }
    }

    /// Each row's text really is the licence its `font` names.
    ///
    /// The failure this catches is silent and entirely plausible: two rows'
    /// `include_str!` paths swapped. Every field is still non-empty, the notices
    /// block still contains every text, and the document still ships every
    /// licence — attributed to the wrong fonts.
    #[test]
    fn each_licence_text_carries_its_distinctive_phrase() {
        assert_eq!(
            PHRASES.len(),
            FONT_LICENSES.len(),
            "the local phrase table covers {} fonts but FONT_LICENSES carries {}. A registered row \
             with no phrase is a row nothing in this file discriminates, so a new font must be \
             given a phrase here at the same time.",
            PHRASES.len(),
            FONT_LICENSES.len()
        );

        for (font, phrase) in PHRASES {
            let row = row_for(font);
            assert!(
                row.text.contains(phrase),
                "the {font} row's licence text does not contain {phrase:?}, the phrase from that \
                 font's own copyright line. The row is populated (see \
                 `every_bundled_font_has_a_non_empty_licence_text`), so this says the text belongs \
                 to a DIFFERENT font — two rows' `include_str!` paths swapped, which ships \
                 correct licences attributed to the wrong fonts."
            );

            // A phrase from the shared OFL boilerplate is in several texts, so it could not
            // tell a swap from a correct wiring.
            let carriers: Vec<&str> = FONT_LICENSES
                .iter()
                .filter(|candidate| candidate.text.contains(phrase))
                .map(|candidate| candidate.font)
                .collect();
            assert_eq!(
                carriers,
                vec![font],
                "{phrase:?} appears in the licence texts of {carriers:?} rather than in {font}'s \
                 alone. A phrase shared by more than one text is boilerplate, and a boilerplate \
                 phrase makes the assertion above unable to detect the swap it exists for — \
                 replace it with a line from that font's own copyright notice."
            );
        }
    }

    /// The rendered notices block carries every registered font, its terms, and its
    /// licence body.
    ///
    /// `FONT_LICENSE_NOTICES` is what actually reaches a user — through every
    /// preview document's head and through both front-ends' About surfaces — so a
    /// registry that is complete while the block built from it is not discharges
    /// nothing.
    #[test]
    fn the_notices_carry_every_registered_font() {
        for row in FONT_LICENSES {
            let font = row.font;
            assert!(
                FONT_LICENSE_NOTICES.contains(font),
                "FONT_LICENSE_NOTICES does not name {font:?}. The registry has the row, so the \
                 block was built from a subset of FONT_LICENSES — the font ships with no visible \
                 attribution anywhere a user can reach."
            );
            assert!(
                FONT_LICENSE_NOTICES.contains(row.license),
                "FONT_LICENSE_NOTICES names {font:?} but not its licence {:?}, so a reader learns \
                 the font is bundled without learning under what terms.",
                row.license
            );
        }

        for (font, phrase) in PHRASES {
            assert!(
                FONT_LICENSE_NOTICES.contains(phrase),
                "FONT_LICENSE_NOTICES does not contain {phrase:?}, so {font}'s licence BODY is \
                 absent even if its name is present. A block that lists every font but omits one \
                 of their texts is the shape this catches."
            );
        }
    }

    /// Every licence body is separated from the next row by a newline.
    ///
    /// The trap, measured: `ia-writer-mono-LICENSE.txt` has NO trailing newline. A
    /// `concat!` that abuts the texts and relies on the files to end in one
    /// therefore welds `…SOFTWARE.` straight onto the next row's header, producing
    /// a line that reads as neither. Every other test in this file passes through
    /// that defect untouched — the phrases are all still present, the fonts are all
    /// still named, and the block still contains every text.
    ///
    /// Both halves are needed. The ordering half proves the rows appear in registry
    /// order (so the assertion below is looking at the boundary it thinks it is),
    /// and the separation half proves the boundary carries an EXPLICIT separator
    /// rather than one borrowed from whichever files happen to end in a newline
    /// today.
    #[test]
    fn every_licence_body_is_separated_from_the_next_row() {
        assert!(
            FONT_LICENSES.len() > 1,
            "FONT_LICENSES carries fewer than two rows, so there is no adjacent pair and this \
             whole test is vacuous. See `every_bundled_font_has_a_non_empty_licence_text`."
        );

        // Ordering: each row's name appears after the previous row's, so the block
        // is the registry laid out in order rather than an arbitrary interleaving.
        let mut cursor = 0usize;
        let mut previous: Option<(&str, usize)> = None;
        for row in FONT_LICENSES {
            let at = FONT_LICENSE_NOTICES[cursor..]
                .find(row.font)
                .map(|offset| cursor + offset)
                .unwrap_or_else(|| {
                    panic!(
                        "FONT_LICENSE_NOTICES has no occurrence of {:?} after byte {cursor}. Either \
                         the row is missing from the block (see \
                         `the_notices_carry_every_registered_font`) or the rows are emitted in a \
                         different order from FONT_LICENSES, which makes the separation check \
                         below inspect the wrong boundary.",
                        row.font
                    )
                });
            if let Some((earlier_font, earlier_at)) = previous {
                assert!(
                    at > earlier_at,
                    "{:?} is rendered at byte {at}, not after {earlier_font:?} at byte \
                     {earlier_at}. The block must lay the rows out in FONT_LICENSES order.",
                    row.font
                );
            }
            previous = Some((row.font, at));
            cursor = at + row.font.len();
        }

        // Separation: whatever follows a row's licence body starts on its own line.
        for pair in FONT_LICENSES.windows(2) {
            let earlier = &pair[0];
            let later = &pair[1];
            let end = FONT_LICENSE_NOTICES
                .find(earlier.text)
                .map(|start| start + earlier.text.len())
                .unwrap_or_else(|| {
                    panic!(
                        "FONT_LICENSE_NOTICES does not contain {}'s licence text verbatim, so the \
                         boundary between it and {} cannot be located. The block must embed each \
                         text byte-for-byte; rewrapping or normalising line endings changes a \
                         third party's licence, which is not this crate's to change.",
                        earlier.font, later.font
                    )
                });
            let next = FONT_LICENSE_NOTICES[end..].chars().next();
            assert_eq!(
                next,
                Some('\n'),
                "the byte after {}'s licence text is {next:?}, not a newline, so {}'s header is \
                 welded onto the end of it. This is the `ia-writer-mono-LICENSE.txt` trap: that \
                 file carries NO trailing newline, so a `concat!` that abuts the rows produces \
                 `…SOFTWARE.<next header>` on one line. Put an EXPLICIT \"\\n\" separator between \
                 every pair of rows rather than relying on the files — most of them do end in a \
                 newline, which is exactly what makes one's omission invisible.",
                earlier.font,
                later.font
            );
        }
    }

    /// The notices cannot terminate, open, or escape the HTML comment they are
    /// emitted inside.
    ///
    /// `render_html_with_highlights` wraps this block in `<!-- … -->` in every
    /// preview document's head, so a licence text containing a comment
    /// delimiter would close the comment early and dump thousands of lines of
    /// legal text into the rendered page — or, worse, leave the rest of the head
    /// inside a comment that never closes. This is the guard that keeps that
    /// placement safe across a future licence bump, which is when a new text
    /// arrives that nobody read.
    #[test]
    fn the_notices_cannot_terminate_an_html_comment() {
        for needle in ["-->", "--!>", "<!--"] {
            assert!(
                !FONT_LICENSE_NOTICES.contains(needle),
                "FONT_LICENSE_NOTICES contains {needle:?}. Emitted inside the preview document's \
                 `<!-- … -->` head comment, that either closes the comment early — spilling the \
                 licence bodies into the rendered page as visible text — or opens a nested one the \
                 parser never closes, taking the rest of the `<head>` with it. A newly bundled \
                 font's licence is the likely source; wrap or re-encode it rather than moving the \
                 notices into the `<body>`, where `base.css`'s first/last-block margin resets \
                 would break."
            );
        }
        for prefix in [">", "->"] {
            assert!(
                !FONT_LICENSE_NOTICES.starts_with(prefix),
                "FONT_LICENSE_NOTICES starts with {prefix:?}. `<!--` followed by `>` or `->` \
                 terminates the comment immediately in the HTML parsing spec, so the whole block \
                 would render as page text. The leading newline the head interpolation inserts is \
                 what normally prevents this; both sides are asserted so neither can be removed \
                 alone."
            );
        }
        assert!(
            !FONT_LICENSE_NOTICES.ends_with("<!-"),
            "FONT_LICENSE_NOTICES ends with `<!-`, which the closing `-->` completes into a nested \
             comment opener, so the comment does not end where the document says it does."
        );
    }

    /// No two rows name the same font.
    ///
    /// A duplicated row renders the same licence twice and, worse, makes
    /// [`row_for`] resolve every lookup to the first of the pair — so a genuinely
    /// mis-wired second row would be invisible to
    /// [`each_licence_text_carries_its_distinctive_phrase`].
    #[test]
    fn font_names_are_unique() {
        for (index, row) in FONT_LICENSES.iter().enumerate() {
            let duplicate = FONT_LICENSES[..index]
                .iter()
                .any(|earlier| earlier.font == row.font);
            assert!(
                !duplicate,
                "FONT_LICENSES row {index} names {:?}, which an earlier row already names. The \
                 notices block would carry that licence twice, and every by-name lookup — this \
                 file's included — would resolve to the first of the two, hiding whatever the \
                 second actually contains.",
                row.font
            );
        }
    }
}
