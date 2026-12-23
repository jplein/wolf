//! The pane drag smokes. A primary press on a pane's title strip, or anywhere in its text grid
//! with Ctrl+Alt held, dragged onto another pane's edge moves the pane there, as
//! `specs/pane-model.md#moving-a-pane` gives; a release over no target, Escape and another
//! button mid-drag each change nothing. No mouse event, wheel or Escape of a drag reaches
//! Neovim, and a Ctrl+Alt click with no movement still does.
//!
//! Each smoke splits the launch pane with `<C-w>v` into L and R, side by side, and reads the
//! layout from Neovim. A move changes no Neovim window, but core sizes each grid to its pane,
//! so `winwidth` and `winheight` of each window read the new layout. Every point is derived
//! from the pane area's constants by [`DragModel`]; none is a hardcoded pane pixel.
//!
//! ## The legs
//!
//! | ID | assertion | kind |
//! | --- | --- | --- |
//! | PS1 | two distinct windows side by side; every injected point inside the extents | premise |
//! | PS2 | an Escape with no drag reaches Neovim's mapping; a wheel with no drag scrolls | premise |
//! | PS7 | a strip drag released over no target, after passing over one, moves nothing | behaviour |
//! | PS8 | Escape mid-drag reaches no Neovim mapping, and the release then moves nothing | behaviour |
//! | PS9 | another button pressed mid-drag cancels it, so the release moves nothing | behaviour |
//! | PS3 | a strip drag of R released over L's bottom edge stacks the two panes | behaviour |
//! | PS4 | R went to L's bottom edge: a click there lands in R | behaviour |
//! | PS5 | the wheel during the drag scrolled neither window | behaviour |
//! | PS6 | the drop target's half is tinted blue during the drag, and the other pane is not | behaviour |
//! | PM1 | two distinct windows side by side; every injected point inside the extents | premise |
//! | PM2 | a Ctrl+Alt click with no movement reaches Neovim as its press, then its release | behaviour |
//! | PM3 | a Ctrl+Alt drag of L from its grid onto R's bottom edge stacks the two panes | behaviour |
//! | PM4 | no Ctrl+Alt mouse event of that drag reached Neovim | behaviour |

use super::pointer::{BASELINE_TOLERANCE_CELLS, MIN_DRAG_CELLS, SCROLL_AXIS_VALUE};
use super::terminal::drawer_paned_at;
use super::*;

/// How far the first motion of every drag moves along x, in output pixels: well past GTK's
/// default `gtk-dnd-drag-threshold` of 8 px, which the smokes' GTK settings leave in place.
const DRAG_START_PX: f64 = 40.0;

/// The `<linux/input-event-codes.h>` `BTN_RIGHT` code, in the pointer helper's grammar: the
/// other button smoke A presses mid-drag.
const POINTER_BUTTON_RIGHT: &str = "273";

/// The seconds a background `wtype` holding Ctrl+Alt is given before the press: the time its
/// key events take to reach the app's seat, so the press carries both modifiers. A press that
/// reads no modifiers on a loaded host means raise this or [`HOLD_MS`], never an assertion.
const MOD_SETTLE: &str = "0.8";

/// How long, in milliseconds, the background `wtype` holds Ctrl+Alt: [`MOD_SETTLE`] and a
/// drag's paced events, about three seconds together, with room under load.
const HOLD_MS: &str = "4000";

/// The seconds smoke B waits after a Ctrl+Alt drag before its layout readback. A mapping's
/// `writefile` runs before that readback, which Neovim takes after the drag's mouse events, so
/// this is a margin only.
const LEAK_SETTLE: &str = "1.0";

/// How far a pixel's blue must exceed both its red and its green for it to count as tinted.
///
/// The fill is `wolf_gnome::pane_drag::DROP_FILL_RGB`, `(0, 136, 255)`, at
/// `DROP_FILL_OPACITY`, `0.6`. Over any grey `v`, blended in sRGB values as the cairo
/// renderer under `cage` blends, that gives exactly `b - r = 153` and `b - g = 71.4`; blended
/// in linear light, at least `85` and `61`. A margin of 40 holds for either, and for no grey.
const FILL_TINT_MARGIN: i32 = 40;

/// The fewest of the target band's pixels that must be tinted. The fill covers the whole
/// band, so every pixel is expected tinted; glyph edges blended in colour are the slack.
const FILL_TINT_FLOOR: f64 = 0.9;

/// The most of the control band's pixels that may be tinted, the band in R at the target
/// band's rows. A run on the code before the drag existed read none tinted in it, and none in
/// the target band.
const FILL_TINT_CEILING: f64 = 0.02;

/// The shell helpers [`PDA_BODY`] and [`PDB_BODY`] use, placed after [`POINTER_PREAMBLE`] and before the body.
///
/// `pd_layout` writes seven integers: `winwidth` and `winheight` of `g:pdl` and `g:pdr`, each
/// window's topline, and the window count. Its third and fourth arguments append to the
/// format and the arguments. `pd_split` splits the launch pane and records L, under the
/// pointer at `L_X`, as `g:pdl` and R as `g:pdr`, then parks both cursors on line 1, so that
/// a pane shrunk by a move keeps its topline.
const PD_HELPERS: &str = r#"
# A move's rebuild, the grids' resize and Neovim's answer.
MOVE_SETTLE=2.0

PD_FMT='%d %d %d %d %d %d %d'
PD_ARGS='winwidth(g:pdl), winheight(g:pdl), winwidth(g:pdr), winheight(g:pdr), getwininfo(g:pdl)[0].topline, getwininfo(g:pdr)[0].topline, len(nvim_tabpage_list_wins(0))'

# $1 is the readback file, $2 the exit code; $3 and $4 extend the format and the arguments.
pd_layout() {
    wtype -- ":call writefile([printf('$PD_FMT${3:-}', $PD_ARGS${4:-})], '$1')"
    wtype -k Return
    wait_file "$1" || exit "$2"
}

nvim_ex() {
    wtype -- ":$1"
    wtype -k Return
    sleep "$SETTLE"
}

# $1 $2 is the point clicked.
click_at() {
    hstep motion "$1" "$2"
    hstep press "$BTN_LEFT"
    hstep release "$BTN_LEFT"
    sleep "$SETTLE"
}

pd_split() {
    wtype -M ctrl -k w -m ctrl
    wtype -k v
    sleep "$SETTLE"
    click_at "$L_X" "$PROBE_Y"
    nvim_ex "let g:pdl = win_getid()"
    click_at "$R_X" "$PROBE_Y"
    nvim_ex "let g:pdr = win_getid()"
    nvim_ex "call win_execute(g:pdl, '1')"
    nvim_ex "call win_execute(g:pdr, '1')"
}
"#;

/// Body of [`a_title_strip_drag_moves_a_pane_under_cage`], appended to [`POINTER_PREAMBLE`]
/// and [`PD_HELPERS`].
///
/// Every drag presses R's title strip and moves [`DRAG_START_PX`] along x first, every event
/// through `hstep`. `ESC_LOG` gets a line from any Escape that reaches Neovim, in normal,
/// visual or operator-pending mode; after leg 8 it moves aside to `ESC_DRAG_LOG`.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `45` | G0 | Neovim did not answer after the split and the probe clicks |
/// | `46` | G7 | Neovim did not answer after leg 7's release over no target |
/// | `47` | G8 | Neovim did not answer after leg 8's Escape and release |
/// | `48` | G9 | Neovim did not answer after leg 9's other button and release |
/// | `49` | G3 | Neovim did not answer after leg 3's release over L's bottom edge |
/// | `50` | POS | Neovim did not answer after the click at L's bottom-zone point |
/// | `51` | WHEEL | Neovim did not answer after the wheel with no drag |
/// | `52` | ESC | an Escape with no drag never reached Neovim's mapping |
const PDA_BODY: &str = r#"
fill_buffer
pd_split
nvim_ex "noremap <Esc> <Cmd>call writefile(['esc'], '$ESC_LOG', 'a')<CR>"
pd_layout "$G0" 45 ' %d %d' ', g:pdl, g:pdr'

# $1 $2 is the last point before the release; R's strip is pressed first.
strip_drag_to() {
    hstep motion "$R_X" "$STRIP_Y"
    hstep press "$BTN_LEFT"
    hstep motion "$R_START_X" "$STRIP_Y"
    hstep motion "$1" "$2"
}

# --- leg 7: over L's top zone, then L's middle, released there ------------------------------
strip_drag_to "$L_X" "$TOP_Y"
hstep motion "$L_X" "$MID_Y"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
pd_layout "$G7" 46

# --- leg 8: over L's bottom zone, Escape, a motion still inside it, released ----------------
strip_drag_to "$L_X" "$BOTTOM_Y"
wtype -k Escape
sleep "$SETTLE"
hstep motion "$L_BOTTOM2_X" "$BOTTOM_Y"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
pd_layout "$G8" 47
if [ -e "$ESC_LOG" ]; then
    mv "$ESC_LOG" "$ESC_DRAG_LOG"
fi

# --- leg 9: over L's bottom zone, the other button, a motion still inside it, released ------
strip_drag_to "$L_X" "$BOTTOM_Y"
hstep press "$BTN_RIGHT"
hstep release "$BTN_RIGHT"
hstep motion "$L_BOTTOM2_X" "$BOTTOM_Y"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
pd_layout "$G9" 48

# --- leg 3: through L's middle to its bottom zone, the wheel, a capture, released -----------
strip_drag_to "$L_X" "$MID_Y"
hstep motion "$L_X" "$BOTTOM_Y"
hstep axis "$SCROLL_AXIS_VALUE" 1
sleep "$SETTLE"
grim "$DRAG_PNG"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
pd_layout "$G3" 49

# --- the pane at L's bottom-zone point, then the wheel there with no drag -------------------
nvim_ex "call win_gotoid(g:pdl)"
click_at "$L_X" "$BOTTOM_Y"
wtype -- ":call writefile([printf('%d', win_getid())], '$POS')"
wtype -k Return
wait_file "$POS" || exit 50
hstep axis "$SCROLL_AXIS_VALUE" 1
sleep "$SETTLE"
wtype -- ":call writefile([printf('%d', getwininfo(win_getid())[0].topline)], '$WHEEL')"
wtype -k Return
wait_file "$WHEEL" || exit 51

# --- an Escape with no drag ------------------------------------------------------------------
wtype -k Escape
wait_file "$ESC_LOG" || exit 52

grim "$OUT_PNG"
hsend quit
exit 0
"#;

/// [`PDA_BODY`]'s exit codes, for failure messages.
const PDA_CODES: &str = "45 G0 (the split or a probe click left the keys off Neovim), 46 G7, \
     47 G8, 48 G9, 49 G3, 50 POS, 51 WHEEL, 52 (an Escape with no drag reached no Neovim \
     mapping)";

/// Body of [`a_ctrl_alt_drag_moves_a_pane_under_cage`], appended to [`POINTER_PREAMBLE`] and
/// [`PD_HELPERS`].
///
/// Each mapped Ctrl+Alt mouse event appends its name to a file of its own, and after the drag
/// each file that exists moves aside to a `.drag` copy. Ctrl+Alt is held by a background
/// `wtype`, started [`MOD_SETTLE`] before the press and held for [`HOLD_MS`].
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `53` | G0 | Neovim did not answer after the split and the probe clicks |
/// | `54` | G1 | Neovim did not answer after the Ctrl+Alt drag |
/// | `55` | press file | the Ctrl+Alt click's press never reached the `<C-A-LeftMouse>` mapping |
/// | `56` | release file | the Ctrl+Alt click's release never reached the `<C-A-LeftRelease>` mapping |
/// | `69` | — | the `wtype` holding Ctrl+Alt through the drag failed |
/// | `70` | — | the `wtype` holding Ctrl+Alt through the click failed |
const PDB_BODY: &str = r#"
pd_split
nvim_ex "nnoremap <C-A-LeftMouse> <Cmd>call writefile(['press'], '$PRESS_LOG', 'a')<CR>"
nvim_ex "nnoremap <C-A-LeftDrag> <Cmd>call writefile(['drag'], '$DRAG_LOG', 'a')<CR>"
nvim_ex "nnoremap <C-A-LeftRelease> <Cmd>call writefile(['release'], '$RELEASE_LOG', 'a')<CR>"
pd_layout "$G0" 53 ' %d %d' ', g:pdl, g:pdr'

hold_ctrl_alt() {
    wtype -M ctrl -M alt -s "$HOLD_MS" -m alt -m ctrl &
    mod_pid=$!
    sleep "$MOD_SETTLE"
}

# --- the drag: L from its grid, through R's middle, onto R's bottom zone ---------------------
hstep motion "$L_X" "$PROBE_Y"
hold_ctrl_alt
hstep press "$BTN_LEFT"
hstep motion "$L_START_X" "$PROBE_Y"
hstep motion "$R_X" "$MID_Y"
hstep motion "$R_X" "$BOTTOM_Y"
hstep release "$BTN_LEFT"
wait "$mod_pid" || exit 69
sleep "$LEAK_SETTLE"
pd_layout "$G1" 54
for f in "$PRESS_LOG" "$DRAG_LOG" "$RELEASE_LOG"; do
    if [ -e "$f" ]; then
        mv "$f" "$f.drag"
    fi
done

# --- the click: a press and a release at R's bottom-zone point, no motion between ------------
hstep motion "$R_X" "$BOTTOM_Y"
hold_ctrl_alt
hstep press "$BTN_LEFT"
hstep release "$BTN_LEFT"
wait "$mod_pid" || exit 70
wait_file "$PRESS_LOG" || exit 55
wait_file "$RELEASE_LOG" || exit 56

grim "$OUT_PNG"
hsend quit
exit 0
"#;

/// [`PDB_BODY`]'s exit codes, for failure messages.
const PDB_CODES: &str = "53 G0 (the split or a probe click left the keys off Neovim), 54 G1, \
     55 and 56 (the Ctrl+Alt click's press or release reached no mapping), 69 and 70 (the \
     `wtype` holding Ctrl+Alt failed)";

/// The pane area and its two halves after `<C-w>v`, in output pixels, from the constants.
///
/// The area spans [`OVERLAY_ORIGIN_X_EXPECTED`] to the output's right edge, and
/// [`OVERLAY_ORIGIN_Y_EXPECTED`] down by the drawer paned's span, the pane area above the
/// command-line strip, with no drawer open. A fresh split's equal weights put the halves'
/// boundary at the midpoint, to within a handle; every point sits far from it.
///
/// A zone point sits inside an edge by half of that edge's drop zone, which reaches
/// `wolf_core::DROP_ZONE_SHARE` of the pane's height inwards, at the half's centre column; the
/// middle point is the half's centre. A pane's rectangle is its whole area, title strip
/// included, which is what core's drop target is given.
#[derive(Clone, Copy, Debug)]
struct DragModel {
    /// The pane area's left edge.
    x0: f64,
    /// The pane area's right edge.
    x1: f64,
    /// The pane area's top edge.
    y0: f64,
    /// The pane area's bottom edge.
    y1: f64,
    /// The halves' boundary.
    mid_x: f64,
    /// The per-pane title strip's height.
    strip_h: f64,
}

impl DragModel {
    /// The model at the launch size.
    fn at_launch() -> Self {
        let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
        let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
        let paned = drawer_paned_at(output_h);
        let x0 = OVERLAY_ORIGIN_X_EXPECTED;
        let y0 = OVERLAY_ORIGIN_Y_EXPECTED;
        Self {
            x0,
            x1: output_w,
            y0,
            y1: y0 + f64::from(paned.span),
            mid_x: (x0 + output_w) / 2.0,
            strip_h: paned.statusbar_h,
        }
    }

    /// The left half's centre column.
    fn l_x(&self) -> f64 {
        (self.x0 + self.mid_x) / 2.0
    }

    /// The right half's centre column.
    fn r_x(&self) -> f64 {
        (self.mid_x + self.x1) / 2.0
    }

    /// A half's width.
    fn half_w(&self) -> f64 {
        self.mid_x - self.x0
    }

    /// The pane area's height, each half's.
    fn h(&self) -> f64 {
        self.y1 - self.y0
    }

    /// The row inside a half's top or bottom edge by half its drop zone.
    fn zone_inset(&self) -> f64 {
        self.h() * wolf_core::DROP_ZONE_SHARE / 2.0
    }

    /// The row of the top-zone points.
    fn top_y(&self) -> f64 {
        self.y0 + self.zone_inset()
    }

    /// The row of the bottom-zone points.
    fn bottom_y(&self) -> f64 {
        self.y1 - self.zone_inset()
    }

    /// The row of the middle points.
    fn mid_y(&self) -> f64 {
        (self.y0 + self.y1) / 2.0
    }

    /// The row of a title-strip press: the strip's middle.
    fn strip_y(&self) -> f64 {
        self.y0 + self.strip_h / 2.0
    }

    /// Asserts that each zone point lies in its edge's zone and nearer that edge than any
    /// other zone reaches, and that each middle point lies in no zone, by core's rule that a
    /// zone reaches `DROP_ZONE_SHARE` of the pane's width or height inwards.
    fn assert_zones(&self, smoke: &str) {
        let model = *self;
        let share = wolf_core::DROP_ZONE_SHARE;
        let (across, down) = (self.half_w() * share, self.h() * share);
        // Each zone point's distance to the nearer side edge of its half, then to its own edge.
        let zone_points = [
            (
                "L's top-zone point",
                self.half_w() / 2.0,
                self.zone_inset(),
                "top",
            ),
            (
                "L's bottom-zone point",
                self.half_w() / 2.0,
                self.zone_inset(),
                "bottom",
            ),
            (
                "L's second bottom-zone point",
                self.half_w() / 2.0 - DRAG_START_PX,
                self.zone_inset(),
                "bottom",
            ),
            (
                "R's bottom-zone point",
                self.half_w() / 2.0,
                self.zone_inset(),
                "bottom",
            ),
        ];
        for (label, side, edge, name) in zone_points {
            let opposite = self.h() - edge;
            assert!(
                edge <= down && edge < side && side > across && opposite > down,
                "{smoke}: {label} sits {edge} px from its {name} edge, whose zone reaches {down} \
                 px, {side} px from the nearer side edge, whose zone reaches {across} px, and \
                 {opposite} px from the opposite edge. Want it inside its own zone and outside \
                 every other, or the drag this smoke models drops on another edge or none. \
                 Model: {model:?}, DROP_ZONE_SHARE {share}."
            );
        }
        let (side, edge) = (self.half_w() / 2.0, self.h() / 2.0);
        assert!(
            side > across && edge > down,
            "{smoke}: a half's middle point sits {side} px from its side edges, whose zones \
             reach {across} px, and {edge} px from its top and bottom, whose zones reach {down} \
             px. Want it in no zone, or the release this smoke makes over no target has one. \
             Model: {model:?}, DROP_ZONE_SHARE {share}."
        );
        let strip = self.strip_y() - self.y0;
        assert!(
            strip > 0.0 && strip < self.strip_h && DRAG_START_PX < self.half_w() / 2.0,
            "{smoke}: a strip press sits {strip} px below the pane's top, against a {} px title \
             strip, and the first motion of {DRAG_START_PX} px against a {} px half. Want the \
             press inside the strip and the first motion inside the pressed half. Model: \
             {model:?}.",
            self.strip_h,
            self.half_w()
        );
    }
}

/// The points [`PDA_BODY`] and [`PDB_BODY`] inject, in output pixels.
#[derive(Clone, Copy, Debug)]
struct Points {
    /// L's centre column: its probe click, zone and middle points.
    l_x: i64,
    /// R's centre column: its probe click, strip press, zone and middle points.
    r_x: i64,
    /// A strip drag's first motion, from R's strip towards L.
    r_start_x: i64,
    /// A grid drag's first motion, from L's grid towards R.
    l_start_x: i64,
    /// The second bottom-zone point in L, which a drag cancelled over the zone moves to.
    l_bottom2_x: i64,
    /// A strip press's row.
    strip_y: i64,
    /// The top-zone points' row.
    top_y: i64,
    /// The middle points' row.
    mid_y: i64,
    /// The bottom-zone points' row.
    bottom_y: i64,
}

impl Points {
    /// The points of `model`.
    fn of(model: &DragModel) -> Self {
        Self {
            l_x: pixel_target(model.l_x(), "L's centre column"),
            r_x: pixel_target(model.r_x(), "R's centre column"),
            r_start_x: pixel_target(model.r_x() - DRAG_START_PX, "a strip drag's first motion"),
            l_start_x: pixel_target(model.l_x() + DRAG_START_PX, "a grid drag's first motion"),
            l_bottom2_x: pixel_target(model.l_x() + DRAG_START_PX, "L's second bottom-zone point"),
            strip_y: pixel_target(model.strip_y(), "a strip press's row"),
            top_y: pixel_target(model.top_y(), "the top-zone row"),
            mid_y: pixel_target(model.mid_y(), "the middle row"),
            bottom_y: pixel_target(model.bottom_y(), "the bottom-zone row"),
        }
    }

    /// Sets the points the bodies read on `cmd`.
    fn env<'c>(&self, cmd: &'c mut Command) -> &'c mut Command {
        cmd.env("L_X", self.l_x.to_string())
            .env("R_X", self.r_x.to_string())
            .env("R_START_X", self.r_start_x.to_string())
            .env("L_START_X", self.l_start_x.to_string())
            .env("L_BOTTOM2_X", self.l_bottom2_x.to_string())
            .env("STRIP_Y", self.strip_y.to_string())
            .env("TOP_Y", self.top_y.to_string())
            .env("MID_Y", self.mid_y.to_string())
            .env("BOTTOM_Y", self.bottom_y.to_string())
    }

    /// Asserts every point the bodies inject lies inside the output's `extents`.
    fn assert_inside(&self, smoke: &str, extents: (i64, i64)) {
        let probe_y = i64::from(PROBE_Y);
        for (label, point) in [
            ("L's probe click", (self.l_x, probe_y)),
            ("R's probe click", (self.r_x, probe_y)),
            ("R's strip press", (self.r_x, self.strip_y)),
            (
                "a strip drag's first motion",
                (self.r_start_x, self.strip_y),
            ),
            ("a grid drag's first motion", (self.l_start_x, probe_y)),
            ("L's top-zone point", (self.l_x, self.top_y)),
            ("L's middle point", (self.l_x, self.mid_y)),
            ("L's bottom-zone point", (self.l_x, self.bottom_y)),
            (
                "L's second bottom-zone point",
                (self.l_bottom2_x, self.bottom_y),
            ),
            ("R's middle point", (self.r_x, self.mid_y)),
            ("R's bottom-zone point", (self.r_x, self.bottom_y)),
        ] {
            assert_inside_extents(smoke, label, point, extents);
        }
    }
}

/// One `pd_layout` readback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    /// `g:pdl`'s `(winwidth, winheight)`.
    l: (i64, i64),
    /// `g:pdr`'s `(winwidth, winheight)`.
    r: (i64, i64),
    /// Each window's topline, L's then R's.
    toplines: (i64, i64),
    /// `len(nvim_tabpage_list_wins(0))`.
    windows: i64,
}

impl Layout {
    /// Whether both panes went from side by side in `before` to stacked: both at least
    /// [`MIN_DRAG_CELLS`] wider and at least as many rows shorter.
    fn stacked_from(&self, before: &Self) -> bool {
        self.l.0 >= before.l.0 + MIN_DRAG_CELLS
            && self.r.0 >= before.r.0 + MIN_DRAG_CELLS
            && self.l.1 <= before.l.1 - MIN_DRAG_CELLS
            && self.r.1 <= before.r.1 - MIN_DRAG_CELLS
    }

    /// Whether both panes have the sizes they had in `before`.
    fn unchanged_from(&self, before: &Self) -> bool {
        self.l == before.l && self.r == before.r
    }
}

/// Reads a `pd_layout` readback of seven integers plus `extra`, returning the extra ones
/// after the [`Layout`]; `None` when the scenario never wrote it.
fn read_layout(path: &Path, extra: usize, smoke: &str) -> Option<(Layout, Vec<i64>)> {
    if !path.exists() {
        return None;
    }
    let v = read_ints(path, 7 + extra, smoke);
    let layout = Layout {
        l: (v[0], v[1]),
        r: (v[2], v[3]),
        toplines: (v[4], v[5]),
        windows: v[6],
    };
    Some((layout, v[7..].to_vec()))
}

/// Unwraps a readback `leg` needs, ending the run on the scenario's exit `status` when it was
/// never written. `codes` names the body's exit codes.
fn require<T>(read: Option<T>, smoke: &str, status: ExitStatus, leg: &str, codes: &str) -> T {
    read.unwrap_or_else(|| {
        panic!(
            "{smoke}: {leg}'s readback does not exist, and the scenario exited {status}. A \
             missing Neovim readback means the keys went elsewhere or the scenario stopped \
             first: {codes}. An exit 0 with a readback missing means it was written somewhere \
             else."
        )
    })
}

/// Asserts the premise each smoke rests on: `ids`, `[g:pdl, g:pdr]`, are two distinct
/// windows, the only two, side by side at equal heights in `g0`.
fn assert_side_by_side(smoke: &str, id: &str, g0: &Layout, ids: &[i64]) {
    assert!(
        ids[0] != ids[1] && g0.windows == 2,
        "{smoke}: {id}: the probe clicks recorded L as window {} and R as {}, with {} windows; \
         want two distinct ids of the only two windows. One id for both means a probe click \
         focused no pane, so every size below would be one window read twice.",
        ids[0],
        ids[1],
        g0.windows
    );
    assert!(
        g0.l.0 > 0
            && g0.l.1 > 0
            && (g0.l.0 - g0.r.0).abs() <= BASELINE_TOLERANCE_CELLS
            && g0.l.1 == g0.r.1,
        "{smoke}: {id}: after `<C-w>v` L is {:?} and R {:?} (columns, rows); want both sized, \
         their widths within {BASELINE_TOLERANCE_CELLS} columns of each other and their \
         heights equal. Anything else is not the side-by-side layout every point here is \
         modelled on.",
        g0.l,
        g0.r
    );
}

/// The pixels the fill is read from in a capture taken during smoke A's leg 3: the target
/// band inside L's bottom half and the control band in R at the same rows.
///
/// Rows run from L's half line, plus the pane's own gutter, to [`BAND_BOTTOM_CLEARANCE_PX`]
/// above the output's bottom edge, which clears the command-line strip; columns are inset
/// [`BAND_X_INSET_PX`] inside each half, which clears the handle between them and the
/// gutters.
fn fill_bands(model: &DragModel, smoke: &str) -> (SampleRect, SampleRect) {
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    let y0 = model.mid_y() + wolf_gnome::editor_inset::EDITOR_PADDING_PX;
    let y1 = output_h - BAND_BOTTOM_CLEARANCE_PX;
    assert!(
        y0 < y1 && y1 <= model.y1,
        "{smoke}: the fill bands' rows {y0}..{y1} must be non-empty and end inside the pane \
         area, which ends at {}; L's bottom half, which the fill covers, spans {}..{}.",
        model.y1,
        model.mid_y(),
        model.y1
    );
    let band = |x0: f64, x1: f64, what: &str| SampleRect {
        x0: pixel_index(x0 + BAND_X_INSET_PX, what),
        x1: pixel_index(x1 - BAND_X_INSET_PX, what),
        y0: pixel_index(y0, what),
        y1: pixel_index(y1, what),
    };
    (
        band(model.x0, model.mid_x, "the target band"),
        band(model.mid_x, model.x1, "the control band"),
    )
}

/// The share of `rect`'s pixels in `capture` whose blue exceeds both their red and their
/// green by at least [`FILL_TINT_MARGIN`].
fn tinted_fraction(capture: &Capture, rect: SampleRect, what: &str) -> f64 {
    let mut hits = 0;
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let (r, g, b) = capture.pixel(x, y);
            let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
            if b >= r + FILL_TINT_MARGIN && b >= g + FILL_TINT_MARGIN {
                hits += 1;
            }
        }
    }
    band_fraction(hits, rect.pixels(), what)
}

/// **A title-strip drag of a pane onto another pane's edge moves it there; a release over no
/// target, Escape and another button each cancel the drag; and while a pane is dragged no
/// wheel or Escape reaches Neovim, and the drop target's half is filled.**
///
/// ## The scenario
///
/// One launch through [`pointer_command`]. `fill_buffer`, so a wheel can move a topline, then
/// `<C-w>v`, the probe clicks that record L and R, and a mapping of Escape that logs it. Each
/// leg drags R by its title strip and reads the layout after a settle; [`PDA_BODY`] has the
/// steps. Legs 7, 8 and 9 each pass over or end in a target before they end, so a cancel is
/// told from a drag that never targeted anything; leg 3 drops R on L's bottom edge.
///
/// A wheel with the primary button held goes to the pane the press began on, as GTK's
/// implicit grab gives, which was measured with two `gtk::DrawingArea`s under `cage`: leg 3's
/// wheel over L reaches R's scroll controller. Both windows' cursors are parked on line 1, so
/// a pane the move shrinks keeps topline 1, and only a scroll can move it.
///
/// After the drop, a click at L's bottom-zone point names the pane there, and a wheel there
/// with no drag, then an Escape, are the controls that show either reaches Neovim at all.
///
/// The fill is read during leg 3, over L's bottom half, against R at the same rows.
///
/// ## Order
///
/// The `readings:` line is printed first, then the legs in the table's order, each once its
/// readbacks exist, then the exit status.
#[test]
fn a_title_strip_drag_moves_a_pane_under_cage() {
    const SMOKE: &str = "a_title_strip_drag_moves_a_pane_under_cage";

    let model = DragModel::at_launch();
    model.assert_zones(SMOKE);
    let points = Points::of(&model);
    let (target_band, control_band) = fill_bands(&model, SMOKE);

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_pane_drag_a_{name}.txt"));
    let g0 = read("g0");
    let g7 = read("g7");
    let g8 = read("g8");
    let g9 = read("g9");
    let g3 = read("g3");
    let pos = read("pos");
    let wheel = read("wheel");
    let esc_log = read("esc");
    let esc_drag_log = read("esc_drag");
    let drag_png = runtime_dir.join("wolf_gnome_pane_drag_a_drag.png");
    let out_png = runtime_dir.join("wolf_gnome_pane_drag_a_smoke.png");
    for path in [
        &g0,
        &g7,
        &g8,
        &g9,
        &g3,
        &pos,
        &wheel,
        &esc_log,
        &esc_drag_log,
        &drag_png,
        &out_png,
    ] {
        clear_evidence(path, SMOKE);
    }

    let body = format!("{PD_HELPERS}\n{PDA_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    points
        .env(&mut cmd)
        .env("BTN_RIGHT", POINTER_BUTTON_RIGHT)
        .env("SCROLL_AXIS_VALUE", SCROLL_AXIS_VALUE)
        .env("G0", &g0)
        .env("G7", &g7)
        .env("G8", &g8)
        .env("G9", &g9)
        .env("G3", &g3)
        .env("POS", &pos)
        .env("WHEEL", &wheel)
        .env("ESC_LOG", &esc_log)
        .env("ESC_DRAG_LOG", &esc_drag_log)
        .env("DRAG_PNG", &drag_png);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless pane drag scenario");

    // The harness's own failures first: after one, no readback is evidence of anything.
    if !status.code().is_some_and(|code| PDA_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    let read_g0 = read_layout(&g0, 2, SMOKE);
    let read_g7 = read_layout(&g7, 0, SMOKE).map(|(g, _)| g);
    let read_g8 = read_layout(&g8, 0, SMOKE).map(|(g, _)| g);
    let read_g9 = read_layout(&g9, 0, SMOKE).map(|(g, _)| g);
    let read_g3 = read_layout(&g3, 0, SMOKE).map(|(g, _)| g);
    let read_pos = pos.exists().then(|| read_ints(&pos, 1, SMOKE)[0]);
    let read_wheel = wheel.exists().then(|| read_ints(&wheel, 1, SMOKE)[0]);
    let read_esc = esc_log.exists().then(|| read_trimmed(&esc_log, SMOKE));
    let read_esc_drag = esc_drag_log
        .exists()
        .then(|| read_trimmed(&esc_drag_log, SMOKE));
    let fractions = drag_png.exists().then(|| {
        let capture = decode_capture(&drag_png, SMOKE, "leg 3's drag");
        (
            tinted_fraction(&capture, target_band, "the target band"),
            tinted_fraction(&capture, control_band, "the control band"),
        )
    });
    println!(
        "{SMOKE} readings: G0 {read_g0:?}, G7 {read_g7:?}, G8 {read_g8:?}, G9 {read_g9:?}, G3 \
         {read_g3:?}, POS {read_pos:?}, WHEEL {read_wheel:?}, ESC {read_esc:?}, ESC_DRAG \
         {read_esc_drag:?}, tinted (target, control) {fractions:?} over {target_band:?} and \
         {control_band:?}; model {model:?}, points {points:?}"
    );

    // --- PS1 ---------------------------------------------------------------------------
    let (g0, ids) = require(read_g0, SMOKE, status, "PS1's G0", PDA_CODES);
    assert_side_by_side(SMOKE, "PS1", &g0, &ids);
    let (id_l, id_r) = (ids[0], ids[1]);
    points.assert_inside(SMOKE, extents);

    // --- PS2 ---------------------------------------------------------------------------
    let esc = require(read_esc, SMOKE, status, "PS2's Escape log", PDA_CODES);
    let wheel_topline = require(read_wheel, SMOKE, status, "PS2's wheel", PDA_CODES);
    assert!(
        esc == "esc" && wheel_topline > 1,
        "{SMOKE}: PS2: with no drag, Escape logged {esc:?} and the wheel left the clicked \
         window's topline at {wheel_topline}; want `esc` and a topline past 1. Without both, \
         Escape or the wheel reaches no Neovim at all, and PS8 and PS5 would hold without a drag."
    );

    // --- PS7 ---------------------------------------------------------------------------
    let g7 = require(read_g7, SMOKE, status, "PS7's G7", PDA_CODES);
    assert!(
        g7.unchanged_from(&g0),
        "{SMOKE}: PS7: after a strip drag of R over L's top zone and then L's middle, released \
         there, L is {:?} and R {:?}, against {:?} and {:?} before; want both unchanged. A \
         changed layout means a release over no target moved a pane.",
        g7.l,
        g7.r,
        g0.l,
        g0.r
    );

    // --- PS8 ---------------------------------------------------------------------------
    assert!(
        read_esc_drag.is_none(),
        "{SMOKE}: PS8: the Escape pressed during leg 8's drag reached Neovim's Escape mapping, \
         which logged {read_esc_drag:?} into {}; want no log. Escape during a drag must be the \
         drag's alone.",
        esc_drag_log.display()
    );
    let g8 = require(read_g8, SMOKE, status, "PS8's G8", PDA_CODES);
    assert!(
        g8.unchanged_from(&g0),
        "{SMOKE}: PS8: after Escape during a strip drag of R held over L's bottom zone, then \
         the release there, L is {:?} and R {:?}, against {:?} and {:?} before; want both \
         unchanged. A stacked layout means the release after Escape still dropped R.",
        g8.l,
        g8.r,
        g0.l,
        g0.r
    );

    // --- PS9 ---------------------------------------------------------------------------
    let g9 = require(read_g9, SMOKE, status, "PS9's G9", PDA_CODES);
    assert!(
        g9.unchanged_from(&g0),
        "{SMOKE}: PS9: after button {POINTER_BUTTON_RIGHT} was pressed and released during a \
         strip drag of R held over L's bottom zone, then the primary release there, L is {:?} \
         and R {:?}, against {:?} and {:?} before; want both unchanged. A stacked layout means \
         the drag outlived the other button.",
        g9.l,
        g9.r,
        g0.l,
        g0.r
    );

    // --- PS3 ---------------------------------------------------------------------------
    let g3 = require(read_g3, SMOKE, status, "PS3's G3", PDA_CODES);
    assert!(
        g3.stacked_from(&g0) && g3.windows == 2,
        "{SMOKE}: PS3: after a strip drag of R released over L's bottom zone, L is {:?} and R \
         {:?} with {} windows, against {:?} and {:?} before; want two windows, both at least \
         {MIN_DRAG_CELLS} columns wider and {MIN_DRAG_CELLS} rows shorter: stacked. Unchanged \
         sizes mean the drag moved nothing; another change means it dropped elsewhere. The \
         leg's capture is {}.",
        g3.l,
        g3.r,
        g3.windows,
        g0.l,
        g0.r,
        drag_png.display()
    );

    // --- PS4 ---------------------------------------------------------------------------
    let at_bottom = require(read_pos, SMOKE, status, "PS4's POS", PDA_CODES);
    assert!(
        at_bottom == id_r,
        "{SMOKE}: PS4: a click at L's bottom-zone point after the drop focused window \
         {at_bottom}; want R ({id_r}), not L ({id_l}). L there means R went to L's top edge, \
         or another edge, or that the click reached no pane, since L is made current before it."
    );

    // --- PS5 ---------------------------------------------------------------------------
    assert!(
        g3.toplines == (1, 1),
        "{SMOKE}: PS5: after the wheel during leg 3's drag, L's and R's toplines are {:?}, \
         against {:?} before the legs; want (1, 1). A topline past 1 means the wheel scrolled \
         a window while a pane was dragged.",
        g3.toplines,
        g0.toplines
    );

    // --- PS6 ---------------------------------------------------------------------------
    let (target, control) = require(fractions, SMOKE, status, "PS6's capture", PDA_CODES);
    assert!(
        target >= FILL_TINT_FLOOR,
        "{SMOKE}: PS6: during leg 3's drag over L's bottom zone, {target:.3} of the target band \
         {target_band:?}, inside L's bottom half, is tinted; want at least {FILL_TINT_FLOOR}. \
         The capture is {}.",
        drag_png.display()
    );
    assert!(
        control <= FILL_TINT_CEILING,
        "{SMOKE}: PS6: during leg 3's drag over L's bottom zone, {control:.3} of the control \
         band {control_band:?}, in R at the target band's rows, is tinted; want at most \
         {FILL_TINT_CEILING}. The capture is {}.",
        drag_png.display()
    );

    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
}

/// **A Ctrl+Alt drag of a pane from its text grid onto another pane's edge moves it there,
/// and sends Neovim no mouse event; a Ctrl+Alt click with no movement still reaches Neovim.**
///
/// ## The scenario
///
/// One launch through [`pointer_command`]. `<C-w>v`, the probe clicks that record L and R,
/// then mappings of `<C-A-LeftMouse>`, `<C-A-LeftDrag>` and `<C-A-LeftRelease>` that each log
/// their event to a file of their own. The drag presses L's grid at [`PROBE_Y`] with Ctrl+Alt
/// held and releases it over R's bottom zone; the click presses and releases R's bottom-zone
/// point, where the lower pane is once the drag moved L, with no motion between.
///
/// Ctrl+Alt is held across the pointer events by a background `wtype`. Under `cage`, with
/// `wolf-pointer-inject`'s pointer, a GTK gesture started [`MOD_SETTLE`] after such a `wtype`
/// read Control and Alt on its press, which was measured; PM2 measures it again through Wolf
/// on every run, since a click it passes carries both modifiers to Neovim.
///
/// ## Order
///
/// PM1, PM2, PM3 and PM4, the scenario's own exit codes read first with PM2's, then the exit
/// status.
#[test]
fn a_ctrl_alt_drag_moves_a_pane_under_cage() {
    const SMOKE: &str = "a_ctrl_alt_drag_moves_a_pane_under_cage";

    let model = DragModel::at_launch();
    model.assert_zones(SMOKE);
    let points = Points::of(&model);

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_pane_drag_b_{name}.txt"));
    let g0 = read("g0");
    let g1 = read("g1");
    let press_log = read("press");
    let drag_log = read("drag");
    let release_log = read("release");
    let drag_copy = |log: &Path| {
        let mut name = log.as_os_str().to_owned();
        name.push(".drag");
        PathBuf::from(name)
    };
    let copies = [
        drag_copy(&press_log),
        drag_copy(&drag_log),
        drag_copy(&release_log),
    ];
    let out_png = runtime_dir.join("wolf_gnome_pane_drag_b_smoke.png");
    for path in [&g0, &g1, &press_log, &drag_log, &release_log, &out_png]
        .into_iter()
        .chain(&copies)
    {
        clear_evidence(path, SMOKE);
    }

    let body = format!("{PD_HELPERS}\n{PDB_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    points
        .env(&mut cmd)
        .env("MOD_SETTLE", MOD_SETTLE)
        .env("HOLD_MS", HOLD_MS)
        .env("LEAK_SETTLE", LEAK_SETTLE)
        .env("G0", &g0)
        .env("G1", &g1)
        .env("PRESS_LOG", &press_log)
        .env("DRAG_LOG", &drag_log)
        .env("RELEASE_LOG", &release_log);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless Ctrl+Alt pane drag scenario");

    // The harness's own failures first: after one, no readback is evidence of anything.
    let code = status.code();
    if !code.is_some_and(|code| PDB_EXITS.contains(&code) || PDB_HOLD_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    let read_log = |log: &Path| log.exists().then(|| read_readback(log, SMOKE));
    let read_g0 = read_layout(&g0, 2, SMOKE);
    let read_g1 = read_layout(&g1, 0, SMOKE).map(|(g, _)| g);
    let leaked: Vec<(String, String)> = copies
        .iter()
        .filter_map(|copy| read_log(copy).map(|text| (copy.display().to_string(), text)))
        .collect();
    println!(
        "{SMOKE} readings: G0 {read_g0:?}, G1 {read_g1:?}, press {:?}, drag {:?}, release \
         {:?}, the drag's logs {leaked:?}, exit {status}; model {model:?}, points {points:?}",
        read_log(&press_log),
        read_log(&drag_log),
        read_log(&release_log)
    );

    // --- PM1 ---------------------------------------------------------------------------
    let (g0, ids) = require(read_g0, SMOKE, status, "PM1's G0", PDB_CODES);
    assert_side_by_side(SMOKE, "PM1", &g0, &ids);
    points.assert_inside(SMOKE, extents);

    // --- PM2 ---------------------------------------------------------------------------
    assert!(
        !code.is_some_and(|code| PDB_HOLD_EXITS.contains(&code)),
        "{SMOKE}: PM2: the scenario exited {status}: the background `wtype` holding Ctrl+Alt \
         failed, 69 through the drag and 70 through the click, so no event of this run is \
         known to carry the modifiers."
    );
    assert!(
        code != Some(55) && code != Some(56),
        "{SMOKE}: PM2: the scenario exited {status}: after a Ctrl+Alt press and release at R's \
         bottom-zone point with no motion between, {} never appeared. 55: the press reached no \
         `<C-A-LeftMouse>` mapping, or no pane took a press after the drag's move; 56: the \
         press did, and the release reached no `<C-A-LeftRelease>` mapping. The press log \
         reads {:?} and the release log {:?}.",
        if code == Some(55) {
            "the press log"
        } else {
            "the release log"
        },
        read_log(&press_log),
        read_log(&release_log)
    );
    let click = (
        read_log(&press_log).map(|text| text.trim().to_string()),
        read_log(&release_log).map(|text| text.trim().to_string()),
        read_log(&drag_log),
    );
    assert!(
        click.0.as_deref() == Some("press")
            && click.1.as_deref() == Some("release")
            && click.2.is_none(),
        "{SMOKE}: PM2: a Ctrl+Alt click with no motion logged press {:?}, release {:?} and \
         drag {:?}; want exactly `press`, exactly `release` and no drag log. A repeated line \
         means the press or release reached Neovim twice; a drag log means the click sent \
         motion.",
        click.0,
        click.1,
        click.2
    );

    // --- PM3 ---------------------------------------------------------------------------
    let g1 = require(read_g1, SMOKE, status, "PM3's G1", PDB_CODES);
    assert!(
        g1.stacked_from(&g0) && g1.windows == 2,
        "{SMOKE}: PM3: after a Ctrl+Alt drag of L from its grid released over R's bottom zone, \
         L is {:?} and R {:?} with {} windows, against {:?} and {:?} before; want two windows, \
         both at least {MIN_DRAG_CELLS} columns wider and {MIN_DRAG_CELLS} rows shorter: \
         stacked. Unchanged sizes mean the drag moved nothing; another change means it dropped \
         elsewhere.",
        g1.l,
        g1.r,
        g1.windows,
        g0.l,
        g0.r
    );

    // --- PM4 ---------------------------------------------------------------------------
    assert!(
        leaked.is_empty(),
        "{SMOKE}: PM4: the Ctrl+Alt drag's mouse events reached Neovim's mappings, which \
         logged {leaked:?} (file, lines); want none of a drag's press, motion or release to \
         reach Neovim."
    );

    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
}
