//! The edit-in-place patch smokes: an edit pane that edits in place brings a later body into its
//! page by core's patch from the body the page holds, so a block the edit leaves stays the same
//! node; a body core answers no patch for comes by a swap; a patch the page refuses is followed by
//! a swap of the body; a substitute's body comes by a patch and the page lands as it does after a
//! swap; and a full load drops the body the pane kept, so the fresh page takes its next body by a
//! swap (`specs/edit-in-place.md#presenting-frames`, `specs/edit-in-place-page.md#the-patch`).
//!
//! The observables are the cage log's lines and readbacks the captive Neovim writes, as in
//! `edit_in_place_whole`: the page answers each reading through the test-only page-script
//! action, and `page_presentation::ACTIVE_RANGE_LOG_ENV` makes the app log the page's active
//! range. A smoke sets `__wolfKept` on the first block of a part, past its position markers, and
//! a later reading reads whether the block at that part's place still carries it, so a mark that
//! stands is a node the page kept. Nothing is captured or OCRed.
//!
//! ## Premises about the components
//!
//! - The first body a framed page takes after its load comes by a swap, since the pane keeps no
//!   body to patch from until then, so each scenario edits once before it marks a block.
//! - An expando set on an element by one page script is read by the next, since the action runs
//!   each in the page logic's world.

use super::edit_in_place_frames::{fr_text, FrLine, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX};
use super::edit_in_place_view::{SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::patch::SHARE;
use wolf_core::markdown::{render_body, unit_table};
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer every smoke here edits in place. Its name carries no asserted term.
const PS_DOC_FILE: &str = "psdoc.md";

/// How many paragraphs [`ps_body`] writes after its head, so the document runs to about 300
/// lines.
const PS_PARAGRAPHS: u32 = 150;

/// The head of the documents of PS1 and PS3: a title and a section heading.
const PS_HEAD: &str = "# Patch title\n\n## Patch part\n\n";

/// The head of PS2's document: a title, then a `<div>` that nothing closes, so the part it opens
/// holds every block after it.
const PS_OPEN_HEAD: &str = "# Patch title\n\n<div>\n\n";

/// The paragraph PS1 and PS2 edit, the middle one.
const PS_EDITED: u32 = 75;

/// The column of [`PS_EDITED`]'s line, 1-based, before which the smokes type: the start of its
/// word `holds`.
const PS_EDIT_COL: u32 = 15;

/// What PS1 and PS2 type first, in insert mode: the edit after which the pane keeps the body.
const PS_PRIME: &str = "x";

/// What PS1 and PS2 type next, after [`PS_PRIME`], so the paragraph holds [`PS_TYPED`].
const PS_NEXT: &str = "q";

/// The text the edited paragraph holds after both edits, which no other paragraph holds.
const PS_TYPED: &str = "xq";

/// The paragraphs of PS3's document that hold [`PS_WORD`], the last the one its cursor stands on,
/// so the substitute leaves the cursor where it stood as the line opened.
const PS_WORD_PARAGRAPHS: [u32; 5] = [20, 40, 60, 80, 100];

/// The word PS3's substitute replaces.
const PS_WORD: &str = "zeta";

/// What PS3's substitute writes in place of [`PS_WORD`], which no line of its document holds.
const PS_REPLACEMENT: &str = "ZETA";

/// What PS3 types over the document.
const PS_SUBSTITUTE: &str = ":%s/zeta/ZETA";

/// A document of `head`, then [`PS_PARAGRAPHS`] one-line paragraphs, each with a blank line after
/// it but the last, so paragraph `k` is line `2k + 3`, ending in a newline. Paragraph `k` holds
/// `word(k)`.
fn ps_body(head: &str, word: impl Fn(u32) -> &'static str) -> String {
    let paragraphs: Vec<String> = (1..=PS_PARAGRAPHS)
        .map(|k| format!("Paragraph {k:03} holds {} words.", word(k)))
        .collect();
    format!("{head}{}\n", paragraphs.join("\n\n"))
}

/// The line of paragraph `k` of [`ps_body`].
fn ps_line(k: u32) -> u32 {
    2 * k + 3
}

/// The unit, `F-L`, of paragraph `k` of [`ps_body`], which is not the last.
fn ps_unit(k: u32) -> String {
    format!("{}-{}", ps_line(k), ps_line(k) + 1)
}

/// The share of `source`'s body that its parts holding `held` take, by their HTML, with the
/// body's length.
fn ps_share(source: &str, held: impl Fn(&str) -> bool) -> (f64, usize) {
    let body = render_body(source, &[]);
    let starts: Vec<usize> = body.match_indices("<wolf-part").map(|(at, _)| at).collect();
    let mut taken = 0;
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(body.len());
        if held(&body[start..end]) {
            taken += end - start;
        }
    }
    (taken as f64 / body.len() as f64, body.len())
}

/// The page script of the reading `@LABEL@`, which first, with `@MARK@`, sets `__wolfKept` on the
/// first block, past its position markers, of each part `@PARTS@` names by index, a negative one
/// from the end. It answers as one JSON string the count of parts, each named part's block as
/// its tag and unit, whether it carries `__wolfKept`, the text of each unit `@UNITS@` names, the
/// fixed slot's rows' texts, the range's slot's cursor's viewport top, the cell's height while no
/// fixed slot stands, `scrollY`, `innerHeight` and the root's `scrollHeight`. An element is
/// tagged when its `data-wolf-unit` carries the key the body's first node declares
/// (`specs/preview.md#the-key`).
const PS_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  var unitOf = function (e) {
    var m = /^(\d+-\d+) (\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
    return m && m[2] === key ? m[1] : null;
  };
  var parts = Array.prototype.filter.call(document.body.children, function (c) {
    return c.localName === 'wolf-part' && c.getAttribute('data-wolf-part') === key;
  });
  var blockOf = function (i) {
    var part = parts[i < 0 ? parts.length + i : i];
    if (!part) { return null; }
    return Array.prototype.filter.call(part.children, function (e) {
      return !e.classList.contains('wolf-src');
    })[0] || null;
  };
  var blocks = @PARTS@.map(blockOf);
  if (@MARK@) {
    blocks.forEach(function (e) { if (e) { e.__wolfKept = true; } });
  }
  var texts = {};
  @UNITS@.forEach(function (u) { texts[u] = ''; });
  Array.prototype.forEach.call(document.querySelectorAll('[data-wolf-unit]'), function (e) {
    var u = unitOf(e);
    if (u !== null && texts.hasOwnProperty(u)) { texts[u] += e.textContent; }
  });
  var slots = Array.prototype.slice.call(document.querySelectorAll('.wolf-slot'));
  var fixed = slots.filter(function (s) { return getComputedStyle(s).position === 'fixed'; })[0] || null;
  var range = slots.filter(function (s) { return getComputedStyle(s).position !== 'fixed'; })[0] || null;
  var cur = range ? range.querySelector('.wolf-cursor') : null;
  if (cur && fixed && fixed.contains(cur)) { cur = null; }
  var m = fixed === null && logic ? logic.metrics() : null;
  var reading = {
    parts: parts.length,
    blocks: blocks.map(function (e) { return e ? e.localName + ' ' + (unitOf(e) || '') : null; }),
    kept: blocks.map(function (e) { return !!(e && e.__wolfKept === true); }),
    texts: texts,
    fixedRows: fixed ? Array.prototype.map.call(fixed.querySelectorAll('.wolf-row'),
      function (r) { return r.textContent; }) : null,
    cursor: cur ? cur.getBoundingClientRect().top : null,
    cell: m ? m.height : null,
    scrollY: window.scrollY,
    innerHeight: window.innerHeight,
    scrollHeight: document.documentElement.scrollHeight
  };
  return JSON.stringify({ label: '@LABEL@', target: null, reading: reading });
})()"#;

/// One reading of a scenario: its label, whether it marks, the parts whose blocks it names and
/// the units whose texts it reads.
struct PsReading {
    label: &'static str,
    mark: bool,
    parts: &'static [i32],
    units: Vec<String>,
}

/// One launch of a patch scenario: its smoke's name, its document, the other files it writes
/// beside it by name, its body, its readings, its markers, the variables it exports beyond those
/// [`ps_launch`] sets, and the readbacks beside V that it writes.
struct PsLaunch<'a> {
    smoke: &'a str,
    doc: &'a str,
    others: &'a [(&'a str, &'a str)],
    body: &'a str,
    readings: &'a [PsReading],
    markers: &'a [&'a str],
    env: &'a [(&'a str, String)],
    readbacks: &'a [&'a PathBuf],
}

/// What [`ps_launch`] leaves: V's window, each reading's `reading` object in its order, and the
/// cage log.
struct PsRun {
    win: i64,
    readings: Vec<Value>,
    log: SlLog,
}

/// What every patch scenario's exit codes mean, for failure messages.
const PS_CODES: &str = "Exit 14: Neovim did not answer a readback. 16: a page script did not \
     run: gdbus is not on PATH, its org.gtk.Actions.Activate of the page-script action exited \
     non-zero, or the app logged no further answer line, so the action is not installed or \
     WOLF_SMOKE_PAGE_SCRIPT did not arm it.";

/// Runs `launch`'s body, appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and
/// [`SL_HELPERS`], in a lone pane over its document as [`PS_DOC_FILE`], beside its other files, in
/// a fresh cwd, with
/// `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`] set. Each reading's
/// [`PS_SCRIPT_TEMPLATE`] script is exported as `PS_<label>`, the markers as `PS_M1` on, and V's
/// file, which the body writes `[win_getid()]` to, as `PS_V`. Panics on a precondition the
/// smokes' docs list, and prints every reading on a `<smoke> readings:` line.
fn ps_launch(launch: &PsLaunch<'_>, runtime_dir: &CageRuntime<'_>) -> PsRun {
    let smoke = launch.smoke;
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    let mut written = vec![(PS_DOC_FILE, launch.doc.trim_end_matches('\n'))];
    written.extend(
        launch
            .others
            .iter()
            .map(|&(name, text)| (name, text.trim_end_matches('\n'))),
    );
    write_relaunch_fixtures(smoke, &cwd, &written);
    let out_png = runtime_dir.join("wolf_gnome_ps_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_ps_v.txt");
    clear_evidence(&v_path, smoke);
    for path in launch.readbacks {
        clear_evidence(path, smoke);
    }
    let scripts: Vec<(&str, PathBuf)> = launch
        .readings
        .iter()
        .map(|reading| {
            let path = runtime_dir.join(format!("wolf_gnome_ps_{}.js", reading.label));
            let script = PS_SCRIPT_TEMPLATE
                .replace("@LABEL@", reading.label)
                .replace("@MARK@", if reading.mark { "true" } else { "false" })
                .replace("@PARTS@", &serde_json::json!(reading.parts).to_string())
                .replace("@UNITS@", &serde_json::json!(reading.units).to_string());
            std::fs::write(&path, script).unwrap_or_else(|e| {
                panic!(
                    "{smoke}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (reading.label, path)
        })
        .collect();

    let script = format!(
        "{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{}",
        launch.body
    );
    let mut cmd = pointer_command(&script, &cwd, runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("PS_DOC", PS_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("PS_V", &v_path);
    for (name, value) in launch.env {
        cmd.env(name, value);
    }
    for (label, path) in &scripts {
        cmd.env(format!("PS_{label}"), path);
    }
    for (n, marker) in launch.markers.iter().enumerate() {
        cmd.env(format!("PS_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless patch scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(smoke, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let mut files = vec![&v_path];
    files.extend(launch.readbacks.iter().copied());
    let evidence = Evidence {
        smoke,
        status,
        files: &files,
        codes: PS_CODES,
    };
    evidence.require(&files, "V");
    let v = read_readback(&v_path, smoke);
    let Some(win) = v.lines().next().and_then(|w| w.parse::<i64>().ok()) else {
        panic!("{smoke}: precondition: V must hold a window handle; V holds {v:?}");
    };
    let log = SlLog::read(smoke, runtime_dir, launch.markers);
    log.print(smoke);
    let readings: Vec<Value> = launch
        .readings
        .iter()
        .map(|reading| {
            let answer = log.answer(smoke, reading.label);
            assert_eq!(
                answer.win, win,
                "{smoke}: precondition: {} must run in window {win}'s page, V's, in a lone pane",
                reading.label
            );
            let value: Value = serde_json::from_str(&answer.raw).unwrap_or_else(|e| {
                panic!(
                    "{smoke}: precondition: {}'s answer must be JSON: {e}: {}",
                    reading.label, answer.raw
                )
            });
            assert!(
                value["reading"].is_object(),
                "{smoke}: precondition: {} must answer a reading: it answered {}",
                reading.label,
                answer.raw
            );
            value["reading"].clone()
        })
        .collect();
    PsRun { win, readings, log }
}

/// Whether `reading` names a block at each of its parts, and each carries the mark.
fn ps_all_kept(reading: &Value) -> bool {
    let blocks = reading["blocks"].as_array().cloned().unwrap_or_default();
    let kept = reading["kept"].as_array().cloned().unwrap_or_default();
    !kept.is_empty()
        && blocks.iter().all(|b| !b.is_null())
        && kept.iter().all(|k| k == &Value::Bool(true))
}

/// Whether `reading` names a block at each of its parts, and none carries the mark.
fn ps_none_kept(reading: &Value) -> bool {
    let blocks = reading["blocks"].as_array().cloned().unwrap_or_default();
    let kept = reading["kept"].as_array().cloned().unwrap_or_default();
    !kept.is_empty()
        && blocks.iter().all(|b| !b.is_null())
        && kept.iter().all(|k| k == &Value::Bool(false))
}

/// Whether some line of `lines` hides exactly `unit` and that unit's hidden text holds `text`.
fn ps_hidden_holds(lines: &[&FrLine], unit: &str, text: &str) -> bool {
    lines
        .iter()
        .any(|line| line.hidden() == Some(vec![unit]) && line.hidden_text_holds(unit, text))
}

// --- PS1: typing patches the page and keeps its far blocks -------------------------------------

/// The markers [`PS1_BODY`] writes to stderr, in order; each splits the cage log.
const PS1_MARKERS: [&str; 4] = [
    "PS1_M1_PRIMED",
    "PS1_M2_MARKED",
    "PS1_M3_TYPED",
    "PS1_M4_SPLIT",
];

/// Body of [`typing_patches_the_page_and_keeps_its_far_blocks_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`PS_DOC_FILE`] on [`PS_EDITED`]'s line at [`PS_EDIT_COL`] and toggle it in place; have
/// Neovim write V. Type `i` and [`PS_PRIME`]; M1. A, which marks; M2. Type [`PS_NEXT`]; B1, M3.
/// Type two Returns; B2. Escape; have Neovim write the buffer's lines to T; M4. Each step follows
/// a settle.
///
/// It adds no exit code to [`POINTER_PREAMBLE`]'s and its helpers'.
const PS1_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome patch smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $PS_DOC"
nvim_ex "call cursor($PS_LINE, $PS_COL)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$PS_V')"
sleep "$MOVE_SETTLE"

wtype -- i
wtype -- "$PS_PRIME"
sleep "$EDIT_SETTLE"
echo "$PS_M1" >&2
page_script "$PS_A"
echo "$PS_M2" >&2

wtype -- "$PS_NEXT"
sleep "$EDIT_SETTLE"
page_script "$PS_B1"
echo "$PS_M3" >&2

wtype -k Return
wtype -k Return
sleep "$EDIT_SETTLE"
page_script "$PS_B2"
wtype -k Escape
sleep "$MOVE_SETTLE"
read_back "$PS_T" "getline(1, '\$')" 14
echo "$PS_M4" >&2

hsend quit
exit 0
"#;

/// **PS1. Typing in a paragraph of an edit pane that edits in place brings the new text into its
/// page by a patch, which keeps a block far from the edit the same node; a paragraph split with
/// two Returns does too, and the page's units are then the buffer's
/// (`specs/edit-in-place.md#presenting-frames`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set, over [`ps_body`] with [`PS_HEAD`]. [`PS1_BODY`] walks it
/// through its keys, the page answering A, B1 and B2 and [`PS1_MARKERS`] splitting the cage log.
/// V reads `[win_getid()]`, and T the buffer's lines after the split. "The marks" are those A
/// sets on the first block of the part after the title's and of the last part; "a later reading
/// keeps them" when the block at each part's place carries its mark.
///
/// ## Assertions
///
/// Preconditions panic first: the scenario ran; V names a window and T exists; each marker is
/// one whole line of the cage log, in order; every active-range and page-script line parses; and
/// each reading has one answer from V's window. The assertions are each evaluated and collected,
/// and the test fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | PS1-marked | A names a block at both parts and marks both | premise |
/// | PS1-typed | a line of the window between M2 and M3 hides [`PS_EDITED`]'s unit alone, its text holding [`PS_TYPED`] | discriminator |
/// | PS1-kept | B1 keeps both marks | discriminator |
/// | PS1-split | B2 keeps both marks | discriminator |
/// | PS1-units | the units the window's last line before M4 gives a top are those of `unit_table` of T less that line's hidden ones | discriminator |
#[test]
fn typing_patches_the_page_and_keeps_its_far_blocks_under_cage() {
    const SMOKE: &str = "typing_patches_the_page_and_keeps_its_far_blocks_under_cage";

    let doc = ps_body(PS_HEAD, |_| "plain");
    let runtime_dir = require_smoke_env();
    let t_path = runtime_dir.join("wolf_gnome_ps1_t.txt");
    let readings = [
        PsReading {
            label: "A",
            mark: true,
            parts: &[1, -1],
            units: Vec::new(),
        },
        PsReading {
            label: "B1",
            mark: false,
            parts: &[1, -1],
            units: Vec::new(),
        },
        PsReading {
            label: "B2",
            mark: false,
            parts: &[1, -1],
            units: Vec::new(),
        },
    ];
    let run = ps_launch(
        &PsLaunch {
            smoke: SMOKE,
            doc: &doc,
            others: &[],
            body: PS1_BODY,
            readings: &readings,
            markers: &PS1_MARKERS,
            env: &[
                ("PS_LINE", ps_line(PS_EDITED).to_string()),
                ("PS_COL", PS_EDIT_COL.to_string()),
                ("PS_PRIME", PS_PRIME.to_owned()),
                ("PS_NEXT", PS_NEXT.to_owned()),
                ("PS_T", t_path.display().to_string()),
            ],
            readbacks: &[&t_path],
        },
        &runtime_dir,
    );
    let [a, b1, b2] = [0, 1, 2].map(|k| &run.readings[k]);
    let t = read_readback(&t_path, SMOKE);
    let edited = ps_unit(PS_EDITED);
    let typed_lines = run.log.fr.segment(run.win, 3);
    let last = run.log.fr.last_before(run.win, 4);
    let mut expected: Vec<String> = unit_table(&t)
        .iter()
        .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
        .filter(|unit| {
            last.and_then(FrLine::hidden)
                .is_none_or(|hidden| !hidden.contains(&unit.as_str()))
        })
        .collect();
    expected.sort();
    let laid_out = last.map(FrLine::laid_out).unwrap_or_default();
    eprintln!(
        "{SMOKE} readings: window {}; A {a}; B1 {b1}; B2 {b2}; T holds {} line(s); units laid \
         out {laid_out:?}",
        run.win,
        t.lines().count()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(&mut failures, "PS1-marked", ps_all_kept(a), || {
        format!(
            "premise: A must find a block at the part after the title's and at the last part, \
             and mark both; it reads {a}"
        )
    });

    pt_check(
        &mut failures,
        "PS1-typed",
        ps_hidden_holds(&typed_lines, &edited, PS_TYPED),
        || {
            format!(
                "after {PS_NEXT:?} is typed, a line of window {} between M2 and M3 must hide \
                 {edited} alone with its text holding {PS_TYPED:?}; the lines are [{}]",
                run.win,
                fr_text(&typed_lines)
            )
        },
    );

    pt_check(&mut failures, "PS1-kept", ps_all_kept(b1), || {
        format!(
            "after {PS_NEXT:?} is typed, the blocks at both marked parts' places must still \
             carry their marks, the same nodes, which a patch keeps and a swap replaces; B1 \
             reads {b1}"
        )
    });

    pt_check(&mut failures, "PS1-split", ps_all_kept(b2), || {
        format!(
            "after two Returns split the paragraph, the blocks at both marked parts' places must \
             still carry their marks; B2 reads {b2}"
        )
    });

    pt_check(
        &mut failures,
        "PS1-units",
        !expected.is_empty() && laid_out == expected,
        || {
            format!(
                "after the split, the units window {}'s last line before M4 lays out must be \
                 unit_table of T, the buffer's {} line(s), less that line's hidden units: it \
                 lays out {} unit(s), T gives {}; only in the page {:?}, only in T {:?}. A unit \
                 a line off is a part whose lines did not move",
                run.win,
                t.lines().count(),
                laid_out.len(),
                expected.len(),
                laid_out
                    .iter()
                    .filter(|u| !expected.contains(u))
                    .collect::<Vec<_>>(),
                expected
                    .iter()
                    .filter(|u| !laid_out.contains(u))
                    .collect::<Vec<_>>()
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

// --- PS2: typing after an open div swaps the page ----------------------------------------------

/// The markers [`PS2_BODY`] writes to stderr for PS2, in order; each splits the cage log.
const PS2_MARKERS: [&str; 3] = ["PS2_M1_PRIMED", "PS2_M2_MARKED", "PS2_M3_TYPED"];

/// Body of [`typing_after_an_open_div_swaps_the_page_under_cage`] and
/// [`a_patch_the_page_refuses_brings_the_body_by_a_swap_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`PS_DOC_FILE`] on [`PS_EDITED`]'s line at [`PS_EDIT_COL`] and toggle it in place; have
/// Neovim write V. Type `i` and [`PS_PRIME`]; M1. A, which marks; M2. Type [`PS_NEXT`]; B, M3.
/// Escape. Each step follows a settle.
///
/// It adds no exit code to [`POINTER_PREAMBLE`]'s and its helpers'.
const PS2_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome patch smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $PS_DOC"
nvim_ex "call cursor($PS_LINE, $PS_COL)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$PS_V')"
sleep "$MOVE_SETTLE"

wtype -- i
wtype -- "$PS_PRIME"
sleep "$EDIT_SETTLE"
echo "$PS_M1" >&2
page_script "$PS_A"
echo "$PS_M2" >&2

wtype -- "$PS_NEXT"
sleep "$EDIT_SETTLE"
page_script "$PS_B"
echo "$PS_M3" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
hsend quit
exit 0
"#;

/// **PS2. Typing in a paragraph past a `<div>` that nothing closes brings the new text into the
/// page by a swap, since the part the `<div>` opens holds most of the body and core answers no
/// patch, so neither the first block nor the last part's stays the same node
/// (`specs/edit-in-place.md#presenting-frames`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set, over [`ps_body`] with [`PS_OPEN_HEAD`]. [`PS2_BODY`] walks it
/// through its keys, the page answering A and B and [`PS2_MARKERS`] splitting the cage log. V
/// reads `[win_getid()]`. "The marks" are those A sets on the first block of the first part and
/// of the last part, the `<div>`'s.
///
/// ## Assertions
///
/// Preconditions panic first: the scenario ran; V names a window; each marker is one whole line
/// of the cage log, in order; every active-range and page-script line parses; and each reading
/// has one answer from V's window. The assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | PS2-share | the part the `<div>` opens takes more than `SHARE` of the body of the buffer after both edits, by `render_body` of it | premise |
/// | PS2-marked | A names a block at both parts and marks both | premise |
/// | PS2-typed | a line of the window between M2 and M3 hides [`PS_EDITED`]'s unit alone, its text holding [`PS_TYPED`] | discriminator |
/// | PS2-swapped | B names a block at both parts and neither carries its mark | discriminator |
#[test]
fn typing_after_an_open_div_swaps_the_page_under_cage() {
    const SMOKE: &str = "typing_after_an_open_div_swaps_the_page_under_cage";

    let doc = ps_body(PS_OPEN_HEAD, |_| "plain");
    let edited_line = format!("Paragraph {PS_EDITED:03} holds");
    let newer = doc.replacen(
        &edited_line,
        &format!("Paragraph {PS_EDITED:03} {PS_TYPED}holds"),
        1,
    );
    let (share, body_len) = ps_share(&newer, |part| part.contains("<div>"));
    let runtime_dir = require_smoke_env();
    let readings = [
        PsReading {
            label: "A",
            mark: true,
            parts: &[0, -1],
            units: Vec::new(),
        },
        PsReading {
            label: "B",
            mark: false,
            parts: &[0, -1],
            units: Vec::new(),
        },
    ];
    let run = ps_launch(
        &PsLaunch {
            smoke: SMOKE,
            doc: &doc,
            others: &[],
            body: PS2_BODY,
            readings: &readings,
            markers: &PS2_MARKERS,
            env: &[
                ("PS_LINE", ps_line(PS_EDITED).to_string()),
                ("PS_COL", PS_EDIT_COL.to_string()),
                ("PS_PRIME", PS_PRIME.to_owned()),
                ("PS_NEXT", PS_NEXT.to_owned()),
            ],
            readbacks: &[],
        },
        &runtime_dir,
    );
    let [a, b] = [0, 1].map(|k| &run.readings[k]);
    let edited = ps_unit(PS_EDITED);
    let typed_lines = run.log.fr.segment(run.win, 3);
    eprintln!(
        "{SMOKE} readings: window {}; the open part takes {share:.3} of a body of {body_len} \
         byte(s) against SHARE {SHARE}; A {a}; B {b}",
        run.win
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(&mut failures, "PS2-share", share > SHARE, || {
        format!(
            "premise: the part the <div> opens must take more than SHARE {SHARE} of the body \
             after both edits, so core answers no patch: it takes {share:.3} of {body_len} \
             byte(s)"
        )
    });

    pt_check(&mut failures, "PS2-marked", ps_all_kept(a), || {
        format!(
            "premise: A must find a block at the first part and at the last, and mark both; it \
             reads {a}"
        )
    });

    pt_check(
        &mut failures,
        "PS2-typed",
        ps_hidden_holds(&typed_lines, &edited, PS_TYPED),
        || {
            format!(
                "after {PS_NEXT:?} is typed past the open <div>, a line of window {} between M2 \
                 and M3 must hide {edited} alone with its text holding {PS_TYPED:?}; the lines \
                 are [{}]",
                run.win,
                fr_text(&typed_lines)
            )
        },
    );

    pt_check(&mut failures, "PS2-swapped", ps_none_kept(b), || {
        format!(
            "after {PS_NEXT:?} is typed past the open <div>, the blocks at both marked parts' \
             places must be other nodes, carrying no mark, since the body came by a swap; B \
             reads {b}. A first block that kept its mark is a patch core should not answer"
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

// --- PS3: a substitute brings its body by a patch and lands ------------------------------------

/// The markers [`PS3_BODY`] writes to stderr, in order; each splits the cage log.
const PS3_MARKERS: [&str; 4] = [
    "PS3_M1_PRIMED",
    "PS3_M2_MARKED",
    "PS3_M3_PREVIEWED",
    "PS3_M4_RAN",
];

/// Body of [`a_substitute_brings_its_body_by_a_patch_and_lands_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`PS_DOC_FILE`] on the last of [`PS_WORD_PARAGRAPHS`]' lines and toggle it in place; have
/// Neovim write V. Type `A`, `y` and Escape, and put the cursor back at the line's start; M1. A,
/// which marks; M2. Set `'inccommand'` to `nosplit`, type [`PS_SUBSTITUTE`] and pause; C1, M3.
/// Return; C2, M4. Each step follows a settle.
///
/// It adds no exit code to [`POINTER_PREAMBLE`]'s and its helpers'.
const PS3_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome patch smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $PS_DOC"
nvim_ex "call cursor($PS_LINE, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$PS_V')"
sleep "$MOVE_SETTLE"

wtype -- Ay
wtype -k Escape
sleep "$EDIT_SETTLE"
nvim_ex "call cursor($PS_LINE, 1)"
sleep "$MOVE_SETTLE"
echo "$PS_M1" >&2
page_script "$PS_A"
echo "$PS_M2" >&2

nvim_ex "set inccommand=nosplit"
wtype -- "$PS_SUBSTITUTE"
sleep "$FR_PAGE_SETTLE"
page_script "$PS_C1"
echo "$PS_M3" >&2

wtype -k Return
sleep "$FR_PAGE_SETTLE"
page_script "$PS_C2"
echo "$PS_M4" >&2

hsend quit
exit 0
"#;

/// **PS3. A `:%s` typed in an edit pane that edits in place, with `'inccommand'` set, and run
/// with Return brings the changed paragraphs into the page by a patch, which keeps a block far
/// from them the same node, and the page lands on the position it recorded as the window turned
/// whole, as after a swap (`specs/edit-in-place.md#where-the-line-lands`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set, over [`ps_body`] with [`PS_HEAD`], whose paragraphs
/// [`PS_WORD_PARAGRAPHS`] hold [`PS_WORD`]. [`PS3_BODY`] walks it through its keys, the page
/// answering A, C1 and C2 and [`PS3_MARKERS`] splitting the cage log. V reads `[win_getid()]`.
/// "The marks" are those A sets on the first block of the part after the title's and of the last
/// part. "The cursor's paragraph" is the last of [`PS_WORD_PARAGRAPHS`], where `:%s` leaves the
/// cursor where it stood as the line opened, so the landing names no row and the page scrolls
/// back to the position it recorded, A's `scrollY`.
///
/// ## Assertions
///
/// Preconditions panic first: the scenario ran; V names a window; each marker is one whole line
/// of the cage log, in order; every active-range and page-script line parses; and each reading
/// has one answer from V's window. The assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | PS3-share | the parts holding [`PS_REPLACEMENT`] take less than `SHARE` of the body after the substitute, by `render_body` of it | premise |
/// | PS3-marked | A names a block at both parts and marks both, with its `scrollY` more than a pixel above `0` and below `scrollHeight - innerHeight` | premise |
/// | PS3-whole | C1 has a fixed slot, a row of which holds [`PS_REPLACEMENT`] | premise |
/// | PS3-text | the window's last line before M4 hides the cursor's paragraph's unit alone, its text holding [`PS_REPLACEMENT`], and C2 reads each other changed paragraph's text holding it and not [`PS_WORD`] | discriminator |
/// | PS3-landed | C2 has no fixed slot and its `scrollY` is A's, within [`FR_TOLERANCE_PX`] | discriminator |
/// | PS3-kept | C2 keeps both marks | discriminator |
#[test]
fn a_substitute_brings_its_body_by_a_patch_and_lands_under_cage() {
    const SMOKE: &str = "a_substitute_brings_its_body_by_a_patch_and_lands_under_cage";

    let word = |k: u32| {
        if PS_WORD_PARAGRAPHS.contains(&k) {
            PS_WORD
        } else {
            "plain"
        }
    };
    let doc = ps_body(PS_HEAD, word);
    let [others @ .., cursor] = PS_WORD_PARAGRAPHS;
    let primed = format!("Paragraph {cursor:03} holds {PS_WORD} words.");
    let newer = doc
        .replacen(&primed, &format!("{primed}y"), 1)
        .replace(PS_WORD, PS_REPLACEMENT);
    let (share, body_len) = ps_share(&newer, |part| part.contains(PS_REPLACEMENT));
    let other_units: Vec<String> = others.iter().map(|&k| ps_unit(k)).collect();
    let cursor_unit = ps_unit(cursor);
    let runtime_dir = require_smoke_env();
    let readings = [
        PsReading {
            label: "A",
            mark: true,
            parts: &[1, -1],
            units: Vec::new(),
        },
        PsReading {
            label: "C1",
            mark: false,
            parts: &[1, -1],
            units: Vec::new(),
        },
        PsReading {
            label: "C2",
            mark: false,
            parts: &[1, -1],
            units: other_units.clone(),
        },
    ];
    let run = ps_launch(
        &PsLaunch {
            smoke: SMOKE,
            doc: &doc,
            others: &[],
            body: PS3_BODY,
            readings: &readings,
            markers: &PS3_MARKERS,
            env: &[
                ("PS_LINE", ps_line(cursor).to_string()),
                ("PS_SUBSTITUTE", PS_SUBSTITUTE.to_owned()),
            ],
            readbacks: &[],
        },
        &runtime_dir,
    );
    let [a, c1, c2] = [0, 1, 2].map(|k| &run.readings[k]);
    let whole = c1["fixedRows"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|r| r.as_str().is_some_and(|t| t.contains(PS_REPLACEMENT)))
    });
    let last_line = run.log.fr.last_before(run.win, 4);
    let lines: Vec<&FrLine> = last_line.into_iter().collect();
    eprintln!(
        "{SMOKE} readings: window {}; the changed parts take {share:.3} of a body of {body_len} \
         byte(s) against SHARE {SHARE}; A {a}; C1 {c1}; C2 {c2}",
        run.win
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(&mut failures, "PS3-share", share < SHARE, || {
        format!(
            "premise: the parts holding {PS_REPLACEMENT:?} must take less than SHARE {SHARE} of \
             the body after the substitute, so core answers a patch: they take {share:.3} of \
             {body_len} byte(s)"
        )
    });

    let room = match (
        a["scrollY"].as_f64(),
        a["scrollHeight"].as_f64(),
        a["innerHeight"].as_f64(),
    ) {
        (Some(y), Some(height), Some(viewport)) => y > 1.0 && y < height - viewport - 1.0,
        _ => false,
    };
    pt_check(&mut failures, "PS3-marked", ps_all_kept(a) && room, || {
        format!(
            "premise: A must find a block at the part after the title's and at the last part, \
             mark both, and stand more than a pixel above 0 and below scrollHeight - innerHeight, \
             so a landing anywhere else reads apart from it; it reads {a}"
        )
    });

    pt_check(&mut failures, "PS3-whole", whole, || {
        format!(
            "premise: while {PS_SUBSTITUTE} is typed, C1 must show the window whole with a row \
             holding {PS_REPLACEMENT:?}, Neovim's preview; C1 reads {c1}"
        )
    });

    let others_hold = other_units.iter().all(|unit| {
        c2["texts"][unit]
            .as_str()
            .is_some_and(|t| t.contains(PS_REPLACEMENT) && !t.contains(PS_WORD))
    });
    pt_check(
        &mut failures,
        "PS3-text",
        ps_hidden_holds(&lines, &cursor_unit, PS_REPLACEMENT) && others_hold,
        || {
            format!(
                "after Return, window {}'s last line before M4 must hide {cursor_unit}, the \
                 cursor's paragraph's unit, alone with its text holding {PS_REPLACEMENT:?}, and \
                 C2 must read each of {other_units:?} holding {PS_REPLACEMENT:?} and not \
                 {PS_WORD:?}; that line is {} and C2's texts are {}",
                run.win,
                fr_text(&lines),
                c2["texts"]
            )
        },
    );

    let landed = match (a["scrollY"].as_f64(), c2["scrollY"].as_f64()) {
        (Some(recorded), Some(y)) => {
            c2["fixedRows"].is_null() && (y - recorded).abs() <= FR_TOLERANCE_PX
        }
        _ => false,
    };
    pt_check(&mut failures, "PS3-landed", landed, || {
        format!(
            "after Return, C2 must stand with no fixed slot at A's scrollY {}, the position the \
             page recorded as the window turned whole, to which a landing that names no row \
             scrolls back; C2 reads {c2}",
            a["scrollY"]
        )
    });

    pt_check(&mut failures, "PS3-kept", ps_all_kept(c2), || {
        format!(
            "after Return, the blocks at both marked parts' places must still carry their marks, \
             the same nodes, which a patch keeps and a swap replaces; C2 reads {c2}"
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

// --- PS4: a patch the page refuses brings the body by a swap -----------------------------------

/// The tail of PS4's document after [`ps_body`] with [`PS_HEAD`]: the document's own end tag of a
/// part, so in the page the blocks after it stand among the body's children and the page refuses
/// every patch (`specs/markdown-stylesheet.md#a-documents-own-markup`).
const PS_END_TAG_TAIL: &str = "\n</wolf-part>\n\nPast the end tag.\n";

/// The markers [`PS2_BODY`] writes to stderr for PS4, in order; each splits the cage log.
const PS4_MARKERS: [&str; 3] = ["PS4_M1_PRIMED", "PS4_M2_MARKED", "PS4_M3_TYPED"];

/// **PS4. Typing in a paragraph of a document whose page refuses every patch brings the new text
/// into the page by the swap that follows the refusal, so neither marked block stays the same
/// node (`specs/edit-in-place.md#presenting-frames`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set, over [`ps_body`] with [`PS_HEAD`] and then [`PS_END_TAG_TAIL`].
/// [`PS2_BODY`] walks it through its keys, the page answering A and B and [`PS4_MARKERS`]
/// splitting the cage log. V reads `[win_getid()]`. "The marks" are those A sets on the first
/// block of the part after the title's and of paragraph 150's part, the last but one: in
/// `WKWebView` the page's last keyed part holds no block past its markers.
///
/// ## Assertions
///
/// Preconditions panic first: the scenario ran; V names a window; each marker is one whole line
/// of the cage log, in order; every active-range and page-script line parses; and each reading
/// has one answer from V's window. The assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// PS4-refused reads that core answered a patch and the page refused it, which no other reading
/// shows: a body core answers no patch for comes by a plain swap, with no refusal before it.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | PS4-marked | A names a block at both parts and marks both | premise |
/// | PS4-refused | a line of the window between M2 and M3 has the call `patch-refused` | premise |
/// | PS4-swapped | a later line of the window, after the first such line and before M3, has the call `swap-present` and hides [`PS_EDITED`]'s unit alone, its text holding [`PS_TYPED`] | discriminator |
/// | PS4-replaced | B names a block at both parts and neither carries its mark | discriminator |
#[test]
fn a_patch_the_page_refuses_brings_the_body_by_a_swap_under_cage() {
    const SMOKE: &str = "a_patch_the_page_refuses_brings_the_body_by_a_swap_under_cage";

    let doc = format!("{}{PS_END_TAG_TAIL}", ps_body(PS_HEAD, |_| "plain"));
    let runtime_dir = require_smoke_env();
    let readings = [
        PsReading {
            label: "A",
            mark: true,
            parts: &[1, -2],
            units: Vec::new(),
        },
        PsReading {
            label: "B",
            mark: false,
            parts: &[1, -2],
            units: Vec::new(),
        },
    ];
    let run = ps_launch(
        &PsLaunch {
            smoke: SMOKE,
            doc: &doc,
            others: &[],
            body: PS2_BODY,
            readings: &readings,
            markers: &PS4_MARKERS,
            env: &[
                ("PS_LINE", ps_line(PS_EDITED).to_string()),
                ("PS_COL", PS_EDIT_COL.to_string()),
                ("PS_PRIME", PS_PRIME.to_owned()),
                ("PS_NEXT", PS_NEXT.to_owned()),
            ],
            readbacks: &[],
        },
        &runtime_dir,
    );
    let [a, b] = [0, 1].map(|k| &run.readings[k]);
    let edited = ps_unit(PS_EDITED);
    let typed_lines = run.log.fr.segment(run.win, 3);
    let calls: Vec<&str> = typed_lines.iter().map(|line| line.call.as_str()).collect();
    let refused_at = typed_lines
        .iter()
        .position(|line| line.call == "patch-refused");
    let swaps_after: Vec<&FrLine> = refused_at
        .map(|at| {
            typed_lines[at + 1..]
                .iter()
                .copied()
                .filter(|line| line.call == "swap-present")
                .collect()
        })
        .unwrap_or_default();
    eprintln!(
        "{SMOKE} readings: window {}; the calls between M2 and M3 {calls:?}; A {a}; B {b}",
        run.win
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(&mut failures, "PS4-marked", ps_all_kept(a), || {
        format!(
            "premise: A must find a block at the part after the title's and at the last part but \
             one, paragraph 150's, and mark both; it reads {a}"
        )
    });

    pt_check(&mut failures, "PS4-refused", refused_at.is_some(), || {
        format!(
            "premise: after {PS_NEXT:?} is typed, a line of window {} between M2 and M3 must have \
             the call patch-refused, a patch core answered and the page refused; the calls there \
             are {calls:?}",
            run.win
        )
    });

    pt_check(
        &mut failures,
        "PS4-swapped",
        ps_hidden_holds(&swaps_after, &edited, PS_TYPED),
        || {
            format!(
                "after {PS_NEXT:?} is typed, a swap-present line of window {} after the first \
                 patch-refused one and before M3 must hide {edited} alone with its text holding \
                 {PS_TYPED:?}; the swap-present lines after it are [{}], of the calls {calls:?}",
                run.win,
                fr_text(&swaps_after)
            )
        },
    );

    pt_check(&mut failures, "PS4-replaced", ps_none_kept(b), || {
        format!(
            "after {PS_NEXT:?} is typed, the blocks at both marked parts' places must be other \
             nodes, carrying no mark, since the body came by a swap; B reads {b}"
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

// --- PS5: a full load drops the kept body ------------------------------------------------------

/// The second Markdown buffer PS5 opens in the same window. Its name carries no asserted term.
const PS_OTHER_FILE: &str = "psnext.md";

/// The paragraph of [`PS_OTHER_FILE`]'s document that differs from [`PS_DOC_FILE`]'s, so core
/// answers a patch between the two bodies.
const PS_OTHER_PARAGRAPH: u32 = 30;

/// What PS5 types after the return to [`PS_DOC_FILE`], in insert mode at [`PS_EDIT_COL`].
const PS_RETYPE: &str = "z";

/// The text PS5's edited paragraph holds after the return's edit, which no other paragraph holds.
const PS_RETYPED: &str = "zxq";

/// The markers [`PS5_BODY`] writes to stderr, in order; each splits the cage log.
const PS5_MARKERS: [&str; 5] = [
    "PS5_M1_PRIMED",
    "PS5_M2_TYPED",
    "PS5_M3_SWITCHED",
    "PS5_M4_RETURNED",
    "PS5_M5_RETYPED",
];

/// The calls of the active-range log that bring a body into an edit-in-place page.
const PS_BODY_CALLS: [&str; 3] = ["swap-present", "patch-present", "patch-refused"];

/// The calls of `run`'s window's lines between marker `k - 1` and marker `k`, in order.
fn ps_calls(run: &PsRun, k: usize) -> Vec<&str> {
    run.log
        .fr
        .segment(run.win, k)
        .iter()
        .map(|line| line.call.as_str())
        .collect()
}

/// Body of [`a_full_load_drops_the_kept_body_under_cage`], appended to [`POINTER_PREAMBLE`],
/// [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`PS_DOC_FILE`] on [`PS_EDITED`]'s line at [`PS_EDIT_COL`] and toggle it in place; have
/// Neovim write V. Type `i` and [`PS_PRIME`]; M1. Type [`PS_NEXT`]; M2. Escape and `:w`; `:e`
/// [`PS_OTHER_FILE`]; M3. `:b#`; M4. Put the cursor back at [`PS_EDIT_COL`] of the edited line,
/// type `i` and [`PS_RETYPE`]; M5. Escape. Each step follows a settle.
///
/// It adds no exit code to [`POINTER_PREAMBLE`]'s and its helpers'.
const PS5_BODY: &str = r#"
nvim_ex "e $PS_DOC"
nvim_ex "call cursor($PS_LINE, $PS_COL)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$PS_V')"
sleep "$MOVE_SETTLE"

wtype -- i
wtype -- "$PS_PRIME"
sleep "$EDIT_SETTLE"
echo "$PS_M1" >&2

wtype -- "$PS_NEXT"
sleep "$EDIT_SETTLE"
echo "$PS_M2" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
nvim_ex "w"
nvim_ex "e $PS_OTHER"
sleep "$FR_PAGE_SETTLE"
echo "$PS_M3" >&2

nvim_ex "b#"
sleep "$FR_PAGE_SETTLE"
echo "$PS_M4" >&2

nvim_ex "call cursor($PS_LINE, $PS_COL)"
sleep "$MOVE_SETTLE"
wtype -- i
wtype -- "$PS_RETYPE"
sleep "$EDIT_SETTLE"
echo "$PS_M5" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
hsend quit
exit 0
"#;

/// **PS5. After an edit pane that edits in place has patched its page, `:e` of another Markdown
/// file and `:b#` back each load the page anew, and the next body comes into the fresh page by a
/// swap: the pane keeps no body across a full load, from which it would hand the page a patch it
/// refuses (`specs/edit-in-place.md#presenting-frames`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` set, over
/// [`ps_body`] with [`PS_HEAD`] beside [`PS_OTHER_FILE`], the same document but for paragraph
/// [`PS_OTHER_PARAGRAPH`]. [`PS5_BODY`] walks it through its keys, [`PS5_MARKERS`] splitting the
/// cage log. V reads `[win_getid()]`. "The body lines" are the window's lines whose call is one
/// of [`PS_BODY_CALLS`].
///
/// The page a full load leaves holds no version, so it refuses every patch
/// (`specs/edit-in-place-page.md#the-patch`), and a pane that kept a body across the loads logs
/// `patch-refused` first after the return.
///
/// ## Assertions
///
/// Preconditions panic first: the scenario ran; V names a window; each marker is one whole line
/// of the cage log, in order; and every active-range line parses. The assertions are each
/// evaluated and collected, and the test fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | PS5-patched | a line of the window between M1 and M2 has the call `patch-present` | premise |
/// | PS5-retyped | a line of the window between M4 and M5 hides [`PS_EDITED`]'s unit alone, its text holding [`PS_RETYPED`] | premise |
/// | PS5-swapped | the window's first body line after M3 has the call `swap-present` | discriminator |
#[test]
fn a_full_load_drops_the_kept_body_under_cage() {
    const SMOKE: &str = "a_full_load_drops_the_kept_body_under_cage";

    let doc = ps_body(PS_HEAD, |_| "plain");
    let other = ps_body(PS_HEAD, |k| {
        if k == PS_OTHER_PARAGRAPH {
            "other"
        } else {
            "plain"
        }
    });
    let runtime_dir = require_smoke_env();
    let run = ps_launch(
        &PsLaunch {
            smoke: SMOKE,
            doc: &doc,
            others: &[(PS_OTHER_FILE, &other)],
            body: PS5_BODY,
            readings: &[],
            markers: &PS5_MARKERS,
            env: &[
                ("PS_LINE", ps_line(PS_EDITED).to_string()),
                ("PS_COL", PS_EDIT_COL.to_string()),
                ("PS_PRIME", PS_PRIME.to_owned()),
                ("PS_NEXT", PS_NEXT.to_owned()),
                ("PS_OTHER", PS_OTHER_FILE.to_owned()),
                ("PS_RETYPE", PS_RETYPE.to_owned()),
            ],
            readbacks: &[],
        },
        &runtime_dir,
    );
    let edited = ps_unit(PS_EDITED);
    let typed_calls = ps_calls(&run, 2);
    let retyped_lines = run.log.fr.segment(run.win, 5);
    let returned: Vec<&str> = [4, 5]
        .into_iter()
        .flat_map(|k| ps_calls(&run, k))
        .filter(|call| PS_BODY_CALLS.contains(call))
        .collect();
    eprintln!(
        "{SMOKE} readings: window {}; the calls between M1 and M2 {typed_calls:?}; the body \
         calls after M3 {returned:?}",
        run.win
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(
        &mut failures,
        "PS5-patched",
        typed_calls.contains(&"patch-present"),
        || {
            format!(
                "premise: after {PS_NEXT:?} is typed, a line of window {} between M1 and M2 must \
                 have the call patch-present, so the pane keeps a body for a full load to drop; \
                 the calls there are {typed_calls:?}",
                run.win
            )
        },
    );

    pt_check(
        &mut failures,
        "PS5-retyped",
        ps_hidden_holds(&retyped_lines, &edited, PS_RETYPED),
        || {
            format!(
                "premise: after {PS_RETYPE:?} is typed back in {PS_DOC_FILE}, a line of window {} \
                 between M4 and M5 must hide {edited} alone with its text holding \
                 {PS_RETYPED:?}, so a body reached the page after the return; the lines are [{}]",
                run.win,
                fr_text(&retyped_lines)
            )
        },
    );

    pt_check(
        &mut failures,
        "PS5-swapped",
        returned.first() == Some(&"swap-present"),
        || {
            format!(
                "after :e {PS_OTHER_FILE} and :b# load the page anew, window {}'s first body line \
                 after M3 must have the call swap-present; the body calls after M3 are \
                 {returned:?}. A patch-refused first is a patch from a body the pane kept across \
                 the loads, and a patch-present first one the fresh page took",
                run.win
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}
