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
//! | H6 | [`the_colour_properties_carry_each_colour_by_name`] |
//! | H7 | [`the_link_face_and_the_scheme_follow_the_colours`] |
//! | H9 | [`each_theme_carries_its_own_sheet_and_faces`] |
//! | H10 | [`a_theme_is_found_by_its_name_and_any_other_name_is_traditional`] |
//! | H11 | [`each_theme_has_a_display_name_and_the_layout_lists_every_theme`] |
//! | H12 | [`the_editor_cells_cross_to_manuscript_alone`] |
//! | H13 | [`each_head_carries_the_licence_notices_in_a_comment_before_its_style`] |
//! | H14 | [`each_underline_style_writes_its_keyword`] |
//! | H15 | [`a_page_is_zoomed_by_the_font_scale_but_in_manuscript`] |

use std::io::Write as _;

use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::{
    editor_cell_properties, page_zoom, preview_colour_properties, preview_head, preview_page,
    render_html, theme_css, BlockHighlight, PreviewTheme,
};
use wolf_core::{LinkFace, PaneLayout, PreviewColours, Rgb, UnderlineStyle, FONT_LICENSE_NOTICES};

/// [`wolf_core::markdown::render_body`] with the parts taken out: no test here is of the parts,
/// which `markdown_parts.rs` covers.
fn render_body(source: &str, code_highlights: &[Option<BlockHighlight>]) -> String {
    without_parts(&wolf_core::markdown::render_body(source, code_highlights))
}

/// The tag a page's body opens with.
const BODY_TAG: &str = "<body class=\"wolf-markdown\">";

/// A source whose body holds a heading and a paragraph.
const SOURCE: &str = "# Probe Heading\n\nOne paragraph.\n";

/// A root style of the shape a front-end sends, with nothing to escape.
const PLAIN_STYLE: &str = "box-sizing:border-box;padding:16px;max-width:800px";

/// Page colours each distinct from every other, with channels that need a leading zero and
/// channels with hex letters, and a link with no background, weight, style or strike of its own
/// and a solid underline in a colour other than its text's.
const COLOURS: PreviewColours = PreviewColours {
    text: rgb(0x01, 0x02, 0x0a),
    background: rgb(0x0b, 0x0c, 0x0d),
    headings: [
        rgb(0x10, 0x0a, 0x01),
        rgb(0x20, 0x0a, 0x02),
        rgb(0x30, 0x0a, 0x03),
        rgb(0x40, 0x0a, 0x04),
        rgb(0x50, 0x0a, 0x05),
        rgb(0x60, 0x0a, 0x06),
    ],
    link: LinkFace {
        text: rgb(0x0a, 0x70, 0x01),
        background: None,
        bold: false,
        italic: false,
        underline: UnderlineStyle::Solid,
        underline_colour: rgb(0x0a, 0x75, 0x0e),
        strikethrough: false,
    },
    code_text: rgb(0x0a, 0x80, 0x02),
    code_background: rgb(0x0a, 0x90, 0x03),
    block_background: rgb(0x0a, 0xa0, 0x04),
    quote: rgb(0x0a, 0xb0, 0x05),
    rule: rgb(0x0a, 0xc0, 0x06),
    header_background: rgb(0x0a, 0xd0, 0x07),
    search_text: rgb(0x0a, 0xe0, 0x08),
    search_background: rgb(0x0a, 0xe1, 0x09),
    current_text: rgb(0x0a, 0xe2, 0x0b),
    current_background: rgb(0x0a, 0xe3, 0x0c),
    dark: true,
};

/// [`COLOURS`]' properties, typed out: each property's value is the colour of the field
/// specs/markdown-stylesheet.md#colours maps it to.
const COLOURS_PROPERTIES: &str = "--wolf-normal-fg:#01020a;--wolf-normal-bg:#0b0c0d;\
     --wolf-h1:#100a01;--wolf-h2:#200a02;--wolf-h3:#300a03;--wolf-h4:#400a04;--wolf-h5:#500a05;\
     --wolf-h6:#600a06;--wolf-link:#0a7001;--wolf-link-bg:transparent;\
     --wolf-link-decoration-line:underline;--wolf-link-decoration-style:solid;\
     --wolf-link-decoration-color:#0a750e;--wolf-code-fg:#0a8002;--wolf-code-bg:#0a9003;\
     --wolf-pre-bg:#0aa004;--wolf-quote:#0ab005;--wolf-rule:#0ac006;\
     --wolf-th-bg:#0ad007;--wolf-search-fg:#0ae008;--wolf-search-bg:#0ae109;\
     --wolf-cur-search-fg:#0ae20b;--wolf-cur-search-bg:#0ae30c;--wolf-color-scheme:dark";

/// An [`Rgb`] of three channels.
const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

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

/// H1. Each theme's head is built once, and no two themes share one.
#[test]
fn the_head_is_built_once() {
    for theme in PreviewTheme::ALL {
        let first = preview_head(theme);
        let second = preview_head(theme);
        assert!(
            first.starts_with("<head>") && first.ends_with("</head>"),
            "premise: preview_head({theme:?}) is the whole <head>…</head> element; it starts {:?}",
            head_of(first)
        );
        assert!(
            std::ptr::eq(first, second),
            "two preview_head({theme:?}) calls must answer the one string built once, but the \
             first is {} bytes at {:p} and the second {} bytes at {:p}: a head built per call",
            first.len(),
            first.as_ptr(),
            second.len(),
            second.as_ptr()
        );
    }
    for (i, a) in PreviewTheme::ALL.into_iter().enumerate() {
        for b in PreviewTheme::ALL.into_iter().skip(i + 1) {
            let (head_a, head_b) = (preview_head(a), preview_head(b));
            assert!(
                head_a != head_b,
                "preview_head({a:?}) and preview_head({b:?}) must differ, each theme carrying its \
                 own sheet and faces, but both are the same {} bytes: one theme answers another's \
                 head, or both were built for one theme",
                head_a.len()
            );
        }
    }
}

/// H2.
#[test]
fn the_root_style_lands_on_the_html_tag_alone() {
    let body = body();
    let unstyled = preview_page(PreviewTheme::Traditional, &body, "");
    let styled = preview_page(PreviewTheme::Traditional, &body, PLAIN_STYLE);
    let expected = format!(
        "<!doctype html><html style=\"{PLAIN_STYLE}\">{}{BODY_TAG}{body}</body></html>",
        preview_head(PreviewTheme::Traditional)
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
    let unstyled = preview_page(PreviewTheme::Traditional, &body, "");
    assert!(
        unstyled.starts_with("<!doctype html><html><head>"),
        "an empty style must add no attribute to <html>; the page starts {:?}",
        head_of(&unstyled)
    );
    let style = "font-family:\"A&B\"";
    let page = preview_page(PreviewTheme::Traditional, &body, style);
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
    let page = preview_page(PreviewTheme::Traditional, &body, "");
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
    let short_page = preview_page(PreviewTheme::Traditional, &short, "");
    let long_page = preview_page(PreviewTheme::Traditional, &long, "");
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
        preview_head(PreviewTheme::Traditional)
    );
    assert!(
        short_prefix == expected,
        "the shared prefix must be the doctype, <html>, preview_head and the body tag; it is {} \
         bytes where that is {}",
        short_prefix.len(),
        expected.len()
    );
}

/// H6. The colours are written as exactly [`COLOURS_PROPERTIES`], in its order: a link neither
/// bold nor italic declares no weight or style, and one with no background `transparent`.
#[test]
fn the_colour_properties_carry_each_colour_by_name() {
    let properties = preview_colour_properties(&COLOURS);
    let got: Vec<&str> = properties.split(';').collect();
    let want: Vec<&str> = COLOURS_PROPERTIES.split(';').collect();
    let missing: Vec<&&str> = want.iter().filter(|d| !got.contains(d)).collect();
    let extra: Vec<&&str> = got.iter().filter(|d| !want.contains(d)).collect();
    assert!(
        properties == COLOURS_PROPERTIES,
        "the colours must be written as exactly the declarations on the right, `name:value` \
         joined by `;` with no spaces and no trailing `;`, each colour lowercase `#rrggbb`. \
         Left is what preview_colour_properties wrote; it lacks {missing:?} and adds {extra:?}, \
         and when both are empty the declarations are in another order.\n  left: \
         {properties}\n right: {COLOURS_PROPERTIES}"
    );
}

/// The declarations of `properties` that name `property`.
fn declared<'a>(properties: &'a str, property: &str) -> Vec<&'a str> {
    properties
        .split(';')
        .filter(|declaration| declaration.split_once(':').map(|(name, _)| name) == Some(property))
        .collect()
}

/// H7. A link with a background, bold, italic, struck through and with a wavy underline in a
/// colour of its own, on a light page, declares each, and no property of it declares H6's value.
#[test]
fn the_link_face_and_the_scheme_follow_the_colours() {
    let colours = PreviewColours {
        link: LinkFace {
            background: Some(rgb(0x0a, 0x7a, 0x0f)),
            bold: true,
            italic: true,
            underline: UnderlineStyle::Wavy,
            underline_colour: rgb(0x0a, 0x7b, 0x0c),
            strikethrough: true,
            ..COLOURS.link
        },
        dark: false,
        ..COLOURS
    };
    let properties = preview_colour_properties(&colours);
    for want in [
        "--wolf-link-bg:#0a7a0f",
        "--wolf-link-font-weight:bold",
        "--wolf-link-font-style:italic",
        "--wolf-link-decoration-line:underline line-through",
        "--wolf-link-decoration-style:wavy",
        "--wolf-link-decoration-color:#0a7b0c",
        "--wolf-color-scheme:light",
    ] {
        let (property, _) = want.split_once(':').expect("a declaration holds a colon");
        let found = declared(&properties, property);
        assert!(
            found == [want],
            "colours with a link {:?} and `dark: false` must declare {property} once, as {want:?}; \
             it declares {found:?}, where H6's colours declare {:?}. The declarations are \
             {properties}",
            colours.link,
            declared(COLOURS_PROPERTIES, property)
        );
    }
}

/// H14. Each underline style a link takes writes its own keyword as the decoration style, once.
#[test]
fn each_underline_style_writes_its_keyword() {
    for (style, keyword) in [
        (UnderlineStyle::Solid, "solid"),
        (UnderlineStyle::Wavy, "wavy"),
        (UnderlineStyle::Double, "double"),
        (UnderlineStyle::Dotted, "dotted"),
        (UnderlineStyle::Dashed, "dashed"),
    ] {
        let colours = PreviewColours {
            link: LinkFace {
                underline: style,
                ..COLOURS.link
            },
            ..COLOURS
        };
        let properties = preview_colour_properties(&colours);
        let found = declared(&properties, "--wolf-link-decoration-style");
        let want = format!("--wolf-link-decoration-style:{keyword}");
        assert!(
            found == [want.as_str()],
            "a link underlined {style:?} must declare {want:?} once; it declares {found:?}"
        );
    }
}

/// The `@font-face` rule opening of `family`, as the head writes it.
fn face_rule(family: &str) -> String {
    format!("@font-face{{font-family:'{family}'")
}

/// H9. Each theme's head ends with its own CSS, Modern's and Manuscript's CSS open with
/// Traditional's, and each head inlines the faces of the families its theme sets and no other
/// text face: Source Serif 4, Source Sans 3 and iA Writer Mono S for Traditional, Sans and iA
/// Writer Mono S for Modern, and iA Writer Mono S for Manuscript, beside the math face every head
/// carries.
///
/// It writes each head's length to stderr, which a run shows on a pass with
/// `--test_output=all`.
#[test]
fn each_theme_carries_its_own_sheet_and_faces() {
    const SERIF: &str = "Source Serif 4";
    const SANS: &str = "Source Sans 3";
    const MONO: &str = "iA Writer Mono S";
    const MATH: &str = "Latin Modern Math";
    let traditional_css = theme_css(PreviewTheme::Traditional);
    for theme in PreviewTheme::ALL {
        let head = preview_head(theme);
        writeln!(
            std::io::stderr(),
            "H9: preview_head({theme:?}) is {} bytes",
            head.len()
        )
        .expect("stderr takes a line");
        let tail = format!("{}</style></head>", theme_css(theme));
        assert!(
            head.ends_with(&tail),
            "preview_head({theme:?}) must end with theme_css({theme:?}), {} bytes, then \
             </style></head>, so the theme's own rules come last in the cascade; the head is {} \
             bytes and ends {:?}",
            theme_css(theme).len(),
            head.len(),
            head.chars()
                .rev()
                .take(120)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        );
        let (carried, absent): (&[&str], &[&str]) = match theme {
            PreviewTheme::Traditional => (&[SERIF, SANS, MONO], &[]),
            PreviewTheme::Modern => (&[SANS, MONO], &[SERIF]),
            PreviewTheme::Manuscript => (&[MONO], &[SERIF, SANS]),
        };
        for &family in carried.iter().chain(&[MATH]) {
            assert!(
                head.contains(&face_rule(family)),
                "preview_head({theme:?}) must inline a face of {family}, which {theme:?} sets, \
                 but holds no `{}`; it is {} bytes",
                face_rule(family),
                head.len()
            );
        }
        for &family in absent {
            assert!(
                !head.contains(&face_rule(family)),
                "preview_head({theme:?}) must inline no face of {family}, which {theme:?} sets on \
                 no element, but holds `{}`; it is {} bytes",
                face_rule(family),
                head.len()
            );
        }
    }
    for theme in [PreviewTheme::Modern, PreviewTheme::Manuscript] {
        let css = theme_css(theme);
        assert!(
            css.starts_with(traditional_css) && css.len() > traditional_css.len(),
            "theme_css({theme:?}) must open with Traditional's CSS, {} bytes, whose colours every \
             theme takes, and add a sheet of its own after it; it is {} bytes and starts {:?}",
            traditional_css.len(),
            css.len(),
            css.chars().take(120).collect::<String>()
        );
    }
}

/// H10. `PreviewTheme::name` and `PreviewTheme::from_name` round-trip each theme by its pinned
/// lowercase name, and any other name, an empty one and one in another case included, is
/// Traditional, which a page in it renders as.
#[test]
fn a_theme_is_found_by_its_name_and_any_other_name_is_traditional() {
    for (theme, name) in [
        (PreviewTheme::Traditional, "traditional"),
        (PreviewTheme::Modern, "modern"),
        (PreviewTheme::Manuscript, "manuscript"),
    ] {
        assert_eq!(
            theme.name(),
            name,
            "{theme:?}'s name must be the pinned {name:?}; left is what name() answers"
        );
        assert_eq!(
            PreviewTheme::from_name(name),
            theme,
            "from_name({name:?}) must answer {theme:?}; left is what it answers"
        );
    }
    for unknown in ["gothic", "", "Modern"] {
        assert_eq!(
            PreviewTheme::from_name(unknown),
            PreviewTheme::Traditional,
            "from_name({unknown:?}), a name no theme has, must answer Traditional; left is what \
             it answers"
        );
    }
    assert_eq!(
        PreviewTheme::default(),
        PreviewTheme::Traditional,
        "PreviewTheme::default() must be Traditional; left is what it answers"
    );
    let unknown = render_html(SOURCE, PreviewTheme::from_name("gothic"));
    let traditional = render_html(SOURCE, PreviewTheme::Traditional);
    assert!(
        unknown == traditional,
        "a source rendered in from_name(\"gothic\") must be its Traditional page byte for byte; \
         the two are {} and {} bytes",
        unknown.len(),
        traditional.len()
    );
}

/// H11. Each theme's display name is its capitalized name, and a pane layout lists every theme,
/// Traditional first, for a front-end's picker.
#[test]
fn each_theme_has_a_display_name_and_the_layout_lists_every_theme() {
    let titles: Vec<&str> = PreviewTheme::ALL.iter().map(|t| t.title()).collect();
    assert_eq!(
        titles,
        ["Traditional", "Modern", "Manuscript"],
        "the display names over PreviewTheme::ALL must be the task's; left is what title() \
         answers"
    );
    let themes = PaneLayout::default().themes();
    assert_eq!(
        themes,
        PreviewTheme::ALL,
        "PaneLayout::themes() must list every theme, Traditional first; left is what it lists"
    );
}

/// H12. The editor's font size and cell height cross to a Manuscript page's root as the
/// properties specs/markdown-stylesheet.md#manuscript names, re-typed here, in px; a theme that
/// reads neither, and a size that is not finite and positive, cross nothing, which leaves a page
/// on its theme's defaults.
#[test]
fn the_editor_cells_cross_to_manuscript_alone() {
    let whole = editor_cell_properties(PreviewTheme::Manuscript, 13.0, 21.0);
    assert_eq!(
        whole, "--wolf-editor-font-size:13px;--wolf-editor-cell-height:21px",
        "Manuscript at 13 and 21 must declare the editor's font size and cell height, in that \
         order, `name:value` joined by `;` with no trailing `;`; left is what \
         editor_cell_properties wrote, and empty means Manuscript reads no cell"
    );
    let fractional = editor_cell_properties(PreviewTheme::Manuscript, 14.5, 25.2);
    assert_eq!(
        fractional, "--wolf-editor-font-size:14.5px;--wolf-editor-cell-height:25.2px",
        "Manuscript at 14.5 and 25.2 must keep each size's fraction; left is what \
         editor_cell_properties wrote"
    );
    for theme in [PreviewTheme::Traditional, PreviewTheme::Modern] {
        assert_eq!(
            editor_cell_properties(theme, 13.0, 21.0),
            "",
            "{theme:?} reads no cell, so it must be given none; left is what \
             editor_cell_properties wrote for it"
        );
    }
    for (font_size, cell_height) in [
        (f64::NAN, 21.0),
        (13.0, f64::INFINITY),
        (0.0, 21.0),
        (13.0, -1.0),
    ] {
        assert_eq!(
            editor_cell_properties(PreviewTheme::Manuscript, font_size, cell_height),
            "",
            "Manuscript at font size {font_size} and cell height {cell_height}, one of them not \
             finite and positive, must be given no cell; left is what editor_cell_properties \
             wrote"
        );
    }
}

/// H15. A page in Traditional or Modern is drawn at its tab's font scale and one in Manuscript,
/// which follows the editor's cells, never is, as specs/preview.md#font-size says; a scale that
/// is not finite and positive zooms no page. Each zoom is compared bit for bit.
#[test]
fn a_page_is_zoomed_by_the_font_scale_but_in_manuscript() {
    for scale in [1.0, 1.25, 0.5] {
        for theme in [PreviewTheme::Traditional, PreviewTheme::Modern] {
            let zoom = page_zoom(theme, scale);
            assert_eq!(
                zoom.to_bits(),
                scale.to_bits(),
                "{theme:?} at a font scale of {scale} must be zoomed by that scale, but \
                 page_zoom answered {zoom}"
            );
        }
        let zoom = page_zoom(PreviewTheme::Manuscript, scale);
        assert_eq!(
            zoom.to_bits(),
            1.0_f64.to_bits(),
            "Manuscript at a font scale of {scale} must be zoomed by 1, since the editor's cells \
             it reads follow the font size, but page_zoom answered {zoom}"
        );
    }
    for theme in PreviewTheme::ALL {
        for scale in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            let zoom = page_zoom(theme, scale);
            assert_eq!(
                zoom.to_bits(),
                1.0_f64.to_bits(),
                "{theme:?} at a font scale of {scale}, which is not finite and positive, must be \
                 zoomed by 1, but page_zoom answered {zoom}"
            );
        }
    }
}

/// H13. Each theme's head carries the licence notices whole, in an HTML comment that opens with
/// `<!--` and a newline and closes with a newline and `-->`, ahead of its `<style>`, whose content
/// the parser reads as CSS.
#[test]
fn each_head_carries_the_licence_notices_in_a_comment_before_its_style() {
    let comment = format!("<!--\n{FONT_LICENSE_NOTICES}\n-->");
    for theme in PreviewTheme::ALL {
        let head = preview_head(theme);
        let at = head.find(&comment).unwrap_or_else(|| {
            panic!(
                "preview_head({theme:?}) must carry FONT_LICENSE_NOTICES, {} bytes, whole as \
                 `<!--\\n{{notices}}\\n-->`, but holds no such comment. Without the newline after \
                 `<!--`, a notice opening with `>` or `->` ends the comment at once. The head \
                 starts {:?}",
                FONT_LICENSE_NOTICES.len(),
                head_of(head)
            )
        });
        let style = head.find("<style>").unwrap_or_else(|| {
            panic!(
                "premise: preview_head({theme:?}) holds a <style>; it starts {:?}",
                head_of(head)
            )
        });
        assert!(
            at + comment.len() <= style,
            "preview_head({theme:?})'s notices comment must end before its first <style>, at byte \
             {style}, but spans bytes {at} to {}: inside a style element the notices are CSS text, \
             not a comment",
            at + comment.len()
        );
    }
}
