//! The header bar's pane mode icons against the artwork they redraw: each symbolic file of
//! `resources/icons/toolbar/` must draw the shapes of its kind's dark file, which macOS shows,
//! so that the two platforms' icons cannot drift apart (`specs/window-toolbar.md`, Icons).
//!
//! It renders both files with `rsvg-convert`, which the Linux dev shell's librsvg puts on `PATH`,
//! and compares their alpha, so the files' fills, which GTK never shows on a symbolic icon, play
//! no part. A missing `rsvg-convert` fails the test.

use std::path::{Path, PathBuf};
use std::process::Command;

use cairo::{Format, ImageSurface};
use wolf_gnome::pane_mode_ui::{icon_name, PaneMode, MODES};

/// The side, in pixels, each icon is rendered at: large enough that an outline's antialiasing
/// is a small share of a shape's edge.
const PI_RENDER_PX: i32 = 96;

/// The most two renders of the same shapes may differ by in any pixel's alpha, of 255.
///
/// At [`PI_RENDER_PX`], a stroke and the filled outline of that stroke differ by at most 31,
/// from where their antialiasing falls, while a changed shape or a changed opacity differs by
/// 127 or more: the edit and edit-in-place icons, whose rows differ only in opacity, differ by
/// up to 127, and the preview against the edit icon by 255.
const PI_MAX_ALPHA_DIFF: u8 = 48;

/// The checkout's icon directory, from this crate's manifest directory.
fn toolbar_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/icons/toolbar")
}

/// The dark file of `mode`'s kind, named by hand: `pane-mode-<kind>-dark.svg`.
fn dark_file(mode: PaneMode) -> &'static str {
    match mode {
        PaneMode::Edit => "pane-mode-edit-dark.svg",
        PaneMode::EditInPlace => "pane-mode-edit-in-place-dark.svg",
        PaneMode::Preview => "pane-mode-preview-dark.svg",
    }
}

/// The alpha of every pixel of `svg` rendered at [`PI_RENDER_PX`] square into `scratch`.
fn render_alpha(svg: &Path, scratch: &Path) -> Vec<u8> {
    let name = svg
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_else(|| panic!("{} has no UTF-8 file stem", svg.display()));
    let png = scratch.join(format!("{name}.png"));
    let side = PI_RENDER_PX.to_string();
    let output = Command::new("rsvg-convert")
        .args([
            "--width", &side, "--height", &side, "--format", "png", "--output",
        ])
        .arg(&png)
        .arg(svg)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "could not run `rsvg-convert` ({e}). It comes with the Linux dev shell's \
                 librsvg: run this test inside `nix develop`."
            )
        });
    assert!(
        output.status.success(),
        "`rsvg-convert` failed on {} ({}): {}. A missing file means the icon is not where \
         `resources/icons/toolbar/` keeps it; a parse error means the SVG is malformed.",
        svg.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let mut file = std::fs::File::open(&png)
        .unwrap_or_else(|e| panic!("could not open the render {}: {e}", png.display()));
    let mut surface = ImageSurface::create_from_png(&mut file)
        .unwrap_or_else(|e| panic!("cairo could not decode {}: {e}", png.display()));
    assert_eq!(
        (surface.format(), surface.width(), surface.height()),
        (Format::ARgb32, PI_RENDER_PX, PI_RENDER_PX),
        "{} must decode as a {PI_RENDER_PX} px square with alpha; another size means \
         `rsvg-convert` kept the file's own aspect, and no alpha means it drew an opaque \
         background, so the alpha compared below would be no shape's",
        png.display()
    );
    let stride = usize::try_from(surface.stride()).expect("a stride is never negative");
    let side = usize::try_from(PI_RENDER_PX).expect("the render size is positive");
    let data = surface
        .data()
        .unwrap_or_else(|e| panic!("could not read the pixels of {}: {e}", png.display()));
    // ARGB32 is native-endian; on the little-endian Linux worker alpha is each pixel's 4th byte.
    (0..side)
        .flat_map(|y| (0..side).map(move |x| (x, y)))
        .map(|(x, y)| data[y * stride + x * 4 + 3])
        .collect()
}

/// The largest difference in alpha between two renders, pixel by pixel.
fn max_alpha_diff(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

/// PI1. Each symbolic icon draws its dark file's shapes and opacities.
///
/// Premise first: each symbolic file differs from every other kind's dark file by more than
/// [`PI_MAX_ALPHA_DIFF`] somewhere, else the bound tells no shape from another. Then the
/// largest alpha difference between each symbolic file and its own dark file is at most
/// [`PI_MAX_ALPHA_DIFF`], printed on the readings line before the assertion.
#[test]
fn each_symbolic_icon_draws_its_dark_files_shapes() {
    const TEST: &str = "each_symbolic_icon_draws_its_dark_files_shapes";
    let dir = toolbar_dir();
    let scratch = wolf_test_support::unique_temp_dir("wolf-pane-mode-icons");

    let symbolic: Vec<(PaneMode, Vec<u8>)> = MODES
        .iter()
        .map(|&mode| {
            let svg = dir.join(format!("{}.svg", icon_name(mode)));
            (mode, render_alpha(&svg, &scratch))
        })
        .collect();
    let dark: Vec<(PaneMode, Vec<u8>)> = MODES
        .iter()
        .map(|&mode| (mode, render_alpha(&dir.join(dark_file(mode)), &scratch)))
        .collect();

    let mut own = Vec::new();
    for (mode, sym) in &symbolic {
        for (other, other_dark) in &dark {
            let diff = max_alpha_diff(sym, other_dark);
            eprintln!(
                "pane_mode_icons readings: {}.svg against {} differs by at most {diff} of 255",
                icon_name(*mode),
                dark_file(*other)
            );
            if mode == other {
                own.push((*mode, diff));
            } else {
                assert!(
                    diff > PI_MAX_ALPHA_DIFF,
                    "{TEST}: premise: {}.svg and {} differ in alpha by at most {diff}, within \
                     PI_MAX_ALPHA_DIFF = {PI_MAX_ALPHA_DIFF}, though they are two kinds' icons. \
                     The bound below cannot then tell one kind's shapes from another's, so the \
                     symbolic file draws another kind's artwork, or the two dark files are alike.",
                    icon_name(*mode),
                    dark_file(*other)
                );
            }
        }
    }
    for (mode, diff) in own {
        assert!(
            diff <= PI_MAX_ALPHA_DIFF,
            "{TEST}: {}.svg and {} differ in some pixel's alpha by {diff} of 255, over \
             PI_MAX_ALPHA_DIFF = {PI_MAX_ALPHA_DIFF}, rendered at {PI_RENDER_PX} px. The header \
             bar's icon no longer draws the artwork macOS shows: a shape, a stroke's width or an \
             opacity of one file changed without the other. Renders kept in {}.",
            icon_name(mode),
            dark_file(mode),
            scratch.display()
        );
    }
}
