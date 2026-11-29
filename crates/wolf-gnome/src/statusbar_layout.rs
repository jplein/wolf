//! The whole per-pane statusbar rulebook, decidable from values: how tall the
//! strip is, where its two lines sit inside it, how big the second line's font is,
//! and what colour and weight each line takes in an active or an inactive pane.
//!
//! The vertical half is named constants and `ceil` arithmetic over the two font
//! sizes. The colour half, [`statusbar_text`], is a pure function over the editor's
//! two colours and an active flag, so the alphas and the bold rule are pinned by a
//! table instead of by a screenshot.
//!
//! ## Units: the caller picks
//!
//! Unit-agnostic, exactly like [`crate::cell_metrics_math`] — see that module's
//! "Units" section for the convention. `crate::pane_view` calls this one in DEVICE
//! PIXELS, feeding [`crate::render::CellMetrics::size_px`]. The consequence, stated
//! rather than fixed: a pad of 3 units is 3 device pixels at every scale, so above
//! 1x it is physically smaller.
//!
//! ## Colours come from the editor, not from the desktop
//!
//! [`statusbar_text`] takes the editor's own default foreground and background —
//! `crate::pane_view` resolves highlight 0, the source the cmdline strip already
//! uses — and has no label tier, by the user's decision: this front-end takes no
//! colour from the OS theme (`notes/wolf-gnome/window-structure.md`).
//!
//! The blend is toward the BACKGROUND rather than toward black, and that is
//! load-bearing: the strip's background is opaque and known (the painter has just
//! filled it), so blending toward it produces exactly the pixels alpha compositing
//! would — with no `set_source_rgba` and no change to
//! [`crate::render::draw_glyph`].

use wolf_core::Rgb;

/// The line-height multiplier applied to each font size.
pub const STATUSBAR_LINE_FACTOR: f64 = 1.25;

/// Vertical padding above the first line and below the last.
pub const STATUSBAR_VERTICAL_PADDING: f64 = 3.0;

/// Gap between the primary and secondary lines.
pub const STATUSBAR_LINE_GAP: f64 = 1.0;

/// The secondary line's font size as a fraction of the primary's.
pub const STATUSBAR_SECONDARY_FONT_SCALE: f64 = 0.8;

/// Floor for the secondary line's font size, in the caller's unit.
pub const STATUSBAR_MIN_SECONDARY_FONT: f64 = 9.0;

/// The secondary line's alpha against the primary line's.
pub const STATUSBAR_SECONDARY_ALPHA: f64 = 0.7;

/// The alpha BOTH lines are scaled by in an inactive pane.
pub const STATUSBAR_INACTIVE_ALPHA: f64 = 0.5;

/// The largest value a colour channel can take, as an `f64` for the blend.
const CHANNEL_MAX: f64 = 255.0;

/// The strip's height and the top and height of each of its two lines, all in the
/// caller's unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatusbarLayout {
    /// The whole strip's height.
    pub height: f64,
    /// The primary (filename) line's top, measured from the strip's top.
    pub primary_line_top: f64,
    /// The primary line's reserved box height.
    pub primary_line_height: f64,
    /// The secondary (path) line's top, measured from the strip's top.
    pub secondary_line_top: f64,
    /// The secondary line's reserved box height.
    pub secondary_line_height: f64,
}

/// The all-zero strip a degenerate input collapses to.
const COLLAPSED: StatusbarLayout = StatusbarLayout {
    height: 0.0,
    primary_line_top: 0.0,
    primary_line_height: 0.0,
    secondary_line_top: 0.0,
    secondary_line_height: 0.0,
};

/// The strip's vertical layout for two font sizes, a vertical padding and a line
/// gap, in whatever unit the caller uses.
///
/// Each line box is `ceil(font_size * `[`STATUSBAR_LINE_FACTOR`]`)`; the primary
/// line sits at `vertical_padding`, the secondary a `line_gap` below it, and the
/// height closes with a second `vertical_padding`.
///
/// **A guard:** any non-finite or negative input collapses the WHOLE result to
/// zeros. Unguarded, an infinite font size yields an infinite strip height, which
/// [`crate::editor_inset::grid_rect`] turns into a zero-extent grid and
/// `geometry::grid_size_for` into a 1x1 one — an editor that paints a single cell.
/// A zero-height strip instead leaves a pane that is all padding and still usable.
#[must_use]
pub fn statusbar_layout(
    primary_font_size: f64,
    secondary_font_size: f64,
    vertical_padding: f64,
    line_gap: f64,
) -> StatusbarLayout {
    if !usable(primary_font_size)
        || !usable(secondary_font_size)
        || !usable(vertical_padding)
        || !usable(line_gap)
    {
        return COLLAPSED;
    }

    let primary_line_height = (primary_font_size * STATUSBAR_LINE_FACTOR).ceil();
    let secondary_line_height = (secondary_font_size * STATUSBAR_LINE_FACTOR).ceil();
    let primary_line_top = vertical_padding;
    let secondary_line_top = vertical_padding + primary_line_height + line_gap;

    StatusbarLayout {
        height: secondary_line_top + secondary_line_height + vertical_padding,
        primary_line_top,
        primary_line_height,
        secondary_line_top,
        secondary_line_height,
    }
}

/// Whether a vertical-layout input names a real distance: finite and not negative.
fn usable(v: f64) -> bool {
    v.is_finite() && v >= 0.0
}

/// The secondary line's font size: the primary scaled by
/// [`STATUSBAR_SECONDARY_FONT_SCALE`], floored at [`STATUSBAR_MIN_SECONDARY_FONT`].
///
/// **Total by construction:** ANY non-finite input yields the floor, not just a
/// NaN one. `f64::max` alone would give the NaN case for free (it discards a NaN
/// operand) but would answer `+inf` for an infinite primary, and that infinity
/// would reach both the strip's `pango::FontDescription` and [`statusbar_layout`],
/// where it collapses the whole strip. One `is_finite` check stops it at the seam.
#[must_use]
pub fn secondary_font_size(primary_font_size: f64) -> f64 {
    if !primary_font_size.is_finite() {
        return STATUSBAR_MIN_SECONDARY_FONT;
    }
    STATUSBAR_MIN_SECONDARY_FONT.max(primary_font_size * STATUSBAR_SECONDARY_FONT_SCALE)
}

/// The two lines' colours plus the primary line's weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusbarText {
    /// The primary (filename) line's colour.
    pub primary: Rgb,
    /// The secondary (path) line's colour.
    pub secondary: Rgb,
    /// Whether the primary line is drawn bold — true exactly when the pane is
    /// active.
    pub primary_bold: bool,
}

/// The strip's two colours and the primary line's weight, for a pane whose editor
/// default foreground is `fg` over background `bg`.
///
/// The primary line is `fg` at full strength in an active pane and at
/// [`STATUSBAR_INACTIVE_ALPHA`] in an inactive one; the secondary line is a further
/// [`STATUSBAR_SECONDARY_ALPHA`] of that. Both blend toward `bg` (see the module
/// docs), and the primary line is bold exactly when the pane is active.
///
/// This is the whole active/inactive treatment: the pane BODY is painted
/// identically either way, with no scrim and no dim, so these two colours and this
/// one flag are the only signal the strip carries.
#[must_use]
pub fn statusbar_text(fg: Rgb, bg: Rgb, active: bool) -> StatusbarText {
    let primary_alpha = if active {
        1.0
    } else {
        STATUSBAR_INACTIVE_ALPHA
    };
    let secondary_alpha = STATUSBAR_SECONDARY_ALPHA * primary_alpha;
    StatusbarText {
        primary: blend(fg, bg, primary_alpha),
        secondary: blend(fg, bg, secondary_alpha),
        primary_bold: active,
    }
}

/// Blends `fg` toward `bg` by `alpha`, channel by channel.
///
/// `pub(crate)` for its second consumer,
/// [`crate::scrollbar::scrollbar_thumb_color`], which reuses this rather than
/// reimplementing the same blend: a second rounding rule is how two colours that
/// are supposed to sit on one scale drift apart.
pub(crate) fn blend(fg: Rgb, bg: Rgb, alpha: f64) -> Rgb {
    Rgb {
        r: blend_channel(fg.r, bg.r, alpha),
        g: blend_channel(fg.g, bg.g, alpha),
        b: blend_channel(fg.b, bg.b, alpha),
    }
}

/// One channel of [`blend`]: `round(bg + (fg - bg) * alpha)`, clamped into
/// `[0, 255]`.
///
/// The clamp is defensive rather than reachable: both endpoints are `u8` and every
/// alpha this module produces is in `[0, 1]`, so the result is already bounded by
/// the two endpoints. It is what makes the cast below provably in range.
fn blend_channel(fg: u8, bg: u8, alpha: f64) -> u8 {
    let bg = f64::from(bg);
    // Clamp in f64 space FIRST so the value is provably within u8 range before the
    // cast, exactly as `geometry::floor_div_clamped` does.
    let v = (bg + (f64::from(fg) - bg) * alpha)
        .round()
        .clamp(0.0, CHANNEL_MAX);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "v is clamped to [0.0, 255.0] and rounded, so the cast is exact and in range"
    )]
    {
        v as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_core::Rgb;

    /// The five fields of a [`StatusbarLayout`] in declaration order — `(height,
    /// primary_line_top, primary_line_height, secondary_line_top,
    /// secondary_line_height)` — so a table row states its expectation as one tuple
    /// and a failure prints all five at once instead of stopping at the first field
    /// that differs. Which field moved is the whole diagnosis here; see the table's
    /// doc comment for the two edits that share a height and differ only in
    /// `primary_line_height`.
    fn fields(layout: StatusbarLayout) -> (f64, f64, f64, f64, f64) {
        (
            layout.height,
            layout.primary_line_top,
            layout.primary_line_height,
            layout.secondary_line_top,
            layout.secondary_line_height,
        )
    }

    /// One [`statusbar_layout`] table row.
    ///
    /// Every expected value is a LITERAL and every row carries its arithmetic beside
    /// it. Nothing is computed from [`STATUSBAR_LINE_FACTOR`] or from any other
    /// production constant: an expectation derived from the constant the production
    /// code reads holds for whatever value that constant takes.
    struct LayoutCase {
        desc: &'static str,
        primary: f64,
        secondary: f64,
        pad: f64,
        gap: f64,
        expected: (f64, f64, f64, f64, f64),
    }

    /// Pins [`statusbar_layout`]'s vertical arithmetic: each line box is
    /// `ceil(font_size * 1.25)`, the primary sits at `vertical_padding`, the
    /// secondary at `vertical_padding + primary + line_gap`, and the height closes
    /// with a second `vertical_padding`.
    ///
    /// - ROW 1 tells `ceil` from `round`, not row 4: `13 * 1.25 = 16.25` rounds to 16
    ///   and ceils to 17, while row 4's `10 * 1.25 = 12.5` is a TIE, and Rust's
    ///   `f64::round` is half-AWAY-from-zero, so the two agree there.
    /// - The assertion compares all five fields rather than the height alone: a
    ///   `line_gap` missing from `secondary_line_top` gives row 1 the same height and
    ///   sTop as `round` does, and only `primary_line_height` tells them apart.
    /// - Rows 6, 7 and 8 pin the non-finite / negative guard.
    ///
    /// The guard's own reason, so it is not tidied away as defensive noise: an
    /// infinite strip height makes
    /// `editor_inset::grid_rect` return a zero grid and `grid_size_for` a 1x1 one —
    /// an editor that paints one cell. Collapsing to a zero-height strip instead
    /// leaves a pane that is all padding and still perfectly usable.
    #[test]
    fn statusbar_layout_table() {
        let cases = [
            LayoutCase {
                // pH = ceil(16.25) = 17; sH = ceil(12.5) = 13; pTop = 3; sTop = 3 + 17 + 1 = 21;
                // h = 21 + 13 + 3 = 37.
                desc: "the worked example, case for case",
                primary: 13.0,
                secondary: 10.0,
                pad: 3.0,
                gap: 1.0,
                expected: (37.0, 3.0, 17.0, 21.0, 13.0),
            },
            LayoutCase {
                // pH = ceil(35) = 35; sH = ceil(28) = 28; sTop = 39; h = 70. Device pixels (see the module doc):
                // the sizes a 22-point-ish font reaches the strip as.
                desc: "a realistic Linux scale in device pixels",
                primary: 28.0,
                secondary: 22.4,
                pad: 3.0,
                gap: 1.0,
                expected: (70.0, 3.0, 35.0, 39.0, 28.0),
            },
            LayoutCase {
                // pH = ceil(10) = 10, an exact product that must not grow; sH = 5; sTop = 2 + 10 + 0 = 12;
                // h = 12 + 5 + 2 = 19.
                desc: "an exact product does not grow",
                primary: 8.0,
                secondary: 4.0,
                pad: 2.0,
                gap: 0.0,
                expected: (19.0, 2.0, 10.0, 12.0, 5.0),
            },
            LayoutCase {
                // pH = sH = ceil(12.5) = 13; sTop = 13; h = 26. 12.5 is a rounding tie, so this row cannot tell
                // `ceil` from half-away-from-zero `round`; row 1 does.
                desc: "a half-pixel product ceils (and would also round) up",
                primary: 10.0,
                secondary: 10.0,
                pad: 0.0,
                gap: 0.0,
                expected: (26.0, 0.0, 13.0, 13.0, 13.0),
            },
            LayoutCase {
                // pH = sH = ceil(20) = 20; sTop = 20; h = 40. No padding or gap puts the line boxes flush, which
                // proves neither term is added unconditionally.
                desc: "zero padding and gap put the lines flush",
                primary: 16.0,
                secondary: 16.0,
                pad: 0.0,
                gap: 0.0,
                expected: (40.0, 0.0, 20.0, 20.0, 20.0),
            },
            // --- Degenerate inputs collapse the WHOLE result --------------------
            LayoutCase {
                desc: "a NaN primary font size collapses the whole result",
                primary: f64::NAN,
                secondary: 10.0,
                pad: 3.0,
                gap: 1.0,
                expected: (0.0, 0.0, 0.0, 0.0, 0.0),
            },
            LayoutCase {
                desc: "an infinite secondary font size collapses the whole result",
                primary: 13.0,
                secondary: f64::INFINITY,
                pad: 3.0,
                gap: 1.0,
                expected: (0.0, 0.0, 0.0, 0.0, 0.0),
            },
            LayoutCase {
                desc: "a negative vertical padding collapses the whole result",
                primary: 13.0,
                secondary: 10.0,
                pad: -3.0,
                gap: 1.0,
                expected: (0.0, 0.0, 0.0, 0.0, 0.0),
            },
        ];

        for case in &cases {
            let got = statusbar_layout(case.primary, case.secondary, case.pad, case.gap);
            assert_eq!(
                fields(got),
                case.expected,
                "case: {} — statusbar_layout({}, {}, {}, {}) as (height, \
                 primary_line_top, primary_line_height, secondary_line_top, \
                 secondary_line_height). Read `primary_line_height` first: a 16 where \
                 17 is expected means `ceil` became `round`, while a 17 with a short \
                 `secondary_line_top` means the line gap went missing — the two edits \
                 produce the same height and are told apart by that field alone.",
                case.desc,
                case.primary,
                case.secondary,
                case.pad,
                case.gap
            );
        }
    }

    /// Tolerance for a font size this module COMPUTED rather than copied, in the
    /// caller's unit. The arithmetic is one multiply against a fraction that is not
    /// exactly representable, so a tight epsilon is right — the same shape
    /// `geometry.rs`'s `approx_fraction` uses.
    const FONT_EPS: f64 = 1e-9;

    /// Whether two font sizes agree within [`FONT_EPS`].
    fn approx(got: f64, want: f64) -> bool {
        (got - want).abs() < FONT_EPS
    }

    /// One [`secondary_font_size`] row.
    struct SecondaryCase {
        desc: &'static str,
        primary: f64,
        expected: f64,
    }

    /// Pins [`secondary_font_size`]: the primary scaled by 0.8, floored at 9.
    ///
    /// CONTRACT THE PRODUCTION FUNCTION OWES, stated here because rows 6 and 7 are
    /// what enforce it: **any non-finite input returns the floor**, not just a NaN
    /// one. That is one `is_finite()` check on the implementation side. `f64::max`
    /// alone gives it for free on the NaN path — it discards a NaN operand — but
    /// answers `+inf` for an infinite primary, which would then reach the strip's
    /// `pango::FontDescription` and [`statusbar_layout`], where it collapses the
    /// whole strip to a zero-height band. Making the seam total instead is strictly
    /// more defensive, in exactly the shape `cell_metrics_math.rs`'s two documented
    /// guards already establish for this crate.
    ///
    /// - Row 3 is the floor: without it a path line is small enough that no OCR and
    ///   few humans could read it.
    /// - Rows 1 and 2 are two different multiples, so a changed factor cannot satisfy
    ///   both by coincidence.
    /// - Row 7 is the `is_finite()` check's only discriminator: `f64::max` alone
    ///   answers `+inf` for it while row 6 stays green, which is why the two rows are
    ///   not redundant.
    ///
    /// ONE NON-CLAIM, so nobody reads more into row 6 than it holds: it does not on
    /// its own prove an explicit non-finite guard, because a bare
    /// `MIN.max(primary * SCALE)` satisfies it. What row 6 proves alone is that SOME
    /// floor exists on the NaN path, which a plain `primary * SCALE` would fail; the
    /// guard itself is row 7's to catch.
    #[test]
    fn secondary_font_size_table() {
        let cases = [
            SecondaryCase {
                // 20 * 0.8 = 16, comfortably above the floor.
                desc: "the scale applies above the floor",
                primary: 20.0,
                expected: 16.0,
            },
            SecondaryCase {
                // 30 * 0.8 = 24. A second multiple, so a changed scale cannot pass
                // both this row and the one above it.
                desc: "a bigger font scales too",
                primary: 30.0,
                expected: 24.0,
            },
            SecondaryCase {
                // 5 * 0.8 = 4, which the floor raises to 9.
                desc: "the floor wins for a small font",
                primary: 5.0,
                expected: 9.0,
            },
            SecondaryCase {
                // 11.25 * 0.8 = 9 exactly: the crossover, where the two arms agree
                // and neither can be told from the other.
                desc: "exactly at the crossover",
                primary: 11.25,
                expected: 9.0,
            },
            SecondaryCase {
                // 12.5 * 0.8 = 10, one step above the crossover — the row that
                // proves the scale is still applied just past the floor.
                desc: "just above the crossover",
                primary: 12.5,
                expected: 10.0,
            },
            SecondaryCase {
                desc: "a NaN primary yields the floor",
                primary: f64::NAN,
                expected: 9.0,
            },
            SecondaryCase {
                // `+inf * 0.8` is `+inf` and `9f64.max(INFINITY)` is `+inf`, so only an explicit `is_finite()`
                // passes; an escaping infinity reaches `statusbar_layout`, which collapses the strip.
                desc: "an infinite primary yields the floor too",
                primary: f64::INFINITY,
                expected: 9.0,
            },
        ];

        for case in &cases {
            let got = secondary_font_size(case.primary);
            assert!(
                approx(got, case.expected),
                "case: {} — secondary_font_size({}) = {got}, want {} (within \
                 {FONT_EPS}). A 4 where 9 is expected means the floor is gone; a 9 \
                 where a larger number is expected means `max` became `min`; an `inf` \
                 means the `is_finite()` guard is missing and `f64::max` alone let the \
                 infinity through, which is the one case a NaN row cannot catch.",
                case.desc,
                case.primary,
                case.expected
            );
        }
    }

    /// Builds an [`Rgb`] from three channels, so a table row reads as a colour rather
    /// than as a struct literal repeated four times.
    fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// One [`statusbar_text`] row.
    struct TextCase {
        desc: &'static str,
        fg: Rgb,
        bg: Rgb,
        active: bool,
        expected: StatusbarText,
    }

    /// Pins [`statusbar_text`]: each channel is `round(bg + (fg - bg) * alpha)` with
    /// `alpha = 1.0` for an active pane's primary line and `0.5` for an inactive
    /// one's, times a further `0.7` for the secondary line — and the primary line is
    /// bold exactly when the pane is active.
    ///
    /// Every expected triple below was derived from that rule and the arithmetic is
    /// written out beside each row, because the blend toward `bg` is the half a
    /// reader is most likely to "simplify" into a composite over black.
    ///
    /// The blend is toward the BACKGROUND rather than toward black, and that is
    /// load-bearing rather than stylistic: the strip's background is opaque and known
    /// (`draw_pane` has just filled it), so blending toward it produces exactly the
    /// pixels alpha compositing would — without `set_source_rgba` and without
    /// touching `render::draw_glyph`. Rows 3 and 4 are the only rows that can tell
    /// the two apart, because rows 1 and 2 sit on a black background where they
    /// coincide.
    ///
    /// - Rows 1 and 2 pin the `active` term in both directions, and
    ///   `primary_bold`: their colour fields can agree, so the flag is the whole of
    ///   the difference.
    /// - Row 1 also keeps the secondary alpha off the primary line, and keeps the
    ///   inactive factor off the secondary alpha of an ACTIVE pane.
    ///
    /// TWO NON-CLAIMS:
    ///
    /// 1. The `[0, 255]` clamp is NOT falsifiable here. Both endpoints are `u8` and
    ///    every alpha is in `[0, 1]`, so the blend is bounded by `min(fg, bg)` and
    ///    `max(fg, bg)` by construction and the clamp never engages. It is
    ///    defensive, and deleting it would leave this table green.
    /// 2. Row 1's secondary sits on a rounding TIE: `255 * 0.7` is exactly `178.5`
    ///    in IEEE double (the real product is under a half-ulp below it), and
    ///    `f64::round` takes a tie away from zero, so the answer is 179. A 178 here
    ///    means the multiplication was reassociated — the value, not the rounding
    ///    mode, is what changed.
    #[test]
    fn statusbar_text_table() {
        let cases = [
            TextCase {
                // Active: primary α 1.0 -> 255; secondary α 0.7 -> 255 * 0.7 = 178.5, rounded half away from
                // zero to 179.
                desc: "an active pane is full strength and bold",
                fg: rgb(255, 255, 255),
                bg: rgb(0, 0, 0),
                active: true,
                expected: StatusbarText {
                    primary: rgb(255, 255, 255),
                    secondary: rgb(179, 179, 179),
                    primary_bold: true,
                },
            },
            TextCase {
                // inactive => primary alpha 0.5: 0 + 255 * 0.5 = 127.5 -> 128.
                // secondary alpha 0.7 * 0.5 = 0.35: 0 + 255 * 0.35 = 89.25 -> 89.
                desc: "an inactive pane dims both lines and is not bold",
                fg: rgb(255, 255, 255),
                bg: rgb(0, 0, 0),
                active: false,
                expected: StatusbarText {
                    primary: rgb(128, 128, 128),
                    secondary: rgb(89, 89, 89),
                    primary_bold: false,
                },
            },
            TextCase {
                // Inactive over grey, so the blend's direction shows: primary α 0.5 -> (120, 70, 20), secondary
                // α 0.35 -> (96, 61, 26). Over black they would be (100, 50, 0) and (70, 35, 0): blue falls to 0.
                desc: "the blend is toward the background, not toward black",
                fg: rgb(200, 100, 0),
                bg: rgb(40, 40, 40),
                active: false,
                expected: StatusbarText {
                    primary: rgb(120, 70, 20),
                    secondary: rgb(96, 61, 26),
                    primary_bold: false,
                },
            },
            TextCase {
                // Active over grey: primary α 1.0 is fg exactly; secondary α 0.7 -> 40 + (fg - 40) * 0.7 =
                // (152, 82, 12), blue being 40 - 28, not 28.
                desc: "an active pane over a non-black background is untouched",
                fg: rgb(200, 100, 0),
                bg: rgb(40, 40, 40),
                active: true,
                expected: StatusbarText {
                    primary: rgb(200, 100, 0),
                    secondary: rgb(152, 82, 12),
                    primary_bold: true,
                },
            },
        ];

        for case in &cases {
            let got = statusbar_text(case.fg, case.bg, case.active);
            assert_eq!(
                got, case.expected,
                "case: {} — statusbar_text({:?}, {:?}, active = {}). The primary line \
                 is the editor foreground at full strength when the pane is active \
                 and at half when it is not; the secondary is a further 0.7 of that; \
                 both blend toward the BACKGROUND, so a channel that fell to 0 where \
                 the background is grey means the rule became a composite over black.",
                case.desc, case.fg, case.bg, case.active
            );
        }
    }
}
