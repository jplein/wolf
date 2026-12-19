//! The edit-in-place active-range smoke: the page of an edit pane that edits in place hides the
//! unit that holds its cursor behind a slot, retargets as the cursor moves between units, and a
//! preview of the pane has nothing active.
//!
//! The observable is the active-range log, `page_activation::ACTIVE_RANGE_LOG_ENV`, which the app
//! writes to its stderr in the cage log: each script a pane sends that changes its page's active
//! range answers a reading of the page, so the log is the page's own DOM after each send.

use super::extras::EXTRAS_HELPERS;
use super::preview_trust::pt_check;
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::page_activation::{ACTIVE_RANGE_LOG_ENV, ACTIVE_RANGE_LOG_PREFIX};

/// The Markdown buffer the smoke edits in place.
const EA_DOC_FILE: &str = "eadoc.md";

/// A cold page's budget from a toggle: the wake, the web view's WebProcess spawn, core's render
/// and the full load, as `edit_in_place_page`'s is.
const EA_PAGE_SETTLE: &str = "3.0";

/// How far a slot's height may sit from the one asked, in CSS pixels: WebKit lays a height out in
/// 1/64 px units.
const EA_HEIGHT_TOLERANCE_PX: f64 = 1.0 / 32.0;

/// The markers [`EA_BODY`] writes to stderr after each step, in order; each splits the cage log.
const EA_MARKERS: [&str; 7] = [
    "EA_M1_ARRIVED",
    "EA_M2_RETARGETED",
    "EA_M3_MOVED_WITHIN",
    "EA_M4_EDITED",
    "EA_M5_AT_THE_END",
    "EA_M6_PREVIEWED",
    "EA_M7_RETURNED",
];

/// The body of [`EA_DOC_FILE`], ending in a newline: a heading, two paragraphs and a second
/// heading, each with a blank line after it, then 60 filler paragraphs and a last paragraph on
/// line 130.
fn ea_body() -> String {
    let mut body = String::from(
        "# Alpha heading\n\nBravo paragraph one\nbravo paragraph two\n\nCharlie paragraph\n\n\
         ## Delta heading\n\n",
    );
    for k in 1..=60 {
        body.push_str(&format!("Filler paragraph {k:02}.\n\n"));
    }
    body.push_str("Zulu paragraph\n");
    body
}

/// [`ea_body`]'s units, written out by hand: `1-2`, `3-5`, `6-7`, `8-9`, a filler's
/// `(8+2k)-(9+2k)` for k from 1 to 60, and `130-130`.
fn ea_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2), (3, 5), (6, 7), (8, 9)];
    units.extend((1..=60).map(|k| (8 + 2 * k, 9 + 2 * k)));
    units.push((130, 130));
    units
}

/// Body of [`edit_in_place_page_hides_the_cursors_unit_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Open [`EA_DOC_FILE`] with the cursor on line 3 and toggle it in place; move to line 6, then
/// to line 7; move back to line 6 and append a line after it, so the cursor stays on line 6;
/// move to line 131; `:WolfPreview`; `:WolfEdit`, toggle plain, move to line 6 and toggle back.
/// Each step ends with a settle and its marker on stderr.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None: it reads nothing back.
const EA_BODY: &str = r#"
# A move's wake and the page's script; an edit's flushes, core's render and the body swap.
MOVE_SETTLE=1.5
EDIT_SETTLE=2.0

nvim_ex "e $EA_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$EA_PAGE_SETTLE"
echo "$EA_M1" >&2

nvim_ex "call cursor(6, 1)"
sleep "$MOVE_SETTLE"
echo "$EA_M2" >&2

nvim_ex "call cursor(7, 1)"
sleep "$MOVE_SETTLE"
echo "$EA_M3" >&2

nvim_ex "call cursor(6, 1)"
nvim_ex "call append(6, 'Charlie added line')"
sleep "$EDIT_SETTLE"
echo "$EA_M4" >&2

nvim_ex "call cursor(131, 1)"
sleep "$MOVE_SETTLE"
echo "$EA_M5" >&2

nvim_ex "WolfPreview"
sleep "$EDIT_SETTLE"
echo "$EA_M6" >&2

nvim_ex "WolfEdit"
nvim_ex "WolfToggleEditInPlace"
nvim_ex "call cursor(6, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$EA_PAGE_SETTLE"
echo "$EA_M7" >&2

hsend quit
exit 0
"#;

/// One active-range log line: the call that sent the script and the page's reading after it.
#[derive(Debug)]
struct EaLine {
    /// The `call=` field: `load`, `move`, `swap` or `deactivate`.
    call: String,
    /// The `page=` field, the page's reading.
    page: Value,
}

impl EaLine {
    /// The reading's `hidden` units, or `None` when it carries no array of strings.
    fn hidden(&self) -> Option<Vec<&str>> {
        self.page["hidden"]
            .as_array()?
            .iter()
            .map(Value::as_str)
            .collect()
    }

    /// The reading's number at `key`.
    fn number(&self, key: &str) -> Option<f64> {
        self.page[key].as_f64()
    }

    /// The slot's number at `key`, `None` when there is no slot.
    fn slot(&self, key: &str) -> Option<f64> {
        self.page["slot"][key].as_f64()
    }

    /// Whether the line is `call`, hides exactly `unit` and its slot is `cells` cells of `cell_h`
    /// tall.
    fn shows(&self, call: &str, unit: &str, cells: f64, cell_h: f64) -> bool {
        self.call == call
            && self.hidden() == Some(vec![unit])
            && self
                .slot("height")
                .is_some_and(|h| (h - cells * cell_h).abs() <= EA_HEIGHT_TOLERANCE_PX)
    }

    /// Whether the slot lies wholly in the viewport, within the height tolerance.
    fn slot_in_view(&self) -> bool {
        let (Some(top), Some(height), Some(scroll), Some(viewport)) = (
            self.slot("top"),
            self.slot("height"),
            self.number("scroll"),
            self.number("viewport"),
        ) else {
            return false;
        };
        scroll <= top + EA_HEIGHT_TOLERANCE_PX
            && top + height <= scroll + viewport + EA_HEIGHT_TOLERANCE_PX
    }
}

/// Parses a cage-log line that starts with [`ACTIVE_RANGE_LOG_PREFIX`]: `win=<win> call=<call>
/// page=<JSON>`.
fn parse_ea_line(line: &str) -> Result<EaLine, String> {
    let body = line
        .strip_prefix(ACTIVE_RANGE_LOG_PREFIX)
        .ok_or_else(|| format!("it does not start with {ACTIVE_RANGE_LOG_PREFIX:?}"))?;
    let (head, page) = body
        .split_once(" page=")
        .ok_or_else(|| "it has no ` page=` field".to_owned())?;
    let call = head
        .split_whitespace()
        .find_map(|field| field.strip_prefix("call="))
        .ok_or_else(|| format!("{head:?} has no `call=` field"))?;
    let page = serde_json::from_str(page).map_err(|e| format!("its page {page:?}: {e}"))?;
    Ok(EaLine {
        call: call.to_owned(),
        page,
    })
}

/// **The page of an edit pane that edits in place hides the unit that holds its cursor behind a
/// slot of the unit's lines in cells: on arrival, on a move into another unit and not on a move
/// within one, after an edit that grows the unit, and at the end of the document, scrolled just
/// enough to show it; a preview of the pane has nothing active, and a return gives the page its
/// cursor's unit.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set. [`EA_BODY`]
/// walks [`EA_DOC_FILE`] through seven steps, writing [`EA_MARKERS`] in turn to stderr after
/// each step's settle. The cage log, split at the markers, gives each step's segment, whose
/// active-range lines are the scripts the step's pane sent and the page's reading after each.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID. A height compares within
/// [`EA_HEIGHT_TOLERANCE_PX`] of a count of cells of `cell_metrics_for_smoke().cell_h`.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`ea_body`]'s unit table is [`ea_units`]; the scenario ran; each marker is one whole line of the cage log, in order; every active-range line parses | precondition |
/// | EA1 | to M1, the last line is `load`, hiding `3-5` behind 3 cells | discriminator |
/// | EA2 | M1 to M2, one line, `move`, hiding `6-7` behind 2 cells, at EA1's scroll | discriminator |
/// | EA3 | M2 to M3, no line | discriminator |
/// | EA4 | M3 to M4, no `move` line, and the last is `swap`, hiding `6-8` behind 3 cells | discriminator |
/// | EA5 | M4 to M5, one line, `move`, hiding `131-131` behind 1 cell, the slot wholly in view and the scroll past EA4's | discriminator |
/// | EA6 | M5 to M6, the last line is `deactivate`, with no slot and nothing hidden | discriminator |
/// | EA7 | M6 to M7, the last line is `load`, hiding `6-8` behind 3 cells | discriminator |
///
/// ## Premises
///
/// - `cell_metrics_for_smoke().cell_h` is the app's cell height, the same `CellMetrics` call over
///   the same inputs, by its doc.
/// - WebKitGTK lays a slot's height out within 1/64 px of the height asked.
/// - `:WolfPreview` and `:WolfEdit` over the pane keep its web view and page. A reload in their
///   place shows in EA6 as a segment with no `deactivate` line.
/// - `:WolfEdit` makes the pane an edit pane that takes the setting, which the first toggle set
///   to edit in place, so the step's two toggles end in place.
#[test]
fn edit_in_place_page_hides_the_cursors_unit_under_cage() {
    const SMOKE: &str = "edit_in_place_page_hides_the_cursors_unit_under_cage";

    let body = ea_body();
    let table: Vec<(u32, u32)> = unit_table(&body)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        ea_units(),
        "{SMOKE}: premise: {EA_DOC_FILE}'s unit table must be the units the assertions name"
    );

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(SMOKE, &cwd, &[(EA_DOC_FILE, body.trim_end_matches('\n'))]);
    let out_png = runtime_dir.join("wolf_gnome_ea_unused.png");
    let cell_h = cell_metrics_for_smoke().cell_h;

    let script = format!("{EXTRAS_HELPERS}\n{EA_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("EA_DOC", EA_DOC_FILE)
        .env("EA_PAGE_SETTLE", EA_PAGE_SETTLE);
    for (n, marker) in EA_MARKERS.iter().enumerate() {
        cmd.env(format!("EA_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place active-range scenario");
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);

    // --- Preconditions ----------------------------------------------------------------
    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the cage log {}: {e}. `cage_command` sends the app's stderr \
             there, so this smoke cannot see what the active-range log wrote.",
            log_path.display()
        )
    });
    let lines: Vec<&str> = log.lines().collect();
    let mut bounds = Vec::new();
    for marker in EA_MARKERS {
        let at: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] == marker).collect();
        match at.as_slice() {
            &[i] if bounds.last().is_none_or(|&last| last < i) => bounds.push(i),
            _ => panic!(
                "{SMOKE}: the cage log {} carries {marker:?} at lines {at:?} (0-based), not once \
                 after the markers before it at {bounds:?}. The scenario echoes each once to \
                 stderr, so after a clean exit the log is not the cage's stderr.",
                log_path.display()
            ),
        }
    }
    let mut segments: Vec<Vec<EaLine>> = Vec::new();
    let mut start = 0;
    for &end in &bounds {
        let segment = lines[start..end]
            .iter()
            .filter(|line| line.starts_with(ACTIVE_RANGE_LOG_PREFIX))
            .map(|line| {
                parse_ea_line(line).unwrap_or_else(|why| {
                    panic!("{SMOKE}: the active-range line {line:?} does not parse: {why}")
                })
            })
            .collect();
        segments.push(segment);
        start = end + 1;
    }
    for (n, segment) in segments.iter().enumerate() {
        for line in segment {
            eprintln!(
                "{SMOKE} readings: to M{}: call={} page={}",
                n + 1,
                line.call,
                line.page
            );
        }
    }
    eprintln!("{SMOKE} readings: cell height {cell_h} px");
    let [s1, s2, s3, s4, s5, s6, s7] = &segments[..] else {
        unreachable!("one segment per marker");
    };
    let text = |segment: &[EaLine]| -> String {
        segment
            .iter()
            .map(|line| format!("call={} page={}", line.call, line.page))
            .collect::<Vec<_>>()
            .join("; ")
    };

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let arrival = s1.last();
    pt_check(
        &mut failures,
        "EA1",
        arrival.is_some_and(|line| line.shows("load", "3-5", 3.0, cell_h)),
        || {
            format!(
                "after the toggle with the cursor on line 3, the last line must be `load` hiding \
                 exactly 3-5 behind 3 cells of {cell_h} px; the lines are [{}]. No line means the \
                 load's finish sent nothing",
                text(s1)
            )
        },
    );
    let retarget = match &s2[..] {
        [line] => Some(line),
        _ => None,
    };
    pt_check(
        &mut failures,
        "EA2",
        retarget.is_some_and(|line| {
            line.shows("move", "6-7", 2.0, cell_h)
                && line.number("scroll") == arrival.and_then(|a| a.number("scroll"))
        }),
        || {
            format!(
                "after a move to line 6, there must be one line, `move` hiding exactly 6-7 behind 2 \
                 cells of {cell_h} px at EA1's scroll {:?}; the lines are [{}]",
                arrival.and_then(|a| a.number("scroll")),
                text(s2)
            )
        },
    );
    pt_check(&mut failures, "EA3", s3.is_empty(), || {
        format!(
            "a move from line 6 to line 7, within the unit 6-7, must send nothing; the lines are \
                 [{}]",
            text(s3)
        )
    });
    let swapped = s4.last();
    pt_check(
        &mut failures,
        "EA4",
        !s4.iter().any(|line| line.call == "move")
            && swapped.is_some_and(|line| line.shows("swap", "6-8", 3.0, cell_h)),
        || {
            format!(
                "after a line appended to the unit 6-7, with the cursor on line 6, there must be no \
                 `move` line and the last must be `swap` hiding exactly 6-8 behind 3 cells of \
                 {cell_h} px; the lines are [{}]",
                text(s4)
            )
        },
    );
    let end = match &s5[..] {
        [line] => Some(line),
        _ => None,
    };
    let before = swapped.and_then(|line| line.number("scroll"));
    pt_check(
        &mut failures,
        "EA5",
        end.is_some_and(|line| {
            line.shows("move", "131-131", 1.0, cell_h)
                && line.slot_in_view()
                && line
                    .number("scroll")
                    .zip(before)
                    .is_some_and(|(now, then)| now > then)
        }),
        || {
            format!(
                "after a move to line 131, the last, there must be one line, `move` hiding exactly \
                 131-131 behind 1 cell of {cell_h} px, the slot wholly in the viewport and the \
                 scroll past EA4's {before:?}; the lines are [{}]",
                text(s5)
            )
        },
    );
    pt_check(
        &mut failures,
        "EA6",
        s6.last().is_some_and(|line| {
            line.call == "deactivate"
                && line.page["slot"].is_null()
                && line.hidden() == Some(vec![])
        }),
        || {
            format!(
                "after `:WolfPreview`, the last line must be `deactivate` with no slot and nothing \
                 hidden; the lines are [{}]",
                text(s6)
            )
        },
    );
    pt_check(
        &mut failures,
        "EA7",
        s7.last()
            .is_some_and(|line| line.shows("load", "6-8", 3.0, cell_h)),
        || {
            format!(
                "after `:WolfEdit`, a toggle plain, a move to line 6 and a toggle back, the last line \
                 must be `load` hiding exactly 6-8 behind 3 cells of {cell_h} px; the lines are [{}]",
                text(s7)
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log_path.display(),
        failures.join("\n")
    );
}
