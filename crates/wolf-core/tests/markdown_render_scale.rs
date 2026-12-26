//! Headless tests that the Markdown renderer's cost grows linearly with a long line and a long
//! code block, while its output stays exactly what it is at small sizes.
//!
//! Each pair pins the exact output at a small size, then renders a large input of the same shape
//! within [`RENDER_TIME_BOUND`] and compares it to the same formula: a line holding an inline
//! base64 image, whose per-stride markers walk the whole line, and a long highlighted code block,
//! whose rows each take their own spans. Only the public render surface is used, and the marker
//! stride is a local literal, as in `markdown_render.rs`.
//!
//! The large cases print their render time on stderr even on a pass.
//!
//! ## Premises
//!
//! - pulldown-cmark puts no length limit on an inline link destination, and its `escape_href`
//!   passes the payload's letters, digits and `:/;,` unchanged, so the image's `src` is the
//!   source's destination byte for byte.
//! - The per-stride markers of a line holding an image sit after the `<img … />` and before the
//!   paragraph's `</p>`: the image's alt text is a region no marker enters. [`expected_image_body`]
//!   is checked against the renderer at the small size by
//!   [`an_inline_image_line_renders_its_markers_after_the_image`].
//! - A column-zero marker of a line inside a fenced block sits before the block's `<pre`, so the
//!   `<pre>` region holds the block alone.

use std::io::Write as _;
use std::time::{Duration, Instant};

use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::unit_key;
use wolf_core::{BlockHighlight, HighlightSpan, HighlightStyle, PreviewTheme};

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

/// The per-stride marker column, re-declared as a literal so that a change of the source's
/// stride fails these tests rather than moving their expectations with it.
const COLUMN_STRIDE: u32 = 100;

/// The source text before an inline image's base64 payload.
const IMAGE_PREFIX: &str = "![x](data:image/png;base64,";

/// A payload that gives the image line about ten stride markers.
const SMALL_IMAGE_PAYLOAD: usize = 1_050;

/// A payload that makes a per-marker walk from the line start cost far more than one walk of the
/// line.
const LARGE_IMAGE_PAYLOAD: usize = 600_000;

/// The rows of the long highlighted block, one span each.
const LARGE_BLOCK_ROWS: usize = 100_000;

/// The longest a large render may take. It sits well above the render that walks each line and
/// each block's spans once, and well below the one that rewalks them per marker or per row, at
/// the unoptimized build both workers test. It is widened, never tightened.
const RENDER_TIME_BOUND: Duration = Duration::from_secs(3);

/// The characters the payload cycles through, each passed unchanged by `escape_href`.
const PAYLOAD_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// The colour of an even row's span in the long block.
const EVEN_ROW_COLOR: u32 = 0x0000_00aa;

/// The colour of an odd row's span in the long block.
const ODD_ROW_COLOR: u32 = 0x0000_bb00;

/// The marker span for hard line `line` (1-based) and character column `col`, as the preview's
/// scroll sync reads it.
fn marker_span(line: u32, col: u32) -> String {
    format!(
        "<span class=\"wolf-src\" id=\"wl-{line}-{col}\" data-line=\"{line}\" \
         data-col=\"{col}\"></span>"
    )
}

/// The inner HTML of the document's `<body class="wolf-markdown">`.
fn body_of(html: &str) -> &str {
    const OPEN: &str = "<body class=\"wolf-markdown\">";
    let start = html
        .find(OPEN)
        .unwrap_or_else(|| panic!("the document has no `{OPEN}`; it starts {:?}", head(html)))
        + OPEN.len();
    let end = html
        .rfind("</body>")
        .expect("the document has no `</body>`");
    &html[start..end]
}

/// The slice of `body` from its first `<pre` through the `</pre>` that follows it.
fn pre_region(body: &str) -> &str {
    let start = body
        .find("<pre")
        .unwrap_or_else(|| panic!("the body has no `<pre`; it starts {:?}", head(body)));
    let end = body[start..]
        .find("</pre>")
        .expect("the body's `<pre` has no `</pre>` after it")
        + start
        + "</pre>".len();
    &body[start..end]
}

/// The first 200 bytes of `text` at most, cut at a character boundary.
fn head(text: &str) -> &str {
    let mut end = text.len().min(200);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Panics, naming `what`, unless `actual` equals `expected`. The message shows the first
/// differing byte and a short window around it in each, never the whole strings.
fn assert_same_text(actual: &str, expected: &str, what: &str) {
    if actual == expected {
        return;
    }
    let at = actual
        .bytes()
        .zip(expected.bytes())
        .position(|(a, e)| a != e)
        .unwrap_or_else(|| actual.len().min(expected.len()));
    let window = |s: &str| -> String {
        let from = at.saturating_sub(80);
        let to = (at + 80).min(s.len());
        String::from_utf8_lossy(&s.as_bytes()[from..to]).into_owned()
    };
    panic!(
        "{what}: the rendered text ({} bytes) differs from the expected ({} bytes) first at byte \
         {at}.\n rendered around it: {:?}\n expected around it: {:?}",
        actual.len(),
        expected.len(),
        window(actual),
        window(expected),
    );
}

/// [`PAYLOAD_ALPHABET`] cycled to `len` characters.
fn payload(len: usize) -> String {
    PAYLOAD_ALPHABET.chars().cycle().take(len).collect()
}

/// The one-line source of an inline image whose base64 payload is `payload`.
fn image_source(payload: &str) -> String {
    format!("{IMAGE_PREFIX}{payload})")
}

/// The span that opens every body and declares the process's key
/// (specs/markdown-stylesheet.md#the-key).
fn key_span() -> String {
    format!(
        "<span class=\"wolf-src\" data-wolf-key=\"{}\"><wbr /></span>",
        unit_key()
    )
}

/// The body [`image_source`]`(payload)` renders to: the span that declares the key, the line's
/// column-zero marker, the paragraph holding the image, tagged as the one unit of line 1 with the
/// key, and then every stride marker below the line's character count.
fn expected_image_body(payload: &str) -> String {
    let line_chars = IMAGE_PREFIX.chars().count() + payload.chars().count() + 1;
    let mut body = key_span();
    body.push_str(&marker_span(1, 0));
    body.push_str(&format!(
        "<p data-wolf-unit=\"1-1 {}\"><img src=\"data:image/png;base64,",
        unit_key()
    ));
    body.push_str(payload);
    body.push_str("\" alt=\"x\" />");
    let stride = COLUMN_STRIDE as usize;
    for col in (stride..line_chars).step_by(stride) {
        body.push_str(&marker_span(1, col as u32));
    }
    body.push_str("</p>\n");
    body
}

/// A span on `row` over the byte columns `[start, end)`, coloured `color` with no emphasis.
fn span(row: u32, start: u32, end: u32, color: u32) -> HighlightSpan {
    HighlightSpan {
        row,
        start_col: start,
        end_col: end,
        style: HighlightStyle {
            color: Some(color),
            bold: false,
            italic: false,
            underline: false,
        },
    }
}

/// The colour [`a_long_highlighted_block_renders_within_the_bound`] gives row `row`.
fn row_color(row: usize) -> u32 {
    if row.is_multiple_of(2) {
        EVEN_ROW_COLOR
    } else {
        ODD_ROW_COLOR
    }
}

/// An image line short enough to render at any speed renders its stride markers after the
/// image, in column order, with the payload intact.
#[test]
fn an_inline_image_line_renders_its_markers_after_the_image() {
    let payload = payload(SMALL_IMAGE_PAYLOAD);
    let html = render_html(&image_source(&payload), PreviewTheme::Traditional);
    assert_same_text(
        body_of(&html),
        &expected_image_body(&payload),
        "the small image line's body must be the span declaring the key, its column-zero marker, \
         the paragraph with the image tagged as unit 1-1 with the key, and a marker at each \
         multiple of the stride below the line's length",
    );
}

/// A line holding a large inline image renders the same body as the small one's formula, within
/// [`RENDER_TIME_BOUND`].
#[test]
fn a_large_inline_image_line_renders_within_the_bound() {
    let payload = payload(LARGE_IMAGE_PAYLOAD);
    let source = image_source(&payload);

    let started = Instant::now();
    let html = render_html(&source, PreviewTheme::Traditional);
    let elapsed = started.elapsed();
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "rendering a {}-byte image line took {elapsed:?}",
        source.len()
    );

    assert_same_text(
        body_of(&html),
        &expected_image_body(&payload),
        "the large image line's body must follow the same formula as the small one's",
    );
    assert!(
        elapsed < RENDER_TIME_BOUND,
        "rendering the {}-byte image line took {elapsed:?}, not under the bound of \
         {RENDER_TIME_BOUND:?}; the output was right",
        source.len()
    );
}

/// A highlighted block, tagged as the unit of its five lines, renders each row's spans in column
/// order, whatever order they are listed in: of spans that overlap, the one starting first is
/// kept, and of two starting together, the one listed first. A span past its row's end is
/// clamped, and an empty span and one on a row past the text are dropped.
#[test]
fn highlighted_rows_render_exactly() {
    let src = "```text\nalpha beta\ngamma\ndelta epsilon\n```\n";
    let block = BlockHighlight {
        spans: vec![
            span(2, 6, 999, 0x0033_3333),
            span(0, 6, 10, 0x0022_2222),
            span(0, 0, 5, 0x0011_1111),
            span(0, 3, 8, 0x0044_4444),
            span(1, 0, 5, 0x0055_5555),
            span(1, 0, 3, 0x0066_6666),
            span(2, 0, 5, 0x0077_7777),
            span(9, 0, 4, 0x0088_8888),
            span(1, 2, 2, 0x0099_9999),
        ],
    };
    let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
    let expected = format!(
        "<pre data-wolf-unit=\"1-5 {}\"><code class=\"language-text\">\
        <span style=\"color:#111111;\">alpha</span> <span style=\"color:#222222;\">beta</span>\n\
        <span style=\"color:#555555;\">gamma</span>\n\
        <span style=\"color:#777777;\">delta</span> <span style=\"color:#333333;\">epsilon</span>\n\
        </code></pre>",
        unit_key()
    );
    assert_same_text(
        pre_region(body_of(&html)),
        &expected,
        "the block's `pre` must carry the tag of its unit, lines 1-5 with the key, and its rows \
         must hold \
         alpha and beta (the #444444 overlap skipped), gamma in the first-listed #555555 (not \
         #666666), delta and the clamped epsilon, and no #888888 or #999999",
    );
}

/// A long highlighted block, its spans listed last row first, renders every row's span in
/// place, tagged as the unit of its fences and rows, within [`RENDER_TIME_BOUND`].
#[test]
fn a_long_highlighted_block_renders_within_the_bound() {
    let mut src = String::from("```text\n");
    for _ in 0..LARGE_BLOCK_ROWS {
        src.push_str("word\n");
    }
    src.push_str("```\n");
    let spans = (0..LARGE_BLOCK_ROWS)
        .rev()
        .map(|row| span(row as u32, 0, 4, row_color(row)))
        .collect();
    let block = BlockHighlight { spans };

    let last_line = LARGE_BLOCK_ROWS + 2;
    let mut expected = format!(
        "<pre data-wolf-unit=\"1-{last_line} {}\"><code class=\"language-text\">",
        unit_key()
    );
    for row in 0..LARGE_BLOCK_ROWS {
        if row > 0 {
            expected.push('\n');
        }
        expected.push_str(&format!(
            "<span style=\"color:#{:06x};\">word</span>",
            row_color(row)
        ));
    }
    expected.push_str("\n</code></pre>");

    let started = Instant::now();
    let html = render_html_with_highlights(&src, PreviewTheme::Traditional, &[Some(block)]);
    let elapsed = started.elapsed();
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "rendering a {LARGE_BLOCK_ROWS}-row highlighted block took {elapsed:?}"
    );

    assert_same_text(
        pre_region(body_of(&html)),
        &expected,
        "the long block's `pre` must carry the tag of its unit, lines 1 through the closing \
         fence, and every row must render as its own span, in row order",
    );
    assert!(
        elapsed < RENDER_TIME_BOUND,
        "rendering the {LARGE_BLOCK_ROWS}-row highlighted block took {elapsed:?}, not under the \
         bound of {RENDER_TIME_BOUND:?}; the output was right"
    );
}
