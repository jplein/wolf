//! Tests for `wolf_gnome::page_presentation`: when the page of an edit pane that edits in place is
//! presented its window's frame, whether its pane counts as focused, the grid its pane takes from
//! the page's answer and when the page posts it, the scripts that tell the page, where a menu
//! anchored to a cell of the presented grid opens and which of the page's answers it holds, which
//! of the page's answers for its view go to core, and how each press, drag and release the page
//! posts is asked about and handed to core.
//!
//! Pure: no display, no Neovim and no compositor. Whether WebKitGTK shows what the scripts ask,
//! and whether the pane's grid takes the answer, are the questions of
//! `smoke_headless/edit_in_place_frames.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | PP1 | [`a_page_showing_another_body_swaps_the_named_one_in`] | step |
//! | PP2 | [`a_page_showing_the_named_body_takes_only_a_changed_presentation`] | step |
//! | PP3 | [`only_the_active_pane_of_a_focused_tab_is_focused`] | focus |
//! | PP4 | [`a_grid_answer_is_two_whole_counts_of_cells`] | grid |
//! | PP5 | [`the_grid_is_sent_only_an_answer_it_was_not_last_sent`] | grid |
//! | PP6 | [`the_scripts_present_through_the_page_logic`] | script |
//! | PP7 | [`a_menu_opens_under_its_cell_or_a_cell_at_the_views_nearest_edge`] | menu |
//! | PP8 | [`only_the_latest_ask_for_the_menus_cell_is_taken`] | menu |
//! | PP9 | [`a_cell_answer_is_a_box_of_finite_numbers_and_some_size`] | menu |
//! | PP10 | [`the_cell_ask_asks_the_page_logic_for_the_cell`] | script |
//! | PP11 | [`an_answer_of_none_to_the_latest_ask_drops_the_held_box`] | menu |
//! | PP12 | [`a_page_is_asked_its_view_once_at_a_time`] | view |
//! | PP13 | [`a_view_is_forwarded_unless_none_or_the_last_forwarded`] | view |
//! | GP2 | [`a_page_is_handed_a_match_string_unless_none_or_the_one_it_holds`] | paint |
//! | GP3 | [`the_paint_script_hands_the_string_as_a_javascript_literal`] | script |
//! | GP4 | [`a_posted_mouse_event_decodes_and_any_other_body_decodes_to_none`] | mouse |
//! | GP5 | [`a_page_event_goes_to_core_with_its_hit_unread`] | mouse |
//! | GP6 | [`the_hit_ask_asks_the_page_logic_at_the_point`] | script |
//! | GP7 | [`one_hit_ask_is_out_and_a_drag_waiting_last_gives_way_to_the_next`] | mouse |
//! | GP8 | [`the_mouse_script_posts_to_its_own_handler`] | script |
//! | GP9 | [`a_mouse_log_line_names_the_event_and_the_hit`] | mouse |
//! | GP10 | [`a_frames_body_comes_by_a_patch_only_from_a_kept_body_with_one`] | step |
//! | GP11 | [`the_patch_script_patches_then_presents_and_paints_in_one_task`] | script |
//! | GP12 | [`a_patch_answer_says_whether_the_page_took_the_patch`] | patch |
//! | GP13 | [`the_patch_log_reading_follows_the_answer`] | script |
//! | GP14 | [`the_grid_report_answers_each_wolfgrid`] | script |
//! | PP20 | [`a_cell_answer_is_in_the_views_pixels_at_its_zoom`] | menu |

use wolf_core::{InputEvent, MouseAction, MouseButton};
use wolf_gnome::layout::PaneId;
use wolf_gnome::page_presentation::{
    cell_box, cell_js, delivery, grid_size, hit_js, is_focused, menu_origin, mouse_log_line,
    page_mouse, paint_due, paint_js, patch_and_present_js, patch_answer, present_js, resize, step,
    swap_and_present_js, swap_js, with_answer_reading, CellAnchor, CellBox, Delivery, GridSize,
    HitAsks, PageMouse, Step, ViewAsks, ASK_GRID_JS, DEACTIVATE_JS, PAGE_GRID_HANDLER,
    PAGE_GRID_JS, PAGE_MOUSE_HANDLER, PAGE_MOUSE_JS, PAGE_READING_JS,
};
use wolf_gnome::preview_ui::SCROLL_REPORT_HANDLER;

/// The version of the body a frame names in the step tests.
const NAMED: u64 = 7;

/// A presentation, as core's `presentation::build` answers one: the tests read it only as text.
const PRESENTATION: &str = r#"{"p":1}"#;

/// Another presentation than [`PRESENTATION`].
const OTHER_PRESENTATION: &str = r#"{"p":2}"#;

/// The pane the focus tests ask about.
const PANE: PaneId = 4;

/// Another pane of the same tab.
const OTHER_PANE: PaneId = 5;

/// The window whose grid the menu tests anchor the menu to.
const WIN: i64 = 1000;

/// Another window.
const OTHER_WIN: i64 = 1001;

/// The height of the view the menu tests place a menu in.
const VIEW_HEIGHT: f64 = 600.0;

/// A cell's box in the view, 20 tall, at `top`.
fn cell_at(top: f64) -> CellBox {
    CellBox {
        left: 37.5,
        top,
        width: 8.5,
        height: 20.0,
    }
}

#[test]
fn a_page_showing_another_body_swaps_the_named_one_in() {
    for shown in [None, Some(NAMED - 1), Some(NAMED + 1)] {
        for presented in [None, Some(PRESENTATION), Some(OTHER_PRESENTATION)] {
            assert_eq!(
                step(shown, presented, NAMED, PRESENTATION),
                Step::SwapAndPresent,
                "a page showing body version {shown:?} (None: no body swapped in since its load) \
                 while the frame names version {NAMED} must swap the named body in and present, \
                 whatever it was last presented ({presented:?}). Present means the page draws \
                 the frame's rows over a body whose units may not be the frame's; None means the \
                 page keeps the other body and the old rows"
            );
        }
    }
}

#[test]
fn a_page_showing_the_named_body_takes_only_a_changed_presentation() {
    for presented in [None, Some(OTHER_PRESENTATION)] {
        assert_eq!(
            step(Some(NAMED), presented, NAMED, PRESENTATION),
            Step::Present,
            "a page showing the named body version {NAMED}, last presented {presented:?}, must be \
             presented {PRESENTATION:?} with no swap. SwapAndPresent reloads a body the page \
             already shows on every change; None leaves the old rows, or none, in its slot"
        );
    }
    assert_eq!(
        step(Some(NAMED), Some(PRESENTATION), NAMED, PRESENTATION),
        Step::None,
        "a page showing the named body version {NAMED} and last presented {PRESENTATION:?} \
         must be sent nothing for that same presentation. Present sends the page a script on \
         every wake; SwapAndPresent swaps the body in again on every wake"
    );
}

#[test]
fn only_the_active_pane_of_a_focused_tab_is_focused() {
    for (tab_focused, active, want) in [
        (true, Some(PANE), true),
        (true, Some(OTHER_PANE), false),
        (false, Some(PANE), false),
        (false, Some(OTHER_PANE), false),
    ] {
        assert_eq!(
            is_focused(tab_focused, PANE, active),
            want,
            "pane {PANE} with the tab focused {tab_focused} and the active pane {active:?} must \
             be focused only when the tab is focused and the pane is its active one, the test \
             GNOME's terminal cursor uses. True for a tab not focused means a window that lost \
             the keyboard still draws a filled cursor; true for another active pane means every \
             pane of the tab draws one; false for the active pane of a focused tab means the \
             pane being typed in draws a hollow one"
        );
    }
}

#[test]
fn a_grid_answer_is_two_whole_counts_of_cells() {
    for (answer, cols, rows) in [("[80,30]", 80, 30), ("[1,65535]", 1, 65535)] {
        assert_eq!(
            grid_size(answer),
            Some(GridSize { cols, rows }),
            "the page's answer {answer:?} must give a grid of {cols} columns and {rows} rows. \
             None means the pane keeps the size it had and never takes the page's cells; \
             another size means the answer was misread"
        );
    }
    for answer in [
        "null",
        "[0,30]",
        "[80.5,30]",
        "[65536,30]",
        "[80]",
        "[80,30,1]",
        "x",
    ] {
        assert_eq!(
            grid_size(answer),
            None,
            "the page's answer {answer:?} is not two whole counts of cells from 1 to 65535, so it \
             must give no grid. Some sends Neovim a grid of no cell, a fraction, a count that \
             overflows a u16, or one read from a malformed answer"
        );
    }
}

#[test]
fn the_grid_is_sent_only_an_answer_it_was_not_last_sent() {
    let answer = GridSize { cols: 80, rows: 30 };
    let other = GridSize { cols: 72, rows: 30 };
    assert_eq!(
        resize(None, Some(other)),
        None,
        "with no answer from the page the pane must send no grid, so it keeps the size it had; \
         Some sends a grid the page never answered"
    );
    assert_eq!(
        resize(Some(answer), Some(answer)),
        None,
        "an answer equal to the grid last sent, {answer:?}, must send nothing; Some sends Neovim \
         the same resize on every report"
    );
    for last_sent in [Some(other), None] {
        assert_eq!(
            resize(Some(answer), last_sent),
            Some(answer),
            "an answer of {answer:?} with {last_sent:?} last sent must be sent. None means the \
             pane's grid stays at the size the native cells give, or at the page's earlier \
             answer"
        );
    }
}

#[test]
fn the_scripts_present_through_the_page_logic() {
    assert_eq!(
        present_js(PRESENTATION),
        r#"window.__wolfInPlace && window.__wolfInPlace.present({"p":1});"#,
        "the present script must call the page logic's present with the presentation, unchanged"
    );
    assert_eq!(
        swap_and_present_js("SWAP;", PRESENTATION),
        r#"(function () { var y = window.scrollY; SWAP; var logic = window.__wolfInPlace; if (!logic) { return; } logic.present({"p":1}, y); })();"#,
        "the swap that presents must read the scroll before the swap, run the swap, then present \
         with the position it read, in one function. A read after the swap takes a position the \
         shorter body clamped; a present before the swap draws rows over the old body"
    );
    assert_eq!(
        swap_js("SWAP;"),
        "(function () { var y = window.scrollY; SWAP; var logic = window.__wolfInPlace; \
         if (!logic) { return; } logic.reapply(y); })();",
        "the swap of a page with no frame must read the scroll before the swap, run the swap, \
         then reapply with the position it read, in one function. A reapply with no position \
         holds the scroll a shorter page clamped"
    );
    assert_eq!(
        DEACTIVATE_JS,
        "window.__wolfInPlace && window.__wolfInPlace.deactivate(); \
         window.__wolfInPlace && window.__wolfInPlace.paint('');",
        "the deactivation script must call the page logic's deactivate, then its paint with the \
         empty string, which clears the ranges it painted: paint keeps its string across \
         deactivate, so a page that becomes a preview's would keep its highlights"
    );
    assert_eq!(
        ASK_GRID_JS, "window.__wolfReportGrid && window.__wolfReportGrid();",
        "the grid's ask must call the page's report of its grid, guarded for a page that lacks it"
    );
}

#[test]
fn a_menu_opens_under_its_cell_or_a_cell_at_the_views_nearest_edge() {
    for (top, want, place) in [
        (100.0, 120.0, "inside the view, under the cell"),
        (
            -50.0,
            20.0,
            "above the view, under a cell on the view's top row",
        ),
        (
            590.0,
            VIEW_HEIGHT,
            "below the view, under a cell on the view's bottom row",
        ),
    ] {
        let cell = cell_at(top);
        assert_eq!(
            menu_origin(cell, VIEW_HEIGHT),
            (cell.left, want),
            "a menu anchored to the cell {cell:?} in a view {VIEW_HEIGHT} tall must open {place}, \
             at the cell's left edge; left is menu_origin's (x, y), right the wanted one"
        );
    }
}

#[test]
fn only_the_latest_ask_for_the_menus_cell_is_taken() {
    let boxed = cell_at(100.0);
    let mut anchor = CellAnchor::default();
    let first = anchor.place(WIN, 3, 4);
    assert!(
        first.is_some(),
        "anchoring the menu to a cell it was not anchored to must answer an ask's token; None \
         means the menu never asks the page where its cell is"
    );
    assert_eq!(
        anchor.place(WIN, 3, 4),
        None,
        "anchoring the menu to the cell it is anchored to must ask nothing; Some asks the page \
         again on every placement, each answer re-placing the menu"
    );
    let second = anchor.again(WIN);
    assert!(
        second.is_some() && second != first,
        "a present or scroll of the anchored window's page must answer a fresh token; it \
         answered {second:?} after {first:?}"
    );
    assert!(
        !anchor.answered(first.unwrap(), Some(boxed)) && anchor.held().is_none(),
        "the answer to the ask {first:?}, which the ask {second:?} superseded, must be refused \
         and leave no box held; it was taken, or a box is held: {:?}. Taking it places the menu \
         at a cell of a frame the page has since replaced",
        anchor.held()
    );
    assert!(
        anchor.answered(second.unwrap(), Some(boxed)),
        "the answer to the latest ask {second:?} must be taken; refusing it leaves the menu \
         hidden"
    );
    assert_eq!(
        (anchor.held(), anchor.cell()),
        (Some(boxed), Some((WIN, 3, 4))),
        "the latest ask's answer must be held for the cell the menu is anchored to; left is \
         (held, cell)"
    );
    assert_eq!(
        anchor.again(OTHER_WIN),
        None,
        "a present or scroll of window {OTHER_WIN}'s page must ask nothing while the menu is \
         anchored in window {WIN}; Some supersedes the anchored window's ask with one of another \
         page"
    );

    let third = anchor.place(WIN, 3, 5);
    assert!(
        third.is_some() && anchor.held().is_none(),
        "anchoring the menu to another cell must ask and drop the box held for the last; it \
         answered {third:?} and holds {:?}, which places the menu at the old cell's box",
        anchor.held()
    );
    let fourth = anchor.again(WIN);
    assert!(
        fourth.is_some() && !anchor.answered(third.unwrap(), Some(boxed)),
        "a present or scroll after the ask {third:?} must answer a fresh token, {fourth:?}, that \
         supersedes it, so the earlier answer is refused"
    );
    assert!(
        anchor.answered(fourth.unwrap(), Some(boxed)) && anchor.held() == Some(boxed),
        "the answer to the latest ask {fourth:?} must be taken and held; held is {:?}",
        anchor.held()
    );

    anchor.clear();
    assert_eq!(
        (anchor.cell(), anchor.held(), anchor.again(WIN)),
        (None, None, None),
        "a cleared anchor must hold no cell and no box, and a present or scroll must then ask \
         nothing; left is (cell, held, again's token)"
    );
    let fifth = anchor.place(WIN, 3, 4);
    let earlier = [first, second, third, fourth];
    assert!(
        fifth.is_some() && !earlier.contains(&fifth),
        "after a clear, anchoring the menu must answer a token none of the earlier asks had; \
         it answered {fifth:?} after {earlier:?}"
    );
    for token in earlier {
        assert!(
            !anchor.answered(token.unwrap(), Some(boxed)) && anchor.held().is_none(),
            "after a clear and a new ask {fifth:?}, the answer to the earlier ask {token:?} must \
             be refused; it was taken, holding {:?}",
            anchor.held()
        );
    }
}

#[test]
fn a_cell_answer_is_a_box_of_finite_numbers_and_some_size() {
    assert_eq!(
        cell_box(r#"{"left":37.5,"top":-12.25,"width":8.5,"height":20}"#, 1.0),
        Some(CellBox {
            left: 37.5,
            top: -12.25,
            width: 8.5,
            height: 20.0,
        }),
        "the page's answer for a cell drawn above the view must give its box, a negative top \
         included. None leaves the menu hidden for a cell the page drew; another box places it \
         away from the cell"
    );
    for (answer, why) in [
        ("null", "the answer of a page with no presented row there"),
        (
            r#"{"left":null,"top":100,"width":8.5,"height":20}"#,
            "a NaN or infinite field, which JSON.stringify writes as null",
        ),
        (
            r#"{"left":37.5,"top":"100","width":8.5,"height":20}"#,
            "a field that is no number",
        ),
        (r#"{"top":100,"width":8.5,"height":20}"#, "a missing field"),
        (
            r#"{"left":37.5,"top":100,"width":0,"height":20}"#,
            "a zero width",
        ),
        (
            r#"{"left":37.5,"top":100,"width":8.5,"height":0}"#,
            "a zero height",
        ),
        ("x", "an answer that is no JSON"),
    ] {
        assert_eq!(
            cell_box(answer, 1.0),
            None,
            "the page's answer {answer:?}, {why}, must give no box; Some places the menu at a \
             cell the page did not answer"
        );
    }
}

/// PP20. A cell answer is in the view's pixels at its zoom: each length times the zoom, and a
/// zoom that is not finite and positive reads as 1.
#[test]
fn a_cell_answer_is_in_the_views_pixels_at_its_zoom() {
    let answer = r#"{"left":37.5,"top":-12.25,"width":8.5,"height":20}"#;
    assert_eq!(
        cell_box(answer, 1.25),
        Some(CellBox {
            left: 46.875,
            top: -15.3125,
            width: 10.625,
            height: 25.0,
        }),
        "the page's answer at a zoom of 1.25 must give its box 1.25 times as large, in the \
         view's pixels; the answer's own CSS pixels put the menu where the view draws no cell"
    );
    for zoom in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            cell_box(answer, zoom),
            cell_box(answer, 1.0),
            "a zoom of {zoom}, which is not finite and positive, must read as 1; right is the \
             box at 1"
        );
    }
}

#[test]
fn the_cell_ask_asks_the_page_logic_for_the_cell() {
    assert_eq!(
        cell_js(3, 14),
        "(function () { var logic = window.__wolfInPlace; return JSON.stringify(logic ? \
         logic.cell(3, 14) : null); })()",
        "the cell's ask must answer the page logic's cell(row, col), row first, as JSON, and null \
         without the page logic. Another order asks the page for another cell"
    );
}

#[test]
fn an_answer_of_none_to_the_latest_ask_drops_the_held_box() {
    let boxed = cell_at(100.0);
    let mut anchor = CellAnchor::default();
    let first = anchor.place(WIN, 3, 4).unwrap();
    assert!(
        anchor.answered(first, Some(boxed)),
        "the answer to the only ask {first} must be taken"
    );
    let again = anchor.again(WIN).unwrap();
    assert_eq!(
        anchor.held(),
        Some(boxed),
        "a present or scroll of the anchored window's page must keep the box held until its ask \
         is answered, so typing that keeps the anchor moves nothing; with none held, the answer \
         of none below has no box to drop"
    );
    assert!(
        anchor.answered(again, None),
        "an answer of none to the latest ask {again}, as a failed ask gives, must be taken; \
         refusing it keeps the menu at the box held from before the ask"
    );
    assert_eq!(
        (anchor.held(), anchor.cell()),
        (None, Some((WIN, 3, 4))),
        "an answer of none to the latest ask must drop the held box and keep the cell, so the \
         menu hides until a later ask answers a box; a box held places it at a cell of a frame \
         the page has since replaced. Left is (held, cell)"
    );
    let later = anchor.again(WIN).unwrap();
    assert!(
        anchor.answered(later, Some(boxed)) && anchor.held() == Some(boxed),
        "after an answer of none, the answer to a later ask {later} must be taken and held, so \
         the menu shows again; held is {:?}",
        anchor.held()
    );
}

#[test]
fn a_page_is_asked_its_view_once_at_a_time() {
    let mut asks = ViewAsks::default();
    assert!(
        asks.want(),
        "a page with no ask out must be asked; false means a scroll is never answered"
    );
    assert!(
        !asks.want(),
        "a page with an ask out must not be asked again; true sends an ask per scroll report, an \
         unbounded stream"
    );
    assert!(
        asks.answered(Some("a")).1,
        "an answer after an ask was wanted meanwhile must ask again, since the page may answer \
         otherwise; false leaves core the view from before the last scroll"
    );
    assert!(
        asks.want(),
        "premise: the ask that follows must go, none being out"
    );
    assert!(
        !asks.answered(Some("a")).1,
        "an answer with no ask wanted meanwhile must not ask again; true asks for ever"
    );
}

#[test]
fn a_view_is_forwarded_unless_none_or_the_last_forwarded() {
    let mut asks = ViewAsks::default();
    let cases: [(Option<&str>, Option<&str>, &str); 5] = [
        (Some("a"), Some("a"), "a first answer"),
        (Some("a"), None, "a repeat of the answer last forwarded"),
        (Some("b"), Some("b"), "another answer"),
        (None, None, "no answer"),
        (
            Some("b"),
            None,
            "the answer last forwarded, after no answer",
        ),
    ];
    for (answer, forward, what) in cases {
        assert!(
            asks.want(),
            "premise: an ask must go before {what}, none being out"
        );
        assert_eq!(
            asks.answered(answer).0.as_deref(),
            forward,
            "{what}, {answer:?}, must forward {forward:?}, None meaning nothing: a repeat \
             forwarded sends core a stream with no end, and a change dropped leaves the slice \
             where it was"
        );
    }
    assert_eq!(
        asks.forwarded(),
        Some("b"),
        "no answer must leave the answer last forwarded as it was; left is the one held"
    );
}

#[test]
fn a_page_is_handed_a_match_string_unless_none_or_the_one_it_holds() {
    let cases = [
        (
            None,
            Some("A"),
            Some("A"),
            "a page handed none since it loaded",
        ),
        (Some("A"), Some("A"), None, "a page holding the answer"),
        (
            Some("A"),
            Some("B"),
            Some("B"),
            "a page holding another string",
        ),
        (Some("A"), None, None, "no answer from core"),
    ];
    for (held, answer, due, what) in cases {
        assert_eq!(
            paint_due(held, answer),
            due,
            "{what}, holding {held:?} and answered {answer:?}, must be handed {due:?}, None \
             meaning nothing: a string handed again repaints on every wake, one left unhanded \
             keeps the page's old ranges, and None handed over clears ranges core still holds"
        );
    }
}

#[test]
fn the_paint_script_hands_the_string_as_a_javascript_literal() {
    assert_eq!(
        paint_js(r#"{"version":1,"sets":[]}"#),
        r#"window.__wolfInPlace && window.__wolfInPlace.paint("{\"version\":1,\"sets\":[]}");"#,
        "the paint script must hand core's string to the page logic's paint as one JavaScript \
         string literal, its quotes escaped; the string written in bare is an object, which \
         paint does not parse"
    );
}

/// A primary-button event at `x`, 20 down, of one click with no modifier held: the hit-ask tests
/// tell one event from another by `x` alone.
fn mouse_at(action: MouseAction, x: f64) -> PageMouse {
    PageMouse {
        action,
        x,
        y: 20.0,
        clicks: 1,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

#[test]
fn a_posted_mouse_event_decodes_and_any_other_body_decodes_to_none() {
    for (body, want) in [
        (
            r#"{"a":"release","x":10.5,"y":20,"n":2,"c":false,"s":true,"o":false}"#,
            PageMouse {
                action: MouseAction::Release,
                x: 10.5,
                y: 20.0,
                clicks: 2,
                ctrl: false,
                shift: true,
                alt: false,
            },
        ),
        (
            r#"{"a":"press","x":0,"y":3.25,"n":1,"c":true,"s":false,"o":true}"#,
            PageMouse {
                action: MouseAction::Press,
                x: 0.0,
                y: 3.25,
                clicks: 1,
                ctrl: true,
                shift: false,
                alt: true,
            },
        ),
        (
            r#"{"a":"drag","x":640,"y":-4,"n":3,"c":false,"s":false,"o":false}"#,
            PageMouse {
                action: MouseAction::Drag,
                x: 640.0,
                y: -4.0,
                clicks: 3,
                ctrl: false,
                shift: false,
                alt: false,
            },
        ),
    ] {
        assert_eq!(
            page_mouse(body),
            Some(want),
            "the posted body {body:?} must decode to {want:?}. None means the pane drops an event \
             the page script posted, so core never sees that press, drag or release; another \
             event means a field was read from the wrong key"
        );
    }
    for (body, why) in [
        (
            r#"{"a":"click","x":10,"y":20,"n":1,"c":false,"s":false,"o":false}"#,
            "an action that is no press, drag or release",
        ),
        (
            r#"{"a":"press","x":10,"y":20,"n":1,"c":false,"s":false}"#,
            "a missing `o`",
        ),
        (
            r#"{"a":"press","x":"10","y":20,"n":1,"c":false,"s":false,"o":false}"#,
            "an `x` that is no number",
        ),
        (
            r#"{"a":"press","x":10,"y":20,"n":-1,"c":false,"s":false,"o":false}"#,
            "a negative click count",
        ),
        (
            r#"{"a":"press","x":10,"y":20,"n":1.5,"c":false,"s":false,"o":false}"#,
            "a click count that is no whole number",
        ),
        ("[1,2]", "an array"),
        (r#""press""#, "a JSON string"),
        ("", "an empty body"),
    ] {
        assert_eq!(
            page_mouse(body),
            None,
            "the body {body:?}, {why}, is no post of the page's mouse script, so it must decode \
             to none; Some hands core an event the page never posted"
        );
    }
}

#[test]
fn a_page_event_goes_to_core_with_its_hit_unread() {
    let mouse = PageMouse {
        action: MouseAction::Drag,
        x: 1.0,
        y: 2.0,
        clicks: 3,
        ctrl: true,
        shift: false,
        alt: true,
    };
    assert_eq!(
        mouse.input(WIN, r#"{"frame":1}"#.to_owned()),
        InputEvent::PageMouse {
            win: WIN,
            hit: r#"{"frame":1}"#.to_owned(),
            button: MouseButton::Left,
            action: MouseAction::Drag,
            clicks: 3,
            ctrl: true,
            shift: false,
            alt: true,
        },
        "a drag of window {WIN}'s page must reach core as a PageMouse of the left button with the \
         page's answer as given, its click count and each modifier as posted; left is the input \
         the pane sends, right the wanted one"
    );
}

#[test]
fn the_hit_ask_asks_the_page_logic_at_the_point() {
    assert_eq!(
        hit_js(12.5, 40.0),
        "(function () { var logic = window.__wolfInPlace; return logic ? logic.hit(12.5, 40) : \
         null; })()",
        "the hit ask must answer the page logic's hit(x, y) at the event's point, x first, and \
         null without the page logic. Another order asks the page about another point"
    );
}

#[test]
fn one_hit_ask_is_out_and_a_drag_waiting_last_gives_way_to_the_next() {
    let press = mouse_at(MouseAction::Press, 1.0);
    let d1 = mouse_at(MouseAction::Drag, 2.0);
    let release = mouse_at(MouseAction::Release, 3.0);
    let press2 = mouse_at(MouseAction::Press, 4.0);
    let d2 = mouse_at(MouseAction::Drag, 5.0);
    let d3 = mouse_at(MouseAction::Drag, 6.0);
    let press3 = mouse_at(MouseAction::Press, 7.0);
    let mut asks = HitAsks::default();
    assert_eq!(
        asks.add(press),
        Some(press),
        "a press with no ask out must be asked about at once; None leaves it waiting for an \
         answer that never comes"
    );
    for (event, what) in [
        (d1, "a drag"),
        (release, "a release"),
        (press2, "a second press"),
        (d2, "a drag after it"),
        (d3, "a drag after that drag"),
    ] {
        assert_eq!(
            asks.add(event),
            None,
            "{what}, {event:?}, posted while an ask is out must wait; Some asks the page again \
             before it answered, so answers can reach core out of order"
        );
    }
    let mut answered = Vec::new();
    for _ in 0..5 {
        answered.push(asks.answered());
    }
    assert_eq!(
        answered,
        [Some(d1), Some(release), Some(press2), Some(d3), None],
        "each answer must give the event that waits first, the drag {d2:?} having given way to \
         the drag {d3:?} that followed it, and then none; a press or release missing loses half \
         of core's gesture, and a drag missing after another press drops the wrong one"
    );
    assert_eq!(
        asks.add(press3),
        Some(press3),
        "once every waiting event was answered no ask is out, so a press must be asked about at \
         once; None means the pane waits for ever"
    );
}

#[test]
fn the_mouse_script_posts_to_its_own_handler() {
    let post = format!("window.webkit.messageHandlers.{PAGE_MOUSE_HANDLER}.postMessage");
    assert!(
        PAGE_MOUSE_JS.contains(&post),
        "the page's mouse script must post to {post}, the handler the view registers; otherwise \
         no press reaches the pane"
    );
    assert!(
        PAGE_MOUSE_HANDLER != SCROLL_REPORT_HANDLER && PAGE_MOUSE_HANDLER != PAGE_GRID_HANDLER,
        "the mouse handler {PAGE_MOUSE_HANDLER:?} must differ from the scroll report's \
         {SCROLL_REPORT_HANDLER:?} and the grid report's {PAGE_GRID_HANDLER:?}; one shared means \
         one handler reads the other's posts"
    );
}

#[test]
fn a_mouse_log_line_names_the_event_and_the_hit() {
    let mouse = PageMouse {
        action: MouseAction::Drag,
        x: 1.0,
        y: 2.0,
        clicks: 2,
        ctrl: false,
        shift: true,
        alt: false,
    };
    assert_eq!(
        mouse_log_line(WIN, &mouse, "null"),
        "wolf-page-mouse: win=1000 action=drag clicks=2 ctrl=false shift=true alt=false hit=null",
        "the mouse log line must name the window, the action, the click count, each modifier and \
         the hit forwarded, in that order, which the smokes parse"
    );
}

#[test]
fn a_frames_body_comes_by_a_patch_only_from_a_kept_body_with_one() {
    let patch = r#"{"from":1}"#;
    assert_eq!(
        delivery(true, Some(patch)),
        Delivery::Patch(patch),
        "a pane that keeps the page's body and has core's patch from it must hand the page that \
         patch; a swap there sends the whole body a patch would spare"
    );
    assert_eq!(
        delivery(true, None),
        Delivery::Swap,
        "a pane that keeps the page's body but has no patch from core must swap the body in"
    );
    assert_eq!(
        delivery(false, Some(patch)),
        Delivery::Swap,
        "a pane that keeps no body for the page must swap, whatever patch it holds, since the \
         page may hold any body; a patch there leads from a body the pane cannot name"
    );
}

#[test]
fn the_patch_script_patches_then_presents_and_paints_in_one_task() {
    assert_eq!(
        patch_and_present_js("PATCH", PRESENTATION, Some("PAINT;")),
        r#"(function () { var logic = window.__wolfInPlace; if (!logic) { return 'missing'; } var y = window.scrollY; var patched = logic.patch(PATCH); if (patched) { logic.present({"p":1}, y); } PAINT; return patched ? 'patched' : 'refused'; })()"#,
        "the patch script must read the scroll before the patch, patch, present with the position \
         it read only when the page took the patch, then paint whether or not it did, and answer \
         the word for what the page did, in one function. A present after a refusal draws the \
         newer body's presentation on the older one"
    );
    assert_eq!(
        patch_and_present_js("PATCH", PRESENTATION, None),
        r#"(function () { var logic = window.__wolfInPlace; if (!logic) { return 'missing'; } var y = window.scrollY; var patched = logic.patch(PATCH); if (patched) { logic.present({"p":1}, y); }  return patched ? 'patched' : 'refused'; })()"#,
        "the patch script with no match string must leave the paint out and keep the rest as it \
         is with one"
    );
}

#[test]
fn a_patch_answer_says_whether_the_page_took_the_patch() {
    assert_eq!(
        patch_answer("patched"),
        Some(true),
        "the answer 'patched' is a patch the page took"
    );
    assert_eq!(
        patch_answer(r#"refused {"slot":null}"#),
        Some(false),
        "the answer 'refused' followed by a reading is a patch the page refused, which the pane \
         then swaps in"
    );
    for answer in ["missing", "", "patchedx"] {
        assert_eq!(
            patch_answer(answer),
            None,
            "the answer {answer:?} names neither a patch taken nor one refused, so the pane must \
             read it as a failed patch and neither record nor swap on it"
        );
    }
}

#[test]
fn the_patch_log_reading_follows_the_answer() {
    assert_eq!(
        with_answer_reading("S"),
        format!("(function () {{ var answer = S; return answer + ' ' + {PAGE_READING_JS}; }})()"),
        "the logged patch script must evaluate the script first, then read the page in the same \
         task, and answer the script's word, a space and the reading, which the pane splits at \
         its first space"
    );
}

#[test]
fn the_grid_report_answers_each_wolfgrid() {
    let listener = "window.addEventListener('wolfgrid', function () { report(true); });";
    assert!(
        PAGE_GRID_JS.contains(listener),
        "the grid report must post the page's grid at each `wolfgrid` the page logic sends when \
         the columns that fit its slot change, holding {listener:?}; otherwise the pane hears of \
         no such change. It reads {PAGE_GRID_JS:?}"
    );
}
