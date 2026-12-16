//! The inline style on a preview page's root element that caps and centres its content and
//! carries `Normal`'s background, and the script that sets it live. Core's
//! `wolf_core::markdown::preview_page` puts it on a full load's `<html>` tag.
//!
//! Its pure seams are `root_style`, `style_update` and `apply_root_style_js`.
//!
//! GTK-free, so the whole rulebook runs in the fast unit suite. The widget work lives in
//! [`crate::pane_view`], whose web view spans its pane below the statusbar strip: the page's
//! scrollbar then sits at the pane's edge, and its margins scroll and click as the page. The
//! column cap is the page's, a `max-width` with auto side margins, never the view's frame.
//!
//! ## The root, never the body
//!
//! The style goes on `<html>` because the preview stylesheet (`base.css` in wolf-core) owns the
//! body's box: its zero padding is what the first-block margin rules and the baseline grid rest
//! on. A style on `<body>` would override both.
//!
//! ## The background is a custom property
//!
//! The style carries `Normal`'s background as `--wolf-normal-bg`, never as the root's own
//! `background`: the theme's body background paints the whole canvas, the root's padding
//! included, so a root colour would show only where the body's does not reach. The theme reads
//! the property before its palette's colour (`specs/architecture.md#theming`).
//!
//! ## The content can sit up to a pixel right of an editor's grid
//!
//! [`crate::editor_inset::grid_rect`] floors its centring offset, and the page centres at the
//! exact, possibly fractional, offset. So a capped page's content starts up to 1 px right of the
//! column a capped editor of the same pane would start at.

use wolf_core::Rgb;

use crate::editor_inset::ColumnCap;

/// The inline style of a preview page's root element: `name:value` declarations joined by `;`,
/// with no spaces and no trailing `;`.
///
/// It always pads the page by `padding` on every side, inside a `border-box`. When `cap` caps
/// anything, which [`crate::editor_inset::grid_rect`] decides the same way (`Some(n)` with
/// `n > 0` and a finite positive cell width), it adds a `max-width` of the capped columns plus both
/// side paddings, centred by auto side margins. The content box then lands where the pane's
/// capped grid rect does, give or take the floor the module doc describes.
///
/// With a `background`, `Normal`'s as the grid fills with it, it ends with that colour as
/// `--wolf-normal-bg`, written `#rrggbb` in lowercase; with none the page keeps its theme's.
#[must_use]
pub fn root_style(cap: ColumnCap, padding: f64, background: Option<Rgb>) -> String {
    let mut style = format!("box-sizing:border-box;padding:{padding}px");
    if let Some(max_cols) = cap.max_cols {
        if max_cols > 0 && cap.cell_w.is_finite() && cap.cell_w > 0.0 {
            let max_width = f64::from(max_cols) * cap.cell_w + 2.0 * padding;
            style.push_str(&format!(
                ";max-width:{max_width}px;margin-left:auto;margin-right:auto"
            ));
        }
    }
    if let Some(Rgb { r, g, b }) = background {
        style.push_str(&format!(";--wolf-normal-bg:#{r:02x}{g:02x}{b:02x}"));
    }
    style
}

/// The script that brings a page whose root carries `applied` to `wanted`, or `None` when the
/// two are equal, so a wake that moves neither the cap nor `Normal`'s background sends nothing.
#[must_use]
pub fn style_update(applied: &str, wanted: &str) -> Option<String> {
    (applied != wanted).then(|| apply_root_style_js(wanted))
}

/// A script that sets the page's root element's `style` attribute to exactly `root_style`, the
/// value carried as a JSON string literal rather than interpolated raw.
#[must_use]
pub fn apply_root_style_js(root_style: &str) -> String {
    let literal = serde_json::Value::String(root_style.to_owned());
    format!("document.documentElement.setAttribute(\"style\",{literal});")
}
