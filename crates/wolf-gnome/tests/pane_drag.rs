//! Tests for `wolf_gnome::pane_drag`, a pane drag's decisions: which press arms one, when its
//! motion starts it, what its release, Escape and a cancelled gesture do, and where its ghost
//! lies.
//!
//! The cases mirror `crates/wolf-macos/Tests/WolfKeyMapTests/PaneDragSeamTests.swift` and keep
//! its ids and fixture values; PD10, that file's bridge decode, has no counterpart here, and
//! PD17 to PD19 are this front-end's alone. Every expected value is written out by hand, never
//! computed by the code under test.
//!
//! Pure: no display, no Neovim and no compositor. Whether the pane view feeds the seam GTK's
//! presses and carries out its answers is the question of `smoke_headless/pane_drag.rs`.

use gdk::ModifierType;
use wolf_core::{DropTarget, PaneEdge, PaneId, PaneRect};
use wolf_gnome::pane_drag::{ghost, on_title_strip, Ghost, PaneDrag, Phase, Press, Release};

/// The pane every press lands on.
const PANE: PaneId = 1;

/// Where every press lands.
const AT: (f64, f64) = (100.0, 50.0);

/// GTK's default `gtk-dnd-drag-threshold`, in pixels, which the smokes' GTK settings leave
/// in place. The seam holds no threshold of its own and takes this as an argument.
const THRESHOLD: f64 = 8.0;

/// The height of the title strip [`on_title_strip`]'s cases are read against.
const STRIP_HEIGHT: f64 = 60.0;

/// A target on the right edge of pane 2.
const TARGET: DropTarget = DropTarget {
    pane: 2,
    edge: PaneEdge::Right,
    rect: PaneRect {
        x: 720.0,
        y: 0.0,
        w: 240.0,
        h: 640.0,
    },
};

/// Control and Alt, the modifiers that arm a drag off the strip.
const CTRL_ALT: ModifierType = ModifierType::CONTROL_MASK.union(ModifierType::ALT_MASK);

/// A press of `button` on [`PANE`] at [`AT`].
fn press(button: u32, on_title_strip: bool, state: ModifierType, may_drag: bool) -> Press {
    Press {
        pane: PANE,
        button,
        on_title_strip,
        state,
        may_drag,
        at: AT,
    }
}

/// A primary press on the title strip with no modifiers, which core allows.
fn strip_press() -> Press {
    press(gdk::BUTTON_PRIMARY, true, ModifierType::empty(), true)
}

/// A seam holding [`strip_press`].
fn held() -> PaneDrag {
    let mut drag = PaneDrag::new();
    assert!(
        drag.press(strip_press()),
        "premise: a primary press on the title strip that core allows must arm, so the held \
         seam every later case starts from exists; read {:?}",
        drag.phase()
    );
    drag
}

/// A seam dragging [`PANE`], moved past the threshold along x.
fn dragging() -> PaneDrag {
    let mut drag = held();
    let dragged = drag.motion(AT.0 + THRESHOLD + 1.0, AT.1, THRESHOLD);
    assert_eq!(
        dragged,
        Some(PANE),
        "premise: motion {} px past the press along x must start the drag of pane {PANE}, so \
         the dragging seam every later case starts from exists; read {:?}",
        THRESHOLD + 1.0,
        drag.phase()
    );
    drag
}

/// PD1: a press on the title strip arms a drag, holding the press where it landed.
#[test]
fn a_press_on_the_title_strip_arms_a_drag() {
    let mut drag = PaneDrag::new();
    let armed = drag.press(strip_press());
    assert!(
        armed
            && drag.phase()
                == Phase::Held {
                    pane: 1,
                    at: (100.0, 50.0),
                },
        "a primary press on pane 1's title strip with no modifiers must arm a drag held at \
         (100, 50); read armed {armed}, phase {:?}. Not armed means the strip starts no drag, \
         or arms only with the modifiers held.",
        drag.phase()
    );
}

/// PD2: Control and Alt together arm a drag off the strip, whatever else is held; either one
/// alone, Super, or Super with either does not.
#[test]
fn a_ctrl_alt_press_anywhere_arms_a_drag() {
    let rows: [(&str, ModifierType, bool); 7] = [
        ("Ctrl+Alt", CTRL_ALT, true),
        (
            "Ctrl+Alt+Shift",
            CTRL_ALT.union(ModifierType::SHIFT_MASK),
            true,
        ),
        ("Ctrl", ModifierType::CONTROL_MASK, false),
        ("Alt", ModifierType::ALT_MASK, false),
        ("Super", ModifierType::SUPER_MASK, false),
        (
            "Ctrl+Super",
            ModifierType::CONTROL_MASK.union(ModifierType::SUPER_MASK),
            false,
        ),
        (
            "Alt+Super",
            ModifierType::ALT_MASK.union(ModifierType::SUPER_MASK),
            false,
        ),
    ];
    assert!(
        rows.iter().any(|row| row.2) && rows.iter().any(|row| !row.2),
        "premise: the table must hold rows that arm and rows that do not, or a constant answer \
         passes it"
    );
    for (name, state, want) in rows {
        let mut drag = PaneDrag::new();
        let armed = drag.press(press(gdk::BUTTON_PRIMARY, false, state, true));
        let want_phase = if want {
            Phase::Held {
                pane: 1,
                at: (100.0, 50.0),
            }
        } else {
            Phase::Idle
        };
        assert!(
            armed == want && drag.phase() == want_phase,
            "a primary press off the title strip with {name} held ({state:?}) must {} a drag; \
             read armed {armed}, phase {:?}, want {want_phase:?}. Armed by Ctrl or Alt alone \
             means the modifiers are matched by any bit rather than both; armed by Super means \
             the window manager's own drag modifier starts a pane drag; Ctrl+Alt not arming \
             means the drag modifiers are not Control and Alt.",
            if want { "arm" } else { "arm no" },
            drag.phase()
        );
    }
}

/// PD3: a plain press off the title strip arms nothing, its release is no drag's, and it
/// drops a press held before it.
#[test]
fn a_plain_press_off_the_strip_arms_nothing() {
    let mut drag = PaneDrag::new();
    let armed = drag.press(press(
        gdk::BUTTON_PRIMARY,
        false,
        ModifierType::empty(),
        true,
    ));
    assert!(
        !armed && !drag.is_active(),
        "a primary press off the title strip with no modifiers must arm nothing, so it reaches \
         Neovim at once; read armed {armed}, phase {:?}",
        drag.phase()
    );
    assert_eq!(
        drag.release(),
        Release::None,
        "the release of a press that armed nothing must be no drag's, so the pane handles it"
    );

    let mut drag = held();
    let armed = drag.press(press(
        gdk::BUTTON_PRIMARY,
        false,
        ModifierType::empty(),
        true,
    ));
    assert!(
        !armed && !drag.is_active(),
        "a plain press off the strip after a held one must leave no drag; read armed {armed}, \
         phase {:?}. A held phase means a press that arms nothing keeps whatever was held, so \
         its release would deliver a stale click.",
        drag.phase()
    );
}

/// PD4: a press core refuses arms nothing, on the strip or with Ctrl+Alt. Core's
/// `may_drag_pane` refuses each pane of a zoomed tab, a lone tree pane and the drawer.
#[test]
fn a_press_core_refuses_arms_nothing() {
    for (name, on_strip, state) in [
        ("on the strip", true, ModifierType::empty()),
        ("with Ctrl+Alt", false, CTRL_ALT),
    ] {
        let mut drag = PaneDrag::new();
        let armed = drag.press(press(gdk::BUTTON_PRIMARY, on_strip, state, false));
        assert!(
            !armed && !drag.is_active(),
            "a primary press {name} that core refuses must arm nothing: a zoomed tab, a lone \
             pane or the drawer would start a drag; read armed {armed}, phase {:?}",
            drag.phase()
        );
    }
}

/// PD5: motion of exactly the threshold along both axes keeps the press held, and its release
/// is a click.
#[test]
fn a_press_short_of_the_threshold_is_a_click() {
    let mut drag = held();
    let dragged = drag.motion(AT.0 + THRESHOLD, AT.1 - THRESHOLD, THRESHOLD);
    assert!(
        dragged.is_none()
            && drag.phase()
                == Phase::Held {
                    pane: 1,
                    at: (100.0, 50.0),
                },
        "motion of exactly the threshold {THRESHOLD} px along each axis, to (108, 42), must \
         keep the press held; read {dragged:?}, phase {:?}. A drag means the threshold is \
         compared with `>=` rather than GTK's `>`.",
        drag.phase()
    );
    assert_eq!(
        drag.release(),
        Release::Click,
        "a held press released short of the threshold must be a click, delivered as it would be \
         with no drag"
    );
    assert_eq!(
        drag.phase(),
        Phase::Idle,
        "a release must leave no drag, or the next press's motion would follow a stale one"
    );
}

/// PD6: motion past the threshold along either axis alone starts the drag of the pressed pane,
/// and once it has started, motion back to the press point keeps dragging it.
#[test]
fn motion_past_the_threshold_starts_the_drag() {
    let past = THRESHOLD + 0.5;
    for (dx, dy) in [(past, 0.0), (0.0, -past)] {
        let mut drag = held();
        let dragged = drag.motion(AT.0 + dx, AT.1 + dy, THRESHOLD);
        assert!(
            dragged == Some(1)
                && drag.phase()
                    == Phase::Dragging {
                        pane: 1,
                        target: None,
                    },
            "motion of ({dx}, {dy}) from the press, past the {THRESHOLD} px threshold along one \
             axis, must start the drag of pane 1 over no target; read {dragged:?}, phase {:?}. \
             Still held means that axis is not compared.",
            drag.phase()
        );
    }

    let mut drag = dragging();
    let back = drag.motion(AT.0, AT.1, THRESHOLD);
    assert_eq!(
        back,
        Some(1),
        "motion back to the press point once dragging must keep answering pane 1, so the view \
         keeps following the drag; read {back:?}, phase {:?}",
        drag.phase()
    );
}

/// PD7: a release over a target moves the dragged pane there.
#[test]
fn a_release_over_a_target_moves() {
    let mut drag = dragging();
    drag.retarget(Some(TARGET));
    assert_eq!(
        drag.target(),
        Some(TARGET),
        "the drag must hold the target core gave, which the view fills; phase {:?}",
        drag.phase()
    );
    assert_eq!(
        drag.release(),
        Release::Move {
            pane: 1,
            target: TARGET,
        },
        "a release over pane 2's right edge must move pane 1 there"
    );
    assert_eq!(drag.phase(), Phase::Idle, "a release must leave no drag");
}

/// PD8: a release after the target went, as when the pointer left every pane, cancels.
#[test]
fn a_release_over_no_target_cancels() {
    let mut drag = dragging();
    drag.retarget(Some(TARGET));
    drag.retarget(None);
    assert_eq!(
        drag.target(),
        None,
        "a drag moved off its target must show none, not {TARGET:?}; phase {:?}",
        drag.phase()
    );
    assert_eq!(
        drag.release(),
        Release::Cancel,
        "a release over no target must cancel and change nothing. A move means the drag kept \
         a target the pointer left; None means the view would hand the release to the pane."
    );
}

/// PD9: Escape cancels a held press and a drag, so the release after it is no drag's. It is
/// not taken with no drag, and no other key cancels one.
#[test]
fn escape_cancels_a_held_press_and_a_drag() {
    let mut pressed = held();
    assert!(
        pressed.key(gdk::Key::Escape),
        "Escape must cancel a held press and be taken; phase after {:?}",
        pressed.phase()
    );
    assert_eq!(
        pressed.release(),
        Release::None,
        "the release after Escape must be no drag's: a click delivers a cancelled press"
    );

    let mut moving = dragging();
    moving.retarget(Some(TARGET));
    assert!(
        moving.key(gdk::Key::Escape),
        "Escape must cancel a drag over a target and be taken; phase after {:?}",
        moving.phase()
    );
    assert_eq!(
        moving.release(),
        Release::None,
        "the release after Escape must be no drag's: a move means Escape cancelled nothing"
    );

    let mut idle = PaneDrag::new();
    assert!(
        !idle.key(gdk::Key::Escape),
        "Escape with no drag must not be taken, so Neovim gets it"
    );

    let mut typed = dragging();
    assert!(
        !typed.key(gdk::Key::a),
        "a key that is not Escape must not be taken during a drag"
    );
    assert!(
        typed.is_active(),
        "a key that is not Escape must leave the drag; phase {:?}",
        typed.phase()
    );
}

/// PD11: a held press and a drag are active, so the view sends no mouse event; no drag, and
/// one released, are not.
#[test]
fn only_a_held_press_or_a_drag_is_active() {
    assert!(
        !PaneDrag::new().is_active(),
        "no drag must be inactive, or every mouse event would be held back"
    );
    assert!(
        held().is_active(),
        "a held press must be active, so the wheel and a terminal's motion wait"
    );
    let mut drag = dragging();
    assert!(drag.is_active(), "a drag must be active");
    let _ = drag.release();
    assert!(
        !drag.is_active(),
        "a released drag must be inactive; phase {:?}",
        drag.phase()
    );
}

// --- PD12 to PD16: the ghost -----------------------------------------------------------------

/// The right pane's title strip, in a 960 by 640 pane area whose window's titlebar is 32 tall.
const GHOST_STRIP: PaneRect = rect(480.0, 0.0, 480.0, 40.0);

/// The pane area every ghost is clipped to.
const AREA: PaneRect = rect(0.0, 0.0, 960.0, 640.0);

/// The window the pane area lies in, its titlebar included.
const WINDOW: PaneRect = rect(0.0, -32.0, 960.0, 672.0);

/// A press on [`GHOST_STRIP`], a quarter of its width and height in.
const ON_STRIP: (f64, f64) = (600.0, 10.0);

/// A rectangle from its components.
const fn rect(x: f64, y: f64, w: f64, h: f64) -> PaneRect {
    PaneRect { x, y, w, h }
}

/// The ghost of a press at `press` with the pointer at `pointer`, over [`AREA`] in `window`.
fn ghost_in(press: (f64, f64), pointer: (f64, f64), window: PaneRect) -> Option<Ghost> {
    ghost(press, GHOST_STRIP, pointer, AREA, window)
}

/// PD12: a drag pressed on the title strip keeps the point it grabbed under the pointer.
#[test]
fn a_strip_drags_ghost_keeps_the_grabbed_point_under_the_pointer() {
    let placed = rect(180.0, 190.0, 480.0, 40.0);
    assert_eq!(
        ghost_in(ON_STRIP, (300.0, 200.0), WINDOW),
        Some(Ghost {
            rect: placed,
            visible: placed
        }),
        "a press 120 by 10 into the strip must put the ghost's corner 120 by 10 up and left of \
         the pointer at (300, 200), the strip's size and wholly shown. A corner 20 above the \
         pointer means the strip's press was taken for a Ctrl+Alt press"
    );
}

/// PD13: a Ctrl+Alt drag pressed in the pane below its strip keeps the press's fraction of the
/// pane's width and puts the pointer at the strip's vertical middle.
#[test]
fn a_ctrl_alt_drags_ghost_keeps_the_fraction_and_centres_the_pointer() {
    let placed = rect(180.0, 180.0, 480.0, 40.0);
    assert_eq!(
        ghost_in((600.0, 300.0), (300.0, 200.0), WINDOW),
        Some(Ghost {
            rect: placed,
            visible: placed
        }),
        "a press a quarter of the pane's width in, below the strip, must put the ghost's left \
         edge a quarter of its width left of the pointer at (300, 200) and its middle on the \
         pointer's y. A top 300 above the pointer means the press kept its grabbed point"
    );
}

/// PD14: the pane area clips a ghost reaching past each of its edges, the whole copy kept.
#[test]
fn the_pane_area_clips_the_ghost_at_each_edge() {
    let cases = [
        ("left", (20.0, 200.0), rect(0.0, 190.0, 380.0, 40.0)),
        ("right", (950.0, 200.0), rect(830.0, 190.0, 130.0, 40.0)),
        ("top", (300.0, 5.0), rect(180.0, 0.0, 480.0, 35.0)),
        ("bottom", (300.0, 630.0), rect(180.0, 620.0, 480.0, 20.0)),
    ];
    for (edge, pointer, visible) in cases {
        let placed = rect(pointer.0 - 120.0, pointer.1 - 10.0, 480.0, 40.0);
        assert_eq!(
            ghost_in(ON_STRIP, pointer, WINDOW),
            Some(Ghost {
                rect: placed,
                visible
            }),
            "a ghost reaching past the pane area's {edge} edge must show only {visible:?} of \
             {placed:?}"
        );
    }
}

/// PD15: no ghost shows while the pointer is outside the window, even where the pane area
/// would show part of it.
#[test]
fn no_ghost_shows_with_the_pointer_outside_the_window() {
    for pointer in [(-5.0, 200.0), (965.0, 200.0), (300.0, 645.0)] {
        assert_eq!(
            ghost_in(ON_STRIP, pointer, WINDOW),
            None,
            "the pointer at {pointer:?}, outside the window {WINDOW:?}, must show no ghost; a \
             ghost means the pane area's clip alone decided"
        );
    }
}

/// PD16: a ghost wholly outside the pane area shows nothing, though the pointer is in the
/// window, and one partly over the area shows that part.
#[test]
fn a_ghost_wholly_outside_the_pane_area_shows_nothing() {
    let wide = rect(-500.0, -32.0, 1460.0, 672.0);
    assert_eq!(
        ghost_in(ON_STRIP, (-400.0, 200.0), wide),
        None,
        "a ghost left of the pane area, under a pointer over a sidebar, must show nothing; a \
         ghost means an empty clip was shown"
    );
    assert_eq!(
        ghost_in(ON_STRIP, (-200.0, 200.0), wide),
        Some(Ghost {
            rect: rect(-320.0, 190.0, 480.0, 40.0),
            visible: rect(0.0, 190.0, 160.0, 40.0),
        }),
        "a ghost reaching into the pane area from a sidebar must show the part inside it"
    );
}

/// PD17: a gesture GTK cancels drops a held press and a drag with nothing delivered, so the
/// release that follows is no drag's; with no drag there is nothing to drop.
#[test]
fn a_cancelled_gesture_drops_a_held_press_and_a_drag() {
    for (name, mut drag) in [("a held press", held()), ("a drag", dragging())] {
        assert!(
            drag.cancel(),
            "cancelling {name} must answer that there was one; phase after {:?}",
            drag.phase()
        );
        assert_eq!(
            drag.release(),
            Release::None,
            "the release after cancelling {name} must be no drag's. A click delivers a press \
             GTK cancelled; a cancel or a move means the drag outlived its gesture."
        );
    }
    assert!(
        !PaneDrag::new().cancel(),
        "cancelling with no drag must answer that there was none"
    );
}

/// PD18: the title strip is the statusbar strip along the pane's top: its top edge is in it,
/// its bottom edge and anything above the pane are not.
#[test]
fn the_title_strip_is_the_statusbar_strip() {
    let rows: [(f64, bool); 5] = [
        (0.0, true),
        (59.5, true),
        (60.0, false),
        (-0.5, false),
        (f64::NAN, false),
    ];
    for (y, want) in rows {
        let read = on_title_strip(y, STRIP_HEIGHT);
        assert_eq!(
            read, want,
            "on_title_strip({y}, {STRIP_HEIGHT}) read {read}, want {want}: the strip is the \
             half-open band [0, {STRIP_HEIGHT}) from the pane's top"
        );
    }
}

/// PD19: only the primary button arms a drag, though the pane's gesture takes every button.
#[test]
fn only_the_primary_button_arms_a_drag() {
    for (name, button) in [
        ("middle", gdk::BUTTON_MIDDLE),
        ("secondary", gdk::BUTTON_SECONDARY),
    ] {
        let mut drag = PaneDrag::new();
        let armed = drag.press(press(button, true, CTRL_ALT, true));
        assert!(
            !armed && !drag.is_active(),
            "a {name} press (button {button}) on the strip with Ctrl+Alt, which core allows, \
             must arm nothing, so a terminal pane still gets it; read armed {armed}, phase {:?}",
            drag.phase()
        );
    }
}
