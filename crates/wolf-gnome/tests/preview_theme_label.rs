//! Tests for `wolf_gnome::preview_theme_label`: the theme label and its chevron at the right end
//! of a preview strip's text span, the file name giving way to them first, and what a press on
//! the strip lands on. The cases share their ids and bounds with the Swift tests of
//! `PreviewThemeLabel`.
//!
//! Pure: no display, no Neovim and no compositor. Every case lays a label 68 px wide in a 14 px
//! font over a span from x 20, on a line from y 3 18 px tall. Each expected value comes from the
//! seam's own `NAME_GAP`, `CHEVRON_GAP` and `chevron_width`, so a change of those constants moves
//! the expectation with it. Whether the strip paints the label where this layout puts it is the
//! question of `pane_view/paint.rs`'s own test and of `smoke_headless/preview_theme_label.rs`.
//!
//! | ID | Test |
//! | --- | --- |
//! | N1 | [`the_label_ends_at_the_spans_right_edge_with_its_chevron_after_it`] |
//! | N2 | [`the_file_name_gives_way_first_at_several_widths`] |
//! | N3 | [`the_label_shows_whole_or_not_at_all`] |
//! | N4 | [`an_unusable_input_shows_no_label`] |
//! | N5 | [`a_press_lands_on_the_label_the_chevron_or_neither`] |

use wolf_gnome::preview_theme_label::{
    chevron_width, PreviewThemeLabel, ThemeLabelHit, CHEVRON_GAP, NAME_GAP,
};

const SPAN_LEFT: f64 = 20.0;
const LINE_TOP: f64 = 3.0;
const LINE_HEIGHT: f64 = 18.0;
const LABEL_WIDTH: f64 = 68.0;
const FONT_SIZE: f64 = 14.0;
/// A span wide enough for the file name, the label and the chevron.
const WIDE: f64 = 440.0;

/// The least span that shows the label: the label, its gap and the chevron.
fn need() -> f64 {
    LABEL_WIDTH + CHEVRON_GAP + chevron_width(FONT_SIZE)
}

/// The label laid out over a span `span_width` wide, every other input the cases' own.
fn layout(span_width: f64) -> PreviewThemeLabel {
    PreviewThemeLabel::new(
        SPAN_LEFT,
        span_width,
        LINE_TOP,
        LINE_HEIGHT,
        LABEL_WIDTH,
        FONT_SIZE,
    )
}

/// N1. The chevron ends at the span's right edge, `chevron_width` wide, and the label ends
/// `CHEVRON_GAP` before it at its text's width, both on the file name's line.
#[test]
fn the_label_ends_at_the_spans_right_edge_with_its_chevron_after_it() {
    let theme = layout(WIDE);
    let (Some(label), Some(chevron)) = (theme.label, theme.chevron) else {
        panic!(
            "a span of {WIDE} px, past the {} px the label needs, must show the label and the \
             chevron; the layout is {theme:?}",
            need()
        );
    };
    assert_eq!(
        chevron.x + chevron.w,
        SPAN_LEFT + WIDE,
        "the chevron's right edge must be the span's; left is where {chevron:?} ends"
    );
    assert_eq!(
        chevron.w,
        chevron_width(FONT_SIZE),
        "the chevron must be chevron_width({FONT_SIZE}) wide; left is its width"
    );
    assert_eq!(
        label.x + label.w + CHEVRON_GAP,
        chevron.x,
        "the label must end CHEVRON_GAP before the chevron: label {label:?}, chevron {chevron:?}"
    );
    assert_eq!(
        label.w, LABEL_WIDTH,
        "the label must be its text's {LABEL_WIDTH} px; left is its width"
    );
    for (name, rect) in [("label", label), ("chevron", chevron)] {
        assert_eq!(
            (rect.y, rect.h),
            (LINE_TOP, LINE_HEIGHT),
            "the {name} must take the file name's line, top {LINE_TOP} and {LINE_HEIGHT} tall; \
             left is its top and height"
        );
    }
}

/// N2. While the span holds the label, the file name takes what the label, the chevron and
/// `NAME_GAP` leave of it, down to nothing.
#[test]
fn the_file_name_gives_way_first_at_several_widths() {
    for span in [WIDE, 200.0, 120.0, need() + NAME_GAP, need() + 5.0] {
        let theme = layout(span);
        assert_eq!(
            theme.label.map(|label| label.w),
            Some(LABEL_WIDTH),
            "a span of {span} px, at least the {} px the label needs, must show the whole label; \
             left is the label's width",
            need()
        );
        let expected = (span - need() - NAME_GAP).max(0.0);
        assert_eq!(
            theme.name_width, expected,
            "at a span of {span} px the file name must take {expected} px; left is what it takes"
        );
    }
}

/// N3. A span of exactly what the label needs shows it and leaves the file name nothing; half a
/// pixel less shows neither the label nor the chevron, and the file name takes the whole span.
#[test]
fn the_label_shows_whole_or_not_at_all() {
    let exact = layout(need());
    assert!(
        exact.label.is_some(),
        "a span of exactly the {} px the label needs must show the label",
        need()
    );
    assert_eq!(
        exact.name_width, 0.0,
        "at the exact fit the file name must take nothing; left is what it takes"
    );

    let short = layout(need() - 0.5);
    assert_eq!(
        (short.label, short.chevron),
        (None, None),
        "a span half a pixel short of the label's {} px must show neither the label nor the \
         chevron, never a label cut short",
        need()
    );
    assert_eq!(
        short.name_width,
        need() - 0.5,
        "with no label the file name must take the whole span; left is what it takes"
    );
}

/// N4. An input the label cannot be laid out from shows no label and no chevron, and a press
/// where the wide layout's label is lands on the strip.
#[test]
fn an_unusable_input_shows_no_label() {
    let Some(label) = layout(WIDE).label else {
        panic!("premise: a span of {WIDE} px with usable inputs shows the label");
    };
    let centre = (label.x + label.w / 2.0, label.y + label.h / 2.0);
    let at = |span_left, span_width, line_top, label_width, font_size| {
        PreviewThemeLabel::new(
            span_left,
            span_width,
            line_top,
            LINE_HEIGHT,
            label_width,
            font_size,
        )
    };
    let cases = [
        (
            "a NaN span left",
            at(f64::NAN, WIDE, LINE_TOP, LABEL_WIDTH, FONT_SIZE),
            Some(WIDE),
        ),
        (
            "a NaN line top",
            at(SPAN_LEFT, WIDE, f64::NAN, LABEL_WIDTH, FONT_SIZE),
            None,
        ),
        (
            "a label width of 0",
            at(SPAN_LEFT, WIDE, LINE_TOP, 0.0, FONT_SIZE),
            Some(WIDE),
        ),
        (
            "a font size of 0",
            at(SPAN_LEFT, WIDE, LINE_TOP, LABEL_WIDTH, 0.0),
            None,
        ),
        (
            "a NaN span width",
            at(SPAN_LEFT, f64::NAN, LINE_TOP, LABEL_WIDTH, FONT_SIZE),
            Some(0.0),
        ),
        (
            "an infinite span width",
            at(SPAN_LEFT, f64::INFINITY, LINE_TOP, LABEL_WIDTH, FONT_SIZE),
            Some(0.0),
        ),
    ];
    for (name, theme, name_width) in cases {
        assert_eq!(
            (theme.label, theme.chevron),
            (None, None),
            "{name} must show no label and no chevron"
        );
        assert_eq!(
            theme.hit(centre.0, centre.1),
            ThemeLabelHit::Strip,
            "with {name} a press where the wide layout's label is, {centre:?}, must be the strip's"
        );
        if let Some(name_width) = name_width {
            assert_eq!(
                theme.name_width, name_width,
                "with {name} the file name must take {name_width} px; left is what it takes"
            );
        }
    }
}

/// N5. A press on the label or the gap after it is the label's, one on the chevron the
/// chevron's, and one anywhere else, the line's bottom edge and the chevron's right edge
/// included, the strip's.
#[test]
fn a_press_lands_on_the_label_the_chevron_or_neither() {
    let theme = layout(WIDE);
    let (Some(label), Some(chevron)) = (theme.label, theme.chevron) else {
        panic!("premise: a span of {WIDE} px shows the label and the chevron");
    };
    let middle = LINE_TOP + LINE_HEIGHT / 2.0;
    let label_centre = label.x + label.w / 2.0;
    let presses = [
        (
            "the label's centre",
            label_centre,
            middle,
            ThemeLabelHit::Label,
        ),
        (
            "the middle of the gap",
            label.x + label.w + CHEVRON_GAP / 2.0,
            middle,
            ThemeLabelHit::Label,
        ),
        (
            "the chevron's centre",
            chevron.x + chevron.w / 2.0,
            middle,
            ThemeLabelHit::Chevron,
        ),
        (
            "the chevron's right edge",
            chevron.x + chevron.w,
            middle,
            ThemeLabelHit::Strip,
        ),
        (
            "the file name's start",
            SPAN_LEFT + 1.0,
            middle,
            ThemeLabelHit::Strip,
        ),
        (
            "the line's bottom edge",
            label_centre,
            LINE_TOP + LINE_HEIGHT,
            ThemeLabelHit::Strip,
        ),
        (
            "above the line",
            label_centre,
            LINE_TOP - 1.0,
            ThemeLabelHit::Strip,
        ),
    ];
    for (name, x, y, want) in presses {
        assert_eq!(
            theme.hit(x, y),
            want,
            "a press at {name}, ({x}, {y}), with the label at {label:?} and the chevron at \
             {chevron:?}, must land on {want:?}"
        );
    }
}
