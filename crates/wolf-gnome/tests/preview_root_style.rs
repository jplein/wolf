//! Tests for `wolf_gnome::preview_width`: the inline style on a preview page's root element
//! that caps and centres its content and carries the editor's cells and the page's colours, and
//! the script that sets it live. Core composes the page that carries the style in its `<html>`
//! tag, which wolf-core's `preview_page.rs` tests.
//!
//! Pure: no display, no Neovim and no compositor. The content box is laid out from the style by
//! [`content_box`], a model of CSS block layout for the root element of a `border-box` page in a
//! viewport of the pane's width: the viewport's width capped by any `max-width`, centred by two
//! `auto` side margins, then inset by the padding. Every expected rect is
//! `editor_inset::grid_rect`'s, so the tests hold the page's content on the grid an editor pane
//! of that size paints. Whether WebKitGTK lays the page out so is the margins smoke's question,
//! in `smoke_headless/preview_margins.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | G1 | [`capped_content_box_is_the_editors_capped_grid_rect`] | layout |
//! | G2 | [`full_width_style_pads_and_caps_nothing`] | layout |
//! | G12 | [`apply_root_style_js_sets_the_roots_style_to_exactly_the_style`] | script |
//! | G13 | [`root_style_carries_the_preview_colours`] | colours |
//! | G14 | [`root_style_without_colours_carries_no_colour_property`] | colours |
//! | G15 | [`a_colorscheme_change_sends_the_new_style_once`] | update |
//! | G16 | [`root_style_carries_the_editors_cells_before_the_colours`] | cells |
//! | G17 | [`a_zoomed_content_box_is_the_editors_grid_rect_on_screen`] | zoom |
//! | G18 | [`a_zoom_not_finite_and_positive_reads_as_one`] | zoom |

use std::collections::HashMap;

use wolf_core::markdown::{editor_cell_properties, preview_colour_properties};
use wolf_core::{LinkFace, PreviewColours, PreviewTheme, Rgb, UnderlineStyle};
use wolf_gnome::editor_inset::{column_cap, grid_rect, GridRect, EDITOR_PADDING_PX, MAX_GRID_COLS};
use wolf_gnome::preview_width::{apply_root_style_js, root_style, style_update};

/// A cell width that is no whole number of pixels, and whose cap leaves an odd margin to centre,
/// so the floor in `grid_rect` matters.
const CELL_W: f64 = 8.5;

/// The statusbar strip's height. The web view starts below it.
const STRIP_H: f64 = 33.0;

/// The pane height.
const PANE_H: f64 = 700.0;

/// A pane wider than the capped content: its centring offset is a half pixel.
const WIDE_W: f64 = 1000.0;

/// A pane narrower than the capped content.
const NARROW_W: f64 = 600.0;

/// The prefix of every custom property the preview theme reads its colours from, re-typed rather
/// than taken from the module under test.
const COLOUR_PROPERTY_PREFIX: &str = "--wolf-";

/// A page's colours, each distinct, with channels that take a leading zero in hex.
const COLOURS: PreviewColours = PreviewColours {
    text: rgb(0xe0, 0xe2, 0xea),
    background: rgb(0x0a, 0x0b, 0x0c),
    headings: [
        rgb(0xf1, 0x01, 0x01),
        rgb(0xf2, 0x02, 0x02),
        rgb(0xf3, 0x03, 0x03),
        rgb(0xf4, 0x04, 0x04),
        rgb(0xf5, 0x05, 0x05),
        rgb(0xf6, 0x06, 0x06),
    ],
    link: LinkFace {
        text: rgb(0x4e, 0xa1, 0xff),
        background: None,
        bold: false,
        italic: false,
        underline: UnderlineStyle::Solid,
        underline_colour: rgb(0x4e, 0xa2, 0xfe),
        strikethrough: false,
    },
    code_text: rgb(0x6d, 0xce, 0xeb),
    code_background: rgb(0x2b, 0x2b, 0x2c),
    block_background: rgb(0x25, 0x25, 0x26),
    quote: rgb(0xff, 0xde, 0x9b),
    rule: rgb(0x7f, 0x7f, 0x8c),
    header_background: rgb(0xc2, 0xbf, 0xa5),
    search_text: rgb(0x5a, 0x5a, 0x03),
    search_background: rgb(0x1a, 0x1a, 0x03),
    current_text: rgb(0x5b, 0x5b, 0x04),
    current_background: rgb(0x1b, 0x1b, 0x04),
    dark: true,
};

/// The current match's custom properties, re-typed, with [`COLOURS`]' current match in them.
const CURRENT_MATCH_PROPERTIES: [(&str, &str); 2] = [
    ("--wolf-cur-search-fg", "#5b5b04"),
    ("--wolf-cur-search-bg", "#1b1b04"),
];

/// An [`Rgb`] of three channels.
const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// The style's declarations, by name. Panics on a malformed one.
fn declarations(style: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for part in style.split(';') {
        let (name, value) = part.split_once(':').unwrap_or_else(|| {
            panic!(
                "{style:?} holds {part:?}, which is no name:value declaration: the format is \
                 name:value joined by ;, with no spaces and no trailing ;"
            )
        });
        assert!(
            !name.is_empty() && !value.is_empty() && !name.contains(' ') && !value.contains(' '),
            "{style:?}: {part:?} is no name:value declaration with no spaces"
        );
        let previous = out.insert(name.to_owned(), value.to_owned());
        assert!(previous.is_none(), "{style:?} declares {name} twice");
    }
    out
}

/// A `px` length. Panics when `value` is none.
fn px(value: Option<&String>, name: &str) -> f64 {
    value
        .and_then(|v| v.strip_suffix("px"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("{name} is {value:?}, not a decimal followed by px"))
}

/// The rect the page's content box lays out at under `style`, in a viewport `viewport_w` wide
/// whose top is `top`, in the pane's coordinates.
fn content_box(style: &str, viewport_w: f64, top: f64, viewport_h: f64) -> GridRect {
    let decls = declarations(style);
    assert_eq!(
        decls.get("box-sizing").map(String::as_str),
        Some("border-box"),
        "{style:?}: the root's box must be border-box, or a max-width caps the content alone and \
         the padding widens it past the grid"
    );
    let side = |name: &str| px(decls.get(name).or_else(|| decls.get("padding")), name);
    let (pt, pr, pb, pl) = (
        side("padding-top"),
        side("padding-right"),
        side("padding-bottom"),
        side("padding-left"),
    );
    let mut width = viewport_w;
    if decls.contains_key("width") {
        width = px(decls.get("width"), "width");
    }
    if decls.contains_key("max-width") {
        width = width.min(px(decls.get("max-width"), "max-width"));
    }
    let auto = |name: &str| decls.get(name).map(String::as_str) == Some("auto");
    let margin_left = if auto("margin-left") && auto("margin-right") {
        ((viewport_w - width) / 2.0).max(0.0)
    } else if decls.contains_key("margin-left") && !auto("margin-left") {
        px(decls.get("margin-left"), "margin-left")
    } else {
        0.0
    };
    GridRect {
        x: margin_left + pl,
        y: top + pt,
        w: width - pl - pr,
        h: viewport_h - pt - pb,
    }
}

/// Asserts the page's content box `css` is the editor's grid rect `grid`: the width, the top and
/// the height exactly, and the left edge at most one pixel right of the grid's, which
/// `grid_rect` floors and the page does not.
fn assert_on_grid(css: GridRect, grid: GridRect, case: &str) {
    let eps = 1e-9;
    assert!(
        (css.w - grid.w).abs() < eps,
        "{case}: the content is {} px wide where the editor's grid is {} px. Wider means the \
         max-width leaves out the padding; the viewport's width or more means a fixed width \
         that overflows a narrow pane",
        css.w,
        grid.w
    );
    let dx = css.x - grid.x;
    assert!(
        (-eps..1.0).contains(&dx),
        "{case}: the content starts at x {} where the editor's grid starts at {}. Only the floor \
         of a half-pixel centring offset may separate them, by less than one pixel; more means \
         the content is not centred or the side padding is wrong",
        css.x,
        grid.x
    );
    assert!(
        (css.y - grid.y).abs() < eps && (css.h - grid.h).abs() < eps,
        "{case}: the content's rows {}..{} must be the grid's {}..{}, the padding below the strip \
         and above the pane's bottom",
        css.y,
        css.y + css.h,
        grid.y,
        grid.y + grid.h
    );
}

/// G1.
#[test]
fn capped_content_box_is_the_editors_capped_grid_rect() {
    let capped = f64::from(MAX_GRID_COLS) * CELL_W;
    assert!(
        WIDE_W - 2.0 * EDITOR_PADDING_PX > capped && NARROW_W - 2.0 * EDITOR_PADDING_PX < capped,
        "premise: the wide pane is wider than the {capped}-px cap and the narrow one narrower"
    );
    assert!(
        ((WIDE_W - 2.0 * EDITOR_PADDING_PX - capped) / 2.0).fract() != 0.0,
        "premise: the wide pane's centring offset is fractional, so the floor is exercised"
    );
    let style = root_style(column_cap(false, CELL_W), EDITOR_PADDING_PX, "", None, 1.0);
    for (name, pane_w) in [("a wide pane", WIDE_W), ("a narrow pane", NARROW_W)] {
        let css = content_box(&style, pane_w, STRIP_H, PANE_H - STRIP_H);
        let grid = grid_rect(
            pane_w,
            PANE_H,
            STRIP_H,
            EDITOR_PADDING_PX,
            column_cap(false, CELL_W),
        );
        assert_on_grid(css, grid, &format!("{name}, style {style:?}"));
    }
}

/// G2.
#[test]
fn full_width_style_pads_and_caps_nothing() {
    let style = root_style(column_cap(true, CELL_W), EDITOR_PADDING_PX, "", None, 1.0);
    let decls = declarations(&style);
    assert!(
        !decls.contains_key("max-width") && !decls.contains_key("width"),
        "a full-width buffer's style must cap nothing, or the full-width flag leaves the page \
         capped: {style:?}"
    );
    for (name, pane_w) in [("a wide pane", WIDE_W), ("a narrow pane", NARROW_W)] {
        let css = content_box(&style, pane_w, STRIP_H, PANE_H - STRIP_H);
        let grid = grid_rect(
            pane_w,
            PANE_H,
            STRIP_H,
            EDITOR_PADDING_PX,
            column_cap(true, CELL_W),
        );
        assert_on_grid(css, grid, &format!("{name}, full width, style {style:?}"));
    }
}

/// The string literal `js` passes `setAttribute("style", …)` on the root element, decoded.
fn root_style_argument(js: &str) -> String {
    let call = "document.documentElement.setAttribute(";
    let start = js
        .find(call)
        .unwrap_or_else(|| panic!("{js:?} must call {call}"));
    let rest = js[start + call.len()..].trim_start();
    let rest = rest
        .strip_prefix("\"style\"")
        .unwrap_or_else(|| panic!("{js:?} must set the \"style\" attribute"))
        .trim_start();
    let rest = rest
        .strip_prefix(',')
        .unwrap_or_else(|| panic!("{js:?}: no second argument"))
        .trim_start();
    let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    match stream.next() {
        Some(Ok(value)) => value,
        other => panic!("{js:?}: the value is no JSON string literal: {other:?}"),
    }
}

/// G12, the live script.
#[test]
fn apply_root_style_js_sets_the_roots_style_to_exactly_the_style() {
    let real = root_style(column_cap(false, CELL_W), EDITOR_PADDING_PX, "", None, 1.0);
    for style in [real.as_str(), "a\"b\\c</script>\n"] {
        let js = apply_root_style_js(style);
        assert!(
            !js.contains("document.body"),
            "the script must style the root element, never the body, whose box base.css owns: \
             {js:?}"
        );
        assert_eq!(
            root_style_argument(&js),
            style,
            "the literal in {js:?} must decode to exactly the style; anything else is raw \
             interpolation or a different value"
        );
    }
}

/// G13, for a capped and a full-width source.
#[test]
fn root_style_carries_the_preview_colours() {
    let properties = preview_colour_properties(&COLOURS);
    assert!(
        !properties.is_empty(),
        "premise: wolf-core writes some declarations for the page's colours"
    );
    for full_width in [false, true] {
        let cap = column_cap(full_width, CELL_W);
        let style = root_style(cap, EDITOR_PADDING_PX, "", Some(&COLOURS), 1.0);
        let tail = format!(";{properties}");
        assert!(
            style.ends_with(&tail),
            "full width {full_width}: {style:?} must end with `;` and the page's colours as \
             wolf-core writes them, {properties:?}, which the theme reads. Without them the page \
             keeps the theme's palette beside the editor's colours"
        );
        let all = declarations(&style);
        let current = CURRENT_MATCH_PROPERTIES.map(|(name, _)| (name, all.get(name).cloned()));
        assert_eq!(
            current,
            CURRENT_MATCH_PROPERTIES.map(|(name, value)| (name, Some(value.to_owned()))),
            "full width {full_width}: {style:?} must carry the current match's colours, which the \
             theme's `::highlight(wolf-cur-search)` rule reads; left is each property's value in \
             the style, None for none, right the colours' current match. None means the page \
             paints the current match in the palette's colours, not Neovim's CurSearch"
        );
        let layout = declarations(&style[..style.len() - tail.len()]);
        assert_eq!(
            layout,
            declarations(&root_style(cap, EDITOR_PADDING_PX, "", None, 1.0)),
            "full width {full_width}: {style:?}: the colours must move no layout declaration, \
             or a colorscheme change shifts the page's content; left is the style's declarations \
             ahead of the colours, right the style without colours"
        );
    }
}

/// G14: before Neovim reports the page's colours.
#[test]
fn root_style_without_colours_carries_no_colour_property() {
    for full_width in [false, true] {
        let style = root_style(
            column_cap(full_width, CELL_W),
            EDITOR_PADDING_PX,
            "",
            None,
            1.0,
        );
        assert!(
            !style.ends_with(';'),
            "full width {full_width}: with no colours {style:?} must end with no `;`, which \
             starts an empty declaration"
        );
        let colours: Vec<String> = declarations(&style)
            .into_keys()
            .filter(|name| name.starts_with(COLOUR_PROPERTY_PREFIX))
            .collect();
        assert!(
            colours.is_empty(),
            "full width {full_width}: with no colours {style:?} must carry no \
             {COLOUR_PROPERTY_PREFIX} property, or it paints a colour Neovim never reported over \
             the theme's; it carries {colours:?}"
        );
    }
}

/// G15: the update a colorscheme change produces, and none for a wake that changes nothing.
#[test]
fn a_colorscheme_change_sends_the_new_style_once() {
    let cap = column_cap(false, CELL_W);
    let other = PreviewColours {
        background: rgb(0xf6, 0xf6, 0xf6),
        ..COLOURS
    };
    let before = root_style(cap, EDITOR_PADDING_PX, "", Some(&COLOURS), 1.0);
    let after = root_style(cap, EDITOR_PADDING_PX, "", Some(&other), 1.0);
    let script = style_update(&before, &after).unwrap_or_else(|| {
        panic!(
            "a change of the page's background from {before:?} to {after:?} must send the new \
             style, or an open preview keeps the old colours until its next full load"
        )
    });
    assert_eq!(
        root_style_argument(&script),
        after,
        "the update {script:?} must set the root's style to exactly the new one"
    );
    assert_eq!(
        style_update(&after, &after),
        None,
        "a wake that moves neither the cap nor a colour must send nothing"
    );
    assert!(
        style_update("", &after).is_some(),
        "a view that has been sent no style must be sent the first one"
    );
}

/// G16. The editor's cells come after the layout's declarations and before the colours, each
/// run joined by `;`, for a capped and a full-width source, and no cells add nothing.
#[test]
fn root_style_carries_the_editors_cells_before_the_colours() {
    let cells = editor_cell_properties(PreviewTheme::Manuscript, 18.5, 23.0);
    let colours = preview_colour_properties(&COLOURS);
    assert!(
        !cells.is_empty() && !colours.is_empty(),
        "premise: wolf-core writes some declarations for Manuscript's cells and for the colours"
    );
    for full_width in [false, true] {
        let cap = column_cap(full_width, CELL_W);
        let layout = root_style(cap, EDITOR_PADDING_PX, "", None, 1.0);
        assert_eq!(
            root_style(cap, EDITOR_PADDING_PX, &cells, Some(&COLOURS), 1.0),
            format!("{layout};{cells};{colours}"),
            "full width {full_width}: the style must be the layout's declarations, then the \
             editor's cells as wolf-core writes them, then the colours; left is what root_style \
             wrote"
        );
        assert_eq!(
            root_style(cap, EDITOR_PADDING_PX, "", Some(&COLOURS), 1.0),
            format!("{layout};{colours}"),
            "full width {full_width}: no cells must add no declaration; left is what root_style \
             wrote"
        );
    }
}

/// G17. At a zoom the style's lengths are the page's CSS pixels, so the content box laid out in
/// a viewport of the pane's size over the zoom, drawn at the zoom below the strip, is the
/// editor's grid rect, capped and full width, in a wide and a narrow pane.
#[test]
fn a_zoomed_content_box_is_the_editors_grid_rect_on_screen() {
    for zoom in [16.0 / 14.0, 1.25, 0.8] {
        for full_width in [false, true] {
            let cap = column_cap(full_width, CELL_W);
            let style = root_style(cap, EDITOR_PADDING_PX, "", None, zoom);
            for (name, pane_w) in [("a wide pane", WIDE_W), ("a narrow pane", NARROW_W)] {
                let css = content_box(&style, pane_w / zoom, 0.0, (PANE_H - STRIP_H) / zoom);
                let drawn = GridRect {
                    x: css.x * zoom,
                    y: STRIP_H + css.y * zoom,
                    w: css.w * zoom,
                    h: css.h * zoom,
                };
                let grid = grid_rect(pane_w, PANE_H, STRIP_H, EDITOR_PADDING_PX, cap);
                assert_on_grid(
                    drawn,
                    grid,
                    &format!(
                        "{name}, full width {full_width}, at zoom {zoom}, style {style:?}: a box \
                         wider by the zoom means a length the style did not give over it"
                    ),
                );
            }
        }
    }
}

/// G18. A zoom that is not finite and positive reads as 1, so the style is the one at 1.
#[test]
fn a_zoom_not_finite_and_positive_reads_as_one() {
    for full_width in [false, true] {
        let cap = column_cap(full_width, CELL_W);
        let at_one = root_style(cap, EDITOR_PADDING_PX, "", None, 1.0);
        for zoom in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                root_style(cap, EDITOR_PADDING_PX, "", None, zoom),
                at_one,
                "full width {full_width}: a zoom of {zoom} must give the style at 1, or the page \
                 takes a length of no zoom the view can stand at; right is the style at 1"
            );
        }
    }
}
