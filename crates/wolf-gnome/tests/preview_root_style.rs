//! Tests for `wolf_gnome::preview_width`: the inline style on a preview page's root element
//! that caps and centres its content and carries `Normal`'s background, and the script that sets
//! it live. Core composes the page that carries the style in its `<html>` tag, which wolf-core's
//! `preview_page.rs` tests.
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
//! | G13 | [`root_style_carries_normals_background`] | background |
//! | G14 | [`root_style_without_normal_carries_no_background`] | background |
//! | G15 | [`a_colorscheme_change_sends_the_new_background_once`] | update |

use std::collections::HashMap;

use wolf_core::Rgb;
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

/// The custom property the preview theme's body reads its background from, re-typed rather than
/// taken from the module under test.
const NORMAL_BG_PROPERTY: &str = "--wolf-normal-bg";

/// A `Normal` background whose every channel takes a leading zero in hex.
const PADDED_NORMAL: Rgb = Rgb {
    r: 0x0a,
    g: 0x0b,
    b: 0x0c,
};

/// [`PADDED_NORMAL`] as the style writes it.
const PADDED_NORMAL_HEX: &str = "#0a0b0c";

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
    let style = root_style(column_cap(false, CELL_W), EDITOR_PADDING_PX, None);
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
    let style = root_style(column_cap(true, CELL_W), EDITOR_PADDING_PX, None);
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
    let real = root_style(column_cap(false, CELL_W), EDITOR_PADDING_PX, None);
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
fn root_style_carries_normals_background() {
    for full_width in [false, true] {
        let cap = column_cap(full_width, CELL_W);
        let style = root_style(cap, EDITOR_PADDING_PX, Some(PADDED_NORMAL));
        let mut with = declarations(&style);
        assert_eq!(
            with.remove(NORMAL_BG_PROPERTY).as_deref(),
            Some(PADDED_NORMAL_HEX),
            "full width {full_width}: {style:?} must carry Normal's background as \
             {NORMAL_BG_PROPERTY}:{PADDED_NORMAL_HEX}, lowercase with every leading zero, which \
             the theme's body reads. None means the page keeps the theme's own colour beside the \
             editor's; a shorter value means a channel lost its leading zero"
        );
        assert_eq!(
            with,
            declarations(&root_style(cap, EDITOR_PADDING_PX, None)),
            "full width {full_width}: {style:?}: the background must move no other declaration, \
             or a colorscheme change shifts the page's content"
        );
    }
}

/// G14: before Neovim reports a `Normal` background.
#[test]
fn root_style_without_normal_carries_no_background() {
    for full_width in [false, true] {
        let style = root_style(column_cap(full_width, CELL_W), EDITOR_PADDING_PX, None);
        assert!(
            !declarations(&style).contains_key(NORMAL_BG_PROPERTY),
            "full width {full_width}: with no Normal background {style:?} must carry no \
             {NORMAL_BG_PROPERTY}, or it paints a colour Neovim never reported over the theme's"
        );
    }
}

/// G15: the update a colorscheme change produces, and none for a wake that changes nothing.
#[test]
fn a_colorscheme_change_sends_the_new_background_once() {
    let cap = column_cap(false, CELL_W);
    let dark = root_style(
        cap,
        EDITOR_PADDING_PX,
        Some(Rgb {
            r: 0x14,
            g: 0x16,
            b: 0x1b,
        }),
    );
    let light = root_style(
        cap,
        EDITOR_PADDING_PX,
        Some(Rgb {
            r: 0xf6,
            g: 0xf6,
            b: 0xf6,
        }),
    );
    let script = style_update(&dark, &light).unwrap_or_else(|| {
        panic!(
            "a change of Normal's background from {dark:?} to {light:?} must send the new style, \
             or an open preview keeps the old background until its next full load"
        )
    });
    assert_eq!(
        root_style_argument(&script),
        light,
        "the update {script:?} must set the root's style to exactly the new one"
    );
    assert_eq!(
        style_update(&light, &light),
        None,
        "a wake that moves neither the cap nor the background must send nothing"
    );
    assert!(
        style_update("", &light).is_some(),
        "a view that has been sent no style must be sent the first one"
    );
}
