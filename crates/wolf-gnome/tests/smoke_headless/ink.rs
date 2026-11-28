//! The ink mask both symbols tests measure with: which pixels of a window are ink, and the two
//! measures that compare two masks.
//!
//! `main.rs` declares it for the symbols smoke, and `symbols_fallback.rs` compiles this file
//! through `#[path]`, so the smoke and the pixel test read glyphs the same way.

/// A pixel's `(r, g, b)`.
pub type Rgb8 = (u8, u8, u8);

/// Anything whose pixels can be read: a capture, or a reference painted in-process.
pub trait Pixels {
    fn rgb(&self, x: usize, y: usize) -> Rgb8;
}

/// A half-open rectangle of pixels in one image's own coordinates: `x0 <= x < x1`,
/// `y0 <= y < y1`.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub x0: usize,
    pub x1: usize,
    pub y0: usize,
    pub y1: usize,
}

/// The largest per-channel difference between `a` and `b`.
pub fn channel_distance(a: Rgb8, b: Rgb8) -> u8 {
    a.0.abs_diff(b.0)
        .max(a.1.abs_diff(b.1))
        .max(a.2.abs_diff(b.2))
}

/// Which pixels of a window are ink.
pub struct Mask {
    w: usize,
    h: usize,
    ink: Vec<bool>,
}

impl Mask {
    /// `window` of `image`: a pixel is ink when its [`channel_distance`] from `bg` is more than
    /// half `fg`'s. It asserts nothing about its inputs, so a caller checks its own premises: that
    /// `window` lies inside `image`, and that `fg` and `bg` differ, without which no pixel is ink.
    pub fn of(image: &dyn Pixels, window: Window, fg: Rgb8, bg: Rgb8) -> Self {
        let threshold = f64::from(channel_distance(fg, bg)) / 2.0;
        let mut ink = Vec::new();
        for y in window.y0..window.y1 {
            for x in window.x0..window.x1 {
                ink.push(f64::from(channel_distance(image.rgb(x, y), bg)) > threshold);
            }
        }
        Self {
            w: window.x1 - window.x0,
            h: window.y1 - window.y0,
            ink,
        }
    }

    /// How many pixels are ink.
    pub fn count(&self) -> usize {
        self.ink.iter().filter(|&&ink| ink).count()
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.ink[y * self.w + x]
    }

    /// Whether any pixel within one pixel of `(x, y)`, Chebyshev distance, is ink.
    fn near(&self, x: usize, y: usize) -> bool {
        (x.saturating_sub(1)..=(x + 1).min(self.w - 1))
            .any(|nx| (y.saturating_sub(1)..=(y + 1).min(self.h - 1)).any(|ny| self.at(nx, ny)))
    }
}

/// The ink of `a` with no ink of `b` within one pixel, plus the same the other way, over the ink
/// of both: 0.0 for the same glyph in the same place, near 1.0 for glyphs that share no stroke.
/// Two empty windows are 0.0, so every caller also checks that its reference holds ink. Panics
/// when the masks differ in size.
pub fn ink_distance(a: &Mask, b: &Mask) -> f64 {
    assert!(
        a.w == b.w && a.h == b.h,
        "two windows of different sizes compared"
    );
    let stray = |p: &Mask, q: &Mask| {
        (0..p.h)
            .flat_map(|y| (0..p.w).map(move |x| (x, y)))
            .filter(|&(x, y)| p.at(x, y) && !q.near(x, y))
            .count()
    };
    let total = a.count() + b.count();
    if total == 0 {
        return 0.0;
    }
    (stray(a, b) + stray(b, a)) as f64 / total as f64
}

/// The pixels that are ink in exactly one of `a` and `b`, over the pixels that are ink in either:
/// the measure for "differs". It has no tolerance, so a glyph drawn inside a solid one, as the hex
/// box sits inside U+F07B, still counts as different where [`ink_distance`] reads them as near. It
/// is never below [`ink_distance`] for the same pair. Two empty windows are 0.0. Panics when the
/// masks differ in size.
pub fn ink_xor(a: &Mask, b: &Mask) -> f64 {
    assert!(
        a.w == b.w && a.h == b.h,
        "two windows of different sizes compared"
    );
    let (one, either) = a
        .ink
        .iter()
        .zip(&b.ink)
        .fold((0usize, 0usize), |(one, either), (&p, &q)| {
            (one + usize::from(p != q), either + usize::from(p || q))
        });
    if either == 0 {
        return 0.0;
    }
    one as f64 / either as f64
}
