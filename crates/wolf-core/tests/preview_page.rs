//! Tests of the page core composes for a Markdown preview: a head built once per theme, a body
//! rendered per change that carries none of it, and the root style on the `<html>` tag alone.
//!
//! Pure: no Neovim. A front-end swaps a pushed body into a page whose head it loaded earlier, so
//! a swap is sound only while every page of the theme shares one head, byte for byte, up to the
//! body tag.
//!
//! | ID | Test |
//! | --- | --- |
//! | H1 | [`the_head_is_built_once`] |
//! | H2 | [`the_root_style_lands_on_the_html_tag_alone`] |
//! | H3 | [`an_empty_style_adds_no_attribute_and_quotes_are_escaped`] |
//! | H4 | [`a_body_carries_none_of_the_head`] |
//! | H5 | [`two_bodies_share_one_head`] |

use wolf_core::markdown::{preview_head, preview_page, render_body, PreviewTheme};

/// The tag a page's body opens with.
const BODY_TAG: &str = "<body class=\"wolf-markdown\">";

/// A source whose body holds a heading and a paragraph.
const SOURCE: &str = "# Probe Heading\n\nOne paragraph.\n";

/// A root style of the shape a front-end sends, with nothing to escape.
const PLAIN_STYLE: &str = "box-sizing:border-box;padding:16px;max-width:800px";

/// The body of [`SOURCE`], rendered plain.
fn body() -> String {
    render_body(SOURCE, &[])
}

/// The page's prefix through [`BODY_TAG`]. Panics when the page has no such tag.
fn through_body_tag(page: &str) -> &str {
    let start = page.find(BODY_TAG).unwrap_or_else(|| {
        panic!(
            "the page must hold {BODY_TAG}; it starts {:?}",
            head_of(page)
        )
    });
    &page[..start + BODY_TAG.len()]
}

/// The first bytes of `page`, for a failure message.
fn head_of(page: &str) -> String {
    page.chars().take(160).collect()
}

/// H1.
#[test]
fn the_head_is_built_once() {
    let first = preview_head(PreviewTheme::Default);
    let second = preview_head(PreviewTheme::Default);
    assert!(
        first.starts_with("<head>") && first.ends_with("</head>"),
        "premise: preview_head is the whole <head>…</head> element; it starts {:?}",
        head_of(first)
    );
    assert!(
        std::ptr::eq(first, second),
        "two preview_head calls for one theme must answer the one string built once, but the \
         first is {} bytes at {:p} and the second {} bytes at {:p}: a head built per call",
        first.len(),
        first.as_ptr(),
        second.len(),
        second.as_ptr()
    );
}

/// H2.
#[test]
fn the_root_style_lands_on_the_html_tag_alone() {
    let body = body();
    let unstyled = preview_page(PreviewTheme::Default, &body, "");
    let styled = preview_page(PreviewTheme::Default, &body, PLAIN_STYLE);
    let expected = format!(
        "<!doctype html><html style=\"{PLAIN_STYLE}\">{}{BODY_TAG}{body}</body></html>",
        preview_head(PreviewTheme::Default)
    );
    assert!(
        styled == expected,
        "the styled page must be the doctype, <html carrying the style, the head, the body tag, \
         the body and the closing tags, and nothing else. The styled page starts {:?}; the \
         expected one starts {:?}. A style after the body tag overrides base.css's body box",
        head_of(&styled),
        head_of(&expected)
    );
    let head_at = |page: &str| {
        page.find("<head>")
            .unwrap_or_else(|| panic!("a page must hold <head>; it starts {:?}", head_of(page)))
    };
    assert!(
        styled[head_at(&styled)..] == unstyled[head_at(&unstyled)..],
        "from <head> on, the styled page must be byte-identical to the unstyled one; the styled \
         page is {} bytes and the unstyled {}",
        styled.len(),
        unstyled.len()
    );
}

/// H3.
#[test]
fn an_empty_style_adds_no_attribute_and_quotes_are_escaped() {
    let body = body();
    let unstyled = preview_page(PreviewTheme::Default, &body, "");
    assert!(
        unstyled.starts_with("<!doctype html><html><head>"),
        "an empty style must add no attribute to <html>; the page starts {:?}",
        head_of(&unstyled)
    );
    let style = "font-family:\"A&B\"";
    let page = preview_page(PreviewTheme::Default, &body, style);
    let tag = "<!doctype html><html style=\"font-family:&quot;A&amp;B&quot;\"><head>";
    assert!(
        page.starts_with(tag),
        "the style {style:?} must reach the attribute with `&` as &amp; and `\"` as &quot;, as \
         {tag:?}; the page starts {:?}. A raw `\"` ends the attribute early",
        head_of(&page)
    );
}

/// H4.
#[test]
fn a_body_carries_none_of_the_head() {
    let body = body();
    assert!(
        body.contains("Probe Heading") && body.contains("id=\"wl-1-0\""),
        "premise: the body holds the source's heading and its first line's marker; the body is \
         {body:?}"
    );
    for piece in [
        "<html",
        "<head",
        "<style",
        "@font-face",
        "Content-Security-Policy",
        "<body",
    ] {
        assert!(
            !body.contains(piece),
            "render_body's output must carry none of the page around it, but it holds {piece:?}: \
             a body swapped into a loaded page would nest a second document. The body starts {:?}",
            head_of(&body)
        );
    }
    let page = preview_page(PreviewTheme::Default, &body, "");
    let wrapped = format!("{BODY_TAG}{body}</body></html>");
    assert!(
        page.ends_with(&wrapped),
        "the page must end with the body tag, the body verbatim and the closing tags; the page \
         is {} bytes and the body {}",
        page.len(),
        body.len()
    );
}

/// H5.
#[test]
fn two_bodies_share_one_head() {
    let short = render_body("# One\n", &[]);
    let long = render_body(
        "# Two\n\nA longer paragraph than the first page has.\n",
        &[],
    );
    assert_ne!(
        short.len(),
        long.len(),
        "premise: the two bodies differ in length"
    );
    let short_page = preview_page(PreviewTheme::Default, &short, "");
    let long_page = preview_page(PreviewTheme::Default, &long, "");
    let short_prefix = through_body_tag(&short_page);
    let long_prefix = through_body_tag(&long_page);
    assert!(
        short_prefix == long_prefix,
        "two pages of one theme must share every byte through {BODY_TAG}, or a body swapped into \
         the loaded page lands under a head that is not the one it was rendered for; the \
         prefixes are {} and {} bytes long",
        short_prefix.len(),
        long_prefix.len()
    );
    let expected = format!(
        "<!doctype html><html>{}{BODY_TAG}",
        preview_head(PreviewTheme::Default)
    );
    assert!(
        short_prefix == expected,
        "the shared prefix must be the doctype, <html>, preview_head and the body tag; it is {} \
         bytes where that is {}",
        short_prefix.len(),
        expected.len()
    );
}
