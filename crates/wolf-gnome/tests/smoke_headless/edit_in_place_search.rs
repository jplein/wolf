//! The edit-in-place search smoke: an edit pane that edits in place paints Neovim's search
//! matches on its page's rendered text and its rows draw those of the active range, `n` moves
//! which are painted, `:nohlsearch` clears them, a page that becomes a preview's paints its
//! scratch's matches (`specs/preview-navigation.md#the-matches`), and one that comes back paints
//! its own again (`specs/page-search.md#search-matches`), its view then naming a newer body than
//! before. Its marker scenario checks that a match in a link's
//! address, which renders no text, is marked after the link's text in a unit outside the active
//! range, and that the marker follows `n` and a resize
//! (`specs/page-search.md#a-match-with-no-rendered-text`). Its raw-markup scenario checks that a
//! match on a raw-markup block's text is painted there, with no marker
//! (`specs/raw-markup-text.md#lining-up`).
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
    "SH_M5_EDIT_IN_PLACE",
];

/// What [`SH_BODY`]'s exit code means, for failure messages.
const SH_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`edit_in_place_pages_paint_the_search_matches_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`SH_DOC_FILE`] on line 1 and run `:WolfEditInPlace`; have Neovim write V. Type `/alpha`
/// and Return; R1, M1. `n` twice; R2, M2. `:nohlsearch`; R3, M3. `n`, then `:WolfPreview`; R4, M4.
/// `:WolfEditInPlace`; R5, M5. Each step follows a settle.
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
nvim_ex "WolfEditInPlace"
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

nvim_ex "WolfEditInPlace"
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
/// the one inside it, `n` moves which it paints, `:nohlsearch` clears them, a page that becomes
/// a preview's paints every match of its text, and one that comes back paints its own again
/// (`specs/page-search.md#search-matches`, `specs/preview-navigation.md#the-matches`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`SH_BODY`] walks [`SH_DOC_FILE`] through its keys, the page
/// answering [`SH_READINGS`] in turn and [`SH_MARKERS`] splitting the cage log. V reads
/// `[win_getid(), synIDattr(synIDtrans(hlID('Search')), 'bg#')]`. "The registry" is a reading's
/// `wolf-search` ranges as (unit, text), sorted. A view is a `wolf-page-view:` line of the cage
/// log, `win=<n> view=<json>`, whose JSON's `frame.version` is the body version it names, `None`
/// when it names none.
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
/// | SH5 | R4's registry is every `alpha` of the page's text: `3-4`'s two, `5-6`'s and `7-8`'s | discriminator |
/// | SH6 | R5's registry is `3-4`'s two `alpha`s and `5-6`'s | discriminator |
/// | SH7 | V's window's first view after M4 names a body version, above the one its last view before M4 names | discriminator |
///
/// ## Premises
///
/// - `:WolfPreview` over the pane keeps its window and its web view, as `edit_in_place_frames`
///   measured, so R4 and R5 run in V's window's page.
/// - A preview's page forwards its view, `{first, last}`, which names no body version
///   (`specs/preview-navigation.md#the-view`), and the app logs it under a prefix of its own, so
///   every view SH7 reads is an edit-in-place page's, and every view of V's window after M4
///   comes after `:WolfEditInPlace`.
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

    let on_preview = sh_ranges(&[
        ("3-4", "alpha"),
        ("3-4", "alpha"),
        ("5-6", "alpha"),
        ("7-8", "alpha"),
    ]);
    pt_check(&mut failures, "SH5", r4.0 == on_preview, || {
        format!(
            "after n turns the highlight on again and :WolfPreview shows the pane's preview, R4's \
             registry must be {on_preview:?}, every alpha of the page's text, since the preview \
             has no active range; it is {:?}. Empty means the preview's page was handed no match \
             string, or painted one for another body",
            r4.0
        )
    });

    let on_78 = sh_ranges(&[("3-4", "alpha"), ("3-4", "alpha"), ("5-6", "alpha")]);
    pt_check(&mut failures, "SH6", r5.0 == on_78, || {
        format!(
            "after :WolfEditInPlace, with 7-8 active, R5's registry must be {on_78:?}; it is {:?}",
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
        .map(|&(_, version)| version);
    pt_check(
        &mut failures,
        "SH7",
        before
            .zip(after.flatten())
            .is_some_and(|(before, after)| before < after),
        || {
            format!(
                "window {win}'s first view after M4, once :WolfEditInPlace brought the page \
                 back, must name a body version above the one its last view before M4 names; \
                 after M4 it names {after:?}, Some(None) for no version and None for no view, \
                 and before {before:?}. Every view of the window as (markers before it, \
                 version): {versions:?}"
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

/// The Markdown buffer the marker smoke edits in place. Its name carries no asserted term.
const MK_DOC_FILE: &str = "mkdoc.md";

/// [`MK_DOC_FILE`]'s text: a heading, then two paragraphs, each with a link whose address holds
/// `quebec`, which neither renders.
const MK_BODY_TEXT: &str =
    "# Marks\n\nSee [the first](#quebec) link.\n\nAnd [the second](#quebec) link.\n";

/// [`MK_BODY_TEXT`]'s units, written out by hand.
const MK_UNITS: [(u32, u32); 3] = [(1, 2), (3, 4), (5, 5)];

/// The point of 3-4's `quebec`, after `See the first`, as a marker names it.
const MK_FIRST: &str = "3-4 13";

/// The point of 5-5's `quebec`, after `And the second`.
const MK_SECOND: &str = "5-5 14";

/// The root's width R3 narrows the page to; `EditInPlaceSearchTests`' class doc gives the probe
/// that found it moves the carets after the links.
const MK_NARROW: &str = "160px";

/// The page script of the reading `@LABEL@`, which runs `@BEFORE@` and then answers as one JSON
/// string every `div.wolf-mark` as its `data-wolf-at`, viewport box and computed
/// `backgroundColor`, and, as `first` and `second`, the caret at offset 0 of the text node after
/// unit 3-4's and 5-5's `a`, with that node's element's computed `font-size` as `em`, `null`
/// where the page lays out no such text. It finds a unit by the key the body's first node
/// declares, as the page logic does, and computes the carets without it.
const MK_SCRIPT_TEMPLATE: &str = r#"(function () {
  @BEFORE@
  var head = document.body.firstChild;
  var key = head && head.nodeType === Node.ELEMENT_NODE
    ? head.getAttribute('data-wolf-key') : null;
  var reader = document.createRange();
  var caret = function (unit) {
    var e = Array.prototype.find.call(document.querySelectorAll('[data-wolf-unit]'),
      function (x) { return x.getAttribute('data-wolf-unit') === unit + ' ' + key; });
    var a = e ? e.querySelector('a') : null;
    var t = a ? a.nextSibling : null;
    if (!t || t.nodeType !== Node.TEXT_NODE) {
      return null;
    }
    reader.setStart(t, 0);
    reader.collapse(true);
    var c = reader.getClientRects()[0];
    return c ? { left: c.left, top: c.top, height: c.height,
      em: parseFloat(getComputedStyle(t.parentElement).fontSize) } : null;
  };
  var marks = Array.prototype.map.call(document.querySelectorAll('.wolf-mark'), function (m) {
    var b = m.getBoundingClientRect();
    return { at: m.getAttribute('data-wolf-at'), left: b.left, top: b.top, width: b.width,
      height: b.height, background: getComputedStyle(m).backgroundColor };
  });
  return JSON.stringify({ label: '@LABEL@', target: null,
    reading: { marks: marks, first: caret('3-4'), second: caret('5-5') } });
})()"#;

/// The readings [`MK_BODY`] has the page answer, in order, each with what its script runs first.
fn mk_scripts() -> [(&'static str, String); 3] {
    let narrow = format!(
        "document.documentElement.style.maxWidth = '{MK_NARROW}'; \
         window.dispatchEvent(new Event('resize'));"
    );
    [("R1", String::new()), ("R2", String::new()), ("R3", narrow)]
}

/// The markers [`MK_BODY`] writes to stderr, in order; each splits the cage log.
const MK_MARKERS: [&str; 3] = ["MK_M1_SEARCHED", "MK_M2_AFTER_N", "MK_M3_NARROWED"];

/// Body of [`edit_in_place_pages_mark_a_match_with_no_rendered_text_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`MK_DOC_FILE`] on line 1 and run `:WolfEditInPlace`; have Neovim write V. Type `/quebec`
/// and Return; R1, M1. `n`; R2, M2. R3, which narrows the root and dispatches `resize` before it
/// reads, M3. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const MK_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome marker smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $MK_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid(), synIDattr(synIDtrans(hlID('Search')), 'bg#')], '$MK_V')"
sleep "$MOVE_SETTLE"

wtype -- /quebec
wtype -k Return
sleep "$MOVE_SETTLE"
page_script "$MK_R1"
echo "$MK_M1" >&2

wtype -- n
sleep "$MOVE_SETTLE"
page_script "$MK_R2"
echo "$MK_M2" >&2

page_script "$MK_R3"
echo "$MK_M3" >&2

hsend quit
exit 0
"#;

/// One marker of a [`MK_SCRIPT_TEMPLATE`] reading: its point, its box as `[left, top, width,
/// height]` and its background.
type MkMark = (String, [f64; 4], String);

/// A caret of a [`MK_SCRIPT_TEMPLATE`] reading, as `[left, top, height, em]`.
type MkCaret = [f64; 4];

/// A [`MK_SCRIPT_TEMPLATE`] reading: its markers, and the carets after 3-4's and 5-5's links.
type MkReading = (Vec<MkMark>, Option<MkCaret>, Option<MkCaret>);

/// Parses a [`MK_SCRIPT_TEMPLATE`] answer's raw JSON into a [`MkReading`]; `None` when it holds
/// no such reading.
fn mk_reading(raw: &str) -> Option<MkReading> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let reading = &value["reading"];
    let marks = reading["marks"]
        .as_array()?
        .iter()
        .map(|m| {
            let at = m["at"].as_str()?.to_owned();
            let edges = ["left", "top", "width", "height"].map(|k| m[k].as_f64());
            let [Some(l), Some(t), Some(w), Some(h)] = edges else {
                return None;
            };
            Some((at, [l, t, w, h], m["background"].as_str()?.to_owned()))
        })
        .collect::<Option<Vec<_>>>()?;
    let caret = |c: &Value| -> Option<MkCaret> {
        let [Some(l), Some(t), Some(h), Some(em)] =
            ["left", "top", "height", "em"].map(|k| c[k].as_f64())
        else {
            return None;
        };
        Some([l, t, h, em])
    };
    Some((marks, caret(&reading["first"]), caret(&reading["second"])))
}

/// How far a marker's edge or size may stray from its caret's, in CSS pixels.
const MK_TOLERANCE: f64 = 0.5;

/// The ways `mark` stands off `caret`: its left, top and height against the caret's and its width
/// against the caret's em, each past [`MK_TOLERANCE`]; empty when it stands there.
fn mk_offsets(mark: &MkMark, caret: &MkCaret) -> Vec<String> {
    let [left, top, width, height] = mark.1;
    [
        ("left", left, caret[0]),
        ("top", top, caret[1]),
        ("height", height, caret[2]),
        ("width", width, caret[3]),
    ]
    .into_iter()
    .filter(|(_, got, want)| (got - want).abs() > MK_TOLERANCE)
    .map(|(what, got, want)| format!("{what} {got} against {want}"))
    .collect()
}

/// **An edit-in-place page marks a search match with no rendered text after the link whose
/// address holds it, in a unit outside its active range, and moves the marker with `n` and with a
/// resize (`specs/page-search.md#a-match-with-no-rendered-text`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`MK_BODY`] walks [`MK_DOC_FILE`] through its keys, the page
/// answering each of [`mk_scripts`] in turn and [`MK_MARKERS`] splitting the cage log. V reads
/// `[win_getid(), synIDattr(synIDtrans(hlID('Search')), 'bg#')]`. "At its caret" is within
/// [`MK_TOLERANCE`] of the caret after the link's text for left, top and height, and of its `em`
/// for width. A marker is read as its box and computed background, never a pixel.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`MK_BODY_TEXT`]'s unit table is [`MK_UNITS`]; the scenario ran; V names a window and a `#rrggbb` colour; each marker is one whole line of the cage log, in order; every active-range and page-script line parses; each reading has one answer from V's window, holding the markers | precondition |
/// | — | the last active-range reading before M1 hides `3-4`, and before M2 `5-5` | premise |
/// | MK1 | R1 holds exactly one marker, at [`MK_SECOND`], at 5-5's caret, in V's `Search` background | discriminator |
/// | MK2 | R1 holds no marker at [`MK_FIRST`] | discriminator |
/// | MK3 | R2 holds exactly one marker, at [`MK_FIRST`], at 3-4's caret | discriminator |
/// | — | R3's 3-4 caret stands elsewhere than R2's | premise |
/// | MK4 | R3's marker at [`MK_FIRST`] stands at R3's 3-4 caret | discriminator |
///
/// ## Premises
///
/// - `/quebec` from line 1 lands on line 3 and `n` on line 5, Neovim's search of the buffer's
///   text, so 3-4 and then 5-5 is active, which the premise rows check.
/// - Each match lies wholly in a link's address, so it maps to a point after the link's text,
///   which `markdown_projection.rs`'s PJ6 measures for this text.
#[test]
fn edit_in_place_pages_mark_a_match_with_no_rendered_text_under_cage() {
    const SMOKE: &str = "edit_in_place_pages_mark_a_match_with_no_rendered_text_under_cage";

    let table: Vec<(u32, u32)> = unit_table(MK_BODY_TEXT)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table, MK_UNITS,
        "{SMOKE}: premise: {MK_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(MK_DOC_FILE, MK_BODY_TEXT.trim_end_matches('\n'))],
    );
    let out_png = runtime_dir.join("wolf_gnome_mk_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_mk_v.txt");
    clear_evidence(&v_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = mk_scripts()
        .into_iter()
        .map(|(label, before)| {
            let path = runtime_dir.join(format!("wolf_gnome_mk_{label}.js"));
            let script = MK_SCRIPT_TEMPLATE
                .replace("@BEFORE@", &before)
                .replace("@LABEL@", label);
            std::fs::write(&path, script).unwrap_or_else(|e| {
                panic!(
                    "{SMOKE}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (label, path)
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{MK_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("MK_DOC", MK_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("MK_V", &v_path);
    for (label, path) in &scripts {
        cmd.env(format!("MK_{label}"), path);
    }
    for (n, marker) in MK_MARKERS.iter().enumerate() {
        cmd.env(format!("MK_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless marker scenario");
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
    let log = SlLog::read(SMOKE, &runtime_dir, &MK_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: V {v_lines:?}; window {win}, Search {search}");
    let reading = |label: &str| {
        let answer = log.answer(SMOKE, label);
        assert_eq!(
            answer.win, win,
            "{SMOKE}: precondition: {label} must run in window {win}'s page, V's, in a lone pane"
        );
        mk_reading(&answer.raw).unwrap_or_else(|| {
            panic!(
                "{SMOKE}: precondition: {label} must answer the markers and the carets; it \
                 answered {}",
                answer.raw
            )
        })
    };
    let [r1, r2, r3] = ["R1", "R2", "R3"].map(reading);

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let fr = &log.fr;

    for (marker, unit, id) in [(1, "3-4", "MK1"), (2, "5-5", "MK3")] {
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

    let points = |r: &MkReading| r.0.iter().map(|m| m.0.clone()).collect::<Vec<_>>();
    let at = |r: &MkReading, point: &str| r.0.iter().find(|m| m.0 == point).cloned();

    let second = at(&r1, MK_SECOND);
    let off = second
        .as_ref()
        .zip(r1.2.as_ref())
        .map(|(m, c)| mk_offsets(m, c));
    pt_check(
        &mut failures,
        "MK1",
        points(&r1) == [MK_SECOND]
            && off.as_ref().is_some_and(Vec::is_empty)
            && second.as_ref().is_some_and(|m| m.2 == search),
        || {
            format!(
                "after /quebec and Return, with 3-4 active, R1 must hold exactly one marker, at \
                 {MK_SECOND}, at 5-5's caret {:?} and in Search's background {search}; it holds \
                 the markers {:?}, that one standing off its caret by {off:?}, None for no such \
                 marker or caret",
                r1.2, r1.0
            )
        },
    );

    pt_check(&mut failures, "MK2", at(&r1, MK_FIRST).is_none(), || {
        format!(
            "with 3-4 active, whose rows draw its quebec, R1 must hold no marker at {MK_FIRST}; \
             it holds the markers {:?}",
            r1.0
        )
    });

    let first = at(&r2, MK_FIRST);
    let off = first
        .as_ref()
        .zip(r2.1.as_ref())
        .map(|(m, c)| mk_offsets(m, c));
    pt_check(
        &mut failures,
        "MK3",
        points(&r2) == [MK_FIRST] && off.as_ref().is_some_and(Vec::is_empty),
        || {
            format!(
                "after n, with 5-5 active, R2 must hold exactly one marker, at {MK_FIRST}, at \
                 3-4's caret {:?}; it holds the markers {:?}, that one standing off its caret by \
                 {off:?}, None for no such marker or caret",
                r2.1, r2.0
            )
        },
    );

    let moved = r2.1.zip(r3.1).is_some_and(|(before, after)| {
        (before[0] - after[0]).abs() > MK_TOLERANCE || (before[1] - after[1]).abs() > MK_TOLERANCE
    });
    pt_check(&mut failures, "MK4", moved, || {
        format!(
            "premise: narrowing the root to {MK_NARROW} must move 3-4's caret; it stands at {:?} \
             in R3 and stood at {:?} in R2",
            r3.1, r2.1
        )
    });
    let narrowed = at(&r3, MK_FIRST);
    let off = narrowed
        .as_ref()
        .zip(r3.1.as_ref())
        .map(|(m, c)| mk_offsets(m, c));
    pt_check(
        &mut failures,
        "MK4",
        off.as_ref().is_some_and(Vec::is_empty),
        || {
            format!(
                "after the root narrowed and the window's resize, R3's marker at {MK_FIRST} must \
                 stand at 3-4's new caret {:?}; it stands off it by {off:?}, None for no such \
                 marker or caret, among the markers {:?}, the caret before being {:?}",
                r3.1, r3.0, r2.1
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

/// The Markdown buffer the raw-markup smoke edits in place. Its name carries no asserted term.
const RW_DOC_FILE: &str = "rwdoc.md";

/// [`RW_DOC_FILE`]'s text: a paragraph, the raw-markup block `<div>foxtrot</div>` and a
/// paragraph, whose units are [`RW_UNITS`].
const RW_BODY_TEXT: &str = "Alpha paragraph.\n\n<div>foxtrot</div>\n\nBravo paragraph.\n";

/// [`RW_BODY_TEXT`]'s units, written out by hand; the block's is the second.
const RW_UNITS: [(u32, u32); 3] = [(1, 2), (3, 4), (5, 5)];

/// The page script of the reading `@LABEL@`, which answers as one JSON string the registry of
/// the `wolf-search` highlight, each range as its text and `in` when its start lies between the
/// opening and the closing comment of unit `3-4`, the block's, else `out`, sorted, since no
/// tagged element holds a raw-markup block's text; how many `div.wolf-mark`s stand; and whether
/// the page holds each of the block's comments.
const RW_SCRIPT_TEMPLATE: &str = r#"(function () {
  var keyed = document.querySelector('[data-wolf-key]');
  var key = keyed ? keyed.getAttribute('data-wolf-key') : '';
  var walker = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT);
  var open = null;
  var close = null;
  for (var c = walker.nextNode(); c; c = walker.nextNode()) {
    if (c.data === 'wolf-unit 3-4 ' + key) { open = c; }
    if (c.data === '/wolf-unit 3-4 ' + key) { close = c; }
  }
  var inside = function (n) {
    return open !== null && close !== null
      && (open.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0
      && (close.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_PRECEDING) !== 0;
  };
  var reader = document.createRange();
  var textOf = function (r) {
    reader.setStart(r.startContainer, r.startOffset);
    reader.setEnd(r.endContainer, r.endOffset);
    return reader.toString();
  };
  var h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
  var registry = h ? Array.from(h, function (r) {
    return [textOf(r), inside(r.startContainer) ? 'in' : 'out'];
  }).sort() : [];
  return JSON.stringify({ label: '@LABEL@', target: null,
    reading: { registry: registry, markers: document.querySelectorAll('.wolf-mark').length,
      comments: [open !== null, close !== null] } });
})()"#;

/// The marker [`RW_BODY`] writes to stderr once its reading has run after `:let @/`.
const RW_MARKERS: [&str; 1] = ["RW_M1_SEARCHED"];

/// Body of [`an_edit_in_place_page_paints_a_raw_blocks_match_with_no_marker_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`RW_DOC_FILE`] on line 1 and run `:WolfEditInPlace`; have Neovim write V. `:let @/ =
/// 'foxtrot'`; R1, M1. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const RW_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome raw smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $RW_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid(), line('.')], '$RW_V')"

nvim_ex "let @/ = 'foxtrot'"
sleep "$MOVE_SETTLE"
page_script "$RW_R1"
echo "$RW_M1" >&2

hsend quit
exit 0
"#;

/// **An edit-in-place page, its cursor outside a raw-markup block, paints a search match on the
/// block's text, which its page read and core lined up with the block's source, and stands no
/// marker for it (`specs/raw-markup-text.md#lining-up`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`RW_BODY`] walks [`RW_DOC_FILE`] through its steps, the page
/// answering R1 and [`RW_MARKERS`] splitting the cage log. V reads `[win_getid(), line('.')]`.
/// "The registry" is R1's `wolf-search` ranges as (text, `in` or `out` of the block's comments).
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`RW_BODY_TEXT`]'s unit table is [`RW_UNITS`]; the scenario ran; V names a window and line 1; the marker is one whole line of the cage log; every active-range and page-script line parses; R1 has one answer from V's window, holding the registry and a marker count | precondition |
/// | RQ2 | R1's registry is the one range `foxtrot`, `in`, and no marker stands | discriminator |
///
/// ## Premises
///
/// - `:let @/` with no search before it leaves `v:hlsearch` at 1 under Wolf's runtime, as
///   wolf-core's `preview_raw_text.rs` measures, so Neovim sends the buffer's match.
/// - The buffer holds `foxtrot` only in the block, so a range reading `foxtrot` between the
///   block's comments is the block's match.
/// - With the cursor on line 1, the active range is `1-2`, so the point the match maps to while
///   core holds no text of the block, the start of `5-5`, is drawn as a marker, which R1 reads as
///   `markers: 1` then, and the marker count tells the block's text lined up from its absence.
#[test]
fn an_edit_in_place_page_paints_a_raw_blocks_match_with_no_marker_under_cage() {
    const SMOKE: &str = "an_edit_in_place_page_paints_a_raw_blocks_match_with_no_marker_under_cage";

    let table: Vec<(u32, u32)> = unit_table(RW_BODY_TEXT)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table, RW_UNITS,
        "{SMOKE}: premise: {RW_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(RW_DOC_FILE, RW_BODY_TEXT.trim_end_matches('\n'))],
    );
    let out_png = runtime_dir.join("wolf_gnome_rw_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_rw_v.txt");
    clear_evidence(&v_path, SMOKE);
    let r1_path = runtime_dir.join("wolf_gnome_rw_R1.js");
    std::fs::write(&r1_path, RW_SCRIPT_TEMPLATE.replace("@LABEL@", "R1")).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to write the script {}: {e}",
            r1_path.display()
        )
    });

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{RW_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("RW_DOC", RW_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("RW_V", &v_path)
        .env("RW_R1", &r1_path)
        .env("RW_M1", RW_MARKERS[0]);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless raw-markup edit-in-place scenario");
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
    let (Some(win), Some(&"1")) = (win, v_lines.get(1)) else {
        panic!(
            "{SMOKE}: precondition: V must hold a window handle and the cursor's line 1, one a \
             line; V holds {v:?}"
        );
    };
    let log = SlLog::read(SMOKE, &runtime_dir, &RW_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: V {v_lines:?}; window {win}");
    let answer = log.answer(SMOKE, "R1");
    assert_eq!(
        answer.win, win,
        "{SMOKE}: precondition: R1 must run in window {win}'s page, V's, in a lone pane"
    );
    let value: Value = serde_json::from_str(&answer.raw).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: precondition: R1's answer must be JSON; it is {}: {e}",
            answer.raw
        )
    });
    let reading = &value["reading"];
    let registry: Option<Vec<(String, String)>> =
        reading["registry"].as_array().and_then(|ranges| {
            ranges
                .iter()
                .map(|r| Some((r[0].as_str()?.to_owned(), r[1].as_str()?.to_owned())))
                .collect()
        });
    let (Some(registry), Some(markers)) = (registry, reading["markers"].as_u64()) else {
        panic!(
            "{SMOKE}: precondition: R1 must answer the registry and a marker count; it answered \
             {}",
            answer.raw
        );
    };

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let want = vec![("foxtrot".to_owned(), "in".to_owned())];
    pt_check(
        &mut failures,
        "RQ2",
        registry == want && markers == 0,
        || {
            format!(
                "after :let @/ = 'foxtrot' with the cursor on line 1, R1's registry must be \
                 {want:?}, the block's foxtrot between its comments, with no marker; it is \
                 {registry:?} with {markers} marker(s), the block's comments found {}. A marker \
                 and an empty registry mean the block's text never lined up with its source",
                reading["comments"]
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
