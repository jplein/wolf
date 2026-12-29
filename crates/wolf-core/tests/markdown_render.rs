//! Integration test for `wolf-core`'s PUBLIC Markdown-preview render surface. It
//! exercises ONLY the re-exported public API — `wolf_core::render_html`,
//! `wolf_core::PreviewTheme`, and `wolf_core::theme_css` — NOT the module's internals
//! (`desired_markers`, `MarkerInjector`, …), which remain private.
//!
//! Note that `MARKER_COLUMN_STRIDE` IS public (re-exported from `lib.rs`), but this
//! file deliberately does not import it: the stride is re-declared locally as a
//! pinned literal (see [`COLUMN_STRIDE`] below) so the assertions check the rendered
//! behavior against an independently stated expectation rather than tautologically
//! comparing the implementation to itself. Changing the source const must therefore
//! FAIL this test, not silently move the goalposts with it. `const BASELINE: i32 = 24`
//! further down follows the same principle.
//!
//! Behavior, not implementation, is asserted: a `>= 100`-character line yields a
//! per-100-column marker `id="wl-{L}-100"`, a shorter line does not, every hard
//! line yields a `wl-{L}-0` anchor, and none of these markers land inside a fenced
//! code block.
//!
//! The two anchor tiers are both pinned here. A `wl-{L}-0` anchor is flushed
//! immediately BEFORE its block's opening tag (so a multi-line paragraph collapses
//! every one of its column-zero anchors to the block top, and their `data-line`
//! values stay in ascending document order — the front-end's fallback sweep depends
//! on that). A per-100-column anchor is placed INSIDE the block's rendered inline
//! content, at its real position, EXCEPT inside a code block, an HTML block, a
//! table or an image's alt text, where it keeps the block-top placement. See the
//! section at the end of this file.
//!
//! ## Why a separate integration test file (not `markdown.rs`'s own `#[cfg(test)]`)
//!
//! `crates/wolf-core/src/markdown.rs` carries its own in-module
//! `#[cfg(test)] mod tests` for the renderer's internals. Testing through the
//! PUBLIC surface here keeps the two layers distinct and pins the re-exported
//! contract from `lib.rs`: an internal refactor may move the in-module tests
//! freely, but anything asserted here is a promise to callers outside the crate.
//!
//! ## Build wiring
//!
//! Bazel does not auto-discover test files, so this one runs only because
//! `crates/wolf-core/BUILD.bazel` declares the `//crates/wolf-core:markdown_render`
//! `rust_test` target (`srcs = ["tests/markdown_render.rs"]`,
//! `crate_root = "tests/markdown_render.rs"` — a pure, nvim-free unit test modeled
//! on the `pane_status_unit` stanza). The in-module tests run under
//! `//crates/wolf-core:wolf_core_lib_test`. A new `tests/*.rs` file added here
//! without its own `rust_test` target is silently skipped on macOS even though
//! `cargo test` would pick it up.
//!
//! This is a PURE render test: no Neovim, no filesystem, no wake — it needs no
//! `WOLF_NVIM_BIN` and never skips.

use std::collections::{HashMap, HashSet};

use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::preview_head;
use wolf_core::markdown::unit_key;
use wolf_core::{
    code_blocks, theme_css, BlockHighlight, HighlightSpan, HighlightStyle, PreviewTheme,
};

/// [`wolf_core::render_html`] with the parts taken out: no test here is of the parts, which
/// `markdown_parts.rs` covers.
fn render_html(source: &str, theme: PreviewTheme) -> String {
    without_parts(&wolf_core::render_html(source, theme))
}

/// [`wolf_core::render_html_with_highlights`] with the parts taken out, as [`render_html`].
fn render_html_with_highlights(
    source: &str,
    theme: PreviewTheme,
    code_highlights: &[Option<BlockHighlight>],
) -> String {
    without_parts(&wolf_core::render_html_with_highlights(
        source,
        theme,
        code_highlights,
    ))
}

/// The per-line/per-100-column marker id substring for hard line `line` (1-based)
/// and 0-based character column `col`, in the `id="wl-{L}-{C}"` anchor scheme.
/// Behavior is asserted via this id substring so the test never depends on the
/// source `MARKER_COLUMN_STRIDE`, the private marker-injection internals, or
/// attribute order.
// The anchor id format is `wl-{L}-{C}` with double-quoted `id="…"`.
fn marker_id(line: u32, col: u32) -> String {
    format!("id=\"wl-{line}-{col}\"")
}

/// The start tag of a paragraph that is the unit `unit`, `F-L`, as its tag names it with the
/// process's key (specs/preview.md#unit-tags).
fn tagged_p(unit: &str) -> String {
    format!("<p data-wolf-unit=\"{unit} {}\">", unit_key())
}

/// `html` from its `<body` tag on, or a marker saying it has none: what a failure
/// message prints of a rendered document, since its head inlines every face as
/// base64 and would bury the message.
fn shown_body(html: &str) -> &str {
    html.find("<body")
        .map_or("(the document has no `<body` tag)", |at| &html[at..])
}

/// `head` with the text of each `<style>` element cut to a marker: what a failure
/// message prints of a document's head, whose style inlines every face as base64 and
/// would bury the charset, the policy meta and any `<script` or meta refresh.
fn shown_head(head: &str) -> String {
    let mut shown = String::new();
    let mut rest = head;
    while let Some(open) = rest.find("<style") {
        let Some(text) = rest[open..].find('>').map(|at| open + at + 1) else {
            break;
        };
        let Some(close) = rest[text..].find("</style>").map(|at| text + at) else {
            break;
        };
        shown.push_str(&rest[..text]);
        shown.push_str("(the style's text, cut)");
        rest = &rest[close..];
    }
    shown.push_str(rest);
    shown
}

/// The per-100-column marker stride (`MARKER_COLUMN_STRIDE = 100`), re-declared
/// LOCALLY as a behavioral constant. The source const is public and could be
/// imported, but pinning the literal here keeps the assertion independent of the
/// implementation: if the source stride changes, this test must fail rather than
/// quietly track it. A line of exactly this many characters is the first that
/// earns a `-100` marker.
const COLUMN_STRIDE: u32 = 100;

/// A paragraph line long enough (>= [`COLUMN_STRIDE`], < `2 * COLUMN_STRIDE`) to
/// earn exactly one per-100-column marker (`-100`) and no `-200`.
const LONG_LINE_LEN: usize = 150;

/// Number of 2-byte multibyte characters ("é") on the multibyte line: between one
/// and two strides of CHARACTERS (so `-100` fires, `-200` does not), while the BYTE
/// length (240) exceeds two strides — proving columns count characters, not bytes.
const MULTIBYTE_CHAR_COUNT: usize = 120;

#[test]
fn render_html_wraps_body_in_a_themed_document() {
    let html = render_html("# Title\n\nHello", PreviewTheme::Traditional);
    let shown = shown_body(&html);

    // The doctype + <style> + body-class document wrapper.
    assert!(
        html.to_ascii_lowercase().contains("<!doctype html"),
        "rendered document must open with a doctype"
    );
    assert!(
        html.contains("<style"),
        "rendered document must embed a <style> block"
    );
    assert!(
        html.contains(r#"class="wolf-markdown""#),
        "the <body> must carry class=\"wolf-markdown\": {shown}"
    );

    // The rendered Markdown body itself.
    assert!(
        html.contains("<h1"),
        "`# Title` must render an <h1>: {shown}"
    );
    assert!(
        html.contains(&tagged_p("3-3")),
        "`Hello` must render a <p> tagged as the unit of line 3, `{}`: {shown}",
        tagged_p("3-3")
    );
    assert!(
        html.contains("Title") && html.contains("Hello"),
        "the source text must survive into the body: {shown}"
    );
}

#[test]
fn code_blocks_enumerates_a_fenced_go_block_via_public_api() {
    // One `CodeBlockInfo` for a fenced go block: lowercased lang plus the body incl. its trailing
    // newline, at the public-API level (the in-module unit test covers the internals).
    let blocks = code_blocks("# H\n\n```go\npackage main\n```\n");
    assert_eq!(blocks.len(), 1, "one fenced code block: {blocks:?}");
    assert_eq!(
        blocks[0].lang.as_deref(),
        Some("go"),
        "the fenced info-string language, lowercased: {blocks:?}"
    );
    assert_eq!(
        blocks[0].text, "package main\n",
        "the block body incl. the trailing newline: {blocks:?}"
    );
}

#[test]
fn render_html_with_highlights_emits_inline_styled_spans_via_public_api() {
    // One `[0, 7)` byte-column span becomes a color+bold inline `<span>` still inside
    // `<pre><code class="language-go">`, through the re-exported highlight types.
    let src = "```go\npackage foo\n```\n";
    let block = BlockHighlight {
        spans: vec![HighlightSpan {
            row: 0,
            start_col: 0,
            end_col: 7,
            style: HighlightStyle {
                color: Some(0x00FF_8800),
                bold: true,
                italic: false,
                underline: false,
            },
        }],
    };
    let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
    let shown = shown_body(&html);
    assert!(
        html.contains(r#"<span style="color:#ff8800;font-weight:bold;">package</span>"#),
        "the `package` token must render as an inline-styled span (color + bold): {shown}"
    );
    assert!(
        html.contains("<pre"),
        "the highlighted block must still be wrapped in <pre>: {shown}"
    );
    assert!(
        html.contains(r#"class="language-go""#),
        "the highlighted block must keep its `class=\"language-go\"`: {shown}"
    );
}

#[test]
fn render_html_empty_highlights_matches_render_html_via_public_api() {
    // The zero-churn delegation contract at the public-API level: an empty highlight
    // slice reproduces the plain `render_html` byte-for-byte.
    let src = "# H\n\n```go\npackage main\nfunc f() {}\n```\n";
    let empty = render_html_with_highlights(src, PreviewTheme::Traditional, &[]);
    let plain = render_html(src, PreviewTheme::Traditional);
    assert_eq!(
        empty, plain,
        "render_html_with_highlights(src, .., &[]) must byte-equal render_html(src, ..)"
    );
}

#[test]
fn every_hard_line_yields_a_column_zero_marker() {
    // Three hard lines: a heading, a BLANK line, and a paragraph. Even the blank
    // line 2 must carry its own `wl-2-0` anchor (a marker per hard line, always).
    let source = "# Title\n\nHello";
    let line_count = source.split('\n').count() as u32;
    assert_eq!(line_count, 3, "sanity: this fixture has three hard lines");

    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);
    for line in 1..=line_count {
        assert!(
            html.contains(&marker_id(line, 0)),
            "every hard line must yield a `wl-{line}-0` anchor: {shown}"
        );
    }
}

#[test]
fn markers_appear_in_source_order() {
    // Distinct blocks over six hard lines; every `wl-{L}-0` anchor must appear in
    // ascending source order in the emitted HTML.
    let source = "# A\n\n## B\n\nC\n";
    let line_count = source.split('\n').count() as u32;

    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let mut last = None;
    for line in 1..=line_count {
        let idx = html
            .find(&marker_id(line, 0))
            .unwrap_or_else(|| panic!("missing `wl-{line}-0` anchor in: {shown}"));
        if let Some(prev) = last {
            assert!(
                prev < idx,
                "anchors must appear in source order: `wl-{line}-0` at {idx} \
                 should follow the previous anchor at {prev}: {shown}"
            );
        }
        last = Some(idx);
    }
}

#[test]
fn heading_marker_sits_immediately_before_its_tag() {
    // The heading on hard line 3 gets its `wl-3-0` anchor immediately before `<h1>`, so scroll-sync
    // can map line 3 to the heading's top.
    let source = "para\n\n# Heading\n";
    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let marker = marker_id(3, 0);
    let marker_idx = html
        .find(&marker)
        .unwrap_or_else(|| panic!("missing `wl-3-0` anchor in: {shown}"));
    let heading_idx = html
        .find("<h1")
        .unwrap_or_else(|| panic!("missing <h1> in: {shown}"));
    assert!(
        marker_idx < heading_idx,
        "`wl-3-0` (at {marker_idx}) must precede its <h1> (at {heading_idx}): {shown}"
    );

    // "Immediately before": nothing but whitespace between the anchor span's close
    // and the opening `<h1`.
    let after_marker = &html[marker_idx..];
    let close = after_marker
        .find("</span>")
        .expect("the anchor must be a self-closed <span…></span>");
    let tail = after_marker[close + "</span>".len()..].trim_start();
    assert!(
        tail.starts_with("<h1"),
        "the `wl-3-0` anchor must sit immediately before its <h1> (found: {:.40}): {shown}",
        tail
    );
}

#[test]
fn long_line_earns_a_per_hundred_column_marker() {
    // Line 1 is short (no `-100` anchor); line 3 has LONG_LINE_LEN chars, earning `wl-3-100` but
    // not `wl-3-200`, since 200 is not strictly < LONG_LINE_LEN.
    assert!(
        LONG_LINE_LEN >= COLUMN_STRIDE as usize,
        "sanity: the long line clears the stride"
    );
    let long_line = "a".repeat(LONG_LINE_LEN);
    let source = format!("short\n\n{long_line}");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert!(
        html.contains(&marker_id(3, COLUMN_STRIDE)),
        "a {LONG_LINE_LEN}-char line must earn a `wl-3-100` per-100-column anchor: {shown}"
    );
    assert!(
        !html.contains(&marker_id(3, 2 * COLUMN_STRIDE)),
        "a {LONG_LINE_LEN}-char line must NOT earn a `wl-3-200` anchor \
         (200 !< {LONG_LINE_LEN}): {shown}"
    );
    assert!(
        !html.contains(&marker_id(1, COLUMN_STRIDE)),
        "the short hard line 1 must NOT earn a `wl-1-100` anchor: {shown}"
    );
}

#[test]
fn no_marker_span_inside_a_fenced_code_block() {
    // Lines 3..=6 are a fenced block: their anchors collapse to before `<pre>`, never inside
    // `<pre><code>`, where they would corrupt the code.
    let source = "# Heading\n\n```\nfn main() {}\ncode two\n```\n";
    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let pre_start = html
        .find("<pre")
        .unwrap_or_else(|| panic!("missing <pre> for the fenced code block in: {shown}"));
    let pre_end = html
        .find("</pre>")
        .unwrap_or_else(|| panic!("missing </pre> in: {shown}"));
    let code_block = &html[pre_start..pre_end];
    assert!(
        !code_block.contains("wolf-src"),
        "no `wolf-src` marker span may appear inside <pre><code>…: {code_block}"
    );
    assert!(
        !code_block.contains("wl-"),
        "no `wl-` anchor id may appear inside <pre><code>…: {code_block}"
    );

    // The code lines' anchors still EXIST (collapsed before the block).
    assert!(
        html.contains(&marker_id(4, 0)),
        "the code line's `wl-4-0` anchor must still exist (collapsed before <pre>): {shown}"
    );
}

#[test]
fn multi_line_paragraph_collapses_its_markers_before_the_single_p() {
    // Three consecutive non-blank lines form ONE paragraph. Each line still gets a
    // unique `wl-{L}-0` anchor, and all of them collapse to BEFORE the single <p>.
    let source = "foo\nbar\nbaz";
    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert_eq!(
        html.matches(&tagged_p("1-3")).count(),
        1,
        "the three lines must render as exactly one <p>, tagged as the unit of lines 1-3, `{}`: \
         {shown}",
        tagged_p("1-3")
    );
    let p_idx = html
        .find(&tagged_p("1-3"))
        .expect("the paragraph must render a <p> tagged as the unit of lines 1-3");

    for line in 1..=3u32 {
        let marker = marker_id(line, 0);
        let idx = html
            .find(&marker)
            .unwrap_or_else(|| panic!("missing `wl-{line}-0` anchor in: {shown}"));
        assert!(
            idx < p_idx,
            "`wl-{line}-0` (at {idx}) must collapse to before the single <p> (at {p_idx}): {shown}"
        );
    }
}

#[test]
fn per_hundred_column_marker_counts_characters_not_bytes() {
    // Columns count characters, not bytes: the "é" line is over 100 chars and over 200 bytes, so
    // `wl-3-100` appears and `wl-3-200` must not, as a byte-based scheme would emit it.
    let multibyte_line = "é".repeat(MULTIBYTE_CHAR_COUNT);
    assert!(
        multibyte_line.chars().count() >= COLUMN_STRIDE as usize
            && multibyte_line.chars().count() < 2 * COLUMN_STRIDE as usize,
        "sanity: the line has between one and two full strides of CHARACTERS"
    );
    assert!(
        multibyte_line.len() > 2 * COLUMN_STRIDE as usize,
        "sanity: the line's BYTE length exceeds two strides (so byte/char differ)"
    );
    // Two leading lines put the multibyte line on hard line 3 as its own paragraph, the shape
    // `long_line_earns_a_per_hundred_column_marker` relies on.
    let source = format!("# Title\n\n{multibyte_line}");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert!(
        html.contains(&marker_id(3, COLUMN_STRIDE)),
        "a >=100-CHARACTER line must earn a `wl-3-100` anchor even when its byte \
         length far exceeds 100: {shown}"
    );
    assert!(
        !html.contains(&marker_id(3, 2 * COLUMN_STRIDE)),
        "a ~{MULTIBYTE_CHAR_COUNT}-CHARACTER line must NOT earn a `wl-3-200` anchor \
         (columns count characters, not bytes): {shown}"
    );
}

#[test]
fn container_collapses_interior_line_markers_before_its_opening_tag() {
    // A container (here a list) collapses every interior `wl-{L}-0` anchor to before its `<ul>`,
    // not per item: all anchors exist but resolve to its top. The items sit on lines 3, 4 and 5.
    let source = "intro\n\n- item one\n- item two\n- item three\n";
    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let list_idx = html
        .find("<ul>")
        .unwrap_or_else(|| panic!("missing the container's opening <ul> in: {shown}"));

    // Each interior line (3, 4, 5) still has a unique anchor, and each collapses to
    // BEFORE the container's opening tag.
    for line in 3..=5u32 {
        let marker = marker_id(line, 0);
        let idx = html
            .find(&marker)
            .unwrap_or_else(|| panic!("missing interior `wl-{line}-0` anchor in: {shown}"));
        assert!(
            idx < list_idx,
            "the interior `wl-{line}-0` anchor (at {idx}) must collapse to before the \
             container's <ul> (at {list_idx}): {shown}"
        );
    }
}

#[test]
fn latex_math_renders_mathml_with_inlined_fonts() {
    // Inline `$…$` and display `$$…$$` render MathML (block mode for display), with Latin Modern
    // Math inlined as a data URI. Assert on stable contracts, never exact MathML bytes.
    let source = "Inline $e=mc^2$ here.\n\n$$\\int_0^1 x\\,dx$$\n";
    let html = render_html(source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert!(
        html.contains("<math"),
        "the LaTeX math must render a <math> element: {shown}"
    );
    assert!(
        html.contains("</math>"),
        "the LaTeX math must close its <math> element: {shown}"
    );
    assert!(
        html.contains("display=\"block\""),
        "the display `$$...$$` math must render `display=\"block\"`: {shown}"
    );
    assert!(
        html.contains("@font-face"),
        "the document must inline an @font-face rule"
    );
    assert!(
        html.contains("data:font/woff2"),
        "fonts must be inlined as base64 data:font/woff2 URIs"
    );
    assert!(
        html.contains("Latin Modern Math"),
        "the document must bundle + pin the `Latin Modern Math` font"
    );
}

#[test]
fn theme_css_default_is_non_empty() {
    assert!(
        !theme_css(PreviewTheme::Traditional).is_empty(),
        "the shipped Traditional theme must return non-empty CSS"
    );
}

/// The theme's media query for its light palette.
const LIGHT_MEDIA: &str = "@media (prefers-color-scheme: light)";

/// Each palette token the theme names on `body.wolf-markdown`, with its dark and its light value:
/// the colours a page shows while its root carries none of Neovim's. Re-typed, never read from
/// `themes/default.css`.
const PALETTE_TOKENS: [(&str, &str, &str); 12] = [
    ("--wolf-theme-fg", "#d4d4d4", "#1f1f1f"),
    ("--wolf-theme-bg", "#1b1b1b", "#f4f4f4"),
    ("--wolf-theme-heading", "#ffffff", "#111111"),
    ("--wolf-theme-link", "#4ea1ff", "#0969da"),
    ("--wolf-theme-code-fg", "#e6e6e6", "#1f1f1f"),
    ("--wolf-theme-code-bg", "#2b2b2b", "#e8e8e8"),
    ("--wolf-theme-pre-bg", "#252525", "#ffffff"),
    ("--wolf-theme-quote", "#a8a8a8", "#656565"),
    ("--wolf-theme-rule", "#3a3a3a", "#d0d0d0"),
    ("--wolf-theme-th-bg", "#262626", "#eaeaea"),
    ("--wolf-theme-search-bg", "#4e3317", "#f9f3c3"),
    ("--wolf-theme-cur-search-bg", "#965a0d", "#fde098"),
];

/// Each search highlight the theme colours, as `(highlight name, its custom properties' stem)`:
/// the matches and the current one (specs/edit-in-place-page.md#painting).
const SEARCH_HIGHLIGHTS: [(&str, &str); 2] =
    [("wolf-search", "search"), ("wolf-cur-search", "cur-search")];

/// Each search highlight's `::highlight()` rule declares exactly a `color` and a
/// `background-color`, the properties both engines apply in such a rule, each from the custom
/// property Neovim's group gives, else the palette's own: the body text and the highlight's
/// background token.
///
/// That both engines apply the two, and no `font-weight`, in a `::highlight()` rule was measured
/// on each by the probe that notes/crates-wolf-core-src-markdown-decisions.md#the-projection
/// quotes whole, with what it printed.
#[test]
fn the_search_highlight_rules_take_their_groups_colours() {
    let theme = theme_css(PreviewTheme::Traditional);
    for (name, stem) in SEARCH_HIGHLIGHTS {
        let selector = format!("body.wolf-markdown ::highlight({name})");
        let found = rule_decls(theme, &selector);
        let want: HashMap<String, String> = [
            (
                "color".to_string(),
                format!("var(--wolf-{stem}-fg, var(--wolf-theme-fg))"),
            ),
            (
                "background-color".to_string(),
                format!("var(--wolf-{stem}-bg, var(--wolf-theme-{stem}-bg))"),
            ),
        ]
        .into();
        assert_eq!(
            found, want,
            "the theme's `{selector}` must declare only the right's two properties: another \
             property is one an engine may not apply in a `::highlight()` rule, an empty left \
             means the rule is gone, and another variable paints `{name}` in another \
             highlight's or group's colours"
        );
    }
}

/// The Traditional theme split at [`LIGHT_MEDIA`]: the part before it, and the media block's inside
/// with its own opening brace dropped, each flat for [`rule_decls`].
fn theme_halves(theme: &str) -> (&str, &str) {
    let (dark, light_block) = theme.split_once(LIGHT_MEDIA).unwrap_or_else(|| {
        panic!(
            "the Traditional theme must carry a `{LIGHT_MEDIA}` block for its light palette: {theme}"
        )
    });
    let open = light_block.find('{').unwrap_or_else(|| {
        panic!("the `{LIGHT_MEDIA}` block must open with a brace: {light_block}")
    });
    (dark, &light_block[open + 1..])
}

/// The page's `color-scheme` is the custom property Neovim's `background` gives, else both
/// schemes, and each palette names every colour as a token on `body.wolf-markdown`, the light
/// one inside [`LIGHT_MEDIA`].
#[test]
fn default_theme_carries_dark_and_light_palettes() {
    let theme = theme_css(PreviewTheme::Traditional);
    let (dark, light) = theme_halves(theme);

    let root = rule_decls(dark, "html");
    assert_eq!(
        root.get("color-scheme").map(String::as_str),
        Some("var(--wolf-color-scheme, light dark)"),
        "the theme's `html` rule must take its `color-scheme` from `--wolf-color-scheme`, else \
         `light dark`. A plain `light dark` keeps the scrollbars on the app's appearance, not \
         Neovim's `background`; `None` means the rule moved off the root. Found: {root:?}"
    );

    let dark_body = rule_decls(dark, "body.wolf-markdown");
    let light_body = rule_decls(light, "body.wolf-markdown");
    for (token, dark_value, light_value) in PALETTE_TOKENS {
        assert_eq!(
            dark_body.get(token).map(String::as_str),
            Some(dark_value),
            "the dark palette's `body.wolf-markdown` must declare `{token}: {dark_value}`, \
             before `{LIGHT_MEDIA}`. Found: {dark_body:?}"
        );
        assert_eq!(
            light_body.get(token).map(String::as_str),
            Some(light_value),
            "the light palette's `body.wolf-markdown`, inside `{LIGHT_MEDIA}`, must declare \
             `{token}: {light_value}`; `None` leaves light mode on the dark token. \
             Found: {light_body:?}"
        );
    }
}

/// The fenced code block's background in each palette is the bundled Lighthouse colorscheme's
/// `slightHighlightBG`, `#252525` dark and `#ffffff` light, copied into the theme's palette
/// tokens, and `pre code` stays transparent so that colour shows behind every line.
///
/// The two values are literals on purpose: an expectation stated independently of the theme, and
/// one a Lighthouse bump must not move, since the palette shows only before Neovim reports a code
/// background.
///
/// Each palette is read by splitting the theme at its `@media` block, the second way around the
/// construct [`style_block`] names. A substring check cannot stand in for the light half's
/// assertion: `#ffffff` is also the dark palette's heading colour.
#[test]
fn code_block_background_is_slight_highlight_in_both_palettes() {
    let theme = theme_css(PreviewTheme::Traditional);
    let (dark, light) = theme_halves(theme);

    let dark_pre = rule_decls(dark, "pre");
    assert_eq!(
        dark_pre.get("background-color").map(String::as_str),
        Some("var(--wolf-pre-bg, var(--wolf-theme-pre-bg))"),
        "the theme's `body.wolf-markdown pre` must paint Neovim's code-block background, \
         `--wolf-pre-bg`, else the palette's `--wolf-theme-pre-bg`. `None` means the rule or \
         its `background-color` is gone from the part of the theme before the `@media` block. \
         Found: {dark_pre:?}"
    );

    let dark_body = rule_decls(dark, "body.wolf-markdown");
    assert_eq!(
        dark_body.get("--wolf-theme-pre-bg").map(String::as_str),
        Some("#252525"),
        "the dark palette's `--wolf-theme-pre-bg` must be Lighthouse's dark \
         `slightHighlightBG`, `#252525`. `#161616` is the colour this replaced; \
         `None` means the token is gone from the part of the theme before the \
         `@media` block. Found: {dark_body:?}"
    );

    let light_body = rule_decls(light, "body.wolf-markdown");
    assert_eq!(
        light_body.get("--wolf-theme-pre-bg").map(String::as_str),
        Some("#ffffff"),
        "the light palette's `--wolf-theme-pre-bg`, inside `{LIGHT_MEDIA}`, must be \
         Lighthouse's light `slightHighlightBG`, `#ffffff`. `#eaeaea` is the colour \
         this replaced; `None` means the light block lost the token, so light \
         mode would inherit the dark one. Found: {light_body:?}"
    );

    let css = rendered_stylesheet();
    let pre_code = rule_decls(&css, "body.wolf-markdown pre code");
    assert_eq!(
        pre_code.get("background").map(String::as_str),
        Some("transparent"),
        "base.css's `body.wolf-markdown pre code` must keep `background: transparent`. \
         Without it the theme's inline `code` chip background (`#2b2b2b` dark, \
         `#e8e8e8` light) paints behind each line's text, and the `pre` colour \
         shows only in the padding and the gaps between lines. Found: {pre_code:?}"
    );
}

/// The declarations every theme's links take, re-typed from `themes/default.css`: the link's
/// face from the root's custom properties, with no fallback for the weight or the style.
const LINK_FACE_DECLARATIONS: [(&str, &str); 7] = [
    ("color", "var(--wolf-link, var(--wolf-theme-link))"),
    ("background-color", "var(--wolf-link-bg, transparent)"),
    ("font-weight", "var(--wolf-link-font-weight)"),
    ("font-style", "var(--wolf-link-font-style)"),
    (
        "text-decoration-line",
        "var(--wolf-link-decoration-line, underline)",
    ),
    (
        "text-decoration-style",
        "var(--wolf-link-decoration-style, solid)",
    ),
    (
        "text-decoration-color",
        "var(--wolf-link-decoration-color, currentcolor)",
    ),
];

/// `theme`'s head style, comments stripped, with [`LIGHT_MEDIA`]'s block cut out and the rules
/// on both sides of it kept, so the rest is flat for [`rule_decls`], as [`style_block`] requires.
fn head_style_without_light_media(theme: PreviewTheme) -> String {
    let css = strip_comments(style_block(preview_head(theme)));
    let at = css.find(LIGHT_MEDIA).unwrap_or_else(|| {
        panic!("premise: {theme:?}'s head style carries no `{LIGHT_MEDIA}` block to cut out")
    });
    let mut depth = 0_usize;
    for (offset, c) in css[at..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 1 => {
                return format!("{}{}", &css[..at], &css[at + offset + 1..]);
            }
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    panic!("premise: {theme:?}'s `{LIGHT_MEDIA}` block in its head style never closes")
}

/// Every theme's links read their whole face from the root's custom properties, as
/// specs/markdown-stylesheet.md#colours gives it: the declarations every rule for `a` in the
/// theme's head merges to are exactly [`LINK_FACE_DECLARATIONS`], so no theme's own rule
/// overrides one, adds a decoration or gives the weight or the style a fallback.
#[test]
fn every_theme_reads_the_link_face_from_the_root() {
    let want: HashMap<String, String> = LINK_FACE_DECLARATIONS
        .iter()
        .map(|&(property, value)| (property.to_string(), value.to_string()))
        .collect();
    for theme in PreviewTheme::ALL {
        let got = rule_decls(&head_style_without_light_media(theme), "a");
        let mut differing: Vec<String> = want
            .keys()
            .chain(got.keys().filter(|property| !want.contains_key(*property)))
            .filter(|property| got.get(*property) != want.get(*property))
            .map(|property| {
                format!(
                    "{property}: got {:?}, want {:?}",
                    got.get(property),
                    want.get(property)
                )
            })
            .collect();
        differing.sort();
        assert!(
            differing.is_empty(),
            "{theme:?}'s head style must give `a` exactly the link face's declarations, merged \
             across every rule for it; it differs in each property below, `None` for one it \
             does not declare:\n{}",
            differing.join("\n")
        );
    }
}

/// No theme's head style holds a rule for an element under the pointer, so hovering a link
/// changes nothing about its look.
#[test]
fn no_theme_styles_a_link_under_the_pointer() {
    for theme in PreviewTheme::ALL {
        let css = strip_comments(style_block(preview_head(theme)));
        let found: Vec<&str> = css
            .match_indices(":hover")
            .map(|(at, _)| {
                let start = css[..at].rfind('}').map_or(0, |close| close + 1);
                css[start..at + ":hover".len()].trim()
            })
            .collect();
        assert!(
            found.is_empty(),
            "{theme:?}'s head style must hold no `:hover` rule, yet it holds {} at the \
             selectors {found:?}",
            found.len()
        );
    }
}

/// The selectors of the page logic's own elements and of the search highlight, which a theme's
/// own sheet must not name, re-typed from `ACTIVE_RANGE_SCRIPT`'s class names.
const PAGE_LOGIC_SELECTORS: [&str; 7] = [
    ".wolf-slot",
    ".wolf-rows",
    ".wolf-row",
    ".wolf-cursor",
    ".wolf-marks",
    ".wolf-mark",
    "::highlight(",
];

/// Neither Modern's nor Manuscript's own sheet, the part of its CSS after Traditional's, names
/// an element of the page logic or the search highlight, so those take Traditional's rules in
/// every theme (specs/markdown-stylesheet.md#selector-cost).
#[test]
fn no_theme_restyles_the_page_logics_elements() {
    let traditional = theme_css(PreviewTheme::Traditional);
    for theme in [PreviewTheme::Modern, PreviewTheme::Manuscript] {
        let css = theme_css(theme);
        let own = css.strip_prefix(traditional).unwrap_or_else(|| {
            panic!(
                "premise: {theme:?}'s CSS, {} bytes, must open with Traditional's, {} bytes, so \
                 its own sheet is what follows",
                css.len(),
                traditional.len()
            )
        });
        let own = strip_comments(own);
        // `.wolf-row` is a prefix of `.wolf-rows`, so a match counts only where a name ends.
        let names = |selector: &str| {
            own.match_indices(selector).any(|(at, _)| {
                selector.ends_with('(')
                    || !own[at + selector.len()..]
                        .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
        };
        let found: Vec<&str> = PAGE_LOGIC_SELECTORS
            .into_iter()
            .filter(|s| names(s))
            .collect();
        assert!(
            found.is_empty(),
            "{theme:?}'s own sheet must name none of {PAGE_LOGIC_SELECTORS:?}, but it names \
             {found:?}"
        );
    }
}

/// Traditional's rule for a hidden match's marker gives it the search highlight's background and
/// nothing else, the colour specs/page-search.md#a-match-with-no-rendered-text takes from
/// specs/markdown-stylesheet.md#colours, which every theme keeps since none restyles the marker.
#[test]
fn the_marker_rule_takes_the_search_background() {
    let decls = rule_decls(
        theme_css(PreviewTheme::Traditional),
        "body.wolf-markdown .wolf-mark",
    );
    let want: HashMap<String, String> = [(
        "background-color".to_string(),
        "var(--wolf-search-bg, var(--wolf-theme-search-bg))".to_string(),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        decls, want,
        "Traditional's sheet must give `body.wolf-markdown .wolf-mark` exactly the search \
         highlight's background; left is every declaration its rules give it. An empty map means \
         no rule names the marker, so it draws with no colour; another value paints it in a colour \
         that is not the search matches'; another property gives it a style the page logic's own \
         box does not set"
    );
}

// --- Baseline-grid assertions: base.css is `include_str!`'d verbatim, so these audit the
// shipped stylesheet through the public `render_html` surface.

/// The baseline unit, re-declared LOCALLY as a behavioral constant: every
/// vertical dimension in `base.css` must be `0` or a whole multiple of this.
const BASELINE: i32 = 24;

/// The width of every border that has to be compensated out of an adjacent
/// padding or absorbed into an explicit height (`th`/`td` `border`, `hr`'s
/// `border-top`). Named so the compensation arithmetic in the failure messages
/// reads as arithmetic.
const BORDER: i32 = 1;

/// `(selector, font-size px, line-height px)` for the six heading levels. h3–h6
/// would otherwise fall through to UA defaults; pinning them here keeps that from
/// silently regressing.
const HEADING_SCALE: &[(&str, i32, i32)] = &[
    ("h1", 32, 48),
    ("h2", 24, 48),
    ("h3", 20, 24),
    ("h4", 18, 24),
    ("h5", 16, 24),
    ("h6", 14, 24),
];

/// `(selector, margin-top px, margin-bottom px)` for the six heading levels:
/// the table under `specs/markdown-stylesheet.md#baseline-grid`, re-typed here
/// rather than read from the crate, as [`BASELINE`] is, so a changed margin in
/// `base.css` fails [`headings_declare_their_spec_margins`] instead of moving
/// the expectation with it.
const HEADING_MARGINS: &[(&str, i32, i32)] = &[
    ("h1", 24, 24),
    ("h2", 24, 24),
    ("h3", 24, 24),
    ("h4", 24, 24),
    ("h5", 24, 24),
    ("h6", 24, 24),
];

/// Every selector in `base.css` that carries a vertical dimension, swept by
/// [`every_vertical_dimension_is_on_the_baseline_grid`].
///
/// # What is deliberately NOT swept, and why
///
/// The omissions below are as much a part of the audit as the inclusions. None
/// of them belongs on this list, and — importantly — none belongs in
/// [`COMPENSATION_ALLOWLIST`] either: allowlisting `code`'s `2px`, for example,
/// would make the sweep report success no matter what later happened to that
/// rule, converting a real audit into a rubber stamp. A comment is the honest
/// record.
///
/// - **`code` and `pre code`** — `code` DOES carry a genuinely vertical
///   dimension, `line-height: 0`, and that value is on grid: zero is a legal
///   multiple of 24, so sweeping the rule would prove nothing about it. What
///   keeps the rule off this list is its `padding: 2px 4px`, whose 2px block
///   edges are off-grid and CORRECT — an inline box's vertical padding paints
///   its background but does NOT grow the line box, so those 2px are
///   layout-neutral and cannot move a baseline. Listing `code` here would fail
///   the sweep on a value the grid does not care about, and allowlisting that
///   value would rubber-stamp the whole rule. The zero is pinned directly and
///   on its own terms instead, by
///   [`inline_code_declares_zero_leading_so_it_cannot_grow_a_line_box`], which
///   is also where the reason it must be zero rather than 24 is written down.
///   `pre code` (`padding: 0`) is asserted directly by
///   [`pre_sits_on_the_baseline_grid`] for its `font-size: inherit` instead.
/// - **`sup` and `sub`** — their `line-height: 0` is trivially on grid, and
///   their `vertical-align` is a shift inside the line box, which no grid
///   dimension measures. Each declaration is pinned instead, by
///   [`superscripts_declare_their_size_zero_leading_and_shift`].
/// - **A footnote definition's label's float and strut** — the float's
///   `margin-right` is horizontal, and the strut's `line-height: 24px` is a
///   line inside the float, whose height the DOM tests measure. Each
///   declaration is pinned instead, by
///   [`footnote_labels_declare_their_float_gap_and_strut`].
/// - **`img`** — `height: auto` is the accepted intrinsic-height drift (the
///   accepted residuals in notes/crates-wolf-core-src-markdown-decisions.md#accepted-residuals).
///   It is unparseable as px by construction, and there is no CSS-only way to snap
///   it. Sweeping it would fail permanently for a drift the design accepts.
/// - **`.wolf-src`** — deliberately ZERO height. Its `line-height: 0` and
///   `font-size: 0` are load-bearing (the body's LENGTH line-height would
///   otherwise inherit a hard 24px into every marker and inject visible blank
///   lines), so 0 here is a correct value the sweep would trivially pass. The
///   sweep leaves this rule alone; do not touch it.
/// - **`html` and `*` / `*::before` / `*::after`** — `box-sizing` only. No
///   vertical dimensions at all, though the inherited `border-box` is what lets
///   `hr` absorb its rule into an explicit height.
const GRID_SELECTORS: &[&str] = &[
    "body.wolf-markdown",
    "body.wolf-markdown > *:not(.wolf-src):not(*:not(.wolf-src) ~ *)",
    "body.wolf-markdown > wolf-part.wolf-first-part > *:not(.wolf-src):not(*:not(.wolf-src) ~ *)",
    "body.wolf-markdown > *:last-child",
    "body.wolf-markdown > wolf-part.wolf-last-part > *:last-child",
    // The general last-block rule: trivially on-grid, but listed so its deletion fails loudly and
    // its anchor-skipping spelling is not "simplified" back to `:last-child`.
    "body.wolf-markdown > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))",
    "body.wolf-markdown > wolf-part.wolf-last-part > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))",
    "p",
    // The paragraph rule's zero: trivially on-grid, but listed so its deletion fails loudly.
    "p.wolf-precedes-p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "blockquote",
    "table",
    "th, td",
    "hr",
    "ul, ol",
    "li > ul, li > ol",
];

/// The vertical longhand properties the sweep checks directly.
const VERTICAL_LONGHANDS: &[&str] = &[
    "margin-top",
    "margin-bottom",
    "padding-top",
    "padding-bottom",
    "line-height",
    "height",
    "scroll-margin-top",
];

/// The ONLY vertical values in `base.css` allowed to be off the 24px grid:
/// `(selector, property, value)`. Each entry names the border it compensates.
/// Adding a value here is the documented way to introduce a compensated
/// dimension — and it forces the author to say which border it pays for.
const COMPENSATION_ALLOWLIST: &[(&str, &str, i32)] = &[
    // Compensates the collapsed `th, td { border: 1px }` row border: 12 + 24 + 11 + 1 = 48, two
    // baselines; the 12/11 split exists because 47 is odd.
    ("th, td", "padding-top", 12),
    ("th, td", "padding-bottom", 11),
    // Compensates the table's own bottom border: a collapsed table is 48N + 1 tall, so 23 + 1
    // brings it to 48N + 24, exactly 2N+1 baselines.
    ("table", "margin-bottom", 23),
];

/// Slices the document's embedded stylesheet out of the `<style>` block.
///
/// # Why a crude parser is legitimate here
///
/// [`style_block`], [`rule_decls`] and [`px`] are NOT a CSS parser. They are
/// valid only because `base.css` is hand-written, flat, and non-nested: every
/// rule is `selector-list { prop: value; … }` at the top level, and it is
/// `include_str!`'d into the document byte-for-byte, so what these helpers read
/// is exactly what ships.
///
/// The one construct that defeats them is `@media`, which exists ONLY in
/// `themes/default.css` (the `prefers-color-scheme: light` block, emitted
/// AFTER `base.css`). Inside it the brace scan desynchronizes, so:
///
/// - every `base.css` rule is still read correctly (it all precedes the
///   `@media`), and
/// - a theme rule is read one of two ways around it: the `hr` assertions in
///   [`hr_occupies_whole_baselines_and_is_painted_by_its_border`] use plain
///   substring checks against the whole document, NOT [`rule_decls`], and
///   [`theme_halves`] splits [`theme_css`] at the `@media` line and drops the
///   block's own opening brace, so each half is flat and [`rule_decls`] reads
///   it correctly.
///
/// Do not grow these helpers into a general CSS parser; if a future stylesheet
/// needs nesting, the tests should assert on something else instead.
fn style_block(html: &str) -> &str {
    let open = html
        .find("<style>")
        .unwrap_or_else(|| panic!("the rendered document must embed a <style> block"));
    let start = open + "<style>".len();
    let end = html[start..]
        .find("</style>")
        .unwrap_or_else(|| panic!("the <style> block must be closed"));
    &html[start..start + end]
}

/// Removes `/* … */` comments. A `base.css` comment may contain braces, colons
/// and semicolons, so comments MUST be stripped before any brace scanning.
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Collapses all runs of whitespace to a single space and trims.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True when a rule's comma-separated selector `entry` addresses the element
/// named by the query `part`.
///
/// `base.css` writes its rules descendant-scoped (`body.wolf-markdown h1`),
/// while the tables here name bare elements (`h1`), so an entry matches when
/// it equals the query OR ends with ` {query}` after a purely-descendant
/// ancestor prefix. The "purely descendant" guard is what keeps the query `ul`
/// from wrongly matching `body.wolf-markdown li > ul` — the discarded prefix
/// would contain a `>` combinator.
fn selector_entry_matches(entry: &str, part: &str) -> bool {
    if entry == part {
        return true;
    }
    let Some(prefix) = entry.strip_suffix(part) else {
        return false;
    };
    prefix.ends_with(' ') && !prefix.contains(['>', '+', '~'])
}

/// The declarations that apply to `selector`, merged across every matching rule
/// in document order (later declarations win, as the cascade resolves them at
/// equal specificity). Merging matters: `h1`'s `scroll-margin-top` lives on the
/// shared `h1, h2, … h6` rule while its `font-size` lives on the per-level rule.
///
/// `selector` may itself be a comma-separated list (`"th, td"`, `"ul, ol"`); a
/// rule matches when ANY of its entries matches ANY query part.
///
/// See [`style_block`] for why this crude scan is valid and where it is not.
fn rule_decls(css: &str, selector: &str) -> HashMap<String, String> {
    let css = strip_comments(css);
    let queries: Vec<String> = selector
        .split(',')
        .map(normalize_ws)
        .filter(|q| !q.is_empty())
        .collect();

    let mut decls = HashMap::new();
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = &rest[..open];
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let body = &after[..close];
        rest = &after[close + 1..];

        let matched = selectors.split(',').map(normalize_ws).any(|entry| {
            queries
                .iter()
                .any(|part| selector_entry_matches(&entry, part))
        });
        if !matched {
            continue;
        }
        for decl in body.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            let prop = normalize_ws(prop).to_ascii_lowercase();
            let value = normalize_ws(value);
            if !prop.is_empty() && !value.is_empty() {
                decls.insert(prop, value);
            }
        }
    }
    decls
}

/// Parses `"Npx"` (or the unitless `"0"`) into whole pixels.
///
/// Returns `i32`, deliberately NOT `f64`: a FRACTIONAL pixel anywhere in this
/// stylesheet is itself a grid violation (it cannot be a whole multiple of 24),
/// so `"9.6px"` must return `None` and fail loudly rather than round silently.
fn px(value: &str) -> Option<i32> {
    let value = value.trim();
    if value == "0" {
        return Some(0);
    }
    value.strip_suffix("px")?.trim().parse::<i32>().ok()
}

/// The top and bottom components of a `margin`/`padding` shorthand, per the CSS
/// 1/2/3/4-value expansion rules.
fn shorthand_block_edges(value: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    match parts.len() {
        1 => Some((parts[0].to_string(), parts[0].to_string())),
        2..=4 => Some((
            parts[0].to_string(),
            if parts.len() == 2 {
                parts[0].to_string()
            } else {
                parts[2].to_string()
            },
        )),
        _ => None,
    }
}

/// Renders a document whose body exercises every styled element, and returns it
/// together with its `<style>` block. The Markdown source is irrelevant to the
/// CSS assertions (the stylesheet is embedded unconditionally) but keeps these
/// tests reading as end-to-end render tests rather than file reads.
fn rendered_stylesheet() -> String {
    let source = "# H1\n\ntext\n\n## H2\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n---\n";
    let html = render_html(source, PreviewTheme::Traditional);
    style_block(&html).to_string()
}

#[test]
fn baseline_unit_is_declared() {
    // The grid's single declared token; literal px elsewhere keep the sweep able to check numbers.
    let html = render_html("# Title\n\ntext", PreviewTheme::Traditional);

    assert!(
        html.contains("--wolf-baseline: 24px"),
        "the stylesheet must declare the grid unit `--wolf-baseline: 24px` on \
         body.wolf-markdown"
    );
}

#[test]
fn body_line_height_is_a_length_not_a_ratio() {
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "body.wolf-markdown");

    let line_height = decls
        .get("line-height")
        .unwrap_or_else(|| panic!("body.wolf-markdown must declare line-height: {decls:?}"));

    // THE most load-bearing declaration in the grid, and the one most likely to
    // be "cleaned up" back into a ratio by a future editor.
    assert!(
        line_height.ends_with("px"),
        "body.wolf-markdown must set `line-height` as a LENGTH (`24px`), not a \
         unitless ratio — found `{line_height}`. A unitless ratio re-multiplies \
         against each DESCENDANT's own font-size, so inline <code> at 0.875em, \
         <small>, and superscripts would each produce a different line box and \
         fall off the {BASELINE}px grid. A length inherits as the COMPUTED \
         {BASELINE}px regardless of descendant font-size: {decls:?}"
    );
    assert_eq!(
        line_height, "24px",
        "body.wolf-markdown line-height must be exactly one baseline \
         ({BASELINE}px): {decls:?}"
    );
    assert_eq!(
        decls.get("font-size").map(String::as_str),
        Some("16px"),
        "body.wolf-markdown font-size must be 16px (16 x 1.5 = {BASELINE}px \
         leading): {decls:?}"
    );
    assert_eq!(
        decls.get("padding").map(String::as_str),
        Some("0"),
        "body padding must be exactly `0`: the preview body is deliberately \
         FLUSH to the pane's edges, and any inset belongs to the preview pane \
         chrome rather than to the document. `0` is trivially on-grid, so the \
         sweep can never object to it — which is precisely why this assertion \
         exists: it pins the explicit zero so a \"comfortable\" padding cannot \
         be silently reintroduced. Note that removing the declaration entirely \
         would also read as `0` in the browser (the UA default) but would lose \
         the record that flush edges are a decision, not an omission: {decls:?}"
    );
}

#[test]
fn headings_declare_explicit_font_size_and_line_height() {
    let css = rendered_stylesheet();

    for &(selector, font_size, line_height) in HEADING_SCALE {
        let decls = rule_decls(&css, selector);

        let declared_size = decls.get("font-size").unwrap_or_else(|| {
            panic!(
                "`{selector}` must declare an explicit font-size — h3..h6 must \
                 NOT fall through to UA defaults (18.7/16/13.3/10.7px, where h5 \
                 equals body text and h6 is illegibly smaller): {decls:?}"
            )
        });
        assert_eq!(
            px(declared_size),
            Some(font_size),
            "`{selector}` font-size must be {font_size}px per the type scale, \
             found `{declared_size}`: {decls:?}"
        );

        let declared_leading = decls.get("line-height").unwrap_or_else(|| {
            panic!(
                "`{selector}` must declare an explicit line-height on the grid — \
                 inheriting the body's {BASELINE}px is only correct for the \
                 levels whose scale says {BASELINE}px, and must be stated, not \
                 assumed: {decls:?}"
            )
        });
        let parsed = px(declared_leading).unwrap_or_else(|| {
            panic!(
                "`{selector}` line-height must be whole pixels, found \
                 `{declared_leading}` (a fractional px cannot sit on the grid): \
                 {decls:?}"
            )
        });
        assert_eq!(
            parsed, line_height,
            "`{selector}` line-height must be {line_height}px per the type \
             scale: {decls:?}"
        );
        assert_eq!(
            parsed % BASELINE,
            0,
            "`{selector}` line-height {parsed}px is not a whole multiple of the \
             {BASELINE}px baseline: {decls:?}"
        );
    }
}

#[test]
fn headings_reserve_anchor_scroll_clearance() {
    // Guards the `scroll-margin-top` declaration's existence: the sweep would catch an off-grid
    // value but not its deletion.
    const ANCHOR_CLEARANCE: i32 = 2 * BASELINE;

    let css = rendered_stylesheet();

    for &(selector, _, _) in HEADING_SCALE {
        // `rule_decls` merges across matching rules, so the shared rule's
        // declaration is visible from every per-level query.
        let decls = rule_decls(&css, selector);

        let declared = decls.get("scroll-margin-top").unwrap_or_else(|| {
            panic!(
                "`{selector}` must declare `scroll-margin-top` (it lives on the \
                 shared `h1, h2, … h6` rule, alongside `font-weight`). It \
                 reserves {ANCHOR_CLEARANCE}px = 2 baselines of clearance above \
                 a heading scrolled into view by an in-document anchor link. The \
                 body has NO padding — it is deliberately flush to the pane \
                 edges — so this is the ONLY thing keeping a jumped-to heading \
                 off the pane's top edge; without it, clicking an anchor jams \
                 the target heading's cap-height flat against the top pixel of \
                 the preview. Deleting the declaration is invisible to every \
                 other assertion here, including the grid sweep, which can only \
                 check a value that exists: {decls:?}"
            )
        });
        let parsed = px(declared).unwrap_or_else(|| {
            panic!(
                "`{selector}` `scroll-margin-top` must be whole integer pixels, \
                 found `{declared}`: {decls:?}"
            )
        });
        assert_eq!(
            parsed, ANCHOR_CLEARANCE,
            "`{selector}` `scroll-margin-top` must be {ANCHOR_CLEARANCE}px \
             (2 baselines of clearance for anchor-link navigation), found \
             {parsed}px. The body has no padding, so this declaration alone \
             prevents an anchor-scrolled heading from sitting flush against the \
             pane's top edge. Any replacement value must ALSO be a whole \
             multiple of the {BASELINE}px baseline to stay on-grid — the sweep \
             enforces that much, but only this test pins the amount of \
             clearance: {decls:?}"
        );
    }
}

#[test]
fn headings_declare_their_spec_margins() {
    // The shared `h1, … h6` rule declares no margin, so a lost per-level rule reads as `None` here.
    let css = rendered_stylesheet();

    for &(selector, top, bottom) in HEADING_MARGINS {
        let decls = rule_decls(&css, selector);

        for (edge, is_top, expected) in
            [("margin-top", true, top), ("margin-bottom", false, bottom)]
        {
            let declared = declared_margin_edge(&decls, is_top).unwrap_or_else(|| {
                panic!(
                    "`{selector}` declares no {edge}, neither as a longhand nor \
                     through a `margin` shorthand. The shared `h1, h2, … h6` rule \
                     carries no margin, so this means the per-level \
                     `body.wolf-markdown {selector}` rule lost its {edge} or was \
                     lost itself, and the heading falls through to the UA \
                     default margin: {decls:?}"
                )
            });
            assert_eq!(
                px(&declared),
                Some(expected),
                "`{selector}` {edge} must be {expected}px per the table under \
                 specs/markdown-stylesheet.md#baseline-grid, found `{declared}`. \
                 The grid sweep cannot see this value, since it passes any whole \
                 multiple of the {BASELINE}px baseline. Every heading has one \
                 baseline above it and one below: {decls:?}"
            );
        }
    }
}

#[test]
fn heading_bottom_rule_is_gone_from_base_and_theme() {
    // h1/h2 carry no section rule, in base or theme: a leftover theme `border-bottom-color` paints
    // nothing and would sit silently until someone re-adds a border.
    let css = rendered_stylesheet();

    for &(selector, font_size, _) in HEADING_SCALE
        .iter()
        .filter(|&&(selector, _, _)| matches!(selector, "h1" | "h2"))
    {
        let decls = rule_decls(&css, selector);

        // `rule_decls` merges every matching rule, so assert `font-size`, which only the per-level rule
        // supplies, or the absence checks below would hold vacuously for a lost rule.
        assert_eq!(
            decls.get("font-size").and_then(|v| px(v)),
            Some(font_size),
            "`{selector}` must still declare its own `font-size: {font_size}px` \
             from the per-level rule in base.css. Without this the two \
             `border-bottom`/`padding-bottom` absence checks below would pass \
             trivially if that rule were lost or renamed, since the merged map \
             stays non-empty from the shared heading rule and the theme's color \
             rule alone: {decls:?}"
        );

        assert_eq!(
            decls.get("border-bottom"),
            None,
            "`{selector}` must NOT declare a `border-bottom` — the section rule \
             under h1/h2 was deliberately removed. Reintroducing one is not a \
             one-line change: a bare {BORDER}px border on a 48px content box \
             makes the heading 49px tall and pushes everything below it off the \
             {BASELINE}px grid, so it also requires re-adding the 23px \
             `padding-bottom` compensation (23 + {BORDER} = {BASELINE}) AND a \
             matching COMPENSATION_ALLOWLIST entry naming the border it pays \
             for: {decls:?}"
        );
        assert_eq!(
            decls.get("padding-bottom"),
            None,
            "`{selector}` must NOT declare a `padding-bottom` at all. The 23px \
             that used to live here existed ONLY to compensate the {BORDER}px \
             `border-bottom`; with the border gone the padding has nothing to \
             pay for, and even an explicit `0` is noise (the UA default is \
             already 0, and h3..h6 declare no padding either) that the grid \
             sweep would then have to parse: {decls:?}"
        );
    }

    // Substring checks over the whole document, since `rule_decls` cannot reach the `@media` block.
    // base.css's comments ship too: if CSS prose trips this, reword the prose, not the check.
    let html = render_html("# Title\n\n## Section\n", PreviewTheme::Traditional);
    assert!(
        !html.contains("border-bottom-color"),
        "no `border-bottom-color` may survive anywhere in the emitted \
         stylesheets — base.css no longer gives h1/h2 a bottom border, so any \
         remaining color declaration paints nothing. That is exactly what makes \
         it dangerous: it is invisible today and becomes a loaded gun for \
         whoever next adds a border. This single check covers BOTH the dark \
         palette and the `prefers-color-scheme: light` block"
    );
}

#[test]
fn blockquote_keeps_its_indent_without_a_border() {
    // The border-left is gone; the padding that used to sit BESIDE it is now the
    // only thing marking a quote off from the surrounding text.
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "blockquote");

    assert_eq!(
        decls.get("padding").map(String::as_str),
        Some("0 24px"),
        "`blockquote` padding must be `0 24px`. The horizontal {BASELINE}px IS \
         the indent — with the `border-left` removed and the body itself flush \
         to the pane edges, this padding is the ONLY thing holding a quote in \
         from the edge, so shrinking it to 0 erases the quote's last structural \
         cue. The VERTICAL `0` is separately load-bearing: it is why blockquote \
         needs no border compensation at all, since border-box height = content \
         height = a sum of on-grid child boxes: {decls:?}"
    );
    assert_eq!(
        decls.get("margin").map(String::as_str),
        Some("0 0 24px"),
        "`blockquote` margin must be `0 0 24px` — one baseline below, zero \
         above: {decls:?}"
    );
    assert_eq!(
        decls.get("border-left"),
        None,
        "`blockquote` must NOT declare a `border-left`; the quote is marked by \
         its {BASELINE}px indent (plus the theme's dimmer text color) alone: \
         {decls:?}"
    );

    // Theme half, same argument as `heading_bottom_rule_is_gone_from_base_and_theme`:
    // substring over the whole document so the one check covers both palettes.
    let html = render_html("> quoted\n", PreviewTheme::Traditional);
    assert!(
        !html.contains("border-left-color"),
        "no `border-left-color` may survive anywhere in the emitted stylesheets \
         — base.css no longer gives blockquote a left border, so the color \
         declaration paints nothing and merely lies in wait for the next person \
         to add one. Covers both the dark palette and the \
         `prefers-color-scheme: light` block"
    );
}

#[test]
fn hr_occupies_whole_baselines_and_is_painted_by_its_border() {
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "hr");

    // base.css structure: the rule is absorbed into an explicit border-box
    // height, so the hr's total footprint is 24 (box) + 24 (margin-top) = 2B.
    assert_eq!(
        decls.get("height").map(String::as_str),
        Some("24px"),
        "`hr` must have an explicit {BASELINE}px height — with the inherited \
         `box-sizing: border-box` this ABSORBS its {BORDER}px rule structurally. \
         A 1px-tall hr plus margins totals 49px and margins alone cannot fix it \
         (an hr before a heading collapses to 24 and re-exposes the 1px): {decls:?}"
    );
    let border_top = decls
        .get("border-top")
        .unwrap_or_else(|| panic!("`hr` must draw its rule with `border-top`: {decls:?}"));
    assert!(
        border_top.contains("1px"),
        "`hr` must draw a {BORDER}px `border-top` (color from the theme), \
         found `{border_top}`: {decls:?}"
    );
    assert_eq!(
        decls.get("margin").map(String::as_str),
        Some("24px 0 0"),
        "`hr` margin must be `24px 0 0`: one baseline above, ZERO below — the \
         {BASELINE}px box already supplies the clear space beneath the rule, so \
         total = {BASELINE} + {BASELINE} = 48px = 2 baselines: {decls:?}"
    );
    assert_eq!(
        decls.get("background").map(String::as_str),
        Some("transparent"),
        "`hr` background must be `transparent` in base.css — the box is now \
         {BASELINE}px tall, so ANY background paints a solid {BASELINE}px bar \
         instead of a hairline: {decls:?}"
    );

    // Theme guard: emitted after base.css, a leftover `hr { background-color }` wins and paints the
    // 24px box as a solid bar. Substring checks, since `rule_decls` cannot reach `@media`.
    let html = render_html("---\n", PreviewTheme::Traditional);
    let theme = theme_css(PreviewTheme::Traditional);
    assert!(
        html.contains("border-top-color: var(--wolf-rule, var(--wolf-theme-rule))"),
        "the theme must color the hr via `border-top-color: var(--wolf-rule, \
         var(--wolf-theme-rule))`, not `background-color`. base.css is emitted BEFORE the \
         theme, so a leftover `hr {{ background-color }}` wins the cascade and paints the hr's \
         {BASELINE}px grid box as a SOLID BAR instead of a hairline: {theme}"
    );
    assert!(
        html.contains("--wolf-theme-rule: #3a3a3a"),
        "the DARK palette must give the hr's border its `--wolf-theme-rule: #3a3a3a`: {theme}"
    );
    assert!(
        html.contains("--wolf-theme-rule: #d0d0d0"),
        "the LIGHT (`prefers-color-scheme: light`) palette must give the hr's border its \
         `--wolf-theme-rule: #d0d0d0`: {theme}"
    );
}

#[test]
fn table_cells_land_two_baselines_per_row() {
    const CELL_PADDING_TOP: i32 = 12;
    const CELL_PADDING_BOTTOM: i32 = 11;
    const CELL_LINE_HEIGHT: i32 = 24;
    const ROW_PITCH: i32 = 48;
    const TABLE_MARGIN_BOTTOM: i32 = 23;

    let css = rendered_stylesheet();
    let cells = rule_decls(&css, "th, td");

    assert_eq!(
        cells.get("padding").map(String::as_str),
        Some("12px 16px 11px"),
        "`th, td` padding must be `12px 16px 11px`. The 12/11 asymmetry is NOT a \
         typo: with `border-collapse: collapse` adjacent rows SHARE one {BORDER}px \
         border, so the row pitch is {CELL_PADDING_TOP} + {CELL_LINE_HEIGHT} \
         (line-height) + {CELL_PADDING_BOTTOM} + {BORDER} = {ROW_PITCH}px = 2 \
         baselines. 47 is odd, so the padding cannot be split evenly; the 1px \
         asymmetry is imperceptible. (16px horizontal is not grid-constrained.): \
         {cells:?}"
    );
    let border = cells
        .get("border")
        .unwrap_or_else(|| panic!("`th, td` must declare a border: {cells:?}"));
    assert!(
        border.contains("1px"),
        "`th, td` border must be {BORDER}px — the 12/11 padding compensates \
         exactly one shared collapsed border. Found `{border}`: {cells:?}"
    );
    assert_eq!(
        CELL_PADDING_TOP + CELL_LINE_HEIGHT + CELL_PADDING_BOTTOM + BORDER,
        ROW_PITCH,
        "row-pitch arithmetic: {CELL_PADDING_TOP} + {CELL_LINE_HEIGHT} + \
         {CELL_PADDING_BOTTOM} + {BORDER} must equal {ROW_PITCH} (2 baselines)"
    );

    let table = rule_decls(&css, "table");
    assert_eq!(
        table.get("border-collapse").map(String::as_str),
        Some("collapse"),
        "`table` must set `border-collapse: collapse` — the whole 2-baseline row \
         pitch depends on adjacent rows SHARING one border: {table:?}"
    );
    assert_eq!(
        table.get("margin").map(String::as_str),
        Some("0 0 23px"),
        "`table` margin-bottom must be {TABLE_MARGIN_BOTTOM}px, not {BASELINE}px \
         — this looks like a typo and is not. A collapsed-border table of N rows \
         has N+1 horizontal lines, so its height is 47N + (N+1) = 48N + {BORDER}: \
         the trailing {BORDER}px is the table's OWN bottom outer border, which \
         has no next row to share with. {TABLE_MARGIN_BOTTOM} + {BORDER} = \
         {BASELINE} brings the total to 48N + {BASELINE} = exactly 2N+1 \
         baselines. Documented residual: whenever the table is immediately \
         followed by a block whose margin-top EXCEEDS {TABLE_MARGIN_BOTTOM}px — \
         every heading and `hr`, each at {BASELINE}px — the {TABLE_MARGIN_BOTTOM}px \
         collapses away against the larger value and re-exposes the {BORDER}px; \
         that error is constant, not accumulating: {table:?}"
    );
}

#[test]
fn pre_sits_on_the_baseline_grid() {
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "pre");

    assert_eq!(
        decls.get("line-height").map(String::as_str),
        Some("24px"),
        "`pre` line-height must be one baseline ({BASELINE}px) so code lines \
         share the body baseline exactly. The only tighter grid-legal value is \
         12px, which is smaller than the 14px code font — lines would overlap: \
         {decls:?}"
    );
    assert_eq!(
        decls.get("padding").map(String::as_str),
        Some("24px"),
        "`pre` padding must be one baseline on every side, so the block totals \
         {BASELINE} + {BASELINE}n + {BASELINE} = {BASELINE}(n+2) — always a whole \
         multiple, with ZERO compensation needed (a `pre` has no border): \
         {decls:?}"
    );
    assert_eq!(
        decls.get("margin").map(String::as_str),
        Some("0 0 24px"),
        "`pre` margin must be `0 0 24px`: {decls:?}"
    );

    // `code` and `pre code` both at 0.9em compound to 0.81em inside <pre>, so the size is set
    // once, on `pre`.
    let pre_code = rule_decls(&css, "pre code");
    assert_eq!(
        pre_code.get("font-size").map(String::as_str),
        Some("inherit"),
        "`pre code` font-size must be `inherit`, NOT a second em-relative value \
         — `code` already sets an em-relative size, so any relative value here \
         COMPOUNDS (0.9em x 0.9em = 0.81em). The size is set once, on `pre`: \
         {pre_code:?}"
    );
    assert_eq!(
        decls.get("font-size").map(String::as_str),
        Some("14px"),
        "`pre` must set the code font-size once, in absolute px: {decls:?}"
    );
}

#[test]
fn inline_code_declares_zero_leading_so_it_cannot_grow_a_line_box() {
    let css = rendered_stylesheet();

    // The full selector, never a bare `code`, which also matches `pre code`: a declaration moved
    // there alone would pass. Its only merge partners are the themes' rules for it, colour only.
    let decls = rule_decls(&css, "body.wolf-markdown code");

    assert_eq!(
        decls.get("line-height").and_then(|v| px(v)),
        Some(0),
        "`body.wolf-markdown code` must declare `line-height: 0`, and the zero is \
         not cosmetic.\n\n\
         WHY ZERO. The body declares its line-height as a LENGTH ({BASELINE}px), \
         which inherits onto the inline code box as a computed length. An inline \
         box's leading is then distributed as HALF-LEADING around THAT BOX'S OWN \
         font metrics, not around the containing block's, and the line box is the \
         UNION of the boxes on the line. Two baseline-aligned boxes whose faces \
         disagree on (ascent - descent) therefore produce a line TALLER than \
         either of them, and the body face and the monospace code face do \
         disagree. So a code box at ANY non-zero leading pushes its line past its \
         {BASELINE}px unit — and, because every later block's top offset shifts \
         with it, the error ACCUMULATES down the document instead of staying \
         constant. `specs/markdown-stylesheet.md` (\"Inline code leading\") \
         records the A/B: 26 / 74 / 123 for a \
         paragraph, a list and a pre against units of 24 / 72 / 120, and 24 / 72 \
         / 120 with this declaration in place. Zero removes the code box's union \
         term and nothing else.\n\n\
         WHAT ZERO DOES NOT DO. It does not collapse the chip: an inline box's \
         CONTENT area — what its background and border-radius paint over — is \
         derived from the font's metrics, not from `line-height`, which governs \
         only the line box. And it does not thin out a code block: `pre` declares \
         its own `line-height: {BASELINE}px` and a block container's own strut \
         governs its line boxes, which is why the measured pre case lands on 120 \
         with the zero inherited into it.\n\n\
         Distinguishable failures: `None` with no `line-height` key means the \
         declaration was deleted, or moved onto another rule — `pre code` is the \
         tempting one and is exactly the move this full-selector query exists to \
         catch, because it would leave inline code in a paragraph off-grid. \
         `None` WITH a `line-height` key present means a non-px value such as \
         `normal`, which leaves the union term in place exactly as a missing \
         declaration does. `Some(n)` for n != 0 means the code element was given \
         leading back: {decls:?}"
    );
}

/// `(selector, vertical-align)` for the superscript rules of
/// specs/markdown-stylesheet.md#superscript-leading, re-typed here as [`HEADING_MARGINS`] is,
/// so a changed shift in `base.css` fails
/// [`superscripts_declare_their_size_zero_leading_and_shift`] instead of moving the expectation.
const SCRIPT_SHIFTS: &[(&str, &str)] = &[
    ("body.wolf-markdown sup", "0.35em"),
    ("body.wolf-markdown sub", "-0.15em"),
];

/// The size every superscript rule of [`SCRIPT_SHIFTS`] declares, re-typed from the spec.
const SCRIPT_FONT_SIZE: &str = "0.75em";

/// Each superscript rule declares zero leading, so a line holding one keeps its block's height,
/// a size below the text's, and its own shift, which keeps its box inside its line. The DOM
/// tests measure what these values lay out; this pins each value as declared.
#[test]
fn superscripts_declare_their_size_zero_leading_and_shift() {
    let css = rendered_stylesheet();
    for &(selector, shift) in SCRIPT_SHIFTS {
        // The full selector, as for inline code: a declaration moved onto another rule fails.
        let decls = rule_decls(&css, selector);
        assert_eq!(
            decls.get("line-height").and_then(|v| px(v)),
            Some(0),
            "`{selector}` must declare `line-height: 0`. `None` with no `line-height` key means \
             the rule or its declaration is gone; `None` with the key a non-px value such as \
             `normal`; `Some(n)` for n != 0 leading given back, which grows the line. Found: \
             {decls:?}"
        );
        assert_eq!(
            decls.get("font-size").map(String::as_str),
            Some(SCRIPT_FONT_SIZE),
            "`{selector}` must declare `font-size: {SCRIPT_FONT_SIZE}`, the size the spec gives \
             a superscript. `None` means the rule or its declaration is gone; another value a \
             size the DOM tests' readings of its box were not taken at. Found: {decls:?}"
        );
        assert_eq!(
            decls.get("vertical-align").map(String::as_str),
            Some(shift),
            "`{selector}` must declare `vertical-align: {shift}`, the shift the spec gives it. \
             `None` means the rule or its declaration is gone, which leaves the engine's own \
             shift; another value a shift the DOM tests' readings of its box were not taken at. \
             Found: {decls:?}"
        );
    }
}

/// `(selector, [(property, value)])` for the rules of specs/markdown-stylesheet.md#footnote-labels,
/// re-typed from the spec as [`SCRIPT_SHIFTS`] is: the float of a label the renderer classes, and
/// every label's strut.
const FOOTNOTE_LABEL_RULES: &[(&str, &[(&str, &str)])] = &[
    (
        "body.wolf-markdown .footnote-definition > .footnote-definition-label.wolf-beside-p",
        &[("float", "left"), ("margin-right", "0.31em")],
    ),
    (
        "body.wolf-markdown .footnote-definition > .footnote-definition-label::before",
        &[
            ("content", "\"\""),
            ("font-size", "16px"),
            ("line-height", "24px"),
            ("vertical-align", "-4.2px"),
        ],
    ),
];

/// A footnote definition's label floats beside a first paragraph a space's advance before its
/// text, and its strut gives the float the body's line, lowered by the sup's shift. The DOM tests
/// measure what these values lay out; this pins each value as declared.
#[test]
fn footnote_labels_declare_their_float_gap_and_strut() {
    let css = rendered_stylesheet();
    for &(selector, expected) in FOOTNOTE_LABEL_RULES {
        // The full selector: a declaration moved onto another rule, or a selector that changed
        // which labels float, fails.
        let decls = rule_decls(&css, selector);
        for &(property, value) in expected {
            assert_eq!(
                decls.get(property).map(String::as_str),
                Some(value),
                "`{selector}` must declare `{property}: {value}`, as the spec's Footnote labels \
                 gives it. `None` with the rule's other declarations found means the declaration \
                 is gone or moved; `None` with none found means no rule has this selector, so it \
                 was deleted or its selector changed; another value is one the DOM tests' \
                 readings of the label were not taken at. Found: {decls:?}"
            );
        }
    }
}

/// The names of the elements in each `<math>` element of `body`, the `math` elements included.
fn formula_elements(body: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut rest = body;
    while let Some(open) = rest.find("<math") {
        let close = rest[open..]
            .find("</math>")
            .map_or(rest.len(), |at| open + at);
        let mut formula = &rest[open..close];
        while let Some(at) = formula.find('<') {
            formula = &formula[at + 1..];
            let name: String = formula
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if !name.is_empty() {
                names.insert(name);
            }
        }
        rest = &rest[close..];
        if rest.starts_with("</math>") {
            rest = &rest["</math>".len()..];
        }
    }
    names
}

/// The type selector each selector entry ends in, over every rule of `css` with an entry that
/// ends in a `sup` or a `sub`: the elements such a rule selects.
fn superscript_rule_types(css: &str) -> HashSet<String> {
    let css = strip_comments(css);
    let mut types = HashSet::new();
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = &rest[..open];
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        rest = &after[close + 1..];

        let entries: Vec<String> = selectors.split(',').map(normalize_ws).collect();
        let selects_a_script = entries.iter().any(|entry| {
            let last = entry.rsplit([' ', '>', '+', '~']).next().unwrap_or("");
            last == "sup" || last == "sub"
        });
        if !selects_a_script {
            continue;
        }
        for entry in &entries {
            let last = entry.rsplit([' ', '>', '+', '~']).next().unwrap_or("");
            let name: String = last
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            types.insert(if name.is_empty() {
                last.to_string()
            } else {
                name
            });
        }
    }
    types
}

/// A formula is MathML, whose scripts are elements of their own, so no element of a rendered
/// formula is one the superscript rules select.
#[test]
fn no_element_of_a_rendered_formula_is_one_the_superscript_rules_select() {
    let source = r"alfa has $a^2$ and $x_i$ and $x_i^2$ inline.

$$\sum_{i=1}^{n} x_i^2$$

bravo after.
";
    let html = render_html(source, PreviewTheme::Traditional);
    let at = html
        .find("<body")
        .unwrap_or_else(|| panic!("the rendered document must have a <body>"));
    let body = &html[at..];
    let in_formulas = formula_elements(body);
    for script in ["msup", "msub", "msubsup", "munderover"] {
        assert!(
            in_formulas.contains(script),
            "premise: the formulas must render a `{script}`, or this test cannot see a rule \
             that selects one. Read: {in_formulas:?}"
        );
    }

    let selected = superscript_rule_types(style_block(&html));
    for element in ["sup", "sub"] {
        assert!(
            selected.contains(element),
            "premise: the stylesheet must hold a rule with an entry ending in `{element}`, or \
             this test reads no superscript rule. Read: {selected:?}"
        );
    }

    let mut shared: Vec<&String> = in_formulas.intersection(&selected).collect();
    shared.sort();
    assert!(
        shared.is_empty(),
        "the superscript rules select {shared:?}, which a rendered formula holds, so they \
         restyle a formula that math.css lays out. The rules select {selected:?}; the formulas \
         hold {in_formulas:?}"
    );
}

#[test]
fn pre_code_declares_no_leading_of_its_own() {
    let css = rendered_stylesheet();

    // The case the test above cannot see: its query never matches `body.wolf-markdown pre code`,
    // so a `line-height` added here would leave it green.
    let decls = rule_decls(&css, "body.wolf-markdown pre code");

    assert!(
        !decls.is_empty(),
        "base.css must keep the `body.wolf-markdown pre code` rule. An EMPTY result \
         means the rule was deleted or renamed, at which point this test is \
         vacuous — `line-height` is absent from a rule that does not exist, and it \
         would stay absent however the stylesheet changed. Restore the rule (it \
         carries `padding: 0`, `font-size: inherit` and `background: transparent`) \
         before reading the assertion below: {decls:?}"
    );
    assert!(
        !decls.contains_key("line-height"),
        "`body.wolf-markdown pre code` must declare NO `line-height`, and the \
         absence is load-bearing rather than an omission.\n\n\
         WHY. `body.wolf-markdown code` declares `line-height: 0` to remove the \
         inline code box's union term from the line box — see \
         `inline_code_declares_zero_leading_so_it_cannot_grow_a_line_box` for the \
         mechanism. The highlight spans `markdown.rs` emits carry colour and the \
         three emphases and never a `line-height`, so inside a code block they \
         inherit that computed zero, and `pre`'s own `line-height: {BASELINE}px` \
         governs the block's line boxes as the container's strut. Re-declaring a \
         `line-height` here — on `pre code`, or on the spans — puts the union term \
         back, and puts it back ONLY on the lines that happen to carry a \
         highlighted token: a PER-TOKEN grid error, which is strictly worse than \
         the constant one the zero removed, because it varies with the document's \
         content instead of being a fixed offset.\n\n\
         WHY THIS TEST AND NOT THE OTHER ONE. \
         `inline_code_declares_zero_leading_so_it_cannot_grow_a_line_box` queries \
         the FULL selector `body.wolf-markdown code`, which cannot match \
         `body.wolf-markdown pre code`, so a `line-height` added here is invisible \
         to it — it goes on reading the zero off the rule it names and stays green. \
         That is deliberate on its side (a bare `code` query would merge the two \
         rules and hide the opposite defect), and it is exactly why this assertion \
         exists as a separate one rather than as a clause of that one. Neither the \
         baseline-grid sweep nor any other test in this file reaches this rule's \
         vertical dimensions either: `code` is deliberately outside \
         `GRID_SELECTORS`.\n\n\
         Found: {decls:?}"
    );
}

#[test]
fn blockquote_last_child_margin_is_zeroed() {
    // Deleting this rule leaves a blockquote's last <p> with an uncollapsed 24px bottom margin (no
    // vertical padding): on-grid but lopsided, and no other test guards it.
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "blockquote > :last-child");

    assert!(
        !decls.is_empty(),
        "base.css must keep the `blockquote > :last-child` rule. Without it a \
         blockquote is one baseline taller than its content (its last <p> keeps \
         `margin-bottom: 24px`, and blockquote's 0 vertical padding gives that \
         margin nothing to collapse through) — on-grid, but lopsided against the \
         quote's 0 top padding"
    );
    assert_eq!(
        decls.get("margin-bottom").and_then(|v| px(v)),
        Some(0),
        "`blockquote > :last-child` must zero `margin-bottom`; any other value \
         re-introduces the trailing gap this rule exists to remove: {decls:?}"
    );
}

#[test]
fn stylesheets_are_emitted_in_base_then_math_then_theme_order() {
    // Emission order base, math, theme is load-bearing: one <style> block, equal specificity.
    // See notes/crates/wolf-core/tests/markdown_render.rs.md#stylesheet-emission-order
    let source = "# Title\n\nInline $e=mc^2$ and a rule.\n\n---\n";
    let html = render_html(source, PreviewTheme::Traditional);

    let base = html.find("--wolf-baseline").unwrap_or_else(|| {
        panic!("expected base.css's `--wolf-baseline` token in the rendered document")
    });
    let math = html
        .find("menv-cases")
        .unwrap_or_else(|| panic!("expected math.css's vendored `menv-cases` selector"));
    let theme = html
        .find("color-scheme: var(--wolf-color-scheme")
        .unwrap_or_else(|| {
            panic!("expected themes/default.css's `color-scheme: var(--wolf-color-scheme` value")
        });

    assert!(
        base < math,
        "base.css (at {base}) must be emitted BEFORE math.css (at {math}) — \
         math.css is vendored and DELIBERATELY wins on the properties it sets \
         inside <math>, which is the accepted display-MathML drift. Flipping \
         this would let base.css's grid silently override vendored math layout"
    );
    assert!(
        math < theme,
        "math.css (at {math}) must be emitted BEFORE the theme (at {theme}) so \
         theme colors win over any color math.css sets"
    );
    assert!(
        base < theme,
        "base.css (at {base}) must be emitted BEFORE the theme (at {theme}): the \
         theme layers color onto base.css's structural rules and MUST win. This \
         is why the theme paints `hr` with `border-top-color` rather than \
         `background-color` — after base.css gave it a 24px grid box, a theme \
         `background-color` would win the cascade and paint a solid bar"
    );
}

/// A negated operator's slash, which math.css paints as a gradient stop, takes the text's colour,
/// so it shows on a dark page as on a light one.
#[test]
fn the_negated_operators_slash_is_drawn_in_the_text_colour() {
    let html = render_html("Inline $a \\not= b$ here.\n", PreviewTheme::Traditional);
    let decls = rule_decls(style_block(&html), "mo.mop-negated");
    let background = decls.get("background").unwrap_or_else(|| {
        panic!("math.css must paint `mo.mop-negated`'s slash with `background`: {decls:?}")
    });
    assert!(
        background.contains("currentColor") && !background.contains("rgba(0, 0, 0, 1)"),
        "`mo.mop-negated`'s gradient must draw its slash in `currentColor` and hold no opaque \
         black `rgba(0, 0, 0, 1)` stop: a black slash vanishes on a dark page. Found: {background}"
    );
}

#[test]
fn every_vertical_dimension_is_on_the_baseline_grid() {
    // Every vertical dimension of every styled selector is 0 or a multiple of 24px, except the
    // allowlisted compensations, each of which names the border it pays for.
    let css = rendered_stylesheet();
    let mut violations: Vec<String> = Vec::new();

    for &selector in GRID_SELECTORS {
        let decls = rule_decls(&css, selector);
        assert!(
            !decls.is_empty(),
            "the sweep expects `{selector}` to be a styled rule in base.css; \
             either the rule was removed (update GRID_SELECTORS) or its selector \
             text changed shape in a way the crude parser cannot address"
        );

        // (effective vertical property, declared value) pairs: the longhands as
        // written, plus the block edges expanded out of any shorthand.
        let mut checks: Vec<(String, String)> = Vec::new();
        for &prop in VERTICAL_LONGHANDS {
            if let Some(value) = decls.get(prop) {
                checks.push((prop.to_string(), value.clone()));
            }
        }
        for shorthand in ["margin", "padding"] {
            let Some(value) = decls.get(shorthand) else {
                continue;
            };
            let Some((top, bottom)) = shorthand_block_edges(value) else {
                violations.push(format!(
                    "`{selector}` has an unparseable `{shorthand}: {value}` \
                     shorthand; the sweep cannot verify its block edges"
                ));
                continue;
            };
            checks.push((format!("{shorthand}-top"), top));
            checks.push((format!("{shorthand}-bottom"), bottom));
        }

        for (prop, value) in checks {
            let Some(parsed) = px(&value) else {
                violations.push(format!(
                    "`{selector}` `{prop}: {value}` is not a whole number of \
                     pixels. Every vertical dimension must be written as literal \
                     integer px (not em, rem, %, or calc()): a fractional or \
                     relative length cannot be verified against the {BASELINE}px \
                     grid, and rem in particular resolves against a root \
                     font-size this document never sets"
                ));
                continue;
            };

            let allowed = COMPENSATION_ALLOWLIST
                .iter()
                .any(|&(s, p, v)| s == selector && p == prop && v == parsed);
            if allowed || parsed % BASELINE == 0 {
                continue;
            }

            violations.push(format!(
                "`{selector}` `{prop}: {value}` is {parsed}px — neither 0, nor a \
                 whole multiple of the {BASELINE}px baseline ({parsed} % \
                 {BASELINE} = {}), nor a documented compensation. If this value \
                 exists to compensate a border, add it to \
                 COMPENSATION_ALLOWLIST with a comment naming the border it \
                 compensates and showing that <value> + <border width> is a \
                 whole multiple of {BASELINE}; otherwise put it back on the grid",
                parsed % BASELINE
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "{} vertical dimension(s) are off the {BASELINE}px baseline grid:\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}

/// R1. A part's rule declares `display: block` and nothing more, so a part lays out as nothing
/// and contains and stacks nothing (specs/markdown-stylesheet.md#parts).
#[test]
fn the_part_rule_declares_display_alone() {
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, "body.wolf-markdown wolf-part");
    let wanted = HashMap::from([("display".to_string(), "block".to_string())]);
    assert_eq!(
        decls, wanted,
        "the declarations base.css gives `body.wolf-markdown wolf-part`, left, must be \
         `display: block` alone, right. None means the rule is gone or its selector changed; \
         another value or another property gives a part a box of its own, a containing block or \
         a stacking context"
    );
}

// --- Edge-reset assertions: the rendered structure, not the declaration text ---
// See notes/crates/wolf-core/tests/markdown_render.rs.md#edge-resets-skip-leading-anchors

/// A direct element child of `<body class="wolf-markdown">`.
#[derive(Debug, Clone)]
struct BodyChild {
    tag: String,
    classes: Vec<String>,
}

impl BodyChild {
    /// True for the scroll-sync `<span class="wolf-src">` anchors — the elements
    /// that displace `:first-child` / `:last-child` off the real content.
    fn is_anchor(&self) -> bool {
        self.classes.iter().any(|c| c == "wolf-src")
    }
}

/// Elements that never open a subtree, so the depth scan in [`body_children`]
/// must not push for them. Only `hr`/`img`/`br` can occur in rendered Markdown;
/// the rest are listed for safety.
const VOID_TAGS: &[&str] = &["hr", "img", "br", "meta", "link", "input", "source"];

/// The `class` attribute of a start tag, split on whitespace.
fn tag_classes(tag_text: &str) -> Vec<String> {
    let Some(at) = tag_text.find("class=\"") else {
        return Vec::new();
    };
    let rest = &tag_text[at + "class=\"".len()..];
    let Some(end) = rest.find('"') else {
        return Vec::new();
    };
    rest[..end].split_whitespace().map(str::to_string).collect()
}

/// The direct element children of the rendered `<body>`, in document order.
///
/// # Why a crude scanner is legitimate here
///
/// Same argument as [`style_block`]: this is not an HTML parser. It is a depth
/// counter over `<`…`>` runs, valid because the fixtures below are deliberately
/// plain Markdown (headings and paragraphs) whose rendered attribute values
/// contain no `>`, and because the only thing being extracted is the TOP-LEVEL
/// child sequence — tag name and classes. Do not feed it tables, MathML, or raw
/// HTML blocks; assert on something else instead.
fn body_children(html: &str) -> Vec<BodyChild> {
    let shown = shown_body(html);
    let open = html
        .find("<body")
        .unwrap_or_else(|| panic!("the rendered document must contain a <body>"));
    let open_end = html[open..]
        .find('>')
        .unwrap_or_else(|| panic!("the <body> start tag must be closed: {shown}"));
    let start = open + open_end + 1;
    let end = html[start..]
        .find("</body>")
        .unwrap_or_else(|| panic!("the <body> must be closed: {shown}"));

    let mut children = Vec::new();
    let mut depth = 0usize;
    let mut rest = &html[start..start + end];
    while let Some(lt) = rest.find('<') {
        let after = &rest[lt..];
        let Some(gt) = after.find('>') else { break };
        let tag_text = &after[..=gt];
        rest = &after[gt + 1..];

        if tag_text.starts_with("</") {
            depth = depth.saturating_sub(1);
            continue;
        }
        if tag_text.starts_with("<!") {
            continue;
        }
        let tag: String = tag_text[1..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if tag.is_empty() {
            continue;
        }
        if depth == 0 {
            children.push(BodyChild {
                tag: tag.clone(),
                classes: tag_classes(tag_text),
            });
        }
        if !tag_text.ends_with("/>") && !VOID_TAGS.contains(&tag.as_str()) {
            depth += 1;
        }
    }
    children
}

/// A one-line summary of the body's child list, for failure messages.
fn describe(children: &[BodyChild]) -> String {
    children
        .iter()
        .map(|c| {
            if c.is_anchor() {
                format!("<{} class=wolf-src>", c.tag)
            } else {
                format!("<{}>", c.tag)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A stand-in for whitespace INSIDE a functional argument. Tokenization below
/// splits on whitespace, so an argument that contains any (`:not(*:not(.wolf-src)
/// ~ *)`) would be torn into several tokens. Substituting a character that is
/// not `char::is_whitespace` keeps the argument one token; it is restored to a
/// plain space the moment tokenization is done, so every consumer downstream
/// sees the argument's real internal structure.
const ARG_SPACE: char = '\u{1}';

/// Splits a selector into `(combinator, compound)` steps, left to right. The
/// first step's combinator is `'\0'`; a descendant combinator is `' '`.
///
/// Combinator characters inside `:not(…)` / `:has(…)` are left alone, and so is
/// whitespace inside them: it round-trips through [`ARG_SPACE`] so the argument
/// survives as ONE token WITHOUT losing its structure. A functional argument may
/// therefore itself be a complex selector — `:not(*:not(.wolf-src) ~ *)` — and
/// [`complex_matches`] evaluates it. Descendant and `>` combinators inside an
/// argument are still not modelable against the flat body-child list, but they
/// are now DETECTED (the whitespace is still there to see) and reported as
/// unsupported rather than silently misread as a single compound.
fn selector_steps(entry: &str) -> Vec<(char, String)> {
    let mut spaced = String::with_capacity(entry.len() * 2);
    let mut depth = 0usize;
    for ch in entry.chars() {
        match ch {
            '(' => {
                depth += 1;
                spaced.push(ch);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                spaced.push(ch);
            }
            _ if ch.is_whitespace() && depth > 0 => spaced.push(ARG_SPACE),
            '>' | '+' | '~' if depth == 0 => {
                spaced.push(' ');
                spaced.push(ch);
                spaced.push(' ');
            }
            _ => spaced.push(ch),
        }
    }

    let mut steps: Vec<(char, String)> = Vec::new();
    let mut pending = '\0';
    for token in spaced.split_whitespace() {
        match token {
            ">" => pending = '>',
            "+" => pending = '+',
            "~" => pending = '~',
            compound => {
                let combinator = if steps.is_empty() {
                    '\0'
                } else if pending == '\0' {
                    ' '
                } else {
                    pending
                };
                steps.push((combinator, compound.replace(ARG_SPACE, " ")));
                pending = '\0';
            }
        }
    }
    steps
}

/// Splits a compound selector (`.wolf-src:first-child`) into its simple
/// selectors (`[".wolf-src", ":first-child"]`), respecting `(…)` nesting.
fn simple_selectors(compound: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for ch in compound.chars() {
        if depth == 0 && matches!(ch, '.' | ':' | '#') && !current.is_empty() {
            parts.push(std::mem::take(&mut current));
        }
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        current.push(ch);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// The argument of a functional pseudo-class (`:not(X)` -> `X`).
///
/// Paren-BALANCED, so a nested functional argument yields the whole inner
/// selector: `:not(*:not(.wolf-src) ~ *)` -> `*:not(.wolf-src) ~ *`. (A naive
/// `strip_suffix(')')` on the inner text stops at the wrong paren and fails
/// outright whenever the argument does not END in its own `)`.) As before, the
/// closing paren must be the part's last character; anything trailing it is
/// syntax this helper does not describe, so it returns `None`.
fn functional_arg(part: &str) -> Option<&str> {
    let open = part.find('(')?;
    let mut depth = 0usize;
    for (offset, ch) in part[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    if open + offset + 1 != part.len() {
                        return None;
                    }
                    return Some(part[open + 1..open + offset].trim());
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the compound selector matches `children[idx]`.
///
/// `None` means "this test's matcher does not understand the syntax" — reported
/// loudly in the failure message rather than silently treated as a match, so an
/// unfamiliar-but-correct fix produces an actionable message instead of a false
/// pass or an inscrutable false failure.
///
/// `:not()` takes a COMPLEX selector (Selectors 4), so its argument is handed to
/// [`complex_matches`], not back to this function: `:not(*:not(.wolf-src) ~ *)`
/// means "has no non-anchor sibling before it". `:has()` still accepts only a
/// relative `+`/`~` compound.
fn compound_matches(compound: &str, children: &[BodyChild], idx: usize) -> Option<bool> {
    let child = children.get(idx)?;
    for part in simple_selectors(compound) {
        let matched = match part.as_str() {
            "*" => true,
            _ if part.starts_with('.') => child.classes.iter().any(|c| c == &part[1..]),
            ":first-child" => idx == 0,
            ":last-child" => idx + 1 == children.len(),
            _ if part.starts_with(":not(") => {
                let inner = functional_arg(&part)?;
                !complex_matches(inner, children, idx)?
            }
            _ if part.starts_with(":has(") => {
                let inner = functional_arg(&part)?;
                match inner.chars().next()? {
                    // `:has(+ X)` — the very next sibling.
                    '+' => {
                        let inner = inner[1..].trim();
                        idx + 1 < children.len() && compound_matches(inner, children, idx + 1)?
                    }
                    // `:has(~ X)` — any following sibling.
                    '~' => {
                        let inner = inner[1..].trim();
                        let mut any = false;
                        for j in idx + 1..children.len() {
                            any |= compound_matches(inner, children, j)?;
                        }
                        any
                    }
                    // A descendant / child argument: this matcher models only the
                    // flat body-child list, so it cannot answer.
                    _ => return None,
                }
            }
            _ if part.starts_with(':') || part.starts_with('#') => return None,
            tag => child.tag == tag.to_ascii_lowercase(),
        };
        if !matched {
            return Some(false);
        }
    }
    Some(true)
}

/// Whether a chain of sibling-combinator steps (rightmost last) matches
/// `children[idx]`.
fn sibling_chain_matches(
    steps: &[(char, String)],
    children: &[BodyChild],
    idx: usize,
) -> Option<bool> {
    let (combinator, compound) = steps.last()?;
    if !compound_matches(compound, children, idx)? {
        return Some(false);
    }
    let head = &steps[..steps.len() - 1];
    if head.is_empty() {
        return Some(true);
    }
    match combinator {
        '+' => {
            if idx == 0 {
                return Some(false);
            }
            sibling_chain_matches(head, children, idx - 1)
        }
        '~' => {
            let mut any = false;
            for j in 0..idx {
                any |= sibling_chain_matches(head, children, j)?;
            }
            Some(any)
        }
        _ => Some(false),
    }
}

/// Whether a COMPLEX selector — one or more compounds joined by combinators —
/// matches `children[idx]`, evaluated against the flat body-child list.
///
/// This is what makes a general first-block selector modelable. CSS has no
/// preceding-sibling combinator and `:has()` only looks forward, so "the first
/// block that is not a scroll-sync anchor" can only be spelled as a negation
/// over the elements BEFORE it:
///
/// ```css
/// body.wolf-markdown > *:not(.wolf-src):not(*:not(.wolf-src) ~ *)
/// ```
///
/// The inner `*:not(.wolf-src) ~ *` is a complex selector — a compound, a `~`,
/// and another compound — which [`compound_matches`] cannot represent. Routing
/// it here lets the negation resolve to "no non-anchor sibling precedes me",
/// which holds for the opening block whatever the LENGTH of the leading anchor
/// run (`.wolf-src:first-child + *` only ever covers a run of exactly one).
///
/// `None` — not `Some(false)` — for anything unmodelable, preserving the design
/// property that unevaluated syntax is COLLECTED and named in the failure
/// message rather than quietly counted as a non-match:
///
/// - a `>` or descendant combinator, which leaves the body-child list entirely;
/// - a leading (relative) combinator such as `:not(~ .wolf-src)`, which has no
///   subject inside this list to anchor against.
fn complex_matches(selector: &str, children: &[BodyChild], idx: usize) -> Option<bool> {
    let selector = selector.trim();
    if selector.starts_with(['+', '~', '>']) {
        return None;
    }
    let steps = selector_steps(selector);
    if steps.is_empty() {
        return Some(false);
    }
    if steps.len() == 1 {
        return compound_matches(&steps[0].1, children, idx);
    }
    if steps[1..].iter().any(|(c, _)| !matches!(c, '+' | '~')) {
        return None;
    }
    sibling_chain_matches(&steps, children, idx)
}

/// Whether one comma-separated selector entry matches the body child at `idx`.
///
/// `None` means unsupported syntax (see [`compound_matches`]).
fn selector_matches_body_child(entry: &str, children: &[BodyChild], idx: usize) -> Option<bool> {
    let steps = selector_steps(entry);
    if steps.is_empty() {
        return Some(false);
    }
    if steps.len() == 1 {
        return compound_matches(&steps[0].1, children, idx);
    }
    // Everything in base.css that can reach a body child is body-scoped.
    if steps[0].1 != "body.wolf-markdown" {
        return Some(false);
    }
    // The first hop lands on a body child; any later hop lands on a descendant of one, which is
    // never the element under test.
    if !matches!(steps[1].0, '>' | ' ') {
        return Some(false);
    }
    if steps[2..].iter().any(|(c, _)| !matches!(c, '+' | '~')) {
        return Some(false);
    }
    sibling_chain_matches(&steps[1..], children, idx)
}

/// CSS specificity as `(ids, classes, types)`; `:not()`/`:has()` contribute
/// their argument's specificity.
fn specificity(entry: &str) -> (u32, u32, u32) {
    let mut acc = (0, 0, 0);
    for (_, compound) in selector_steps(entry) {
        for part in simple_selectors(&compound) {
            add_specificity(&part, &mut acc);
        }
    }
    acc
}

fn add_specificity(part: &str, acc: &mut (u32, u32, u32)) {
    if part == "*" {
        return;
    }
    if part.starts_with('#') {
        acc.0 += 1;
    } else if part.starts_with('.') {
        acc.1 += 1;
    } else if part.starts_with(':') {
        if let Some(inner) = functional_arg(part) {
            let inner = inner.trim_start_matches(['+', '~', '>', ' ']);
            let (a, b, c) = specificity(inner);
            acc.0 += a;
            acc.1 += b;
            acc.2 += c;
        } else if part.starts_with("::") {
            acc.2 += 1;
        } else {
            acc.1 += 1;
        }
    } else {
        acc.2 += 1;
    }
}

/// Every top-level rule as `(selector list, declarations)`, in document order.
///
/// Truncated at the first `@media` for the reason given on [`style_block`]: the
/// brace scan desynchronizes inside it, and everything these tests care about
/// (all of `base.css`) precedes it.
fn stylesheet_rules(css: &str) -> Vec<(String, HashMap<String, String>)> {
    let css = strip_comments(css);
    let scan = match css.find("@media") {
        Some(at) => &css[..at],
        None => css.as_str(),
    };

    let mut rules = Vec::new();
    let mut rest = scan;
    while let Some(open) = rest.find('{') {
        let selectors = normalize_ws(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let body = &after[..close];
        rest = &after[close + 1..];

        let mut decls = HashMap::new();
        for decl in body.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            let prop = normalize_ws(prop).to_ascii_lowercase();
            let value = normalize_ws(value);
            if !prop.is_empty() && !value.is_empty() {
                decls.insert(prop, value);
            }
        }
        rules.push((selectors, decls));
    }
    rules
}

/// The vertical margin edge a rule declares, whether written as a longhand or
/// as the corresponding edge of a `margin` shorthand. (No rule in `base.css`
/// writes both; if one ever does, the longhand is taken.)
fn declared_margin_edge(decls: &HashMap<String, String>, top: bool) -> Option<String> {
    let longhand = if top { "margin-top" } else { "margin-bottom" };
    if let Some(value) = decls.get(longhand) {
        return Some(value.clone());
    }
    let (t, b) = shorthand_block_edges(decls.get("margin")?)?;
    Some(if top { t } else { b })
}

/// The declaration that WINS `margin-top` (or `margin-bottom`) on
/// `children[idx]`: highest specificity, last rule breaking ties — which is the
/// whole cascade at equal origin/importance, since no `!important` exists in
/// this stylesheet.
///
/// Returns the winner as `(selector list, value)` plus any selector entries the
/// matcher could not evaluate, so a failure can say so out loud.
fn winning_margin(
    css: &str,
    children: &[BodyChild],
    idx: usize,
    top: bool,
) -> (Option<(String, String)>, Vec<String>) {
    /// A cascade candidate: `(specificity, source order, selector list, value)`.
    /// Ordered by `(specificity, order)` — highest specificity wins, last rule
    /// breaks ties.
    type Candidate = ((u32, u32, u32), usize, String, String);

    let mut unsupported = Vec::new();
    let mut winner: Option<Candidate> = None;

    for (order, (selectors, decls)) in stylesheet_rules(css).into_iter().enumerate() {
        let Some(value) = declared_margin_edge(&decls, top) else {
            continue;
        };
        let mut best: Option<(u32, u32, u32)> = None;
        for entry in selectors.split(',').map(normalize_ws) {
            if entry.is_empty() {
                continue;
            }
            match selector_matches_body_child(&entry, children, idx) {
                Some(true) => {
                    let spec = specificity(&entry);
                    if best.is_none_or(|b| spec > b) {
                        best = Some(spec);
                    }
                }
                Some(false) => {}
                None => unsupported.push(entry),
            }
        }
        let Some(spec) = best else { continue };
        let candidate = (spec, order, selectors, value);
        if winner
            .as_ref()
            .is_none_or(|(s, o, _, _)| (spec, order) > (*s, *o))
        {
            winner = Some(candidate);
        }
    }

    (
        winner.map(|(_, _, selectors, value)| (selectors, value)),
        unsupported,
    )
}

/// A rendering note for the failure messages below: which anchors displace the
/// edge, spelled out from the actual child list.
fn anchor_note(children: &[BodyChild], idx: usize, leading: bool) -> String {
    let displacing = if leading {
        children[..idx].iter().filter(|c| c.is_anchor()).count()
    } else {
        children[idx + 1..].iter().filter(|c| c.is_anchor()).count()
    };
    let edge = if leading { "before" } else { "after" };
    format!(
        "{displacing} `wolf-src` scroll-sync anchor(s) sit {edge} it in the \
         rendered body [{}]",
        describe(children)
    )
}

#[test]
fn first_child_margin_reset_reaches_the_opening_heading() {
    // A document that opens with a heading: the case the opening-block rule exists for.
    let html = render_html("# Title\n\nBody text.\n", PreviewTheme::Traditional);
    let shown = shown_body(&html);
    let children = body_children(&html);
    assert!(
        !children.is_empty(),
        "the rendered body must have element children: {shown}"
    );

    let idx = children
        .iter()
        .position(|c| !c.is_anchor())
        .unwrap_or_else(|| panic!("the body must contain a content block: {shown}"));
    assert_eq!(
        children[idx].tag,
        "h1",
        "fixture sanity: the first content block must be the <h1>, found \
         [{}]",
        describe(&children)
    );

    let css = style_block(&html).to_string();
    let (winner, unsupported) = winning_margin(&css, &children, idx, true);
    let &(_, unreset, _) = HEADING_MARGINS
        .iter()
        .find(|&&(selector, _, _)| selector == "h1")
        .expect("HEADING_MARGINS has an h1 row");

    let (selector, value) = winner.unwrap_or_else(|| {
        panic!(
            "NO rule sets a `margin-top` on the document's opening <h1>, so it \
             cannot even be inspected — {}. Unevaluated selectors: {unsupported:?}",
            anchor_note(&children, idx, true)
        )
    });
    assert_eq!(
        px(&value),
        Some(0),
        "the opening <h1>'s winning `margin-top` is `{value}` (from `{selector}`), \
         but it MUST resolve to 0.\n\n\
         Why: the body has NO padding — it is deliberately flush to the pane's \
         edges — so an unreset {unreset}px `margin-top` on the opening block resolves \
         one of two ways. Either it collapses out through the body's top edge \
         (the body has no border-top, no padding-top, no clearance and \
         establishes no BFC, so parent-child collapsing applies) and displaces \
         the WHOLE document {unreset}px down; or, if the leading anchor's anonymous \
         block box blocks the collapse-through, the {unreset}px sit inside the body \
         between that box and the heading. Which one it is depends on the \
         anonymous container's inherited strut and is engine-dependent — and it \
         does not matter, because BOTH put the opening heading {unreset}px below the \
         top edge and defeat flush-to-edge. (In the collapse-out case there is \
         no visible COLOR gap: neither base.css nor the theme sets a background \
         on `html`, so the body's background propagates to the canvas and paints \
         the escaped margin. The symptom is purely positional.) That is \
         what `body.wolf-markdown > *:not(.wolf-src):not(*:not(.wolf-src) ~ *) \
         {{ margin-top: 0 }}` is for — but {}. That selector reads \"not an \
         anchor, and no non-anchor sibling precedes it\", so it deliberately \
         SKIPS a leading anchor run of any length and lands on the first REAL \
         block. If this fails, the rule has either been narrowed back to \
         something structural — `:first-child` matches the first element child \
         whatever it is, so it lands on an anchor span that has no margin to \
         zero — or it has lost the cascade to a later/more specific \
         `margin-top`. That margin is a multiple of {BASELINE}px, so the grid \
         sweep passes.\n\n\
         The fix belongs in the SELECTOR — it must reach the first non-anchor \
         block — and must NOT touch the `.wolf-src` rule itself, whose \
         `font-size: 0` / `line-height: 0` is load-bearing for scroll-sync.\n\n\
         Unevaluated selectors (extend this test's matcher if the fix is \
         spelled with syntax it does not model): {unsupported:?}",
        anchor_note(&children, idx, true)
    );
}

/// The shortest leading anchor run this fixture must produce to be testing
/// anything: a run of ONE is already covered by the test above, and would still
/// be covered by a narrow `.wolf-src:first-child + *` selector — the shape
/// `base.css` deliberately does NOT use.
const MIN_LEADING_ANCHORS: usize = 2;

#[test]
fn first_child_margin_reset_survives_a_multi_anchor_leading_run() {
    // A leading anchor run longer than one: leading blank lines flush a marker per skipped line
    // before the <h1> (long-heading anchors go inside it), and opening blank lines are ordinary.
    let html = render_html("\n\n# Title\n\nBody.\n", PreviewTheme::Traditional);
    let shown = shown_body(&html);
    let children = body_children(&html);

    let idx = children
        .iter()
        .position(|c| !c.is_anchor())
        .unwrap_or_else(|| panic!("the body must contain a content block: {shown}"));
    assert_eq!(
        children[idx].tag,
        "h1",
        "fixture sanity: the first content block must be the <h1>, found [{}]",
        describe(&children)
    );
    assert!(
        idx >= MIN_LEADING_ANCHORS,
        "fixture sanity: this test only means something if MORE THAN ONE anchor \
         precedes the opening block, and this source produced {idx}: [{}].\n\n\
         If marker emission changed so leading blank lines no longer stack \
         anchors, pick another source that does stack them (NOT a heading \
         longer than 100 columns — those anchors are placed inside the <h1> \
         now) rather than weakening this assertion — the point is to cover \
         leading runs of arbitrary length.",
        describe(&children)
    );

    let css = style_block(&html).to_string();
    let (winner, unsupported) = winning_margin(&css, &children, idx, true);

    let (selector, value) = winner.unwrap_or_else(|| {
        panic!(
            "NO rule sets a `margin-top` on the document's opening <h1> — {}. \
             Unevaluated selectors: {unsupported:?}",
            anchor_note(&children, idx, true)
        )
    });
    assert_eq!(
        px(&value),
        Some(0),
        "the opening <h1>'s winning `margin-top` is `{value}` (from `{selector}`), \
         but it MUST resolve to 0 — {}.\n\n\
         This is the SAME displacement as \
         `first_child_margin_reset_reaches_the_opening_heading`, re-exposed by a \
         LONGER leading anchor run. A NARROW selector of the form\n\n    \
         body.wolf-markdown > .wolf-src:first-child + *\n\n\
         reaches the block after exactly ONE anchor and stops there, which is \
         why `base.css` does not use it. The general form it uses instead has to \
         negate over everything before the block, because CSS has no \
         preceding-sibling combinator and `:has()` only looks forward:\n\n    \
         body.wolf-markdown > *:not(.wolf-src):not(*:not(.wolf-src) ~ *)\n\n\
         — \"not an anchor, and no non-anchor sibling precedes it\". Any shape \
         with that meaning passes; so would no longer emitting leading anchors. \
         Do NOT touch the `.wolf-src` rule.\n\n\
         Unevaluated selectors: {unsupported:?}",
        anchor_note(&children, idx, true)
    );
}

#[test]
fn last_child_margin_reset_reaches_the_closing_block() {
    // A trailing newline, the common case, puts a `wolf-src` anchor after the final block via
    // `flush_before(usize::MAX)`.
    let html = render_html("# Title\n\nLast paragraph.\n", PreviewTheme::Traditional);
    let shown = shown_body(&html);
    let children = body_children(&html);
    assert!(
        !children.is_empty(),
        "the rendered body must have element children: {shown}"
    );

    let idx = children
        .iter()
        .rposition(|c| !c.is_anchor())
        .unwrap_or_else(|| panic!("the body must contain a content block: {shown}"));
    assert_eq!(
        children[idx].tag,
        "p",
        "fixture sanity: the last content block must be the <p>, found [{}]",
        describe(&children)
    );

    let css = style_block(&html).to_string();
    let (winner, unsupported) = winning_margin(&css, &children, idx, false);

    let (selector, value) = winner.unwrap_or_else(|| {
        panic!(
            "NO rule sets a `margin-bottom` on the document's final block — {}. \
             Unevaluated selectors: {unsupported:?}",
            anchor_note(&children, idx, false)
        )
    });
    assert_eq!(
        px(&value),
        Some(0),
        "the final block's winning `margin-bottom` is `{value}` (from \
         `{selector}`), but it MUST resolve to 0 — {}.\n\n\
         This reset exists so the document does not end with a stray baseline \
         of margin below the last line of content, at the pane's bottom edge. \
         The rule that CARRIES \
         that invariant for the common case — a source ending in a newline, as \
         this fixture does — is the general form:\n\n    \
         body.wolf-markdown > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))\n\n\
         — \"not an anchor, and no non-anchor sibling follows it\". It has to \
         negate over everything after the block because the bare structural \
         spelling is INERT here: `:last-child` matches the last ELEMENT child, \
         which is the zero-size scroll-sync anchor that \
         `flush_before(usize::MAX)` emits after the closing tag, and that \
         anchor has no margin to zero — so the real last block keeps its \
         margin.\n\n\
         `base.css` DOES also ship the naive `body.wolf-markdown > *:last-child` \
         ahead of the general rule, but only as a partial FALLBACK: it is \
         correct just for sources that do not end in a newline, where no \
         trailing anchor exists. It is not the rule under test here.\n\n\
         Any selector shape meaning \"last non-anchor child\" passes. Do NOT \
         change the `.wolf-src` rule (its `font-size: 0` / `line-height: 0` is \
         load-bearing) and do NOT change marker emission.\n\n\
         Unevaluated selectors (extend this test's matcher if the fix is \
         spelled with syntax it does not model): {unsupported:?}",
        anchor_note(&children, idx, false)
    );
}

#[test]
fn last_child_margin_reset_reaches_a_closing_heading() {
    // Each source ends in a newline, so a trailing anchor follows the heading and only the general
    // `:has()` rule can zero the heading's own 24px margin-bottom.
    for (tag, source) in [
        ("h3", "Body.\n\n### Closing\n"),
        ("h4", "Body.\n\n#### Closing\n"),
        ("h5", "Body.\n\n##### Closing\n"),
        ("h6", "Body.\n\n###### Closing\n"),
    ] {
        let html = render_html(source, PreviewTheme::Traditional);
        let shown = shown_body(&html);
        let children = body_children(&html);

        let idx = children
            .iter()
            .rposition(|c| !c.is_anchor())
            .unwrap_or_else(|| panic!("the body must contain a content block: {shown}"));
        assert_eq!(
            children[idx].tag,
            tag,
            "fixture sanity: the last content block of {source:?} must be the \
             <{tag}>, found [{}]",
            describe(&children)
        );
        assert!(
            idx + 1 < children.len(),
            "fixture sanity: {source:?} ends in a newline, so a `wolf-src` anchor \
             must follow the closing <{tag}>, and none does: [{}]. Without it the \
             naive `body.wolf-markdown > *:last-child` fallback reaches the \
             heading and this test no longer reaches the general rule",
            describe(&children)
        );

        let css = style_block(&html).to_string();
        let (winner, unsupported) = winning_margin(&css, &children, idx, false);

        let (selector, value) = winner.unwrap_or_else(|| {
            panic!(
                "NO rule sets a `margin-bottom` on the document's closing <{tag}> \
                 — {}. The per-level `body.wolf-markdown {tag}` rule declares one, \
                 so it was lost too. Unevaluated selectors: {unsupported:?}",
                anchor_note(&children, idx, false)
            )
        });
        assert_eq!(
            px(&value),
            Some(0),
            "the closing <{tag}>'s winning `margin-bottom` is `{value}` (from \
             `{selector}`), but it MUST resolve to 0 — {}.\n\n\
             A heading is followed by one baseline of margin, and a heading that \
             is the document's last block must still end flush at the pane's \
             bottom edge. If the winner is `body.wolf-markdown {tag}` at 24px, \
             the general last-block reset\n\n    \
             body.wolf-markdown > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))\n\n\
             no longer reaches the block, or a more specific or later rule \
             outranks it: the trailing anchor makes the naive `:last-child` \
             fallback inert here. A 24px residue is on the grid, so the sweep \
             cannot see it. Do NOT change the `.wolf-src` rule or marker \
             emission.\n\n\
             Unevaluated selectors (extend this test's matcher if the fix is \
             spelled with syntax it does not model): {unsupported:?}",
            anchor_note(&children, idx, false)
        );
    }
}

#[test]
fn scroll_sync_anchors_stay_zero_sized() {
    // Keeps `.wolf-src` zero-sized: body sets `line-height` as a length, so without these zeros each
    // marker inherits a 24px line box. No edit to this rule can fix the structural `:first-child`.
    let css = rendered_stylesheet();
    let decls = rule_decls(&css, ".wolf-src");

    assert_eq!(
        decls.get("font-size").and_then(|v| px(v)),
        Some(0),
        "`.wolf-src` must keep `font-size: 0`: {decls:?}"
    );
    assert_eq!(
        decls.get("line-height").and_then(|v| px(v)),
        Some(0),
        "`.wolf-src` must keep `line-height: 0`. The body declares its \
         line-height as a LENGTH ({BASELINE}px), which inherits as a COMPUTED \
         length — so a marker span without its own explicit 0 would get a full \
         {BASELINE}px line box and inject a visible blank line before every \
         block: {decls:?}"
    );
    assert_eq!(
        decls.get("height").and_then(|v| px(v)),
        Some(0),
        "`.wolf-src` must keep `height: 0`: {decls:?}"
    );
}

// --- Inline-level anchoring for the per-100-column markers ---
// See notes/crates/wolf-core/tests/markdown_render.rs.md#inline-column-anchors

/// Number of `"lorem ipsum dolor "` (18-character) repeats that make the
/// regression fixture's paragraph: 30 × 18 = 540 characters on ONE hard line, so
/// it earns interior anchors at columns 100, 200, 300, 400 and 500.
const REGRESSION_PARAGRAPH_REPEATS: usize = 30;

/// The `id="wl-…"` values in the document, in document order.
///
/// A crude scanner, legitimate for the same reason [`body_children`]'s is: the
/// anchor markup is a fixed shape emitted by this crate.
///
/// LOAD-BEARING ASSUMPTION: it scans the WHOLE document, so it relies on the
/// `<style>` block containing no `id="`. That is true today but is not enforced
/// anywhere — an ID selector written as an attribute selector
/// (`[id="wl-1-0"] { … }`) in `base.css` or a theme would be picked up as a
/// marker id and this helper would report anchors that do not exist. The
/// `embedded_stylesheets_carry_no_markup_like_text` guard in `markdown.rs` does
/// NOT cover this needle — it only rejects `<`-prefixed sequences. If a
/// stylesheet ever needs such a selector, restrict this scan to the body first.
fn marker_ids_in_document_order(html: &str) -> Vec<String> {
    const NEEDLE: &str = "id=\"wl-";
    let mut ids = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(NEEDLE) {
        let after = &rest[at + "id=\"".len()..];
        let end = after
            .find('"')
            .unwrap_or_else(|| panic!("an anchor id must be closed by a quote: {after}"));
        ids.push(after[..end].to_string());
        rest = &after[end..];
    }
    ids
}

/// The `data-line` of every `data-col="0"` anchor, in document order.
///
/// LOAD-BEARING ASSUMPTION: like [`marker_ids_in_document_order`], this scans the
/// WHOLE document and relies on the `<style>` block containing no `data-line="`.
/// That is a REAL risk rather than a theoretical one: the front-end already
/// selects on `.wolf-src[data-col="0"]`, so mirroring that selector into
/// `base.css` is a plausible future edit, and a `[data-line="…"]` rule alongside
/// it would be parsed here as an anchor. The
/// `embedded_stylesheets_carry_no_markup_like_text` guard in `markdown.rs` does
/// NOT cover this needle. If such a selector is ever added, restrict this scan to
/// the body first.
fn column_zero_marker_lines(html: &str) -> Vec<u32> {
    const NEEDLE: &str = "data-line=\"";
    let mut lines = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(NEEDLE) {
        let after = &rest[at + NEEDLE.len()..];
        let end = after
            .find('"')
            .unwrap_or_else(|| panic!("a data-line attribute must be closed: {after}"));
        let line: u32 = after[..end]
            .parse()
            .unwrap_or_else(|_| panic!("a data-line must be numeric: {}", &after[..end]));
        let tail = &after[end + 1..];
        if tail.starts_with(" data-col=\"0\"") {
            lines.push(line);
        }
        rest = tail;
    }
    lines
}

/// The marker ids the SCHEME predicts for `source`, recomputed here from the
/// documented rule rather than read out of the implementation: `wl-{L}-0` for
/// every hard line, plus `wl-{L}-{k*100}` for every multiple of
/// [`COLUMN_STRIDE`] strictly less than the line's CHARACTER length.
fn expected_marker_ids(source: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (idx, line) in source.split('\n').enumerate() {
        let line_no = idx as u32 + 1;
        ids.push(format!("wl-{line_no}-0"));

        let char_len = line.chars().count() as u32;
        let mut col = COLUMN_STRIDE;
        while col < char_len {
            ids.push(format!("wl-{line_no}-{col}"));
            col += COLUMN_STRIDE;
        }
    }
    ids
}

/// A document exercising every placement path at once: a heading, a very long
/// single-line paragraph, a list with a long item, a table with a long cell, a
/// fenced code block with a long line, an image with long alt text, and a
/// trailing newline (which leaves a final empty hard line).
fn mixed_marker_fixture() -> String {
    let long_para = "lorem ipsum dolor ".repeat(REGRESSION_PARAGRAPH_REPEATS);
    let long_item = "list word ".repeat(15);
    let long_cell = "w".repeat(130);
    let long_code = "z".repeat(150);
    let long_alt = "alt word ".repeat(15);

    let mut source = String::new();
    source.push_str("# Title\n\n");
    source.push_str(&long_para);
    source.push_str("\n\n- item one\n- ");
    source.push_str(&long_item);
    source.push_str("\n\n| a | b |\n| --- | --- |\n| ");
    source.push_str(&long_cell);
    source.push_str(" | y |\n\n```text\n");
    source.push_str(&long_code);
    source.push_str("\n```\n\n![");
    source.push_str(&long_alt);
    source.push_str("](pic.png)\n");
    source
}

#[test]
fn long_single_line_paragraph_anchors_inside_the_paragraph() {
    // Line 3 is a 540-char paragraph: `wl-3-0` stays at the block top, but `wl-3-{100,200,300}` sit
    // inside the <p> in order, so a cursor deep in the line resolves deep in the paragraph.
    let paragraph = "lorem ipsum dolor ".repeat(REGRESSION_PARAGRAPH_REPEATS);
    assert!(
        paragraph.chars().count() > 3 * COLUMN_STRIDE as usize,
        "fixture sanity: the paragraph must clear three strides"
    );
    let source = format!("# Title\n\n{paragraph}");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let p_open = html.find(&tagged_p("3-3")).unwrap_or_else(|| {
        panic!(
            "the long line must render one <p>, tagged as the unit of line 3, `{}`: {shown}",
            tagged_p("3-3")
        )
    });
    let p_close = html
        .find("</p>")
        .unwrap_or_else(|| panic!("the <p> must be closed: {shown}"));

    let zero = html
        .find(&marker_id(3, 0))
        .unwrap_or_else(|| panic!("missing the `wl-3-0` anchor: {shown}"));
    assert!(
        zero < p_open,
        "the column-ZERO anchor must keep its block-top placement: `wl-3-0` at \
         {zero} must precede the <p> at {p_open}: {shown}"
    );

    let mut previous = p_open;
    for stride in 1..=3u32 {
        let col = stride * COLUMN_STRIDE;
        let idx = html
            .find(&marker_id(3, col))
            .unwrap_or_else(|| panic!("missing the `wl-3-{col}` anchor: {shown}"));
        assert!(
            previous < idx && idx < p_close,
            "REGRESSION: the `wl-3-{col}` anchor (at {idx}) must sit INSIDE the \
             paragraph's inline content, after the previous anchor (at {previous}) \
             and before the </p> (at {p_close}).\n\n\
             When the per-100-column anchors all collapse to the paragraph's top \
             instead, the preview reveals the START of the paragraph while the \
             user is typing at its END — the exact reported symptom: `#wl-3-{col}` \
             resolves, but its rect is the paragraph's top, so cursor-follow \
             scrolls the wrong wrapped visual line into view.\n\n{shown}"
        );
        previous = idx;
    }
}

#[test]
fn inline_marker_never_lands_inside_a_fenced_code_block() {
    // Line 4 is a 200-char code line whose `wl-4-100` falls inside the fence; one Text event can
    // span a whole code line, so without the exclusion the marker would split the code.
    let code_line = "x".repeat(2 * COLUMN_STRIDE as usize);
    let source = format!("# H\n\n```\n{code_line}\ncode two\n```\n");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let pre_start = html
        .find("<pre")
        .unwrap_or_else(|| panic!("missing <pre> for the fenced code block: {shown}"));
    let pre_end = html
        .find("</pre>")
        .unwrap_or_else(|| panic!("missing </pre>: {shown}"));
    let inside = &html[pre_start..pre_end];
    assert!(
        !inside.contains("wolf-src"),
        "no `wolf-src` anchor may be split into <pre><code>…: {inside}"
    );
    assert!(
        !inside.contains("wl-"),
        "no `wl-` anchor id may appear inside <pre><code>…: {inside}"
    );
    assert!(
        html.contains(&marker_id(4, COLUMN_STRIDE)),
        "the code line's `wl-4-100` anchor must still EXIST outside the <pre> \
         (excluded from the block, never dropped): {shown}"
    );
}

#[test]
fn inline_marker_never_lands_inside_a_highlighted_code_block() {
    // `CodeHighlighter` rewrites the interior into one inline-HTML event but keeps Start/End, so
    // the exclusion must still bracket the block and leave the `<pre><code>` wrapper untouched.
    const HIGHLIGHT_END_COL: u32 = 10;
    let code_line = "x".repeat(2 * COLUMN_STRIDE as usize);
    let source = format!("# H\n\n```rust\n{code_line}\ncode two\n```\n");
    let block = BlockHighlight {
        spans: vec![HighlightSpan {
            row: 0,
            start_col: 0,
            end_col: HIGHLIGHT_END_COL,
            style: HighlightStyle {
                color: Some(0x0000_FF00),
                bold: false,
                italic: false,
                underline: false,
            },
        }],
    };

    let html = render_html_with_highlights(&source, PreviewTheme::Traditional, &[Some(block)]);
    let shown = shown_body(&html);

    let pre_start = html
        .find("<pre")
        .unwrap_or_else(|| panic!("missing <pre> for the highlighted block: {shown}"));
    let pre_end = html
        .find("</pre>")
        .unwrap_or_else(|| panic!("missing </pre>: {shown}"));
    let inside = &html[pre_start..pre_end];
    assert!(
        !inside.contains("wolf-src"),
        "no `wolf-src` anchor may land inside a HIGHLIGHTED <pre><code>: {inside}"
    );
    assert!(
        !inside.contains("wl-"),
        "no `wl-` anchor id may appear inside a HIGHLIGHTED <pre><code>: {inside}"
    );
    assert!(
        html.contains(r#"class="language-rust""#),
        "the highlighted block must keep its `class=\"language-rust\"`: {shown}"
    );
    assert!(
        html.contains(&marker_id(4, COLUMN_STRIDE)),
        "the code line's `wl-4-100` anchor must still EXIST outside the <pre>: {shown}"
    );
}

#[test]
fn image_alt_attribute_never_receives_a_marker() {
    // Column 100 falls inside the alt text, which pulldown-cmark builds by escaping text and
    // dropping raw HTML, so a leaked marker would corrupt `alt="…"` or vanish.
    let source = format!("![{}](i.png)", "alt word ".repeat(20));
    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let img_start = html
        .find("<img")
        .unwrap_or_else(|| panic!("missing the <img> element: {shown}"));
    let img_len = html[img_start..]
        .find("/>")
        .unwrap_or_else(|| panic!("the <img> element must be closed with `/>`: {shown}"));
    let img_tag = &html[img_start..img_start + img_len + "/>".len()];
    assert!(
        !img_tag.contains("wolf-src"),
        "no `wolf-src` anchor may be escaped into the image's alt attribute: {img_tag}"
    );
    assert!(
        !img_tag.contains("wl-"),
        "no `wl-` anchor id may appear inside the <img> tag: {img_tag}"
    );
    assert!(
        html.contains(&marker_id(1, COLUMN_STRIDE)),
        "the `wl-1-100` anchor must still exist in the document — if it is missing \
         it leaked into the image and was silently dropped while the alt attribute \
         was built: {shown}"
    );
}

#[test]
fn escapes_and_entities_survive_inline_anchoring() {
    // Column 100 (the `;`) falls inside `&amp;`, whose rendered payload is unrelated to its bytes;
    // `\*escaped\*` then has bytes covered by no event. 174 chars: past one stride, short of two.
    let source = format!("{}&amp; \\*escaped\\* {}", "a".repeat(96), "a".repeat(60));
    assert!(
        source.chars().count() > COLUMN_STRIDE as usize
            && source.chars().count() < 2 * COLUMN_STRIDE as usize,
        "fixture sanity: exactly one interior anchor (`wl-1-100`) is expected"
    );

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert!(
        html.contains("*escaped*"),
        "the escaped `\\*escaped\\*` must render as the literal `*escaped*`, \
         uninterrupted by an anchor span: {shown}"
    );
    assert!(
        !html.contains("<em>"),
        "the backslash escapes must still suppress emphasis (no <em>): {shown}"
    );
    assert_eq!(
        html.matches("&amp;").count(),
        1,
        "the source's single `&amp;` must render exactly once, un-split: {shown}"
    );
    assert!(
        !html.contains("&amp;amp;"),
        "the entity must not be double-escaped: {shown}"
    );
    assert!(
        html.contains(&marker_id(1, COLUMN_STRIDE)),
        "a marker that cannot be placed by splitting must still be emitted \
         somewhere (never dropped): {shown}"
    );
}

#[test]
fn column_zero_markers_still_collapse_to_the_block_top() {
    // `wl-{1,2,3}-0` collapse before the <p> while `wl-1-100`/`-200` sit inside it, so markers are
    // not globally ascending; the col-0 subsequence still is, as the test below pins.
    let long_first_line = "a".repeat(250);
    let source = format!("{long_first_line}\nsecond line\nthird line\n");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    assert_eq!(
        html.matches(&tagged_p("1-3")).count(),
        1,
        "the three hard lines must render as exactly one <p>, tagged as the unit of lines 1-3, \
         `{}`: {shown}",
        tagged_p("1-3")
    );
    let p_open = html
        .find(&tagged_p("1-3"))
        .expect("the paragraph must render a <p> tagged as the unit of lines 1-3");
    let p_close = html
        .find("</p>")
        .unwrap_or_else(|| panic!("the <p> must be closed: {shown}"));

    for line in 1..=3u32 {
        let idx = html
            .find(&marker_id(line, 0))
            .unwrap_or_else(|| panic!("missing the `wl-{line}-0` anchor: {shown}"));
        assert!(
            idx < p_open,
            "`wl-{line}-0` (at {idx}) must still collapse to before the <p> (at \
             {p_open}) — the tier-4 fallback sweep depends on it: {shown}"
        );
    }

    for stride in 1..=2u32 {
        let col = stride * COLUMN_STRIDE;
        let idx = html
            .find(&marker_id(1, col))
            .unwrap_or_else(|| panic!("missing the `wl-1-{col}` anchor: {shown}"));
        assert!(
            p_open < idx && idx < p_close,
            "`wl-1-{col}` (at {idx}) must sit inside the <p> ({p_open}..{p_close}): {shown}"
        );
    }
}

#[test]
fn every_marker_id_appears_exactly_once() {
    // None emitted twice, none dropped, over a fixture that drives every placement path.
    let source = mixed_marker_fixture();
    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let found = marker_ids_in_document_order(&html);
    let unique: HashSet<&String> = found.iter().collect();
    assert_eq!(
        found.len(),
        unique.len(),
        "every `wl-…` anchor id must be emitted EXACTLY once; the document order \
         was {found:?}"
    );

    let expected = expected_marker_ids(&source);
    let expected_set: HashSet<&String> = expected.iter().collect();
    let missing: Vec<&&String> = expected_set.difference(&unique).collect();
    assert!(
        missing.is_empty(),
        "every marker the scheme predicts must exist in the document; missing \
         {missing:?} (deferring a marker must never drop it): {shown}"
    );
    let extra: Vec<&&String> = unique.difference(&expected_set).collect();
    assert!(
        extra.is_empty(),
        "the document must not carry anchors the scheme does not predict; extra \
         {extra:?}: {shown}"
    );
}

#[test]
fn column_zero_markers_appear_in_ascending_document_order() {
    // The tier-4 sweep walks `.wolf-src[data-col="0"]` backwards, so col-0 `data-line` must not
    // decrease; interior anchors break global order, so never widen the sweep to all `.wolf-src`.
    let source = mixed_marker_fixture();
    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let lines = column_zero_marker_lines(&html);
    assert!(
        !lines.is_empty(),
        "fixture sanity: the document must carry column-zero anchors: {shown}"
    );
    for pair in lines.windows(2) {
        assert!(
            pair[0] <= pair[1],
            "the `data-col=\"0\"` anchors must stay in non-decreasing `data-line` \
             order in the document: found {} before {} in {lines:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn inline_marker_lands_inside_its_own_list_item() {
    // A container claims all its items' markers at its `Start`, so siblings' deferred markers
    // coexist; line 2 (242 chars) earns `wl-2-100`/`-200` at bytes 112 and 212, in the second item.
    let long = "lorem ipsum ".repeat(20);
    let source = format!("- short one\n- {long}\n");

    let second_line = source
        .split('\n')
        .nth(1)
        .expect("fixture sanity: the source has a second hard line");
    assert!(
        second_line.chars().count() > 2 * COLUMN_STRIDE as usize
            && second_line.chars().count() < 3 * COLUMN_STRIDE as usize,
        "fixture sanity: the long item must earn exactly `wl-2-100` and `wl-2-200`, \
         but hard line 2 is {} characters",
        second_line.chars().count()
    );

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let ul_open = html
        .find("<ul>")
        .unwrap_or_else(|| panic!("the two items must render one <ul>: {shown}"));
    let ul_close = html
        .find("</ul>")
        .unwrap_or_else(|| panic!("the <ul> must be closed: {shown}"));
    let first_li_close = html
        .find("</li>")
        .unwrap_or_else(|| panic!("missing the first item's </li>: {shown}"));
    let last_li_close = html
        .rfind("</li>")
        .unwrap_or_else(|| panic!("missing the second item's </li>: {shown}"));
    assert!(
        first_li_close < last_li_close,
        "fixture sanity: the list must render TWO <li> elements: {shown}"
    );

    // 1. Column-zero still collapses to the container's top (unchanged).
    let zero = html
        .find(&marker_id(2, 0))
        .unwrap_or_else(|| panic!("missing the `wl-2-0` anchor: {shown}"));
    assert!(
        zero < ul_open,
        "the column-ZERO anchor must still collapse to the container top: `wl-2-0` \
         at {zero} must precede the <ul> at {ul_open}: {shown}"
    );

    // 2. The interior anchor belongs to the SECOND item, not the first.
    let interior = html
        .find(&marker_id(2, COLUMN_STRIDE))
        .unwrap_or_else(|| panic!("missing the `wl-2-100` anchor: {shown}"));
    assert!(
        first_li_close < interior && interior < last_li_close,
        "the `wl-2-100` anchor (at {interior}) must sit inside the SECOND <li> — \
         after the first item's </li> (at {first_li_close}) and before the last \
         </li> (at {last_li_close}).\n\n\
         When it lands earlier, the bug is: a deferred column marker drained at \
         the *first* `End(Item)` lands in the wrong `<li>`; the drain at a block \
         `End` must be bounded by that End's own `range.end`. A container claims \
         every item's markers at its own `Start`, so an UNBOUNDED drain at the \
         first item's `End` flushes item two's marker into item one — and the \
         preview then scrolls to the wrong list item.\n\n{shown}"
    );

    // 3. And it never escapes the list.
    assert!(
        interior < ul_close,
        "the `wl-2-100` anchor (at {interior}) must not escape the list (</ul> at \
         {ul_close}): {shown}"
    );
}

// --- Nested excluded blocks: a container's deferred markers must not drain inside them ---
// See notes/crates/wolf-core/tests/markdown_render.rs.md#nested-excluded-blocks

/// The slice of `html` from the first `open` to the first `close`, with its
/// [`shown_body`] in the panic message when either is missing. Crude on purpose —
/// the fixtures below emit exactly one code block / table each.
fn region_between<'a>(html: &'a str, open: &str, close: &str) -> &'a str {
    let shown = shown_body(html);
    let start = html
        .find(open)
        .unwrap_or_else(|| panic!("missing `{open}` in: {shown}"));
    let end = html
        .find(close)
        .unwrap_or_else(|| panic!("missing `{close}` in: {shown}"));
    assert!(
        start < end,
        "`{open}` (at {start}) must precede `{close}` (at {end}): {shown}"
    );
    &html[start..end]
}

/// The failure message shared by the three nested-exclusion tests: names the bug
/// and the required placement. `container` / `nested` describe the fixture.
fn nested_exclusion_failure(container: &str, nested: &str, region: &str, html: &str) -> String {
    let shown = shown_body(html);
    format!(
        "an anchor span landed inside the {nested} nested in a {container}.\n\n\
         A container defers markers across its WHOLE range, including ones whose \
         offsets fall inside a nested excluded block; those must be flushed AHEAD \
         of the nested block's opening tag, not drained at its `End` (by which \
         point the suppression depth is already back to 0). Every other \
         code-block/table test uses a TOP-LEVEL block, where nothing is ever \
         deferred, so only this test can see the bug.\n\n\
         Region: {region}\n\nBody: {shown}"
    )
}

#[test]
fn nested_code_block_in_a_blockquote_takes_no_inline_marker() {
    // Line 2 (`> ` + 200 = 202 chars) earns `wl-2-100`/`-200` at bytes 106 and 206, inside the
    // fence and deferred by the blockquote.
    let long = "x".repeat(2 * COLUMN_STRIDE as usize);
    let source = format!("> ```\n> {long}\n> ```\n");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let inside = region_between(&html, "<pre", "</pre>");
    assert!(
        !inside.contains("wolf-src"),
        "{}",
        nested_exclusion_failure("blockquote", "fenced code block", inside, &html)
    );
    assert!(
        !inside.contains("wl-"),
        "{}",
        nested_exclusion_failure("blockquote", "fenced code block", inside, &html)
    );

    for stride in 1..=2u32 {
        let col = stride * COLUMN_STRIDE;
        assert!(
            html.contains(&marker_id(2, col)),
            "the code line's `wl-2-{col}` anchor must still EXIST outside the <pre> \
             — excluded from the block, never dropped: {shown}"
        );
    }
}

#[test]
fn nested_code_block_in_a_list_item_takes_no_inline_marker() {
    // The same hole via `List`/`Item`, the shape this repo's Markdown uses: line 2 (2 + 200 chars)
    // puts `wl-2-100`/`-200` at bytes 106 and 206, inside the fence.
    let long = "x".repeat(2 * COLUMN_STRIDE as usize);
    let source = format!("- ```\n  {long}\n  ```\n");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let li_open = html
        .find("<li>")
        .unwrap_or_else(|| panic!("fixture sanity: the source must render a <li>: {shown}"));
    let inside = region_between(&html, "<pre", "</pre>");
    let pre_start = html
        .find("<pre")
        .unwrap_or_else(|| panic!("missing <pre>: {shown}"));
    assert!(
        li_open < pre_start,
        "fixture sanity: the fenced block must be NESTED inside the list item \
         (<li> at {li_open}, <pre> at {pre_start}) — if it is not, the test is not \
         exercising the deferred path at all: {shown}"
    );

    assert!(
        !inside.contains("wolf-src"),
        "{}",
        nested_exclusion_failure("list item", "fenced code block", inside, &html)
    );
    assert!(
        !inside.contains("wl-"),
        "{}",
        nested_exclusion_failure("list item", "fenced code block", inside, &html)
    );

    for stride in 1..=2u32 {
        let col = stride * COLUMN_STRIDE;
        assert!(
            html.contains(&marker_id(2, col)),
            "the code line's `wl-2-{col}` anchor must still EXIST outside the <pre>: {shown}"
        );
    }
}

#[test]
fn nested_table_in_a_list_item_takes_no_inline_marker() {
    // Foster-parenting: the HTML parser relocates a span between `<tbody>` and `<tr>` out of the
    // table. Line 3 is 140 chars, so `wl-3-100` sits at byte 128, inside it, deferred by the list.
    let long_cell = "w".repeat(130);
    let source = format!("- | a | b |\n  | --- | --- |\n  | {long_cell} | y |\n");

    let html = render_html(&source, PreviewTheme::Traditional);
    let shown = shown_body(&html);

    let li_open = html.find("<li>").unwrap_or_else(|| {
        panic!(
            "fixture sanity: the source must render a <li>. If pulldown-cmark stopped \
             parsing this indented table inside the list item, FIX THE FIXTURE (a \
             blockquote-wrapped table reaches the same code path) rather than \
             deleting the test: {shown}"
        )
    });
    let table_start = html.find("<table").unwrap_or_else(|| {
        panic!(
            "fixture sanity: the source must render a <table> nested in the list \
             item. If pulldown-cmark stopped parsing it, FIX THE FIXTURE (a \
             blockquote-wrapped table reaches the same code path) rather than \
             deleting the test: {shown}"
        )
    });
    assert!(
        li_open < table_start,
        "fixture sanity: the table must be NESTED inside the list item (<li> at \
         {li_open}, <table> at {table_start}): {shown}"
    );

    let inside = region_between(&html, "<table", "</table>");
    assert!(
        !inside.contains("wolf-src"),
        "{}",
        nested_exclusion_failure("list item", "table", inside, &html)
    );
    assert!(
        !inside.contains("wl-"),
        "{}",
        nested_exclusion_failure("list item", "table", inside, &html)
    );

    assert!(
        html.contains(&marker_id(3, COLUMN_STRIDE)),
        "the long cell's `wl-3-100` anchor must still EXIST outside the <table> \
         — excluded from the block, never dropped: {shown}"
    );
}

// --- The bundled text faces and the paragraph rule (specs/markdown-stylesheet.md) ---

/// The faces each theme's head inlines beside the math face, as (family, `font-style`,
/// `font-weight`), re-typed rather than read from the crate, as [`BASELINE`] is. Each Source face
/// is its family's variable font over `200 900`; each iA Writer Mono S face is one static file.
fn theme_text_faces(theme: PreviewTheme) -> Vec<(&'static str, &'static str, &'static str)> {
    let source = |families: &[&'static str]| -> Vec<(&'static str, &'static str, &'static str)> {
        families
            .iter()
            .flat_map(|&family| {
                ["normal", "italic"].map(|style| (family, style, SOURCE_FACE_WEIGHTS))
            })
            .collect()
    };
    match theme {
        PreviewTheme::Traditional => {
            source(&["Source Serif 4", "Source Sans 3", "Source Code Pro"])
        }
        PreviewTheme::Modern => source(&["Source Sans 3", "Source Code Pro"]),
        PreviewTheme::Manuscript => vec![
            (MANUSCRIPT_FACE_FAMILY, "normal", "400"),
            (MANUSCRIPT_FACE_FAMILY, "italic", "400"),
            (MANUSCRIPT_FACE_FAMILY, "normal", "700"),
            (MANUSCRIPT_FACE_FAMILY, "italic", "700"),
        ],
    }
}

/// The `font-weight` range every Source face declares: each file is its family's variable font,
/// whose `wght` axis spans this range.
const SOURCE_FACE_WEIGHTS: &str = "200 900";

/// The family Manuscript sets every element in, the editor's default face.
const MANUSCRIPT_FACE_FAMILY: &str = "iA Writer Mono S";

/// The family of the bundled math face, whose rule declares neither a style nor a weight.
const MATH_FACE_FAMILY: &str = "Latin Modern Math";

/// One `@font-face` rule's `font-family` (quotes stripped), `font-style` and `font-weight`
/// descriptors, `None` where the rule declares none.
type FaceKey = (Option<String>, Option<String>, Option<String>);

/// Every `@font-face` rule in `css` as its [`FaceKey`] and its payload, the text between
/// `base64,` and the closing `')`, in document order.
///
/// A rule ends at its first `}` and a descriptor at the next `;`, which holds because the
/// standard base64 alphabet has no `}`, `;` or `:`. The `src` descriptor's own `;`, inside
/// `data:font/woff2;base64,`, splits it into pieces this scan ignores.
fn font_face_rules(css: &str) -> Vec<(FaceKey, String)> {
    const OPEN: &str = "@font-face{";
    let mut rules = Vec::new();
    let mut rest = css;
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len()..];
        let close = after
            .find('}')
            .unwrap_or_else(|| panic!("an `@font-face` rule at byte {at} is never closed"));
        let body = &after[..close];
        rest = &after[close + 1..];

        let (mut family, mut style, mut weight) = (None, None, None);
        for decl in body.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match prop.trim() {
                "font-family" => family = Some(value.trim_matches(['\'', '"']).to_string()),
                "font-style" => style = Some(value.to_string()),
                "font-weight" => weight = Some(value.to_string()),
                _ => {}
            }
        }
        let payload = body
            .split_once("base64,")
            .and_then(|(_, tail)| tail.split_once("')"))
            .map(|(payload, _)| payload.to_string())
            .unwrap_or_default();
        rules.push(((family, style, weight), payload));
    }
    rules
}

/// The [`FaceKey`]s of `keys` not matched one for one in `other`: what `keys` holds more of.
fn face_keys_beyond(keys: &[FaceKey], other: &[FaceKey]) -> Vec<FaceKey> {
    let mut unmatched = other.to_vec();
    let mut beyond = Vec::new();
    for key in keys {
        match unmatched.iter().position(|k| k == key) {
            Some(at) => {
                unmatched.swap_remove(at);
            }
            None => beyond.push(key.clone()),
        }
    }
    beyond
}

/// Each theme's rendered head inlines one `@font-face` per face of the families it sets and no
/// other, as [`theme_text_faces`] lists them, and the math face, which declares neither a style
/// nor a weight.
///
/// A multiset, so a doubled rule, a rule for a face that no longer ships and a face whose
/// family, style or weight drifted each fail it, as well as a missing one.
#[test]
fn every_text_face_is_inlined_with_its_family_style_and_weights() {
    for theme in PreviewTheme::ALL {
        let html = render_html("# Title\n\ntext", theme);
        let found: Vec<FaceKey> = font_face_rules(style_block(&html))
            .into_iter()
            .map(|(key, _)| key)
            .collect();

        let mut expected: Vec<FaceKey> = theme_text_faces(theme)
            .into_iter()
            .map(|(family, style, weight)| {
                (
                    Some(family.to_string()),
                    Some(style.to_string()),
                    Some(weight.to_string()),
                )
            })
            .collect();
        expected.push((Some(MATH_FACE_FAMILY.to_string()), None, None));

        let missing = face_keys_beyond(&expected, &found);
        let extra = face_keys_beyond(&found, &expected);
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{theme:?}'s rendered head's `@font-face` rules, as (family, font-style, \
             font-weight), are not its faces one for one.\n  expected but absent: {missing:?}\n  \
             present but not expected: {extra:?}\n  every rule found, in order: {found:?}"
        );
    }
}

/// A bundled face's committed woff2: the [`FaceKey`] family, style and weight of the rule that
/// must inline it, the file's name and its bytes.
type FaceFile = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
    &'static [u8],
);

/// Each bundled face's committed woff2, read at compile time from the files the sidecars are made
/// from.
const INLINED_FACE_FILES: [FaceFile; 11] = [
    (
        "Source Serif 4",
        Some("normal"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-serif-4-roman.woff2",
        include_bytes!("../src/markdown/assets/source-serif-4-roman.woff2"),
    ),
    (
        "Source Serif 4",
        Some("italic"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-serif-4-italic.woff2",
        include_bytes!("../src/markdown/assets/source-serif-4-italic.woff2"),
    ),
    (
        "Source Sans 3",
        Some("normal"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-sans-3-upright.woff2",
        include_bytes!("../src/markdown/assets/source-sans-3-upright.woff2"),
    ),
    (
        "Source Sans 3",
        Some("italic"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-sans-3-italic.woff2",
        include_bytes!("../src/markdown/assets/source-sans-3-italic.woff2"),
    ),
    (
        "Source Code Pro",
        Some("normal"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-code-pro-upright.woff2",
        include_bytes!("../src/markdown/assets/source-code-pro-upright.woff2"),
    ),
    (
        "Source Code Pro",
        Some("italic"),
        Some(SOURCE_FACE_WEIGHTS),
        "source-code-pro-italic.woff2",
        include_bytes!("../src/markdown/assets/source-code-pro-italic.woff2"),
    ),
    (
        MANUSCRIPT_FACE_FAMILY,
        Some("normal"),
        Some("400"),
        "ia-writer-mono-s-regular.woff2",
        include_bytes!("../src/markdown/assets/ia-writer-mono-s-regular.woff2"),
    ),
    (
        MANUSCRIPT_FACE_FAMILY,
        Some("italic"),
        Some("400"),
        "ia-writer-mono-s-italic.woff2",
        include_bytes!("../src/markdown/assets/ia-writer-mono-s-italic.woff2"),
    ),
    (
        MANUSCRIPT_FACE_FAMILY,
        Some("normal"),
        Some("700"),
        "ia-writer-mono-s-bold.woff2",
        include_bytes!("../src/markdown/assets/ia-writer-mono-s-bold.woff2"),
    ),
    (
        MANUSCRIPT_FACE_FAMILY,
        Some("italic"),
        Some("700"),
        "ia-writer-mono-s-bold-italic.woff2",
        include_bytes!("../src/markdown/assets/ia-writer-mono-s-bold-italic.woff2"),
    ),
    (
        MATH_FACE_FAMILY,
        None,
        None,
        "latinmodern-math.woff2",
        include_bytes!("../src/markdown/assets/latinmodern-math.woff2"),
    ),
];

/// `bytes` in the standard base64 alphabet with `=` padding and no line breaks, the form of a
/// `.woff2.b64` sidecar. The test's own, since the crate has no base64 dependency.
fn standard_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let triple = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        for sextet in 0..4 {
            if sextet <= chunk.len() {
                out.push(char::from(
                    ALPHABET[((triple >> (18 - 6 * sextet)) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Each inlined payload, in every theme's head, is the base64 of its face's committed woff2,
/// which keeps every `.woff2.b64` sidecar in step with the file it is made from.
///
/// A payload that is another listed file's encoding says which file the rule took; one that is
/// none of them, a sidecar made from some other file or edited by hand.
#[test]
fn every_inlined_face_is_its_committed_woff2() {
    assert_eq!(
        (
            standard_base64(b"Man"),
            standard_base64(b"Ma"),
            standard_base64(b"M")
        ),
        ("TWFu".to_string(), "TWE=".to_string(), "TQ==".to_string()),
        "fixture sanity: the test's encoder must give RFC 4648's standard encodings with padding"
    );

    let encodings: Vec<(&str, String)> = INLINED_FACE_FILES
        .iter()
        .map(|&(_, _, _, file, bytes)| (file, standard_base64(bytes)))
        .collect();

    let mut mismatches: Vec<String> = Vec::new();
    for theme in PreviewTheme::ALL {
        let html = render_html("# Title\n\ntext", theme);
        let rules = font_face_rules(style_block(&html));
        let faces = theme_text_faces(theme);
        let carried = |family: &str, style: Option<&str>, weight: Option<&str>| {
            family == MATH_FACE_FAMILY
                || faces
                    .iter()
                    .any(|&(f, s, w)| f == family && Some(s) == style && Some(w) == weight)
        };
        for (&(family, style, weight, file, _), (_, expected)) in
            INLINED_FACE_FILES.iter().zip(&encodings)
        {
            if !carried(family, style, weight) {
                continue;
            }
            let matching: Vec<&String> = rules
                .iter()
                .filter(|((f, s, w), _)| {
                    f.as_deref() == Some(family) && s.as_deref() == style && w.as_deref() == weight
                })
                .map(|(_, payload)| payload)
                .collect();
            let [payload] = matching.as_slice() else {
                panic!(
                    "{} `@font-face` rules of {theme:?}'s head declare family `{family}`, style \
                     {style:?} and weight {weight:?}, where exactly one must inline `{file}`; \
                     `every_text_face_is_inlined_with_its_family_style_and_weights` lists the \
                     rules",
                    matching.len()
                );
            };
            if *payload == expected {
                continue;
            }
            let first_difference = payload
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(payload.len().min(expected.len()));
            let other = encodings
                .iter()
                .find(|(_, encoding)| encoding == *payload)
                .map_or("none of the listed files", |(other, _)| *other);
            mismatches.push(format!(
                "{theme:?}'s `{family}` {style:?} {weight:?} rule's payload is {} bytes and the \
                 base64 of `{file}` is {}; they first differ at byte {first_difference}; the \
                 payload is the base64 of {other}",
                payload.len(),
                expected.len()
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "an inlined face is not its committed woff2:\n  - {}",
        mismatches.join("\n  - ")
    );
}

/// Manuscript's first-line indent is the token `--wolf-indent`, declared on the body as a whole
/// number of `ch`, the cells of the editor's face, and a paragraph after another takes it, as
/// specs/markdown-stylesheet.md#manuscript says.
///
/// It reads Manuscript's own sheet, the part of its CSS after Traditional's, which has no
/// `@media` for [`rule_decls`] to stumble on.
#[test]
fn manuscript_indents_by_a_named_whole_number_of_cells() {
    let traditional = theme_css(PreviewTheme::Traditional);
    let manuscript = theme_css(PreviewTheme::Manuscript);
    let own = manuscript.strip_prefix(traditional).unwrap_or_else(|| {
        panic!(
            "premise: Manuscript's CSS, {} bytes, must open with Traditional's, {} bytes, so its \
             own sheet is what follows",
            manuscript.len(),
            traditional.len()
        )
    });

    let body = rule_decls(own, "body.wolf-markdown");
    let token = body.get("--wolf-indent").map_or("", String::as_str);
    let cells = token
        .strip_suffix("ch")
        .and_then(|n| n.trim().parse::<u32>().ok());
    assert!(
        cells.is_some_and(|n| n >= 1),
        "Manuscript's `body.wolf-markdown` must declare `--wolf-indent` as a whole number of `ch`, \
         at least 1, so that an indented line starts on a column of the editor's grid; it reads \
         `{token}` (empty when the sheet declares none), which parses to {cells:?} whole cells"
    );

    let follower = rule_decls(own, "p.wolf-follows-p");
    assert_eq!(
        follower.get("text-indent").map(String::as_str),
        Some("var(--wolf-indent)"),
        "Manuscript's `p.wolf-follows-p` must take its `text-indent` from the `--wolf-indent` \
         token, so the named whole-cell indent is the one a paragraph gets; its declarations are \
         {follower:?}"
    );
}

/// The body is set in Source Serif 4 over a serif fallback, wraps with `text-wrap: pretty` and
/// turns font smoothing off, headings are in Source Sans 3 at weight 600, and code in Source Code
/// Pro ahead of a monospace stack, as specs/markdown-stylesheet.md#faces says.
#[test]
fn body_headings_and_code_are_set_in_the_source_families() {
    let css = rendered_stylesheet();

    let body = rule_decls(&css, "body.wolf-markdown");
    let body_family = body.get("font-family").map_or("", String::as_str);
    assert!(
        body_family.starts_with("\"Source Serif 4\""),
        "`body.wolf-markdown`'s `font-family` must open with \"Source Serif 4\"; it is \
         `{body_family}` (empty when the rule declares none)"
    );
    assert_eq!(
        body_family.rsplit(',').next().map(str::trim),
        Some("serif"),
        "`body.wolf-markdown`'s `font-family` must end in the generic `serif`; it is \
         `{body_family}`"
    );
    assert_eq!(
        body.get("text-wrap").map(String::as_str),
        Some("pretty"),
        "`body.wolf-markdown` must declare `text-wrap: pretty`; its declarations are {body:?}"
    );
    assert_eq!(
        body.get("-webkit-font-smoothing").map(String::as_str),
        Some("antialiased"),
        "`body.wolf-markdown` must declare `-webkit-font-smoothing: antialiased`, or WebKit on \
         macOS thickens the preview's text past the grid panes' weight; its declarations are \
         {body:?}"
    );

    for &(heading, _, _) in HEADING_SCALE {
        let decls = rule_decls(&css, heading);
        let family = decls.get("font-family").map_or("", String::as_str);
        assert!(
            family.starts_with("\"Source Sans 3\""),
            "`{heading}`'s `font-family` must open with \"Source Sans 3\"; it is `{family}` \
             (empty when no rule for it declares one)"
        );
        assert_eq!(
            decls.get("font-weight").map(String::as_str),
            Some("600"),
            "`{heading}` must keep `font-weight: 600`; its declarations are {decls:?}"
        );
    }

    // The full selector, as the inline-code leading test queries it: `pre` takes its face from
    // the `code` element it holds.
    let code = rule_decls(&css, "body.wolf-markdown code");
    let code_family = code.get("font-family").map_or("", String::as_str);
    assert!(
        code_family.starts_with("\"Source Code Pro\""),
        "`body.wolf-markdown code`'s `font-family` must open with \"Source Code Pro\"; it is \
         `{code_family}`"
    );
    assert!(
        code_family
            .split(',')
            .any(|entry| entry.trim() == "monospace"),
        "`body.wolf-markdown code`'s `font-family` must keep the generic `monospace` as a \
         fallback; it is `{code_family}`"
    );
}

/// A document holding every kind of block a paragraph can sit beside, each paragraph the same
/// word so that only the classes tell them apart: a heading, a paragraph of
/// [`HARD_WRAPPED_LINES`] source lines, a tight list (which holds no paragraph), a code block,
/// a quote of two paragraphs, a rule, and a loose list item of two paragraphs.
const PARAGRAPH_CLASS_SOURCE: &str = "lima\n\n#### oscar\n\nlima\n\n\
    lima\nlima\nlima\nlima\nlima\nlima\nlima\n\n\
    - mike\n\nlima\n\n~~~\nzulu\n~~~\n\nlima\n\n> quebec\n>\n> romeo\n\nlima\n\n---\n\n\
    lima\n\nlima\n\n- sierra\n\n  tango\n";

/// The source lines of [`PARAGRAPH_CLASS_SOURCE`]'s hard-wrapped paragraph, each of which puts a
/// marker before it: more than a sibling-selector list of six marker steps, such as
/// `p + .wolf-src + p` taken to six, would skip.
const HARD_WRAPPED_LINES: usize = 7;

/// The class sets of [`PARAGRAPH_CLASS_SOURCE`]'s paragraphs in document order, nested ones
/// included, each labelled for the failure message.
const PARAGRAPH_CLASSES: [(&str, &[&str]); 12] = [
    ("P0, first in the document, before the heading", &[]),
    ("A, after the heading, before B", &["wolf-precedes-p"]),
    (
        "B, hard-wrapped, after A, before the list",
        &["wolf-follows-p"],
    ),
    ("C, after the tight list, before the code block", &[]),
    ("D, after the code block, before the quote", &[]),
    ("Q1, first in the quote", &["wolf-precedes-p"]),
    ("Q2, second in the quote", &["wolf-follows-p"]),
    ("E, after the quote, before the rule", &[]),
    ("F, after the rule, before G", &["wolf-precedes-p"]),
    ("G, after F, before the loose list", &["wolf-follows-p"]),
    ("S, first in the loose item", &["wolf-precedes-p"]),
    ("U, second in the loose item", &["wolf-follows-p"]),
];

/// The byte offsets of every paragraph start tag in `body`, `<p>` or `<p …>`, never `<pre`.
fn paragraph_start_tags(body: &str) -> Vec<usize> {
    body.match_indices("<p")
        .filter(|&(at, _)| matches!(body.as_bytes().get(at + 2), Some(b'>' | b' ')))
        .map(|(at, _)| at)
        .collect()
}

/// In a document with no scene break, the renderer opens each paragraph with `wolf-precedes-p`
/// when the sibling block after it is a paragraph and `wolf-follows-p` when the one before it is,
/// inside quotes and list items too, however many position markers sit between the two
/// (specs/markdown-stylesheet.md#paragraphs). `markdown_scene_breaks.rs` covers the classes beside
/// a scene break.
#[test]
fn paragraphs_are_classed_by_the_blocks_beside_them() {
    let html = render_html(PARAGRAPH_CLASS_SOURCE, PreviewTheme::Traditional);
    let body_at = html
        .find("<body")
        .unwrap_or_else(|| panic!("the rendered document has no `<body` tag"));
    let body = &html[body_at..];
    let starts = paragraph_start_tags(body);
    assert_eq!(
        starts.len(),
        PARAGRAPH_CLASSES.len(),
        "fixture sanity: the source must render {} paragraphs, nested ones included; it \
         rendered {}. Body: {body}",
        PARAGRAPH_CLASSES.len(),
        starts.len()
    );

    let a_close = starts[1]
        + body[starts[1]..]
            .find("</p>")
            .unwrap_or_else(|| panic!("paragraph A is never closed. Body: {body}"));
    let markers_before_b = body[a_close..starts[2]]
        .matches("class=\"wolf-src\"")
        .count();
    assert!(
        markers_before_b >= HARD_WRAPPED_LINES,
        "fixture sanity: {markers_before_b} `wolf-src` markers sit between A's `</p>` and B's \
         start tag, fewer than B's {HARD_WRAPPED_LINES} source lines. Body: {body}"
    );

    let found: Vec<Vec<String>> = starts
        .iter()
        .map(|&at| {
            let close = body[at..].find('>').map_or(body.len(), |gt| at + gt + 1);
            let mut classes = tag_classes(&body[at..close]);
            classes.sort();
            classes
        })
        .collect();
    let wrong: Vec<String> = PARAGRAPH_CLASSES
        .iter()
        .zip(&found)
        .filter(|((_, expected), found)| *expected != found.as_slice())
        .map(|((label, expected), found)| {
            format!("{label}: expected {expected:?}, found {found:?}")
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "paragraphs carry the wrong classes:\n  - {}\nBody: {body}",
        wrong.join("\n  - ")
    );
}

/// The paragraph rule's declarations, and the margins they win on the rendered paragraphs of a
/// document with no scene break: a follower is indented 1.5em, a plain paragraph is not, and only
/// a paragraph followed by another loses its bottom margin. `markdown_scene_breaks.rs` covers the
/// classes beside a scene break.
#[test]
fn the_paragraph_rule_indents_a_follower_and_closes_the_gap_before_it() {
    let html = render_html(
        "lima\n\n#### oscar\n\nlima\n\nlima\n\n#### papa\n",
        PreviewTheme::Traditional,
    );
    let css = style_block(&html).to_string();
    let follower = rule_decls(&css, "p.wolf-follows-p");
    assert_eq!(
        follower.get("text-indent").map(String::as_str),
        Some("1.5em"),
        "`body.wolf-markdown p.wolf-follows-p` must declare `text-indent: 1.5em`; its \
         declarations are {follower:?} (empty when no such rule exists)"
    );
    let plain = rule_decls(&css, "p");
    assert!(
        !plain.contains_key("text-indent"),
        "`body.wolf-markdown p` must declare no `text-indent`, which would indent every \
         paragraph; its declarations are {plain:?}"
    );

    let children = body_children(&html);
    let paragraphs: Vec<usize> = children
        .iter()
        .enumerate()
        .filter(|(_, child)| child.tag == "p")
        .map(|(idx, _)| idx)
        .collect();
    let classes: Vec<&Vec<String>> = paragraphs.iter().map(|&i| &children[i].classes).collect();
    let [first, second, third] = paragraphs.as_slice() else {
        panic!(
            "fixture sanity: the source must render three top-level paragraphs; it rendered \
             [{}]",
            describe(&children)
        );
    };

    for (idx, top, want, which) in [
        (
            *first,
            false,
            24,
            "the first paragraph's `margin-bottom`, before a heading",
        ),
        (
            *second,
            false,
            0,
            "the second paragraph's `margin-bottom`, before a paragraph",
        ),
        (
            *third,
            false,
            24,
            "the third paragraph's `margin-bottom`, before a heading",
        ),
        (
            *third,
            true,
            0,
            "the third paragraph's `margin-top`, after a paragraph",
        ),
    ] {
        let (winner, unsupported) = winning_margin(&css, &children, idx, top);
        let won = winner.as_ref().and_then(|(_, value)| px(value));
        assert_eq!(
            won,
            Some(want),
            "{which} must resolve to {want}px; the winning rule and value are {winner:?} \
             (`None` when no rule sets it). The paragraphs' classes are {classes:?}; \
             unevaluated selectors: {unsupported:?}"
        );
    }
}

/// The scene-marker rule's declaration, and the margins rendered paragraphs win beside a marker:
/// it is centred, with one line of space above it after a paragraph and one below it, and the
/// paragraphs either side gain no margin of their own (specs/markdown-stylesheet.md#scene-breaks).
#[test]
fn the_scene_marker_rule_centres_it_between_two_lines() {
    let html = render_html("lima\n\n⁂\n\nlima\n", PreviewTheme::Traditional);
    let css = style_block(&html).to_string();
    let marker_rule = rule_decls(&css, "p.wolf-scene-marker");
    assert_eq!(
        marker_rule.get("text-align").map(String::as_str),
        Some("center"),
        "`body.wolf-markdown p.wolf-scene-marker` must declare `text-align: center`; its \
         declarations are {marker_rule:?} (empty when no such rule exists)"
    );

    let children = body_children(&html);
    let paragraphs: Vec<usize> = children
        .iter()
        .enumerate()
        .filter(|(_, child)| child.tag == "p")
        .map(|(idx, _)| idx)
        .collect();
    let classes: Vec<&Vec<String>> = paragraphs.iter().map(|&i| &children[i].classes).collect();
    let [before, marker, after] = paragraphs.as_slice() else {
        panic!(
            "fixture sanity: the source must render three top-level paragraphs; it rendered [{}]",
            describe(&children)
        );
    };
    assert!(
        children[*marker]
            .classes
            .iter()
            .any(|c| c == "wolf-scene-marker"),
        "the middle paragraph, `⁂`, must carry `wolf-scene-marker`, or the centring rule never \
         reaches it; the paragraphs' classes are {classes:?}"
    );

    for (idx, top, want, which) in [
        (
            *before,
            false,
            24,
            "the paragraph before the marker's `margin-bottom`",
        ),
        (*marker, true, 0, "the marker's `margin-top`"),
        (*marker, false, 24, "the marker's `margin-bottom`"),
        (
            *after,
            true,
            0,
            "the paragraph after the marker's `margin-top`",
        ),
    ] {
        let (winner, unsupported) = winning_margin(&css, &children, idx, top);
        let won = winner.as_ref().and_then(|(_, value)| px(value));
        assert_eq!(
            won,
            Some(want),
            "{which} must resolve to {want}px; the winning rule and value are {winner:?} \
             (`None` when no rule sets it). The paragraphs' classes are {classes:?}; \
             unevaluated selectors: {unsupported:?}"
        );
    }
}

// --- Bundled-font licence notices in the document head ---
// Phrases are local literals: importing them from `wolf_core::licenses` would assert x == x.

/// Source Serif 4's distinctive phrase, from its own copyright line.
///
/// Every phrase below comes from a copyright line rather than from shared licence
/// boilerplate: several of the texts are the same licence, so a boilerplate phrase
/// would be present whichever texts were emitted and could not tell a complete block
/// from a partial one.
const LICENCE_PHRASE_SOURCE_SERIF: &str = "Copyright 2014 - 2023 Adobe";
/// Source Sans 3's distinctive phrase, from its copyright line.
const LICENCE_PHRASE_SOURCE_SANS: &str = "Copyright 2010-2022 Adobe";
/// Source Code Pro's distinctive phrase, from its copyright line. It runs on to the
/// ASCII-quoted `'Source'`, because up to the name it also matches Source Serif 4's
/// line, which quotes the name in curly quotes.
const LICENCE_PHRASE_SOURCE_CODE: &str =
    "2023 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'";
/// Latin Modern Math's distinctive phrase. Shaped unlike the others because
/// the GUST file carries no copyright line — this is the only line naming the
/// rights holder.
const LICENCE_PHRASE_LATIN_MODERN: &str = "GUST is the Polish TeX Users Group";
/// JetBrains Mono's distinctive phrase, from its copyright line.
const LICENCE_PHRASE_JETBRAINS: &str = "The JetBrains Mono Project Authors";
/// iA Writer Mono S's distinctive phrase. It deliberately omits the copyright
/// glyph and the quoted reserved font name: a literal that has to match bytes
/// exactly is safer with no non-ASCII character and no escaped quote in it.
const LICENCE_PHRASE_IA_WRITER: &str = "Information Architects Inc.";
/// Symbols Nerd Font Mono's distinctive phrase, from the Nerd Fonts project's MIT
/// copyright line.
const LICENCE_PHRASE_NERD_FONTS: &str = "Ryan L McIntyre";

/// Each bundled font paired with the phrase that identifies its licence text, so a
/// failure message names which font lost its attribution.
const LICENCE_PHRASES: [(&str, &str); 7] = [
    ("Source Serif 4", LICENCE_PHRASE_SOURCE_SERIF),
    ("Source Sans 3", LICENCE_PHRASE_SOURCE_SANS),
    ("Source Code Pro", LICENCE_PHRASE_SOURCE_CODE),
    ("Latin Modern Math", LICENCE_PHRASE_LATIN_MODERN),
    ("JetBrains Mono", LICENCE_PHRASE_JETBRAINS),
    ("iA Writer Mono S", LICENCE_PHRASE_IA_WRITER),
    ("Symbols Nerd Font Mono", LICENCE_PHRASE_NERD_FONTS),
];

#[test]
fn every_bundled_font_licence_ships_in_the_rendered_document() {
    // A licence-compliance obligation: the preview faces embed as base64 `@font-face` payloads and
    // the others ship as editor or icon faces in the same distribution.
    let html = render_html("# Hi\n\ntext", PreviewTheme::Traditional);

    for (font, phrase) in LICENCE_PHRASES {
        assert!(
            html.contains(phrase),
            "the rendered document does not contain {phrase:?}, the distinctive phrase \
             from {font}'s licence. Every phrase missing means the `{{licenses}}` \
             interpolation was dropped from `render_html_with_highlights`'s format \
             string; one missing means that font's row left `FONT_LICENSES` or its \
             `include_str!` was re-pointed. Either way a rendered preview — the \
             surface a reader actually sees — ships the font with no attribution."
        );
    }
}

#[test]
fn the_licence_notices_sit_in_the_document_head() {
    // Head placement is load-bearing: a new body child would take `:last-child` from the real last
    // block, and the compile-time notices keep the head byte-identical on every render.
    let html = render_html("# Hi\n\ntext", PreviewTheme::Traditional);

    let body_at = html.find("<body").unwrap_or_else(|| {
        panic!("the rendered document has no `<body` tag at all");
    });

    for (font, phrase) in LICENCE_PHRASES {
        let first = html.find(phrase).unwrap_or_else(|| {
            panic!(
                "the rendered document does not contain {phrase:?} ({font}) anywhere, so its \
                 PLACEMENT cannot be judged. Read \
                 `every_bundled_font_licence_ships_in_the_rendered_document` first — it fails for \
                 the same reason and explains it."
            )
        });
        assert!(
            first < body_at,
            "{font}'s licence phrase {phrase:?} first appears at byte {first}, after `<body` at \
             byte {body_at}. The notices must sit in the `<head>`: inside `<body>` they take \
             `:last-child` (or, prepended, the first-block selector) and silently strip the \
             margin reset off the document's real last block."
        );

        // The discriminating negative: a block emitted in BOTH places would satisfy
        // the check above while still breaking the body's margin resets.
        let last = html.rfind(phrase).unwrap_or(first);
        assert!(
            last < body_at,
            "{font}'s licence phrase {phrase:?} also appears at byte {last}, after `<body` at byte \
             {body_at}. A second copy inside the body is exactly as damaging to `base.css`'s \
             first/last-block selectors as moving it there would be."
        );
    }
}

// --- The content security policy in the document head (specs/preview-trust.md) ---

/// A document carrying each hostile construct a previewed file may hold, one block
/// each: an inline script, a handler attribute, a meta refresh, a form, and a script
/// smuggled through math's `\text{}`.
const HOSTILE_SOURCE: &str = "# Hostile\n\n\
    <script>document.title = 'ran';</script>\n\n\
    <img src=\"missing.png\" onerror=\"document.title = 'ran'\">\n\n\
    <meta http-equiv=\"refresh\" content=\"0;url=https://example.invalid/\">\n\n\
    <form action=\"https://example.invalid/\"><button>go</button></form>\n\n\
    Math $\\text{<script>document.title = 'ran'</script>}$ here.\n";

/// The hostile meta refresh exactly as [`HOSTILE_SOURCE`] writes it.
const HOSTILE_REFRESH: &str =
    "<meta http-equiv=\"refresh\" content=\"0;url=https://example.invalid/\">";

/// What the head must open with: the charset, then the policy meta.
const POLICY_HEAD_PREFIX: &str = "<!doctype html><html><head><meta charset=\"utf-8\">\
    <meta http-equiv=\"Content-Security-Policy\" content=\"";

/// The text of `html` through its first `</head>`, inclusive.
fn document_head(html: &str) -> &str {
    let end = html.find("</head>").unwrap_or_else(|| {
        panic!("the rendered document has no `</head>`, so it has no head to judge")
    });
    &html[..end + "</head>".len()]
}

/// The policy's directives as `(name, sources)`, sorted by name, from the `content`
/// of the head's policy meta, split on `;` and whitespace.
fn policy_directives(head: &str) -> Vec<(String, Vec<String>)> {
    let rest = head.strip_prefix(POLICY_HEAD_PREFIX).unwrap_or_else(|| {
        panic!(
            "the head does not open with the charset and then the policy meta \
             ({POLICY_HEAD_PREFIX:?}). No policy meta means a previewed document's script, \
             frames and forms are refused by nothing in the page; a meta after other head \
             content means it is no longer the first thing the head says: {}",
            shown_head(head)
        )
    });
    let value = &rest[..rest.find('"').unwrap_or_else(|| {
        panic!(
            "the policy meta's `content` attribute is never closed: {}",
            shown_head(head)
        )
    })];
    let mut directives: Vec<(String, Vec<String>)> = value
        .split(';')
        .map(str::split_whitespace)
        .filter_map(|mut words| {
            let name = words.next()?.to_owned();
            Some((name, words.map(str::to_owned).collect()))
        })
        .collect();
    directives.sort();
    directives
}

#[test]
fn hostile_document_renders_with_the_policy_in_its_head() {
    let html = render_html(HOSTILE_SOURCE, PreviewTheme::Traditional);
    let head = document_head(&html);
    let shown = shown_head(head);

    assert!(
        head.starts_with(POLICY_HEAD_PREFIX),
        "the head must open with the charset and then the content security policy meta \
         ({POLICY_HEAD_PREFIX:?}). Without it every script, frame and form a previewed \
         document carries is refused by nothing in the page itself: {shown}"
    );

    let directives = policy_directives(head);
    let script_src = directives
        .iter()
        .find(|(name, _)| name == "script-src")
        .map(|(_, sources)| sources.clone());
    let others: Vec<(String, Vec<String>)> = directives
        .iter()
        .filter(|(name, _)| name != "script-src")
        .cloned()
        .collect();
    let expected_others: Vec<(String, Vec<String>)> = [
        ("base-uri", "'none'"),
        ("font-src", "data:"),
        ("form-action", "'none'"),
        ("frame-src", "'none'"),
        ("object-src", "'none'"),
        ("style-src", "'unsafe-inline'"),
    ]
    .iter()
    .map(|(name, source)| ((*name).to_owned(), vec![(*source).to_owned()]))
    .collect();
    assert_eq!(
        others, expected_others,
        "the policy's directives other than `script-src` must be exactly these, each with \
         its one source. A missing directive leaves that kind of load unrestricted; a \
         widened source (`*`, `'self'`, `'unsafe-inline'` for fonts) admits what a \
         document embeds; an extra directive such as `default-src` would block the \
         document's own images. Policy: {directives:?}"
    );
    let script_src = script_src.unwrap_or_else(|| {
        panic!(
            "the policy has no `script-src`, and it sets no `default-src`, so it admits every \
             script a document carries: {directives:?}"
        )
    });
    assert_eq!(
        script_src,
        ["'none'"],
        "`script-src` must hold exactly one source, `'none'`, so that no document script runs. \
         Any other source admits a script, by its text (a hash, a nonce, `'unsafe-inline'`) \
         or by its origin (`'self'`, a host, a scheme): {script_src:?}"
    );

    let lower_head = head.to_ascii_lowercase();
    assert!(
        !lower_head.contains("<script") && !lower_head.contains("http-equiv=\"refresh\""),
        "the head must carry no `<script` and no meta refresh: the document's raw HTML \
         belongs in the body, and a head copy of it would be read before the policy \
         applies to anything: {shown}"
    );
    let body = &html[head.len()..];
    assert!(
        body.contains(HOSTILE_REFRESH),
        "the hostile meta refresh must still reach the body verbatim. If it does not, the \
         raw HTML never reached the page, so this test no longer shows the policy \
         standing in front of it; change the fixture, not the assertion: {body}"
    );
}

#[test]
fn rendered_head_is_identical_across_documents() {
    let hostile = render_html(HOSTILE_SOURCE, PreviewTheme::Traditional);
    let plain = render_html("# Title\n\nhello\n", PreviewTheme::Traditional);
    let (hostile_head, plain_head) = (document_head(&hostile), document_head(&plain));

    if let Some(at) = hostile_head
        .bytes()
        .zip(plain_head.bytes())
        .position(|(a, b)| a != b)
    {
        let from = at.saturating_sub(40);
        panic!(
            "the heads of two different documents differ at byte {at}: {:?} against {:?}. \
             The head must be a constant, because a front-end swaps only the body on an \
             edit (specs/preview.md#loading-a-page), so a head that varies with the document goes \
             stale in place",
            &hostile_head[from..(at + 40).min(hostile_head.len())],
            &plain_head[from..(at + 40).min(plain_head.len())],
        );
    }
    assert_eq!(
        hostile_head.len(),
        plain_head.len(),
        "the heads of two different documents agree up to the shorter one but differ in \
         length, so one head carries document-dependent text at its end"
    );
}
