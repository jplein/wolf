//! The edit-in-place search smoke: an edit pane that edits in place paints Neovim's search
//! matches on its page's rendered text and its rows draw those of the active range, `n` moves
//! which are painted, `:nohlsearch` clears them, and a page that becomes a preview's paints none
//! and one that comes back paints them again (`specs/edit-in-place.md#search-matches`), its view
//! then naming a newer body than before.
//!
//! The observables are the cage log's lines and readbacks the captive Neovim writes, as in
//! `edit_in_place_view`: the page answers each reading through the test-only page-script action,
//! and `page_presentation::ACTIVE_RANGE_LOG_ENV` makes the app log the page's active range.
//! Nothing is captured or OCRed.

use super::edit_in_place_frames::{FR_HELPERS, FR_PAGE_SETTLE};
use super::edit_in_place_view::{fv_rgb, SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer the smoke edits in place. Its name carries no asserted term.
const SH_DOC_FILE: &str = "shdoc.md";

/// [`SH_DOC_FILE`]'s text, ending in a newline: a heading, then one-line paragraphs, `alpha` in
/// three of them, each with a blank line after it but the last.
const SH_BODY_TEXT: &str =
    "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\n\
                            alpha three\n\nA last unit without the word.\n";

/// [`SH_BODY_TEXT`]'s units, written out by hand.
const SH_UNITS: [(u32, u32); 5] = [(1, 2), (3, 4), (5, 6), (7, 8), (9, 9)];

/// The page script of the reading `@LABEL@`, which answers as one JSON string the registry of
/// the `wolf-search` highlight, each range as its unit `F-L`, `?` when its start lies in no
/// tagged element, and its text, sorted; and each slot row's `data-row` and its runs, each as
/// its first column, its text and its computed `backgroundColor`.
const SH_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var m = logic ? logic.metrics() : null;
  var h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
  var unitOf = function (r) {
    var n = r.startContainer;
    var e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
    var tagged = e ? e.closest('[data-wolf-unit]') : null;
    var u = tagged ? /^(\d+-\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
    return u ? u[1] : '?';
  };
  var reader = document.createRange();
  var textOf = function (r) {
    reader.setStart(r.startContainer, r.startOffset);
    reader.setEnd(r.endContainer, r.endOffset);
    return reader.toString();
  };
  var registry = h ? Array.from(h, function (r) { return [unitOf(r), textOf(r)]; }).sort() : [];
  var rows = Array.prototype.map.call(document.querySelectorAll('.wolf-slot .wolf-row'),
    function (row) {
      var runs = Array.prototype.map.call(row.children, function (run) {
        var col = m ? String(Math.round(parseFloat(run.style.left) / m.width)) : '?';
        return [col, run.textContent, getComputedStyle(run).backgroundColor];
      });
      return [row.getAttribute('data-row'), runs];
    });
  return JSON.stringify({ label: '@LABEL@', target: null,
    reading: { registry: registry, rows: rows } });
})()"#;

/// The readings [`SH_BODY`] has the page answer, in order.
const SH_READINGS: [&str; 5] = ["R1", "R2", "R3", "R4", "R5"];

/// The markers [`SH_BODY`] writes to stderr, in order; each splits the cage log.
const SH_MARKERS: [&str; 5] = [
    "SH_M1_SEARCHED",
    "SH_M2_AFTER_NN",
    "SH_M3_NOHLSEARCH",
    "SH_M4_PREVIEW",
    "SH_M5_EDIT",
];

/// What [`SH_BODY`]'s exit code means, for failure messages.
const SH_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`edit_in_place_pages_paint_the_search_matches_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`SH_DOC_FILE`] on line 1 and toggle it in place; have Neovim write V. Type `/alpha` and
/// Return; R1, M1. `n` twice; R2, M2. `:nohlsearch`; R3, M3. `n`, then `:WolfPreview`; R4, M4.
/// `:WolfEdit`; R5, M5. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const SH_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome search smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $SH_DOC"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid(), synIDattr(synIDtrans(hlID('Search')), 'bg#')], '$SH_V')"
sleep "$MOVE_SETTLE"

wtype -- /alpha
wtype -k Return
sleep "$MOVE_SETTLE"
page_script "$SH_R1"
echo "$SH_M1" >&2

wtype -- n
sleep "$MOVE_SETTLE"
wtype -- n
sleep "$MOVE_SETTLE"
page_script "$SH_R2"
echo "$SH_M2" >&2

nvim_ex "nohlsearch"
sleep "$MOVE_SETTLE"
page_script "$SH_R3"
echo "$SH_M3" >&2

wtype -- n
sleep "$MOVE_SETTLE"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
page_script "$SH_R4"
echo "$SH_M4" >&2

nvim_ex "WolfEdit"
sleep "$FR_PAGE_SETTLE"
page_script "$SH_R5"
echo "$SH_M5" >&2

hsend quit
exit 0
"#;

/// A reading's registry as `(unit, text)` pairs and its slot rows as `(data-row, runs)`, each run
/// as `[column, text, background]`, from a [`SH_SCRIPT_TEMPLATE`] answer's raw JSON; `None` when
/// it holds no such reading.
type ShReading = (Vec<(String, String)>, Vec<(String, Vec<[String; 3]>)>);

/// Parses a [`SH_SCRIPT_TEMPLATE`] answer's raw JSON into a [`ShReading`].
fn sh_reading(raw: &str) -> Option<ShReading> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let reading = &value["reading"];
    let string = |v: &Value| v.as_str().map(str::to_owned);
    let registry = reading["registry"]
        .as_array()?
        .iter()
        .map(|range| Some((string(&range[0])?, string(&range[1])?)))
        .collect::<Option<Vec<_>>>()?;
    let rows = reading["rows"]
        .as_array()?
        .iter()
        .map(|row| {
            let runs = row[1]
                .as_array()?
                .iter()
                .map(|run| Some([string(&run[0])?, string(&run[1])?, string(&run[2])?]))
                .collect::<Option<Vec<_>>>()?;
            Some((string(&row[0])?, runs))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((registry, rows))
}

/// `pairs` as owned `(unit, text)` pairs, for comparing with a registry.
fn sh_ranges(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|&(unit, text)| (unit.to_owned(), text.to_owned()))
        .collect()
}

/// **An edit-in-place page paints the search matches outside its active range and its rows draw
/// the one inside it, `n` moves which it paints, `:nohlsearch` clears them, and a page that
/// becomes a preview's paints none and paints them again once it comes back
/// (`specs/edit-in-place.md#search-matches`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`SH_BODY`] walks [`SH_DOC_FILE`] through its keys, the page
/// answering [`SH_READINGS`] in turn and [`SH_MARKERS`] splitting the cage log. V reads
/// `[win_getid(), synIDattr(synIDtrans(hlID('Search')), 'bg#')]`. "The registry" is a reading's
/// `wolf-search` ranges as (unit, text), sorted. A view is a `wolf-page-view:` line of the cage
/// log, `win=<n> view=<json>`, whose JSON's `frame.version` is the body version it names.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`SH_BODY_TEXT`]'s unit table is [`SH_UNITS`]; the scenario ran; V names a window and a `#rrggbb` colour; each marker is one whole line of the cage log, in order; every active-range and page-script line parses; each reading has one answer from V's window, holding a registry and the slot's rows | precondition |
/// | — | the last active-range reading before M1 hides `3-4`, before M2 `5-6`, and before M5 `7-8` | premise |
/// | SH1 | R1's registry is `5-6`'s and `7-8`'s `alpha` | discriminator |
/// | SH2 | R1's slot row `0` holds a run from column 14 painting `Search`'s background | discriminator |
/// | SH3 | R2's registry is `3-4`'s two `alpha`s and `7-8`'s | discriminator |
/// | SH4 | R3's registry is empty | discriminator |
/// | SH5 | R4's registry is empty | discriminator |
/// | SH6 | R5's registry is `3-4`'s two `alpha`s and `5-6`'s | discriminator |
/// | SH7 | the body version V's window's first view after M4 names is above the one its last view before M4 names | discriminator |
///
/// ## Premises
///
/// - `:WolfPreview` over the pane keeps its window and its web view, as `edit_in_place_frames`
///   measured, so R4 and R5 run in V's window's page.
/// - A preview's page is asked no view (`specs/edit-in-place.md#the-slice`), so every view of
///   V's window after M4 comes after `:WolfEdit`.
/// - Neovim draws the match under the cursor in `CurSearch` and another in `Search`, whose
///   backgrounds differ, so SH2 reads the active unit's second match, measured with the probe
///   command in `notes/edit-in-place-measurements-search.md#search-matches`.
#[test]
fn edit_in_place_pages_paint_the_search_matches_under_cage() {
    const SMOKE: &str = "edit_in_place_pages_paint_the_search_matches_under_cage";

    let table: Vec<(u32, u32)> = unit_table(SH_BODY_TEXT)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table, SH_UNITS,
        "{SMOKE}: premise: {SH_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(SH_DOC_FILE, SH_BODY_TEXT.trim_end_matches('\n'))],
    );
    let out_png = runtime_dir.join("wolf_gnome_sh_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_sh_v.txt");
    clear_evidence(&v_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = SH_READINGS
        .iter()
        .map(|&label| {
            let path = runtime_dir.join(format!("wolf_gnome_sh_{label}.js"));
            std::fs::write(&path, SH_SCRIPT_TEMPLATE.replace("@LABEL@", label)).unwrap_or_else(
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

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{SH_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("SH_DOC", SH_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("SH_V", &v_path);
    for (label, path) in &scripts {
        cmd.env(format!("SH_{label}"), path);
    }
    for (n, marker) in SH_MARKERS.iter().enumerate() {
        cmd.env(format!("SH_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless search scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&v_path],
        codes: SH_CODES,
    };
    evidence.require(&[&v_path], "V");
    let v = read_readback(&v_path, SMOKE);
    let v_lines: Vec<&str> = v.lines().collect();
    let win: Option<i64> = v_lines.first().and_then(|w| w.parse().ok());
    let search = v_lines.get(1).and_then(|hex| fv_rgb(hex));
    let (Some(win), Some(search)) = (win, search) else {
        panic!(
            "{SMOKE}: precondition: V must hold a window handle and `Search`'s background as \
             #rrggbb, one a line; V holds {v:?}"
        );
    };
    let log = SlLog::read(SMOKE, &runtime_dir, &SH_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: V {v_lines:?}; window {win}, Search {search}");
    let reading = |label: &str| {
        let answer = log.answer(SMOKE, label);
        assert_eq!(
            answer.win, win,
            "{SMOKE}: precondition: {label} must run in window {win}'s page, V's, in a lone pane"
        );
        sh_reading(&answer.raw).unwrap_or_else(|| {
            panic!(
                "{SMOKE}: precondition: {label} must answer the registry and the slot's rows; it \
                 answered {}",
                answer.raw
            )
        })
    };
    let [r1, r2, r3, r4, r5] = SH_READINGS.map(reading);

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let fr = &log.fr;

    for (marker, unit, id) in [(1, "3-4", "SH1"), (2, "5-6", "SH3"), (5, "7-8", "SH6")] {
        let last = fr.last_before(win, marker);
        pt_check(
            &mut failures,
            id,
            last.is_some_and(|l| l.hidden() == Some(vec![unit])),
            || {
                format!(
                    "premise: before marker {marker}, window {win}'s last reading must hide \
                     exactly {unit}, the cursor's unit; it is {}",
                    last.map_or_else(|| "none".to_owned(), |l| l.text())
                )
            },
        );
    }

    let on_34 = sh_ranges(&[("5-6", "alpha"), ("7-8", "alpha")]);
    pt_check(&mut failures, "SH1", r1.0 == on_34, || {
        format!(
            "after /alpha and Return, with 3-4 active, R1's registry must be {on_34:?}, the \
             alphas outside the active range; it is {:?}",
            r1.0
        )
    });

    let row0 =
        r1.1.iter()
            .find(|(row, _)| row == "0")
            .map(|(_, runs)| runs);
    let at_14: Vec<&[String; 3]> = row0
        .map(|runs| runs.iter().filter(|run| run[0] == "14").collect())
        .unwrap_or_default();
    pt_check(
        &mut failures,
        "SH2",
        at_14.iter().any(|run| run[2] == search),
        || {
            format!(
                "R1's slot row 0, line 3, must hold a run from column 14, the unit's second \
                 alpha, painting `Search`'s background {search}; its runs from column 14 are \
                 {at_14:?}, of the rows {:?}, each run as [column, text, background]",
                r1.1
            )
        },
    );

    let on_56 = sh_ranges(&[("3-4", "alpha"), ("3-4", "alpha"), ("7-8", "alpha")]);
    pt_check(&mut failures, "SH3", r2.0 == on_56, || {
        format!(
            "after n twice, with 5-6 active, R2's registry must be {on_56:?}; it is {:?}",
            r2.0
        )
    });

    pt_check(&mut failures, "SH4", r3.0.is_empty(), || {
        format!(
            "after :nohlsearch, R3's registry must be empty; it is {:?}",
            r3.0
        )
    });

    pt_check(&mut failures, "SH5", r4.0.is_empty(), || {
        format!(
            "after n turns the highlight on again and :WolfPreview shows the pane's preview, R4's \
             registry must be empty; it is {:?}",
            r4.0
        )
    });

    let on_78 = sh_ranges(&[("3-4", "alpha"), ("3-4", "alpha"), ("5-6", "alpha")]);
    pt_check(&mut failures, "SH6", r5.0 == on_78, || {
        format!(
            "after :WolfEdit, with 7-8 active, R5's registry must be {on_78:?}; it is {:?}",
            r5.0
        )
    });

    // M4 is the fourth marker, so a view that follows it has four markers before its line.
    let versions = log.view_versions(win);
    let before = versions
        .iter()
        .rev()
        .find(|&&(seen, _)| seen < 4)
        .and_then(|&(_, version)| version);
    let after = versions
        .iter()
        .find(|&&(seen, _)| seen >= 4)
        .and_then(|&(_, version)| version);
    pt_check(
        &mut failures,
        "SH7",
        before
            .zip(after)
            .is_some_and(|(before, after)| before < after),
        || {
            format!(
                "the body version that window {win}'s first view forwarded after M4, once \
                 :WolfEdit brought the page back, names must be above the one its last view \
                 before M4 names; after M4 it is {after:?}, before {before:?}, None for no such \
                 view. Every view of the window as (markers before it, version): {versions:?}"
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
