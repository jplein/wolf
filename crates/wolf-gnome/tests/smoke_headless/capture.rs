//! Screenshots and what is read off them: decoding a `grim` capture, sample bands, a
//! colour's extent, OCR of a capture or a band crop, and `capture_row_hits`, which prints a
//! kept capture's per-row hits.

use super::*;

/// Asserts the retained screenshot exists and is non-empty.
pub(crate) fn assert_png_present(smoke: &str, out_png: &Path) {
    let meta = std::fs::metadata(out_png).unwrap_or_else(|e| {
        panic!(
            "{smoke}: expected screenshot {} to exist after its cage scenario, but: {e}",
            out_png.display()
        )
    });
    assert!(
        meta.len() > 0,
        "{smoke}: screenshot {} exists but is empty (grim produced no image data)",
        out_png.display()
    );
}

/// A pixel's colour as `(r, g, b)`. No alpha: see [`decode_capture`].
pub(crate) type Rgb8 = (u8, u8, u8);

/// Bytes per pixel in a decoded `grim` capture. Four even for
/// [`cairo::Format::Rgb24`], whose fourth byte is PADDING — see [`decode_capture`].
const CAPTURE_BYTES_PER_PIXEL: usize = 4;

/// How far inside a pane's own left and right edges the sampled columns start.
///
/// It clears three things at once, and names them rather than its number. First, half
/// of the `gtk::Paned` handle between the two panes — this binary deliberately never
/// models that handle's width, so the boundary between the two halves is known only
/// to within it. Second, the pane's own `editor_inset::EDITOR_PADDING_PX` gutter.
/// Third, the WebKit scrollbar a document taller than its viewport would draw down
/// the view's right edge (this fixture is far shorter than that, so the clearance is
/// belt-and-braces there).
///
/// FOUR paddings, because the padding is the only one of the three whose size this
/// file knows: at the pinned output that is 80 px, against a GTK handle of
/// single-digit pixels and a scrollbar of roughly fifteen. Derived values at
/// 1280x720: the preview band spans columns 846..1200 and the editor band 331..686.
pub(crate) const BAND_X_INSET_PX: f64 = 4.0 * wolf_gnome::editor_inset::EDITOR_PADDING_PX;

/// How far above the output's bottom edge the sampled rows stop.
///
/// It clears the window's full-width command-line strip, the pane's own bottom
/// `EDITOR_PADDING_PX` gutter, and the message toast that would sit above the strip
/// if the captive Neovim emitted one. SIX paddings — 120 px at the pinned output —
/// against a strip one grid row tall (44 px at [`SMOKE_FONT_PT`]) plus that 20 px
/// gutter. Derived value: the sampled rows end at y = 600.
pub(crate) const BAND_BOTTOM_CLEARANCE_PX: f64 = 6.0 * wolf_gnome::editor_inset::EDITOR_PADDING_PX;

/// A rectangle of output pixels this smoke samples, in absolute compositor
/// coordinates. Half-open on both axes: `x0 <= x < x1`, `y0 <= y < y1`.
///
/// A struct rather than four loose `usize`s because the samplers below would
/// otherwise take five and six arguments — `clippy::too_many_arguments` territory —
/// and because four same-typed positional arguments are exactly the shape a later
/// edit transposes silently.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SampleRect {
    pub(crate) x0: usize,
    pub(crate) x1: usize,
    pub(crate) y0: usize,
    pub(crate) y1: usize,
}

impl SampleRect {
    /// How many pixels the rectangle covers.
    pub(crate) fn pixels(self) -> usize {
        (self.x1 - self.x0) * (self.y1 - self.y0)
    }
}

/// A decoded `grim` capture: its pixels COPIED out of the cairo surface, plus the
/// three numbers needed to address them.
pub(crate) struct Capture {
    /// The surface's bytes, owned. See [`decode_capture`] for why they are copied.
    pub(crate) data: Vec<u8>,
    /// Bytes per row, which is NOT `width * 4` in general.
    pub(crate) stride: usize,
    /// The capture's width in pixels.
    pub(crate) width: usize,
    /// The capture's height in pixels.
    pub(crate) height: usize,
}

impl Capture {
    /// The `(r, g, b)` at `(x, y)`.
    ///
    /// Little-endian byte order inside a pixel is `B, G, R, X`. The fourth byte is
    /// read by NOTHING here — see [`decode_capture`].
    pub(crate) fn pixel(&self, x: usize, y: usize) -> Rgb8 {
        let i = y * self.stride + x * CAPTURE_BYTES_PER_PIXEL;
        (self.data[i + 2], self.data[i + 1], self.data[i])
    }

    /// How many pixels inside `rect` are exactly `colour`.
    pub(crate) fn count_exactly(&self, rect: SampleRect, colour: Rgb8) -> usize {
        let mut hits = 0;
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                if self.pixel(x, y) == colour {
                    hits += 1;
                }
            }
        }
        hits
    }

    /// For each row `rect.y0..rect.y1`, top to bottom, how many of its pixels in
    /// `rect.x0..rect.x1` are exactly `colour`: the count `preview_render.rs`'s
    /// majority run scan compares per row. [`row_hits_listing`] prints it.
    pub(crate) fn row_hits(&self, rect: SampleRect, colour: Rgb8) -> Vec<usize> {
        (rect.y0..rect.y1)
            .map(|y| {
                (rect.x0..rect.x1)
                    .filter(|&x| self.pixel(x, y) == colour)
                    .count()
            })
            .collect()
    }

    /// The first COLUMN inside `rect` at least `min_off` of whose sampled rows are NOT
    /// `colour`, or `None` if there is none.
    ///
    /// The far edge of a filled surface, located from the SURFACE side rather than from
    /// whatever lies beyond it. An outset `box-shadow` is a band of NEITHER colour: a
    /// scan for the far side's exact value walks through the shadow and reports an edge
    /// several columns past the surface it was asked about, which is a rectangle that
    /// silently contains pixels the surface never painted.
    ///
    /// `min_off` is what keeps the formulation usable on a surface with ROUNDED corners,
    /// where a line near the edge is mostly the surface and partly not. A threshold of
    /// one would stop at the first line the corner's arc touches — and on a scan that
    /// starts inside those lines, that is the scan's own first line, so the located edge
    /// would sit at the scan's start whatever the surface did. See
    /// `PICKOVER_EDGE_MIN_NON_FILL_PX` for the measured separation its one caller
    /// relies on.
    pub(crate) fn first_column_past_surface(
        &self,
        rect: SampleRect,
        colour: Rgb8,
        min_off: usize,
    ) -> Option<usize> {
        (rect.x0..rect.x1).find(|&x| {
            (rect.y0..rect.y1)
                .filter(|&y| self.pixel(x, y) != colour)
                .count()
                >= min_off
        })
    }

    /// [`Self::first_column_past_surface`]'s transpose: the first ROW in `rows` at least
    /// `min_off` of whose sampled `columns` are NOT `colour`, or `None` if there is
    /// none. That doc comment carries the reasoning for both.
    ///
    /// It takes two tuples rather than a [`SampleRect`]: `rows` is the range scanned and
    /// `columns` the span sampled.
    ///
    /// An EMPTY `columns` span makes every row read zero not-matching pixels, so the
    /// scan runs off the end of `rows` and answers `None` rather than answering its own
    /// first row. The caller establishes a non-empty span before calling — see assertion
    /// 6 of `file_picker_covers_the_live_preview_under_cage`, which is ordered ahead of
    /// this scan for exactly that reason.
    pub(crate) fn first_row_past_surface(
        &self,
        columns: (usize, usize),
        rows: (usize, usize),
        colour: Rgb8,
        min_off: usize,
    ) -> Option<usize> {
        let (x0, x1) = columns;
        let (y0, y1) = rows;
        (y0..y1).find(|&y| (x0..x1).filter(|&x| self.pixel(x, y) != colour).count() >= min_off)
    }
}

/// `count / total`, with both sides widened to `f64` without an `as` cast.
///
/// `u32` is the intermediate because `f64::from(u32)` is lossless and a sampled band
/// is tens of thousands of pixels, so the narrowing can only fail on a rect that is
/// already nonsense.
pub(crate) fn band_fraction(count: usize, total: usize, what: &str) -> f64 {
    assert!(
        total > 0,
        "{what}: the sampled band is EMPTY, so every fraction computed from it would be a division \
         by zero and every threshold below would be vacuous. Re-derive the band's rectangle from \
         CAGE_OUTPUT_*_EXPECTED and OVERLAY_ORIGIN_*_EXPECTED."
    );
    let numerator = u32::try_from(count)
        .unwrap_or_else(|e| panic!("{what}: pixel count {count} does not fit in a u32 ({e})"));
    let denominator = u32::try_from(total)
        .unwrap_or_else(|e| panic!("{what}: band size {total} does not fit in a u32 ({e})"));
    f64::from(numerator) / f64::from(denominator)
}

/// [`Capture::row_hits`]'s `hits` over `rect`, as one line for a failure message: the
/// column span and its width, the strict-majority threshold, and each row's count, a run
/// of rows with equal counts collapsed into one `ya..=yb: n` entry.
pub(crate) fn row_hits_listing(rect: SampleRect, hits: &[usize]) -> String {
    let width = rect.x1 - rect.x0;
    let mut entries = Vec::new();
    let mut start = 0;
    while start < hits.len() {
        let mut end = start;
        while end + 1 < hits.len() && hits[end + 1] == hits[start] {
            end += 1;
        }
        entries.push(format!(
            "{}..={}: {}",
            rect.y0 + start,
            rect.y0 + end,
            hits[start]
        ));
        start = end + 1;
    }
    format!(
        "per-row exact hits over columns {}..{} ({width} px; a majority is more than {}): {}",
        rect.x0,
        rect.x1,
        width / 2,
        entries.join(", ")
    )
}

/// Rounds a derived pixel coordinate to the `usize` index [`Capture::pixel`]
/// addresses rows and columns with, through [`pixel_target`]'s finite-and-in-range
/// check — never a bare `as` cast.
pub(crate) fn pixel_index(value: f64, what: &str) -> usize {
    let rounded = pixel_target(value, what);
    usize::try_from(rounded).unwrap_or_else(|e| {
        panic!(
            "{what} = {rounded} is not a usable pixel index ({e}). `pixel_target` has already \
             proved it non-negative and finite, so this is unreachable unless that bound changed."
        )
    })
}

/// Decodes one `grim` capture into owned pixels, checking its format and size first.
///
/// ## Two PNG facts a later reader will "simplify" back, both MEASURED
///
/// **The decoded format is [`cairo::Format::Rgb24`], NOT `ARgb32`.** `grim` writes an
/// OPAQUE PNG, so cairo picks the format with no alpha channel. A decoder written
/// against `paint_golden.rs`'s in-memory surfaces — which really are `ARgb32` —
/// asserts the wrong one and fails on a perfectly good capture.
///
/// **The little-endian byte order inside a pixel is `B, G, R, X`, where the fourth
/// byte is PADDING and not alpha.** Cairo keeps the 32-bit stride for `Rgb24`, so the
/// arithmetic is the same as `ARgb32`'s and only the meaning of the last byte
/// changes. Its contents are UNDEFINED, so nothing here may read it — which is why
/// [`Rgb8`] carries no alpha component and why every comparison in this smoke is on
/// three channels.
///
/// ## Why the bytes are copied
///
/// `ImageSurface::data` hands out a borrow of the live surface and refuses while any
/// other reference exists. Copying into an owned `Vec` and dropping the surface here
/// means no caller has to keep the surface alive alongside its samples, and no
/// assertion below can fail to compile for a borrow reason that has nothing to do
/// with what it is measuring.
///
/// This is also ASSERTION 2 of
/// `preview_document_follows_the_configured_appearance_under_cage`: the size check
/// is what makes every derived rectangle in this section mean what it says.
pub(crate) fn decode_capture(path: &Path, smoke: &str, label: &str) -> Capture {
    let mut file = std::fs::File::open(path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not open {label}'s capture {}: {e}. The scenario runs `grim` under \
             `set -eu`, so a cage status of 0 with no file here means grim wrote somewhere else.",
            path.display()
        )
    });
    let mut surface = ImageSurface::create_from_png(&mut file).unwrap_or_else(|e| {
        panic!(
            "{smoke}: cairo could not decode {label}'s capture {} as a PNG: {e}. A zero-length \
             file means `grim` produced no image data; a decode error on a non-empty file means \
             it is not a PNG at all.",
            path.display()
        )
    });
    let format = surface.format();
    assert!(
        matches!(format, Format::Rgb24),
        "{smoke}: {label}'s capture {} decoded as {format:?}, not Rgb24. `grim` writes an OPAQUE \
         PNG and cairo picks the format with no alpha channel for one, so Rgb24 is what a real \
         capture gives. An ARgb32 here means the file did not come from `grim`. Do NOT relax this \
         to accept both: the per-pixel byte layout this smoke reads is written down against Rgb24 \
         in `decode_capture`'s doc comment, and its fourth byte is PADDING rather than alpha.",
        path.display()
    );
    let width = usize::try_from(surface.width())
        .unwrap_or_else(|e| panic!("{smoke}: {label}'s capture has a negative width ({e})"));
    let height = usize::try_from(surface.height())
        .unwrap_or_else(|e| panic!("{smoke}: {label}'s capture has a negative height ({e})"));
    let stride = usize::try_from(surface.stride())
        .unwrap_or_else(|e| panic!("{smoke}: {label}'s capture has a negative stride ({e})"));

    let want_w = usize::try_from(CAGE_OUTPUT_W_EXPECTED)
        .expect("CAGE_OUTPUT_W_EXPECTED is a small positive literal");
    let want_h = usize::try_from(CAGE_OUTPUT_H_EXPECTED)
        .expect("CAGE_OUTPUT_H_EXPECTED is a small positive literal");
    assert!(
        width == want_w && height == want_h,
        "{smoke}: {label}'s capture {} is {width}x{height}, not the {want_w}x{want_h} this binary \
         pins as the cage output. EVERY sampling rectangle in this smoke is derived from those two \
         numbers plus OVERLAY_ORIGIN_*_EXPECTED, so a different output size does not merely shift \
         the bands — it aims them at panes that are not where they were measured, and every \
         assertion on them would be reading the wrong region while still producing plausible \
         percentages. Re-measure the output and the overlay origin together; do not adjust one.",
        path.display()
    );
    assert!(
        stride >= width * CAPTURE_BYTES_PER_PIXEL,
        "{smoke}: {label}'s capture reports a stride of {stride} bytes for {width} pixels, which \
         is less than the {} its own format needs. Every pixel read would then run into the \
         previous row. This is a cairo invariant, so a failure here means the surface is not the \
         image surface it claims to be.",
        width * CAPTURE_BYTES_PER_PIXEL
    );

    let data = surface
        .data()
        .unwrap_or_else(|e| {
            panic!(
                "{smoke}: cairo refused to lend {label}'s decoded pixels ({e}). That happens when \
                 another reference to the surface is still alive, which cannot be the case here."
            )
        })
        .to_vec();
    drop(surface);

    Capture {
        data,
        stride,
        width,
        height,
    }
}

/// The capture reader a diagnosis calls: [`decode_capture`], [`Capture::row_hits`] and
/// [`row_hits_listing`], checked against a capture it paints, then pointed at a kept one.
///
/// ## What it checks
///
/// It paints a [`CAGE_OUTPUT_W_EXPECTED`] x [`CAGE_OUTPUT_H_EXPECTED`] `Rgb24` surface
/// through cairo, writes it as a PNG and reads it back through [`decode_capture`]. Over a
/// 100-column span, the fill colour covers 10 rows fully and 5 rows at exactly half, so
/// the listing shows a run that is one pixel short of a majority. Two look-alikes must
/// read zero: the fill one blue step off below the half rows, and the fill itself just
/// right of the span. The fill's channels all differ, so a decoder reading `R, G, B` in
/// the wrong order reads zero everywhere.
///
/// ## Reading a kept capture
///
/// With `WOLF_CAPTURE_PNG` naming a capture, it then prints that capture's listing for
/// `WOLF_CAPTURE_COLOUR` (`rrggbb`, required) over `WOLF_CAPTURE_RECT` (`x0,y0,x1,y1`,
/// half-open, default the whole capture). The capture must be the pinned output size,
/// which [`decode_capture`] asserts.
///
/// No compositor, no cage slot and no subprocess; its file lives under `temp_dir()`.
#[test]
fn capture_row_hits() {
    const GUARD: &str = "capture_row_hits";
    const FILL: Rgb8 = (0x30, 0x60, 0x90);
    const NEAR_FILL: Rgb8 = (0x30, 0x60, 0x91);
    let span = SampleRect {
        x0: 200,
        x1: 300,
        y0: 95,
        y1: 120,
    };

    let w = i32::try_from(CAGE_OUTPUT_W_EXPECTED).expect("the pinned output width fits an i32");
    let h = i32::try_from(CAGE_OUTPUT_H_EXPECTED).expect("the pinned output height fits an i32");
    let surface = ImageSurface::create(Format::Rgb24, w, h)
        .unwrap_or_else(|e| panic!("{GUARD}: cairo could not create a {w}x{h} surface: {e}"));
    {
        let cr = Context::new(&surface)
            .unwrap_or_else(|e| panic!("{GUARD}: cairo could not draw on the surface: {e}"));
        let paint = |colour: Rgb8, x: f64, y: f64, rw: f64, rh: f64| {
            cr.set_source_rgb(
                f64::from(colour.0) / 255.0,
                f64::from(colour.1) / 255.0,
                f64::from(colour.2) / 255.0,
            );
            cr.rectangle(x, y, rw, rh);
            cr.fill()
                .unwrap_or_else(|e| panic!("{GUARD}: cairo could not fill a rectangle: {e}"));
        };
        paint((0, 0, 0), 0.0, 0.0, f64::from(w), f64::from(h));
        paint(FILL, 200.0, 100.0, 100.0, 10.0);
        paint(FILL, 200.0, 110.0, 50.0, 5.0);
        paint(NEAR_FILL, 200.0, 115.0, 100.0, 5.0);
        paint(FILL, 300.0, 95.0, 100.0, 25.0);
    }
    let png =
        std::env::temp_dir().join(format!("wolf-capture-row-hits-{}.png", std::process::id()));
    {
        let mut file = std::fs::File::create(&png)
            .unwrap_or_else(|e| panic!("{GUARD}: could not create {}: {e}", png.display()));
        surface
            .write_to_png(&mut file)
            .unwrap_or_else(|e| panic!("{GUARD}: cairo could not write {}: {e}", png.display()));
    }
    drop(surface);
    let capture = decode_capture(&png, GUARD, "the painted capture");
    let _ = std::fs::remove_file(&png);

    let mut want = vec![0; 5];
    want.extend([100; 10]);
    want.extend([50; 5]);
    want.extend([0; 5]);
    let hits = capture.row_hits(span, FILL);
    assert_eq!(
        hits, want,
        "{GUARD}: Capture::row_hits over {span:?} read {hits:?}, expected 0 for rows 95..=99, 100 \
         for 100..=109, 50 for 110..=114 and 0 for 115..=119. Zero everywhere means the pixel \
         read takes the channels in the wrong order, or the PNG round trip changed the colour. \
         Non-zero first or last rows mean the count reaches the fill right of the span, or \
         counts the one-step-off look-alike below the half rows as a hit, so it is not exact."
    );
    let listing = row_hits_listing(span, &hits);
    let want_listing = "per-row exact hits over columns 200..300 (100 px; a majority is more \
                        than 50): 95..=99: 0, 100..=109: 100, 110..=114: 50, 115..=119: 0";
    assert_eq!(
        listing, want_listing,
        "{GUARD}: row_hits_listing printed {listing:?}, expected {want_listing:?}. Row numbers \
         off by the span's top mean the listing indexes rows from 0; one entry per row means \
         equal counts are no longer collapsed; a wrong threshold misstates which rows the \
         majority scans accept."
    );

    let Some(kept) = std::env::var_os("WOLF_CAPTURE_PNG") else {
        return;
    };
    let kept = PathBuf::from(kept);
    let colour = std::env::var("WOLF_CAPTURE_COLOUR")
        .ok()
        .and_then(|raw| {
            let raw = raw.trim().trim_start_matches('#');
            if raw.len() != 6 {
                return None;
            }
            let byte = |i: usize| u8::from_str_radix(raw.get(i..i + 2)?, 16).ok();
            Some((byte(0)?, byte(2)?, byte(4)?))
        })
        .unwrap_or_else(|| {
            panic!(
                "{GUARD}: WOLF_CAPTURE_PNG is set, so WOLF_CAPTURE_COLOUR must name the colour to \
                 count as six hex digits, rrggbb; it reads {:?}",
                std::env::var("WOLF_CAPTURE_COLOUR")
            )
        });
    let capture = decode_capture(&kept, GUARD, "WOLF_CAPTURE_PNG");
    let rect = match std::env::var("WOLF_CAPTURE_RECT") {
        Err(_) => SampleRect {
            x0: 0,
            x1: capture.width,
            y0: 0,
            y1: capture.height,
        },
        Ok(raw) => {
            let parts: Vec<usize> = raw
                .split(',')
                .map(|part| part.trim().parse::<usize>())
                .collect::<Result<_, _>>()
                .unwrap_or_else(|e| {
                    panic!("{GUARD}: WOLF_CAPTURE_RECT={raw:?} is not x0,y0,x1,y1 ({e})")
                });
            let [x0, y0, x1, y1] = parts[..] else {
                panic!("{GUARD}: WOLF_CAPTURE_RECT={raw:?} is not four numbers x0,y0,x1,y1");
            };
            assert!(
                x0 < x1 && y0 < y1 && x1 <= capture.width && y1 <= capture.height,
                "{GUARD}: WOLF_CAPTURE_RECT={raw:?} is empty or reaches outside the {}x{} \
                 capture; it is half-open, x0 <= x < x1 and y0 <= y < y1",
                capture.width,
                capture.height
            );
            SampleRect { x0, x1, y0, y1 }
        }
    };
    eprintln!(
        "{GUARD} readings: {} for {colour:?} over {rect:?}: {}",
        kept.display(),
        row_hits_listing(rect, &capture.row_hits(rect, colour))
    );
}

/// Runs `tesseract <png> stdout --psm 11` and returns its lowercased text output.
/// (`--psm 11` — "sparse text" — is needed because the default page-segmentation
/// mode returns empty on the sparse, light-on-dark editor grid.) Panics with the
/// captured stderr if tesseract fails to run or exits non-zero.
///
/// This is the reader every smoke but one uses, and its mode is deliberately fixed
/// rather than a parameter. The one exception reads the page a SECOND time through
/// `ocr_uniform_block_to_lowercase`; that function's doc says why, and nothing
/// about this one changes for it.
pub(crate) fn ocr_to_lowercase(png: &Path) -> String {
    let output = Command::new("tesseract")
        .arg(png)
        .arg("stdout")
        .arg("--psm")
        .arg("11")
        .output()
        .expect("failed to spawn `tesseract` for OCR");
    assert!(
        output.status.success(),
        "tesseract failed on {} ({}): {}",
        png.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_lowercase()
}

/// Crops `band` out of an already-taken capture, writes the crop to `band_png`, and
/// returns `tesseract <band_png> stdout --psm 11` lowercased.
///
/// A THIRD reader, used by `terminal_drawer_opens_and_is_not_persisted_under_cage`,
/// by the project-search smokes,
/// `search_panel_streams_results_and_opens_the_match_under_cage` and
/// `search_chord_reveals_the_sidebar_and_escape_returns_to_the_editor_under_cage`,
/// and by `empty_state_shows_open_folder_button_under_cage`. The search smokes crop
/// for a different reason than the drawer's: their claim is WHICH half of the window
/// draws a search result, the sidebar or the pane area, and a whole-page reading
/// cannot say where on the page a word was. Their bands are `projsearch_sidebar_band`
/// and `projsearch_pane_band`, and the `--psm 11` at them is NOT measured; a misread
/// there is first a question for the crop. The empty-state smoke's claim is of the same
/// kind, that a button's label lies below the suggested-action pill, and its band is
/// derived from that pill's box.
///
/// ## Why it crops instead of taking a second `grim`
///
/// The sample is limited to the band below the drawer's statusbar, the region
/// measured stable across runs — `drawer_band_rect` owns that derivation and the
/// md5 evidence behind it. Doing the limiting with a second, region-limited
/// `grim` would sample a DIFFERENT INSTANT: the marker leg's capture is deliberately
/// taken right after the marker line runs, before any readback scrolls the one-row
/// drawer, and a second capture would be after several more keystrokes. Cropping the
/// retained PNG keeps every assertion about one frame.
///
/// The crop is RETAINED as its own file rather than being a temporary, because a
/// failing band assertion is unreadable without it: the panic prints the OCR text,
/// and the only way to tell "the band is blank" from "tesseract misread a marker
/// that is plainly there" is to look at the pixels that were fed to it.
///
/// ## Why it is a separate function rather than a mode/rect parameter on
/// [`ocr_to_lowercase`]
///
/// The same reason `ocr_uniform_block_to_lowercase` gives, and it applies with more
/// force to a RECTANGLE than to a mode: an optional crop on the shared reader is a
/// value a later change can pass wrongly from a call site that looks unrelated, and
/// the symptom would be a distant smoke reading a fraction of its own page while
/// still finding enough of its term to pass. The reader every other OCR assertion
/// depends on stays a fixed, unparameterized command over a whole file.
///
/// The `--psm 11` here is the same sparse-text mode, and it is MEASURED at this band:
/// in a measured run the crop's entire OCR output was the single token
/// `ZZDRAWERMARK]` — the marker, one stray bracket, and no statusbar ink at all, which
/// is the band's placement and the mode's suitability in one reading. If the marker is
/// visibly present in the retained crop and the assertion still fails, `--psm 6` is the
/// first thing to try —
/// `ocr_uniform_block_to_lowercase`'s doc comment carries the precedent, including
/// the measured case where a narrow column read correctly in one mode and not the
/// other.
pub(crate) fn ocr_band_to_lowercase(
    png: &Path,
    band: SampleRect,
    band_png: &Path,
    smoke: &str,
) -> String {
    let capture = decode_capture(png, smoke, "the banded capture");

    // Non-vacuity: an empty band panics below or hands tesseract a blank image, which passes every
    // must-not-contain.
    assert!(
        band.x0 < band.x1 && band.y0 < band.y1,
        "{smoke}: the sampled band {band:?} is empty or inverted, so there is nothing to read. \
         Re-derive it from the function that built it rather than adjusting the assertion."
    );
    assert!(
        band.x1 <= capture.width && band.y1 <= capture.height,
        "{smoke}: the sampled band {band:?} runs past the {}x{} capture. Every band is derived \
         from CAGE_OUTPUT_*_EXPECTED, OVERLAY_ORIGIN_*_EXPECTED or a production function, so this \
         means the cage output size has moved and the band is aimed at pixels that do not exist.",
        capture.width,
        capture.height
    );

    let width = i32::try_from(band.x1 - band.x0)
        .unwrap_or_else(|e| panic!("{smoke}: the band's width does not fit in an i32 ({e})"));
    let height = i32::try_from(band.y1 - band.y0)
        .unwrap_or_else(|e| panic!("{smoke}: the band's height does not fit in an i32 ({e})"));
    let mut crop = ImageSurface::create(Format::Rgb24, width, height).unwrap_or_else(|e| {
        panic!("{smoke}: could not create the {width}x{height} band surface: {e}")
    });
    let stride = usize::try_from(crop.stride())
        .unwrap_or_else(|e| panic!("{smoke}: the band surface has a negative stride ({e})"));
    {
        let mut data = crop
            .data()
            .unwrap_or_else(|e| panic!("{smoke}: cairo refused to lend the band's pixels ({e})"));
        for (row, y) in (band.y0..band.y1).enumerate() {
            for (col, x) in (band.x0..band.x1).enumerate() {
                let (r, g, b) = capture.pixel(x, y);
                let i = row * stride + col * CAPTURE_BYTES_PER_PIXEL;
                // Little-endian `B, G, R, X`, as `Capture::pixel` reads it; the padding byte is set so the buffer
                // holds no uninitialized bytes.
                data[i] = b;
                data[i + 1] = g;
                data[i + 2] = r;
                data[i + 3] = 0xff;
            }
        }
    }
    let mut file = std::fs::File::create(band_png).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not create the band crop {}: {e}",
            band_png.display()
        )
    });
    crop.write_to_png(&mut file).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not write the band crop {}: {e}. `cairo`'s `png` feature is enabled \
             unconditionally in this crate's Cargo.toml, so this is not a feature-flag problem.",
            band_png.display()
        )
    });
    drop(file);

    let output = Command::new("tesseract")
        .arg(band_png)
        .arg("stdout")
        .arg("--psm")
        .arg("11")
        .output()
        .expect("failed to spawn `tesseract` for OCR of a band crop");
    assert!(
        output.status.success(),
        "{smoke}: tesseract failed on the band crop {} ({}): {}. The crop is written by this binary \
         rather than by `grim`, so a failure here is about the crop — an empty rectangle, or a \
         surface cairo would not encode — and not about what the app rendered.",
        band_png.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_lowercase()
}

/// The extent of the rows and columns of `area` that each carry at least `min_run`
/// pixels of exactly `colour`: from the first such row to the last, and the first such
/// column to the last. `None` when no row or no column qualifies.
///
/// A count per line rather than a run, so the glyphs drawn across a row of a document
/// lower its count without breaking the extent; and a threshold rather than any pixel,
/// so a stray coincidence of the colour elsewhere cannot widen it.
pub(crate) fn colour_extent(
    capture: &Capture,
    area: SampleRect,
    colour: Rgb8,
    min_run: usize,
) -> Option<SampleRect> {
    let rows: Vec<usize> = (area.y0..area.y1)
        .filter(|&y| {
            (area.x0..area.x1)
                .filter(|&x| capture.pixel(x, y) == colour)
                .count()
                >= min_run
        })
        .collect();
    let columns: Vec<usize> = (area.x0..area.x1)
        .filter(|&x| {
            (area.y0..area.y1)
                .filter(|&y| capture.pixel(x, y) == colour)
                .count()
                >= min_run
        })
        .collect();
    Some(SampleRect {
        x0: *columns.first()?,
        x1: *columns.last()? + 1,
        y0: *rows.first()?,
        y1: *rows.last()? + 1,
    })
}
