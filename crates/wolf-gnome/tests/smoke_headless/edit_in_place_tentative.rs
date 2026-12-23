//! The edit-in-place tentative-match smoke: while a search pattern is typed in an edit pane that
//! edits in place, its page scrolls to the current match and paints it, the active unit staying
//! raw where it was, `<Esc>` scrolls the page back, and Return turns the match's unit raw in view
//! (`specs/edit-in-place.md#the-tentative-match`).
//!
//! The observables are the cage log's lines and a readback the captive Neovim writes, as in
//! `edit_in_place_search`: the page answers each reading through the test-only page-script
//! action, and `page_presentation::ACTIVE_RANGE_LOG_ENV` makes the app log the page's active
//! range. Nothing is captured or OCRed.

use super::edit_in_place_frames::{near, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX};
use super::edit_in_place_view::{SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer the smoke edits in place. Its name carries no asserted term.
const TT_DOC_FILE: &str = "ttdoc.md";

/// How many paragraphs [`tt_body`] writes.
const TT_PARAGRAPHS: u32 = 60;

/// The paragraph of [`tt_body`] that holds the one `zephyr`, thirty paragraphs above the last,
/// so that more than a viewport's height of the page lies below it.
const TT_ZEPHYR_PARAGRAPH: u32 = 30;

/// What the smoke types after `/`: a prefix of `zephyr`, so the page paints the prefix alone.
const TT_TYPED: &str = "zeph";

/// The body of [`TT_DOC_FILE`], ending in a newline: [`TT_PARAGRAPHS`] one-line paragraphs, each
/// with a blank line after it but the last, so paragraph `k` is line `2k - 1`. Only paragraph
/// [`TT_ZEPHYR_PARAGRAPH`] holds `zephyr`.
fn tt_body() -> String {
    let paragraphs: Vec<String> = (1..=TT_PARAGRAPHS)
        .map(|k| {
            let word = if k == TT_ZEPHYR_PARAGRAPH {
                "zephyr"
            } else {
                "plain"
            };
            format!("Paragraph {k:02} holds {word} words.")
        })
        .collect();
    format!("{}\n", paragraphs.join("\n\n"))
}

/// [`tt_body`]'s units, written out by hand: `(2k - 1)-(2k)` for each paragraph but the last, and
/// the last paragraph's line alone.
fn tt_units() -> Vec<(u32, u32)> {
    let mut units: Vec<(u32, u32)> = (1..TT_PARAGRAPHS).map(|k| (2 * k - 1, 2 * k)).collect();
    units.push((2 * TT_PARAGRAPHS - 1, 2 * TT_PARAGRAPHS - 1));
    units
}

/// The unit, `F-L`, of line 1, where the cursor stands until Return.
const TT_FIRST_UNIT: &str = "1-2";

/// The unit, `F-L`, of [`TT_ZEPHYR_PARAGRAPH`]'s line.
fn tt_zephyr_unit() -> String {
    let line = 2 * TT_ZEPHYR_PARAGRAPH - 1;
    format!("{line}-{}", line + 1)
}

/// The page script of the reading `@LABEL@`, which answers as one JSON string `scrollY`,
/// `innerHeight`, the root's `scrollHeight`, what `slot()` answers, the unit `F-L` of each tagged
/// element whose computed `display` is `none`, and each range of the `wolf-cur-search` highlight
/// as its unit, `?` when its start lies in no tagged element, its text and its client rect's top
/// and bottom. An element is tagged when its `data-wolf-unit` carries the key the body's first
/// node declares (`specs/markdown-stylesheet.md#the-key`).
const TT_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  var unitOf = function (e) {
    var m = /^(\d+-\d+) (\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
    return m && m[2] === key ? m[1] : null;
  };
  var hidden = Array.prototype.filter.call(document.querySelectorAll('[data-wolf-unit]'),
    function (e) { return unitOf(e) !== null && getComputedStyle(e).display === 'none'; })
    .map(unitOf);
  var rangeUnit = function (r) {
    var n = r.startContainer;
    var e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
    var tagged = e ? e.closest('[data-wolf-unit]') : null;
    return (tagged && unitOf(tagged)) || '?';
  };
  var h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-cur-search') : undefined;
  var current = h ? Array.from(h, function (r) {
    var b = r.getBoundingClientRect();
    return [rangeUnit(r), r.toString(), b.top, b.bottom];
  }) : [];
  return JSON.stringify({ label: '@LABEL@', target: null, reading: {
    scrollY: window.scrollY, innerHeight: window.innerHeight,
    scrollHeight: document.documentElement.scrollHeight,
    slot: logic ? logic.slot() : null, hidden: hidden, current: current } });
})()"#;

/// The readings [`TT_BODY`] has the page answer, in order.
const TT_READINGS: [&str; 4] = ["R1", "R2", "R3", "R4"];

/// The markers [`TT_BODY`] writes to stderr, in order; each splits the cage log.
const TT_MARKERS: [&str; 4] = [
    "TT_M1_ARRIVED",
    "TT_M2_TYPED",
    "TT_M3_ESCAPED",
    "TT_M4_RETURNED",
];

/// What [`TT_BODY`]'s exit code means, for failure messages.
const TT_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`typing_a_search_scrolls_the_page_to_the_match_and_back_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`TT_DOC_FILE`] on line 1 and toggle it in place; have Neovim write V; R1, M1. Type `/`
/// and [`TT_TYPED`]; R2, M2. Escape; R3, M3. Type `/` and [`TT_TYPED`] and Return; R4, M4. Each
/// step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const TT_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome tentative smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $TT_DOC"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$TT_V')"
sleep "$MOVE_SETTLE"
page_script "$TT_R1"
echo "$TT_M1" >&2

wtype -- "/$TT_TYPED"
sleep "$MOVE_SETTLE"
page_script "$TT_R2"
echo "$TT_M2" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
page_script "$TT_R3"
echo "$TT_M3" >&2

wtype -- "/$TT_TYPED"
sleep "$MOVE_SETTLE"
wtype -k Return
sleep "$FR_PAGE_SETTLE"
page_script "$TT_R4"
echo "$TT_M4" >&2

hsend quit
exit 0
"#;

/// One [`TT_SCRIPT_TEMPLATE`] answer.
#[derive(Debug)]
struct TtReading {
    /// `window.scrollY`.
    scroll_y: f64,
    /// `window.innerHeight`.
    inner_height: f64,
    /// The root's `scrollHeight`.
    scroll_height: f64,
    /// `slot()`'s top and height in the document's coordinates, `None` with no slot.
    slot: Option<(f64, f64)>,
    /// The hidden units.
    hidden: Vec<String>,
    /// Each `wolf-cur-search` range as its unit, its text, and its client rect's top and bottom.
    current: Vec<(String, String, f64, f64)>,
}

/// Parses a [`TT_SCRIPT_TEMPLATE`] answer's raw JSON into a [`TtReading`], `None` when it holds no
/// such reading.
fn tt_reading(raw: &str) -> Option<TtReading> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let reading = &value["reading"];
    let string = |v: &Value| v.as_str().map(str::to_owned);
    let slot = &reading["slot"];
    let slot = if slot.is_null() {
        None
    } else {
        Some((slot["top"].as_f64()?, slot["height"].as_f64()?))
    };
    let hidden = reading["hidden"]
        .as_array()?
        .iter()
        .map(string)
        .collect::<Option<Vec<_>>>()?;
    let current = reading["current"]
        .as_array()?
        .iter()
        .map(|range| {
            Some((
                string(&range[0])?,
                string(&range[1])?,
                range[2].as_f64()?,
                range[3].as_f64()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(TtReading {
        scroll_y: reading["scrollY"].as_f64()?,
        inner_height: reading["innerHeight"].as_f64()?,
        scroll_height: reading["scrollHeight"].as_f64()?,
        slot,
        hidden,
        current,
    })
}

/// How far a client rect's bottom may sit from the viewport's after the least whole-pixel scroll
/// that shows it: the scroll rounds up to a whole pixel.
const TT_BOTTOM_PX: f64 = 1.0;

/// **While a search pattern is typed in an edit pane that edits in place, its page scrolls to the
/// current match by the least whole number of pixels and paints it, with the active unit raw
/// where it was; `<Esc>` scrolls it back; and Return turns the match's unit raw in view
/// (`specs/edit-in-place.md#the-tentative-match`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`TT_BODY`] walks [`TT_DOC_FILE`] through its keys, the page
/// answering [`TT_READINGS`] in turn and [`TT_MARKERS`] splitting the cage log. V reads
/// `[win_getid()]`. "The current registry" is a reading's `wolf-cur-search` ranges, and "the
/// slot's unit" its hidden units.
///
/// ## Assertions
///
/// Preconditions panic first: [`tt_body`]'s unit table is [`tt_units`]; the scenario ran; V names
/// a window; each marker is one whole line of the cage log, in order; every active-range and
/// page-script line parses; and each reading has one answer from V's window, holding its numbers,
/// the slot, the hidden units and the current registry.
///
/// Two premises are collected with the assertions: R1's slot's unit is [`TT_FIRST_UNIT`]; and the
/// zephyr unit's document top lies above the `height` less the `viewport` of the active-range
/// log's first reading with a slot, so no clamp to the page's end reaches the scroll to it. The
/// assertions are each evaluated and collected, and the test fails at the end listing every
/// failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | R2-current | R2's current registry is the `zephyr` unit's [`TT_TYPED`] alone | discriminator |
/// | R2-view | R2's current range is in view, its bottom at the viewport's | discriminator |
/// | R2-slot | R2's slot's unit and document top are R1's | discriminator |
/// | R3 | R3's `scrollY` is R1's and its current registry is empty | discriminator |
/// | R4 | R4's slot hides the `zephyr` unit and lies in the viewport | discriminator |
#[test]
fn typing_a_search_scrolls_the_page_to_the_match_and_back_under_cage() {
    const SMOKE: &str = "typing_a_search_scrolls_the_page_to_the_match_and_back_under_cage";

    let body = tt_body();
    let table: Vec<(u32, u32)> = unit_table(&body)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        tt_units(),
        "{SMOKE}: premise: {TT_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(SMOKE, &cwd, &[(TT_DOC_FILE, body.trim_end_matches('\n'))]);
    let out_png = runtime_dir.join("wolf_gnome_tt_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_tt_v.txt");
    clear_evidence(&v_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = TT_READINGS
        .iter()
        .map(|&label| {
            let path = runtime_dir.join(format!("wolf_gnome_tt_{label}.js"));
            std::fs::write(&path, TT_SCRIPT_TEMPLATE.replace("@LABEL@", label)).unwrap_or_else(
                |e| {
                    panic!(
                        "{SMOKE}: failed to write the script {}: {e}",
                        path.display()
                    )
                },
            );
            (label, path)
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{TT_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("TT_DOC", TT_DOC_FILE)
        .env("TT_TYPED", TT_TYPED)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("TT_V", &v_path);
    for (label, path) in &scripts {
        cmd.env(format!("TT_{label}"), path);
    }
    for (n, marker) in TT_MARKERS.iter().enumerate() {
        cmd.env(format!("TT_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless tentative-match scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&v_path],
        codes: TT_CODES,
    };
    evidence.require(&[&v_path], "V");
    let v = read_readback(&v_path, SMOKE);
    let Some(win) = v.lines().next().and_then(|w| w.parse::<i64>().ok()) else {
        panic!("{SMOKE}: precondition: V must hold a window handle; V holds {v:?}");
    };
    let log = SlLog::read(SMOKE, &runtime_dir, &TT_MARKERS);
    log.print(SMOKE);
    let reading = |label: &str| {
        let answer = log.answer(SMOKE, label);
        assert_eq!(
            answer.win, win,
            "{SMOKE}: precondition: {label} must run in window {win}'s page, V's, in a lone pane"
        );
        tt_reading(&answer.raw).unwrap_or_else(|| {
            panic!(
                "{SMOKE}: precondition: {label} must answer its numbers, the slot, the hidden \
                 units and the current registry; it answered {}",
                answer.raw
            )
        })
    };
    let [r1, r2, r3, r4] = TT_READINGS.map(reading);
    eprintln!(
        "{SMOKE} readings: window {win}; R1 scrollY {}, innerHeight {}, scrollHeight {}, slot \
         {:?}; R2 scrollY {}, current {:?}",
        r1.scroll_y, r1.inner_height, r1.scroll_height, r1.slot, r2.scroll_y, r2.current
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let zephyr = tt_zephyr_unit();

    pt_check(
        &mut failures,
        "premise",
        r1.hidden == [TT_FIRST_UNIT] && r1.slot.is_some(),
        || {
            format!(
                "premise: R1 must hide exactly {TT_FIRST_UNIT}, the cursor's unit, behind a slot; \
                 it hides {:?} with the slot {:?}",
                r1.hidden, r1.slot
            )
        },
    );

    let first_present = log
        .fr
        .segment(win, 1)
        .into_iter()
        .find(|line| line.slot("top").is_some());
    let room =
        first_present.and_then(|line| Some(line.number("height")? - line.number("viewport")?));
    let zephyr_top = first_present.and_then(|line| line.top(&zephyr));
    pt_check(
        &mut failures,
        "premise",
        matches!((zephyr_top, room), (Some(top), Some(room)) if top < room),
        || {
            format!(
                "premise: the {zephyr} unit's document top, {zephyr_top:?}, must lie above the \
                 first present's height less its viewport, {room:?}, so more than a viewport of \
                 the page stands below it and no clamp to the page's end reaches the scroll to \
                 it; the first present's reading is {}",
                first_present.map_or_else(|| "none".to_owned(), |l| l.text())
            )
        },
    );

    let want_current = [(zephyr.clone(), TT_TYPED.to_owned())];
    let r2_current: Vec<(String, String)> = r2
        .current
        .iter()
        .map(|(unit, text, _, _)| (unit.clone(), text.clone()))
        .collect();
    pt_check(
        &mut failures,
        "R2-current",
        r2_current == want_current,
        || {
            format!(
            "after /{TT_TYPED}, R2's current registry must be {want_current:?}, the typed prefix \
             in the zephyr unit; it is {r2_current:?}, each as (unit, text)"
        )
        },
    );

    let in_view = r2.current.first().is_some_and(|&(_, _, top, bottom)| {
        top >= 0.0 && bottom <= r2.inner_height && r2.inner_height - bottom < TT_BOTTOM_PX
    });
    pt_check(&mut failures, "R2-view", in_view, || {
        format!(
            "after /{TT_TYPED}, R2's current range must lie inside the {}px viewport with its \
             bottom within {TT_BOTTOM_PX}px of the viewport's, the least scroll that shows it; \
             its ranges are {:?}, each as (unit, text, client top, client bottom), at scrollY {}",
            r2.inner_height, r2.current, r2.scroll_y
        )
    });

    let same_slot = r2.hidden == r1.hidden
        && matches!((r1.slot, r2.slot), (Some((t1, _)), Some((t2, _))) if near(t1, t2));
    pt_check(&mut failures, "R2-slot", same_slot, || {
        format!(
            "after /{TT_TYPED}, R2's slot must hide R1's units {:?} at R1's document top {:?}, \
             since the cursor and the active range stay until Return; R2 hides {:?} with the slot \
             {:?}, each slot as (top, height)",
            r1.hidden, r1.slot, r2.hidden, r2.slot
        )
    });

    pt_check(
        &mut failures,
        "R3",
        near(r3.scroll_y, r1.scroll_y) && r3.current.is_empty(),
        || {
            format!(
                "after Escape, R3's scrollY must be R1's {} and its current registry empty; R3's \
                 scrollY is {} and its current registry {:?}",
                r1.scroll_y, r3.scroll_y, r3.current
            )
        },
    );

    let r4_in_view = r4.slot.is_some_and(|(top, height)| {
        top >= r4.scroll_y - FR_TOLERANCE_PX
            && top + height <= r4.scroll_y + r4.inner_height + FR_TOLERANCE_PX
    });
    pt_check(
        &mut failures,
        "R4",
        r4.hidden == [zephyr.as_str()] && r4_in_view,
        || {
            format!(
                "after /{TT_TYPED} and Return, R4's slot must hide {zephyr}, the match's unit, \
                 and lie inside the viewport; R4 hides {:?} with the slot {:?} as (top, height), \
                 at scrollY {} in a {}px viewport",
                r4.hidden, r4.slot, r4.scroll_y, r4.inner_height
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}
