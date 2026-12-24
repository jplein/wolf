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
//! | H7 | [`the_link_decoration_and_the_scheme_follow_the_colours`] |
//! | H8 | [`traditional_head_is_the_pinned_head`] |
//! | H9 | [`each_theme_carries_its_own_sheet_and_faces`] |
//! | H10 | [`a_theme_is_found_by_its_name_and_any_other_name_is_traditional`] |
//! | H11 | [`each_theme_has_a_display_name_and_the_layout_lists_every_theme`] |
//! | H12 | [`the_editor_cells_cross_to_manuscript_alone`] |

use std::io::Write as _;

use wolf_core::markdown::{
    editor_cell_properties, preview_colour_properties, preview_head, preview_page, render_body,
    render_html, theme_css, PreviewTheme,
};
use wolf_core::{PaneLayout, PreviewColours, Rgb};

/// The tag a page's body opens with.
const BODY_TAG: &str = "<body class=\"wolf-markdown\">";

/// A source whose body holds a heading and a paragraph.
const SOURCE: &str = "# Probe Heading\n\nOne paragraph.\n";

/// A root style of the shape a front-end sends, with nothing to escape.
const PLAIN_STYLE: &str = "box-sizing:border-box;padding:16px;max-width:800px";

/// Page colours each distinct from every other, with channels that need a leading zero and
/// channels with hex letters.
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
    link: rgb(0x0a, 0x70, 0x01),
    link_underlined: false,
    code_text: rgb(0x0a, 0x80, 0x02),
    code_background: rgb(0x0a, 0x90, 0x03),
    block_background: rgb(0x0a, 0xa0, 0x04),
    quote: rgb(0x0a, 0xb0, 0x05),
    rule: rgb(0x0a, 0xc0, 0x06),
    header_background: rgb(0x0a, 0xd0, 0x07),
    dark: true,
};

/// [`COLOURS`]' properties, typed out: each property's value is the colour of the field
/// specs/markdown-stylesheet.md#colours maps it to.
const COLOURS_PROPERTIES: &str = "--wolf-normal-fg:#01020a;--wolf-normal-bg:#0b0c0d;\
     --wolf-h1:#100a01;--wolf-h2:#200a02;--wolf-h3:#300a03;--wolf-h4:#400a04;--wolf-h5:#500a05;\
     --wolf-h6:#600a06;--wolf-link:#0a7001;--wolf-link-decoration:none;--wolf-code-fg:#0a8002;\
     --wolf-code-bg:#0a9003;--wolf-pre-bg:#0aa004;--wolf-quote:#0ab005;--wolf-rule:#0ac006;\
     --wolf-th-bg:#0ad007;--wolf-color-scheme:dark";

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

/// H6.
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

/// H7.
#[test]
fn the_link_decoration_and_the_scheme_follow_the_colours() {
    let colours = PreviewColours {
        link_underlined: true,
        dark: false,
        ..COLOURS
    };
    let properties = preview_colour_properties(&colours);
    let declared: Vec<&str> = properties.split(';').collect();
    for (want, other) in [
        (
            "--wolf-link-decoration:underline",
            "--wolf-link-decoration:none",
        ),
        ("--wolf-color-scheme:light", "--wolf-color-scheme:dark"),
    ] {
        assert!(
            declared.contains(&want) && !declared.contains(&other),
            "colours with `link_underlined: true` and `dark: false` must declare {want:?} and not \
             {other:?}; the declarations are {declared:?}"
        );
    }
}

/// Today's Traditional head, as M1 of the themes' plan measured it: its length in bytes.
const TRADITIONAL_HEAD_LEN: usize = 2_222_595;

/// Today's Traditional head's FNV-1a-64 digest, from the same measurement.
const TRADITIONAL_HEAD_FNV: u64 = 0xdef9_e26d_2b9f_8679;

/// The 64-bit FNV-1a digest of `bytes`: the test's own, since the crate has no hash to pin a
/// head by.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

/// H8. Traditional's head is today's, byte for byte: every byte of `base.css`, `math.css`,
/// `themes/default.css`, the face sidecars and the licence texts ships in it, comments included,
/// so an edit to any of them, or to how the head is put together, moves the pin.
#[test]
fn traditional_head_is_the_pinned_head() {
    assert_eq!(
        fnv1a_64(b"a"),
        0xaf63_dc4c_8601_ec8c,
        "fixture sanity: the test's FNV-1a-64 must give the published digest of \"a\""
    );
    let head = preview_head(PreviewTheme::Traditional);
    let digest = fnv1a_64(head.as_bytes());
    assert!(
        head.len() == TRADITIONAL_HEAD_LEN && digest == TRADITIONAL_HEAD_FNV,
        "Traditional's head must be today's head byte for byte, {TRADITIONAL_HEAD_LEN} bytes with \
         FNV-1a-64 {TRADITIONAL_HEAD_FNV:#018x}; it is {} bytes with {digest:#018x}. Every byte of \
         the files it inlines ships in it, comments included, so the same length with another \
         digest is a byte changed in place",
        head.len()
    );
}

/// The `@font-face` rule opening of `family`, as the head writes it.
fn face_rule(family: &str) -> String {
    format!("@font-face{{font-family:'{family}'")
}

/// H9. Each theme's head ends with its own CSS, Modern's and Manuscript's CSS open with
/// Traditional's, and each head inlines the faces of the families its theme sets and no other
/// text face: Source Serif 4, Source Sans 3 and Source Code Pro for Traditional, Sans and Code
/// Pro for Modern, and iA Writer Mono S for Manuscript, beside the math face every head carries.
///
/// It writes each head's length to stderr, which a run shows on a pass with
/// `--test_output=all`.
#[test]
fn each_theme_carries_its_own_sheet_and_faces() {
    const SERIF: &str = "Source Serif 4";
    const SANS: &str = "Source Sans 3";
    const CODE: &str = "Source Code Pro";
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
            PreviewTheme::Traditional => (&[SERIF, SANS, CODE], &[MONO]),
            PreviewTheme::Modern => (&[SANS, CODE], &[SERIF, MONO]),
            PreviewTheme::Manuscript => (&[MONO], &[SERIF, SANS, CODE]),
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
