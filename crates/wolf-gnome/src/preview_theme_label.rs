//! The theme label of the title strip of a pane that shows a page, as values: where the label
//! and its chevron lie at the end of the strip's text span, how much of the span the file name
//! keeps, and what a press on the strip lands on.
//!
//! GTK-free, in device pixels, the unit the strip is painted in. `crate::pane_view` lays the
//! label out from the grid rect's span and the label's measured width when it paints a strip, and
//! hit-tests a press against the layout it painted.

use crate::editor_inset::GridRect;

/// The least space between the file name and the label.
pub const NAME_GAP: f64 = 12.0;

/// The space between the label and its chevron.
pub const CHEVRON_GAP: f64 = 4.0;

/// The chevron's width as a share of the strip's primary font size.
pub const CHEVRON_SCALE: f64 = 0.6;

/// The chevron's width for a strip whose primary font is `font_size` pixels, rounded up to a whole
/// pixel.
#[must_use]
pub fn chevron_width(font_size: f64) -> f64 {
    (font_size * CHEVRON_SCALE).ceil()
}

/// What a press on a title strip that shows a theme label lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeLabelHit {
    /// The label, or the gap between it and the chevron.
    Label,
    /// The chevron.
    Chevron,
    /// The rest of the strip, all of a strip that shows no label: a press there is the strip's.
    Strip,
}

/// The theme label of a pane's title strip: the pane's theme name with a chevron after
/// it, right-aligned at the end of the strip's text span on the file name's line.
///
/// The file name gives way first: it keeps the span left of the label, less [`NAME_GAP`], down to
/// nothing. A span too narrow for the label, [`CHEVRON_GAP`] and the chevron together shows
/// neither, and the file name keeps the whole span; so does a non-finite input, or a label width
/// or font size that is not positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewThemeLabel {
    /// The width the file name may take from the span's left edge; never negative.
    pub name_width: f64,
    /// The label's box on the file name's line, or `None` when the strip shows no label.
    pub label: Option<GridRect>,
    /// The chevron's box on the same line, `None` exactly when `label` is.
    pub chevron: Option<GridRect>,
}

impl PreviewThemeLabel {
    /// Lays the label out over the strip's text span from `span_left`, `span_width` wide, the
    /// pane's grid rect's, on the file name's line from `line_top`, `line_height` tall, for a
    /// label `label_width` wide in a primary font of `font_size` pixels. Every input is
    /// pane-local, in device pixels.
    #[must_use]
    pub fn new(
        span_left: f64,
        span_width: f64,
        line_top: f64,
        line_height: f64,
        label_width: f64,
        font_size: f64,
    ) -> Self {
        let inputs = [
            span_left,
            span_width,
            line_top,
            line_height,
            label_width,
            font_size,
        ];
        let span = if span_width.is_finite() {
            span_width.max(0.0)
        } else {
            0.0
        };
        let chevron_w = chevron_width(font_size);
        if !inputs.iter().all(|v| v.is_finite())
            || label_width <= 0.0
            || font_size <= 0.0
            || span < label_width + CHEVRON_GAP + chevron_w
        {
            return Self {
                name_width: span,
                label: None,
                chevron: None,
            };
        }
        let chevron_x = span_left + span - chevron_w;
        let label_x = chevron_x - CHEVRON_GAP - label_width;
        Self {
            name_width: (label_x - NAME_GAP - span_left).max(0.0),
            label: Some(GridRect {
                x: label_x,
                y: line_top,
                w: label_width,
                h: line_height,
            }),
            chevron: Some(GridRect {
                x: chevron_x,
                y: line_top,
                w: chevron_w,
                h: line_height,
            }),
        }
    }

    /// What a press at pane-local `x`, `y` lands on. The label's box reaches the chevron's, so
    /// the gap between them is the label's, and both span the file name's line alone.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> ThemeLabelHit {
        let (Some(label), Some(chevron)) = (self.label, self.chevron) else {
            return ThemeLabelHit::Strip;
        };
        let on_line = (label.y..label.y + label.h).contains(&y);
        if on_line && (chevron.x..chevron.x + chevron.w).contains(&x) {
            ThemeLabelHit::Chevron
        } else if on_line && (label.x..chevron.x).contains(&x) {
            ThemeLabelHit::Label
        } else {
            ThemeLabelHit::Strip
        }
    }
}
