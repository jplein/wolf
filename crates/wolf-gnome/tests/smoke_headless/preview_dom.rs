//! The preview stylesheet's DOM tests: each loads a fixture of wolf-core's
//! `tests/testdata/stylesheet/` into a preview web view built by the app's own constructor,
//! reads the laid-out page with `MEASURE_SCRIPT`, and asserts that `check` finds no violation of
//! specs/markdown-stylesheet.md in it, its colours included: each coloured element in the colour
//! the root style carries for it, or in the theme's palette when the root carries none. Each page
//! is measured with the active range's page logic, `ACTIVE_RANGE_SCRIPT`, installed and nothing
//! active, so the rules hold on a page that can edit in place before any unit is active. One test
//! loads every fixture of the directory with no colour on the root, and DG1 and DG2 load the
//! colours fixture under given root colours. DG3 runs wolf-core's swap check there instead, which
//! times the page logic's `swap()` of two bodies and judges the ratio of their times
//! (specs/markdown-stylesheet.md#selector-cost). DG4 to DG6 run wolf-core's parts checks
//! (specs/markdown-stylesheet.md#parts) on the same page: DG4 parses the body of every fixture of
//! wolf-core's stylesheet, active-range and parts directories with its parts and with none, DG5
//! lays out the long document with its parts and with none, and DG6 times changes near its top
//! against a layout of the whole body. DG7 and DG8 run wolf-core's call checks there
//! (specs/edit-in-place-page.md#active-range): DG7 times each call of the page logic in the long
//! document against a tenth of it, and DG8 a `swap()` after the calls that could leave a live
//! range against one before them. DG9 reads the cell across a `present()` and a root style, DG10
//! loads every stylesheet fixture with the cell's probe in place, and DG11 reads a painted
//! range's colour from the view's own snapshot. PG1 to PG6 and PG8 run wolf-core's patch checks
//! there (specs/edit-in-place-page.md#the-patch), each group of cases played by `patch()` and by
//! `swap()` and the cost check timing one against the other in the long document, and PG7 reads
//! a patched page's painted ranges from the snapshot.
//!
//! No app runs. Each fixture runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`measure_page_payload`], which builds the view, loads the fixture's page as
//! `preview_page` composes it, runs the script its test gives it, and writes the JSON the script
//! answers into the cage's runtime directory; the test then judges that JSON against the
//! fixture's expectations, its top-level blocks included. Nothing is OCRed, and only DG11 asks the
//! payload for a snapshot, which the view itself takes once the script has answered. The
//! `preview_active_range` tests run their scenarios through the same payload, by
//! [`fixture_page`] and [`cage_reading`].

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_core::markdown::{call_metrics, part_metrics, patch_metrics, swap_metrics};
use wolf_core::markdown::{preview_page, render_body, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_core::{PreviewColours, Rgb};
use wolf_gnome::editor_inset::{ColumnCap, EDITOR_PADDING_PX};
use wolf_gnome::preview_width::root_style;

use super::*;

/// The scenario every DOM test runs in its cage: this binary, on its payload alone.
const DOM_SCENARIO: &str = r#"set -eu
exec "$DOM_BIN" --exact preview_dom::measure_page_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the page file the payload loads; unset, the payload does nothing.
const DOM_PAGE_ENV: &str = "WOLF_DOM_PAGE";

/// The variable holding the base URI the payload loads the page under.
const DOM_BASE_ENV: &str = "WOLF_DOM_BASE";

/// The variable naming the file the payload writes the script's JSON to.
const DOM_OUT_ENV: &str = "WOLF_DOM_OUT";

/// The variable naming the file holding the script the payload runs, as the body of an async
/// function, once the page has loaded.
const DOM_SCRIPT_ENV: &str = "WOLF_DOM_SCRIPT";

/// The variable naming the PNG file the payload saves the view's snapshot of its visible region
/// to, once the script has answered; unset, the payload takes none.
const DOM_SNAPSHOT_ENV: &str = "WOLF_DOM_SNAPSHOT";

/// The page file's name in the cage's runtime directory.
const DOM_PAGE_NAME: &str = "wolf_gnome_dom_page.html";

/// The JSON file's name in the cage's runtime directory.
const DOM_OUT_NAME: &str = "wolf_gnome_dom_metrics.json";

/// The script file's name in the cage's runtime directory.
const DOM_SCRIPT_NAME: &str = "wolf_gnome_dom_script.js";

/// The snapshot's name in the cage's runtime directory.
const DOM_SNAPSHOT_NAME: &str = "wolf_gnome_dom_snapshot.png";

/// How long the payload waits for the page to load and the script to answer. The page's faces
/// are inline `data:` URIs, so nothing waits on a network; widen it, never tighten it, when a
/// loaded host misses it.
const DOM_DEADLINE: Duration = Duration::from_secs(60);

/// How often the payload's main loop wakes while it waits, so a load that never finishes still
/// reaches [`DOM_DEADLINE`].
const DOM_TICK: Duration = Duration::from_millis(100);

/// The page's colours DG1 puts on the root, each distinct from every other and from both
/// palettes' colours, so an element that ignores its property shows another colour.
const FULL: PreviewColours = PreviewColours {
    text: rgb(0xe0, 0xe2, 0xea),
    background: rgb(0x14, 0x16, 0x1b),
    headings: [
        rgb(0xf1, 0x01, 0x01),
        rgb(0xf2, 0x02, 0x02),
        rgb(0xf3, 0x03, 0x03),
        rgb(0xf4, 0x04, 0x04),
        rgb(0xf5, 0x05, 0x05),
        rgb(0xf6, 0x06, 0x06),
    ],
    link: rgb(0x4a, 0x70, 0x01),
    link_underlined: false,
    code_text: rgb(0x6d, 0xce, 0x01),
    code_background: rgb(0x2d, 0x2e, 0x01),
    block_background: rgb(0x25, 0x25, 0x01),
    quote: rgb(0xff, 0xde, 0x01),
    rule: rgb(0x7f, 0x7f, 0x8c),
    header_background: rgb(0xc2, 0xbf, 0xa5),
    search_text: rgb(0x5a, 0x5a, 0x03),
    search_background: rgb(0x1a, 0x1a, 0x03),
    dark: true,
};

/// An [`Rgb`] of three channels.
const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// The payload each DOM test and active-range test runs inside its cage: loads the page
/// `WOLF_DOM_PAGE` names under the base URI `WOLF_DOM_BASE` into a view from
/// `wolf_gnome::pane_view::new_preview_view`, in a presented window, runs the script the file
/// `WOLF_DOM_SCRIPT` names once the load finishes, and writes the string it returns to
/// `WOLF_DOM_OUT`. It panics naming the failed load, the script's error or the deadline.
///
/// It returns at once when `WOLF_DOM_PAGE` is unset, as wolf-core's re-executed payloads do, so
/// a run of the ignored tests outside a DOM test's cage passes it.
#[test]
#[ignore = "the DOM tests' payload, run inside their cage by fixture_failure"]
fn measure_page_payload() {
    const PAYLOAD: &str = "preview_dom::measure_page_payload";
    let Some(page_path) = std::env::var_os(DOM_PAGE_ENV) else {
        return;
    };
    let base = std::env::var(DOM_BASE_ENV).unwrap_or_else(|e| {
        panic!("{PAYLOAD}: {DOM_BASE_ENV} is not set beside {DOM_PAGE_ENV}: {e}")
    });
    let out = std::env::var_os(DOM_OUT_ENV)
        .unwrap_or_else(|| panic!("{PAYLOAD}: {DOM_OUT_ENV} is not set beside {DOM_PAGE_ENV}"));
    let page = std::fs::read_to_string(&page_path).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to read the page {}: {e}",
            Path::new(&page_path).display()
        )
    });
    let script_path = std::env::var_os(DOM_SCRIPT_ENV)
        .unwrap_or_else(|| panic!("{PAYLOAD}: {DOM_SCRIPT_ENV} is not set beside {DOM_PAGE_ENV}"));
    let script = std::fs::read_to_string(&script_path).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to read the script {}: {e}",
            Path::new(&script_path).display()
        )
    });

    gtk::init().unwrap_or_else(|e| panic!("{PAYLOAD}: GTK did not initialise in the cage: {e}"));
    wolf_gnome::app::pin_unset_xft_dpi();
    let view = wolf_gnome::pane_view::new_preview_view();
    let window = gtk::Window::new();
    window.set_child(Some(&view));
    window.present();

    let answer: Rc<RefCell<Option<Result<String, String>>>> = Rc::default();
    let measured = Rc::new(Cell::new(false));
    {
        let answer = Rc::clone(&answer);
        view.connect_load_changed(move |view, event| {
            if event != webkit6::LoadEvent::Finished
                || answer.borrow().is_some()
                || measured.replace(true)
            {
                return;
            }
            let answer = Rc::clone(&answer);
            view.call_async_javascript_function(
                &script,
                None,
                None,
                None,
                gio::Cancellable::NONE,
                move |result| {
                    let read = match result {
                        Ok(value) if value.is_string() => Ok(value.to_str().to_string()),
                        Ok(value) => Err(format!(
                            "the script returned a value that is not a string: {}",
                            value.to_str()
                        )),
                        Err(e) => Err(format!("the script failed: {e}")),
                    };
                    answer.replace(Some(read));
                },
            );
        });
    }
    {
        let answer = Rc::clone(&answer);
        view.connect_load_failed(move |_view, _event, uri, error| {
            answer.replace(Some(Err(format!(
                "the page failed to load at {uri}: {error}"
            ))));
            false
        });
    }
    view.load_html(&page, Some(&base));

    let tick = glib::timeout_add_local(DOM_TICK, || glib::ControlFlow::Continue);
    let context = glib::MainContext::default();
    let deadline = Instant::now() + DOM_DEADLINE;
    while answer.borrow().is_none() && Instant::now() < deadline {
        context.iteration(true);
    }
    tick.remove();

    let read = answer.borrow_mut().take();
    match read {
        Some(Ok(json)) => {
            if let Some(png) = std::env::var_os(DOM_SNAPSHOT_ENV) {
                save_snapshot(PAYLOAD, &view, Path::new(&png), deadline);
            }
            std::fs::write(&out, json).unwrap_or_else(|e| {
                panic!(
                    "{PAYLOAD}: failed to write the metrics to {}: {e}",
                    Path::new(&out).display()
                )
            });
        }
        Some(Err(e)) => panic!("{PAYLOAD}: {e}"),
        None => panic!(
            "{PAYLOAD}: no answer within {DOM_DEADLINE:?}: the page never finished loading, or the \
             script never settled"
        ),
    }
}

/// Saves `view`'s snapshot of its visible region, as WebKitGTK draws it, to `png`, running the
/// main loop until the snapshot is saved; panics, naming `payload`, when it fails or is not saved
/// by `deadline`.
fn save_snapshot(payload: &str, view: &webkit6::WebView, png: &Path, deadline: Instant) {
    let saved: Rc<RefCell<Option<Result<(), String>>>> = Rc::default();
    {
        let saved = Rc::clone(&saved);
        let png = png.to_path_buf();
        view.snapshot(
            webkit6::SnapshotRegion::Visible,
            webkit6::SnapshotOptions::NONE,
            None::<&gio::Cancellable>,
            move |result| {
                let done = match result {
                    Ok(texture) => texture
                        .save_to_png(&png)
                        .map_err(|e| format!("failed to save it to {}: {e}", png.display())),
                    Err(e) => Err(format!("the view took none: {e}")),
                };
                saved.replace(Some(done));
            },
        );
    }
    let tick = glib::timeout_add_local(DOM_TICK, || glib::ControlFlow::Continue);
    let context = glib::MainContext::default();
    while saved.borrow().is_none() && Instant::now() < deadline {
        context.iteration(true);
    }
    tick.remove();
    let done = saved.borrow_mut().take();
    match done {
        Some(Ok(())) => {}
        Some(Err(e)) => panic!("{payload}: the snapshot failed: {e}"),
        None => panic!("{payload}: no snapshot within {DOM_DEADLINE:?}"),
    }
}

/// wolf-core's stylesheet fixtures, the directory every fixture is read from.
fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../wolf-core/tests/testdata/stylesheet")
}

/// The fixture at `source_path` as a preview loads it: its text, the page and the base URI.
///
/// The page is the app's: `preview_page` around `render_body` of the whole fixture, the root
/// style a pane under `cap` gives with `colours`, and the base URI of the fixture's own path, so
/// the content security policy, the inlined faces and the stylesheet are those a preview loads.
pub(crate) fn fixture_page(
    test: &str,
    source_path: &Path,
    cap: ColumnCap,
    colours: Option<&PreviewColours>,
) -> (String, String, String) {
    let source_path = source_path.canonicalize().unwrap_or_else(|e| {
        panic!(
            "{test}: the fixture {} does not resolve: {e}",
            source_path.display()
        )
    });
    let text = std::fs::read_to_string(&source_path).unwrap_or_else(|e| {
        panic!(
            "{test}: failed to read the fixture {}: {e}",
            source_path.display()
        )
    });
    let source_str = source_path
        .to_str()
        .unwrap_or_else(|| panic!("{test}: {} is not UTF-8", source_path.display()));
    let base = base_uri_for(source_str)
        .unwrap_or_else(|| panic!("{test}: {source_str} gives no preview base URI"));
    let page = preview_page(
        PreviewTheme::Default,
        &render_body(&text, &[]),
        &root_style(cap, EDITOR_PADDING_PX, colours),
    );
    (text, page, base)
}

/// Loads `page` under `base` in a cage of its own through [`measure_page_payload`], runs
/// `script` there once the page has loaded, and returns the string the script answered. `what`
/// names the page in a failure. A cage that fails or writes no answer panics.
///
/// The cage's slot is taken here and freed on return, so a caller holds none between pages.
pub(crate) fn cage_reading(test: &str, what: &str, page: &str, base: &str, script: &str) -> String {
    cage_run(test, what, page, base, script, false).0
}

/// [`cage_reading`], with the payload also saving the view's snapshot of its visible region once
/// the script has answered: the script's string and the snapshot's PNG bytes.
fn cage_reading_with_snapshot(
    test: &str,
    what: &str,
    page: &str,
    base: &str,
    script: &str,
) -> (String, Vec<u8>) {
    let (reading, png) = cage_run(test, what, page, base, script, true);
    let png = png.unwrap_or_else(|| panic!("{test}: the payload saved no snapshot of {what}"));
    (reading, png)
}

/// Runs the payload as [`cage_reading`] documents it and, with `snapshot`, has it save the view's
/// snapshot, whose bytes it reads before the cage's runtime directory goes.
fn cage_run(
    test: &str,
    what: &str,
    page: &str,
    base: &str,
    script: &str,
    snapshot: bool,
) -> (String, Option<Vec<u8>>) {
    let runtime_dir = require_smoke_env();
    let png = runtime_dir.join(DOM_SNAPSHOT_NAME);
    clear_evidence(&png, test);
    let page_path = runtime_dir.join(DOM_PAGE_NAME);
    std::fs::write(&page_path, page)
        .unwrap_or_else(|e| panic!("{test}: failed to write {}: {e}", page_path.display()));
    let script_path = runtime_dir.join(DOM_SCRIPT_NAME);
    std::fs::write(&script_path, script)
        .unwrap_or_else(|e| panic!("{test}: failed to write {}: {e}", script_path.display()));
    let out = runtime_dir.join(DOM_OUT_NAME);
    clear_evidence(&out, test);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{test}: this test binary's own path is unknown: {e}"));

    let mut command = cage_command(DOM_SCENARIO, &make_temp_cwd(), &runtime_dir);
    command
        .env("DOM_BIN", &exe)
        .env(DOM_PAGE_ENV, &page_path)
        .env(DOM_BASE_ENV, base)
        .env(DOM_SCRIPT_ENV, &script_path)
        .env(DOM_OUT_ENV, &out);
    if snapshot {
        command.env(DOM_SNAPSHOT_ENV, &png);
    }
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the DOM payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the DOM payload on {what} exited {status}. A 101 is the payload \
         panicking, and its message in the cage log names a failed load, a script error or the \
         deadline; any other code is the cage, its bus or the scenario failing before or around \
         the payload."
    );
    assert!(
        out.exists(),
        "{test}: the cage exited 0 but the payload wrote no answer for {what} to {}: its \
         `--exact` name matched no test, so nothing loaded the page.",
        out.display()
    );
    let reading = std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", out.display()));
    let saved = snapshot.then(|| {
        std::fs::read(&png).unwrap_or_else(|e| {
            panic!(
                "{test}: the payload answered for {what} but its snapshot {} reads nothing: {e}",
                png.display()
            )
        })
    });
    (reading, saved)
}

/// Loads `fixture`'s page in its own cage through [`cage_reading`], measures it with
/// `MEASURE_SCRIPT` after installing `ACTIVE_RANGE_SCRIPT` with nothing active, and returns why
/// `check` does not pass the metrics, if it does not: its violations, judging each element's
/// colour against `colours` on the root, or against the theme's palette when it is `None`, or
/// the error that left it judging nothing, with the metrics.
///
/// `prefix` runs between the two scripts. When it returns `{"probePremise": why}` in place of the
/// metrics, that `why` is the failure.
fn fixture_failure(
    test: &str,
    fixture: &str,
    colours: Option<&PreviewColours>,
    prefix: &str,
) -> Option<String> {
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
    let (text, page, base) = fixture_page(test, &source_path, ColumnCap::uncapped(1.0), colours);
    let parsed = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("{test}: {fixture}.markdown does not parse: {e}"));
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{prefix}{MEASURE_SCRIPT}");
    let metrics = cage_reading(test, &format!("{fixture}.markdown"), &page, &base, &script);
    let premise = serde_json::from_str::<serde_json::Value>(&metrics)
        .ok()
        .and_then(|v| v["probePremise"].as_str().map(str::to_owned));
    if let Some(why) = premise {
        return Some(format!("{fixture}.markdown: premise: {why}"));
    }
    let violations = match check(&parsed, &metrics) {
        Ok(violations) => violations,
        Err(e) => {
            return Some(format!(
                "{fixture}.markdown: check could not judge the payload's metrics: {e}\n{metrics}"
            ))
        }
    };

    let readings: serde_json::Value = serde_json::from_str(&metrics)
        .unwrap_or_else(|e| panic!("{test}: the metrics check took are not JSON: {e}"));
    let used: Vec<String> = readings["used"]
        .as_array()
        .map(|faces| {
            faces
                .iter()
                .map(|f| {
                    let field = |key: &str| f[key].as_str().unwrap_or("?").to_string();
                    format!("{} {}", field("family"), field("style"))
                })
                .collect()
        })
        .unwrap_or_default();
    eprintln!(
        "{test} {fixture} readings: {} block(s); scheme {}; body background {}, colour {}; used \
         faces {used:?}; {} violation(s)",
        readings["blocks"].as_array().map_or(0, Vec::len),
        readings["scheme"],
        readings["body"]["background"],
        readings["body"]["color"],
        violations.len()
    );
    if violations.is_empty() {
        return None;
    }
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    Some(format!(
        "WebKitGTK's layout of {fixture}.markdown breaks the stylesheet's rules, each line a \
         rule's anchor, the block and what it read against what the rule wants:\n{}",
        listed.join("\n")
    ))
}

/// Every fixture of wolf-core's stylesheet directory, each in a cage of its own with no colour
/// on the root, keeps every rule: so a new fixture is loaded with no test written for it, and
/// the colours fixture keeps the theme's palette, as before Neovim reports any colour.
#[test]
fn stylesheet_fixtures_hold_in_the_dom_under_cage() {
    assert_every_fixture_holds("stylesheet_fixtures_hold_in_the_dom_under_cage", "");
}

/// Loads every fixture of wolf-core's stylesheet directory through [`fixture_failure`] with
/// `prefix`, each in a cage of its own with no colour on the root, and asserts none fails.
fn assert_every_fixture_holds(test: &str, prefix: &str) {
    let dir = fixture_dir();
    let mut stems: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{test}: failed to list {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", dir.display()))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("{test}: {} has no UTF-8 stem", path.display()))
                .to_string()
        })
        .collect();
    stems.sort();
    assert!(
        !stems.is_empty(),
        "{test}: premise: {} holds no `.markdown` fixture, so this test would load none",
        dir.display()
    );

    let failures: Vec<String> = stems
        .iter()
        .filter_map(|stem| fixture_failure(test, stem, None, prefix))
        .collect();
    assert!(
        failures.is_empty(),
        "{test}: {} of the {} fixture(s) {stems:?} fail in WebKitGTK:\n\n{}",
        failures.len(),
        stems.len(),
        failures.join("\n\n")
    );
}

/// DG1. A page whose root carries a colour for every element paints each element in its own.
#[test]
fn stylesheet_colours_hold_in_the_dom_under_cage() {
    const TEST: &str = "stylesheet_colours_hold_in_the_dom_under_cage";
    let failure = fixture_failure(TEST, "colours", Some(&FULL), "");
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}

/// DG2. A link in no colour of its own, `Normal`'s, is underlined.
#[test]
fn stylesheet_link_without_a_colour_is_underlined_under_cage() {
    const TEST: &str = "stylesheet_link_without_a_colour_is_underlined_under_cage";
    let underlined = PreviewColours {
        link_underlined: true,
        ..FULL
    };
    let failure = fixture_failure(TEST, "colours", Some(&underlined), "");
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}

/// DG3. A swap of a body four times another's size takes at most `RATIO_BOUND` times as long in
/// WebKitGTK, every sheet core embeds loaded: no rule of them makes a change to the body's
/// children cost time in proportion to their count.
#[test]
fn a_swap_costs_in_proportion_to_its_body_under_cage() {
    const TEST: &str = "a_swap_costs_in_proportion_to_its_body_under_cage";
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(TEST, &source_path, ColumnCap::uncapped(1.0), None);
    let reading = cage_reading(
        TEST,
        "paragraphs.markdown",
        &page,
        &base,
        &swap_metrics::script(),
    );
    let judged = swap_metrics::check(&reading);
    let line = judged.as_ref().unwrap_or_else(|line| line);
    writeln!(std::io::stderr(), "{TEST} readings: {line}")
        .unwrap_or_else(|e| panic!("{TEST}: failed to write the readings to stderr: {e}"));
    if let Err(line) = judged {
        panic!("{TEST}: WebKitGTK's swaps break the swap check: {line}");
    }
}

/// Runs `script`, one of wolf-core's parts checks' scripts, on the `paragraphs.markdown` page in
/// a cage of its own, writes the line `check` judges the reading with to stderr as
/// `{test} readings: {line}`, and panics with it when `check` fails the reading.
fn assert_parts_check(test: &str, script: &str, check: fn(&str) -> Result<String, String>) {
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(test, &source_path, ColumnCap::uncapped(1.0), None);
    let reading = cage_reading(test, "paragraphs.markdown", &page, &base, script);
    let judged = check(&reading);
    let line = judged.as_ref().unwrap_or_else(|line| line);
    writeln!(std::io::stderr(), "{test} readings: {line}")
        .unwrap_or_else(|e| panic!("{test}: failed to write the readings to stderr: {e}"));
    if let Err(line) = judged {
        panic!(
            "{test}: WebKitGTK's page breaks the parts' rules, \
             specs/markdown-stylesheet.md#parts: {line}"
        );
    }
}

/// DG4. The body of every fixture of wolf-core's stylesheet, active-range and parts directories,
/// parsed in WebKitGTK with each part replaced by its children, is the tree of the same body with
/// no part, and its parts stand among the body's children alone.
#[test]
fn a_bodys_parts_nest_its_markup_as_none_do_under_cage() {
    const TEST: &str = "a_bodys_parts_nest_its_markup_as_none_do_under_cage";
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wolf-core/tests/testdata");
    let mut named: Vec<(String, String)> = Vec::new();
    for dir in ["stylesheet", "active-range", "parts"] {
        let path = testdata.join(dir);
        let before = named.len();
        for entry in std::fs::read_dir(&path)
            .unwrap_or_else(|e| panic!("{TEST}: failed to list {}: {e}", path.display()))
        {
            let file = entry
                .unwrap_or_else(|e| panic!("{TEST}: failed to read {}: {e}", path.display()))
                .path();
            if file.extension().is_none_or(|ext| ext != "markdown") {
                continue;
            }
            let stem = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("{TEST}: {} has no UTF-8 stem", file.display()));
            let text = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("{TEST}: failed to read {}: {e}", file.display()));
            named.push((format!("{dir}/{stem}"), text));
        }
        assert!(
            named.len() > before,
            "{TEST}: premise: {} holds no `.markdown` fixture, so the tree check would judge \
             none of its markup",
            path.display()
        );
    }
    named.sort();
    let sources: Vec<(&str, &str)> = named
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    assert_parts_check(
        TEST,
        &part_metrics::tree_script(&sources),
        part_metrics::tree_check,
    );
}

/// DG5. The long document's page in WebKitGTK is as tall with its parts as with each part
/// replaced by its children, and every element that carries a `data-wolf-unit` keeps its box.
#[test]
fn the_long_document_lays_out_with_parts_as_with_none_under_cage() {
    const TEST: &str = "the_long_document_lays_out_with_parts_as_with_none_under_cage";
    assert_parts_check(
        TEST,
        &part_metrics::layout_script(),
        part_metrics::layout_check,
    );
}

/// DG6. In WebKitGTK a spacer near the long document's top that loses a row, a paragraph there
/// hidden, and the body's child that holds it replaced by a parse of itself each cost at most
/// `FRACTION` of a layout of the whole body.
#[test]
fn a_change_near_the_top_costs_a_fraction_of_a_layout_under_cage() {
    const TEST: &str = "a_change_near_the_top_costs_a_fraction_of_a_layout_under_cage";
    assert_parts_check(TEST, &part_metrics::cost_script(), part_metrics::cost_check);
}

/// Runs `script`, one of wolf-core's call checks' scripts, on the `paragraphs.markdown` page in a
/// cage of its own, writes the line `check` judges the reading with to stderr as
/// `{test} readings: {line}`, and panics with it when `check` fails the reading.
fn assert_call_check(test: &str, script: &str, check: fn(&str) -> Result<String, String>) {
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(test, &source_path, ColumnCap::uncapped(1.0), None);
    let reading = cage_reading(test, "paragraphs.markdown", &page, &base, script);
    let judged = check(&reading);
    let line = judged.as_ref().unwrap_or_else(|line| line);
    writeln!(std::io::stderr(), "{test} readings: {line}")
        .unwrap_or_else(|e| panic!("{test}: failed to write the readings to stderr: {e}"));
    if let Err(line) = judged {
        panic!("{test}: WebKitGTK's page logic breaks the call check: {line}");
    }
}

/// DG7. In WebKitGTK each call `call_metrics::BOUNDS` names takes at most its bound times as long
/// in the long document as in the long document of a tenth of its lines: no call but `swap()`
/// does work in proportion to the document's length.
#[test]
fn page_calls_cost_alike_in_a_long_document_under_cage() {
    const TEST: &str = "page_calls_cost_alike_in_a_long_document_under_cage";
    assert_call_check(TEST, &call_metrics::cost_script(), call_metrics::cost_check);
}

/// DG8. In WebKitGTK a `swap()` of the long document's body after a hundred `view()` calls,
/// after a `hit()` and after a paint of thousands of ranges takes at most `SWAP_BOUND` times one
/// before them: no call leaves a live range behind it.
#[test]
fn a_swap_after_the_calls_costs_what_one_before_does_under_cage() {
    const TEST: &str = "a_swap_after_the_calls_costs_what_one_before_does_under_cage";
    assert_call_check(TEST, &call_metrics::swap_script(), call_metrics::swap_check);
}

/// What DG9 runs after `ACTIVE_RANGE_SCRIPT`: `metrics()` once the faces have loaded, after a
/// `present()` of the first paragraph with no cursor, under a root `letter-spacing` of 2px, the
/// cell of a presentation of the same range drawn whole under it, and `metrics()` once the
/// property is gone.
const CELL_SCRIPT: &str = r#"const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
const m1 = W.metrics();
const [first, last] = document.querySelector('p[data-wolf-unit]').getAttribute('data-wolf-unit')
  .split(' ')[0].split('-').map(Number);
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const presentation = (rows, whole) => ({
  frame: { version: 1, first, last, rows, anchor: 0, act: 1,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole,
    land: { seq: 0, row: null } },
  lines: Array.from({ length: rows }, (_, k) => [run('row ' + k)]),
  cursor: null,
  focused: true,
});
W.present(presentation(2, false), window.scrollY);
const m2 = W.metrics();
document.documentElement.style.setProperty('letter-spacing', '2px');
const m3 = W.metrics();
W.present(presentation(12, true), window.scrollY);
const whole = W.cell(0, 0);
document.documentElement.style.removeProperty('letter-spacing');
const m4 = W.metrics();
return JSON.stringify({ m1, m2, m3, whole, m4 });
"#;

/// DG9. In WebKitGTK `metrics()` answers the same cell before and after a `present()`, a cell
/// 2 px wider under a root `letter-spacing` of 2px, and the first cell again once it is gone, and
/// a presentation drawn whole under it draws with the wider cell: the page measures the cell at
/// each call and keeps none (specs/edit-in-place-page.md#the-cell).
#[test]
fn the_cell_holds_across_a_present_and_follows_the_root_style_under_cage() {
    const TEST: &str = "the_cell_holds_across_a_present_and_follows_the_root_style_under_cage";
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(TEST, &source_path, ColumnCap::uncapped(1.0), None);
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{CELL_SCRIPT}");
    let reading = cage_reading(TEST, "paragraphs.markdown", &page, &base, &script);
    writeln!(std::io::stderr(), "{TEST} readings: {reading}")
        .unwrap_or_else(|e| panic!("{TEST}: failed to write the readings to stderr: {e}"));
    let cells: serde_json::Value = serde_json::from_str(&reading)
        .unwrap_or_else(|e| panic!("{TEST}: the script's answer is not JSON: {e}: {reading}"));
    let width = |key: &str| cells[key]["width"].as_f64();
    let Some(w1) = width("m1").filter(|w| *w > 0.0) else {
        panic!(
            "{TEST}: premise: metrics() must answer a cell of some width once the faces have \
             loaded: m1 reads {}",
            cells["m1"]
        );
    };
    assert_eq!(
        cells["m2"], cells["m1"],
        "{TEST}: metrics() after a present() must answer the cell it answered before, left m2 \
         after it, right m1 before it: a cell that differs is a measurement the present() changed"
    );
    let w3 = width("m3").unwrap_or(f64::NAN);
    assert!(
        (w3 - (w1 + 2.0)).abs() < 0.01,
        "{TEST}: metrics() under a root letter-spacing of 2px must answer a cell 2 px wider than \
         {w1}, the cell before it: it reads {w3}. {w1} again is a cell the page kept and did not \
         measure again; NaN is no cell"
    );
    let drawn = width("whole").unwrap_or(f64::NAN);
    assert!(
        (drawn - w3).abs() < 0.01,
        "{TEST}: a presentation drawn whole under the root letter-spacing must draw with {w3}, the \
         cell metrics() answers under it: cell(0, 0) reads {drawn} wide. {w1} is the cell of the \
         presentation before the turn; NaN is no cell drawn"
    );
    assert_eq!(
        cells["m4"], cells["m1"],
        "{TEST}: metrics() once the root letter-spacing is gone must answer the first cell again, \
         left m4, right m1"
    );
}

/// What DG10 runs between `ACTIVE_RANGE_SCRIPT` and `MEASURE_SCRIPT`: `metrics()` once, and in
/// place of the metrics `{"probePremise": why}` when no `pre > code` stands in the key's span
/// after it, or when the body's height changed across it.
const PROBE_PREFIX: &str = r#"const probeHeightBefore = document.body.getBoundingClientRect().height;
window.__wolfInPlace.metrics();
await document.fonts.ready;
const probeHeightAfter = document.body.getBoundingClientRect().height;
if (document.body.firstChild.querySelector('pre > code') === null) {
  return JSON.stringify({ probePremise: "no `pre > code` stands in the key's span after " +
    "metrics(), so the cell's probe is not in place" });
}
if (probeHeightAfter !== probeHeightBefore) {
  return JSON.stringify({ probePremise: 'the body is ' + probeHeightAfter + ' px tall with ' +
    "the cell's probe in place, against " + probeHeightBefore + ' px before metrics()' });
}
"#;

/// DG10. In WebKitGTK every stylesheet fixture keeps every rule with the cell's probe in place
/// in the key's span after `metrics()`, and its body is as tall as before the probe: the probe
/// lays out nothing, and its `pre`, the page's first, takes the colours the sheets give every
/// `pre` (specs/edit-in-place-page.md#the-cell).
#[test]
fn stylesheet_fixtures_hold_with_the_cells_probe_under_cage() {
    assert_every_fixture_holds(
        "stylesheet_fixtures_hold_with_the_cells_probe_under_cage",
        PROBE_PREFIX,
    );
}

/// What DG11 runs after `ACTIVE_RANGE_SCRIPT`: with the search colours `#ff00ff` on the root, it
/// presents the second paragraph with no cursor, paints the first nine bytes of the first
/// paragraph's unit, waits two frames, and answers the viewport box and text of the first nine
/// characters of the first and third paragraphs, the registry's texts and the viewport's size.
const PAINT_SCRIPT: &str = r#"const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
document.documentElement.style.setProperty('--wolf-search-bg', '#ff00ff');
document.documentElement.style.setProperty('--wolf-search-fg', '#ff00ff');
const [painted, active, clear] = Array.from(document.querySelectorAll('p[data-wolf-unit]'),
  (el) => {
    const [first, last] = el.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
    return { first, last, el };
  });
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
W.present({
  frame: { version: 1, first: active.first, last: active.last, rows: 1, anchor: 0, act: 1,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false,
    land: { seq: 0, row: null } },
  lines: [[run('raw source')]],
  cursor: null,
  focused: true,
}, window.scrollY);
W.paint(JSON.stringify({ version: 1,
  sets: [{ name: 'wolf-search', ranges: [[painted.first, painted.last, 0, 9]] }] }));
await new Promise((done) => {
  requestAnimationFrame(() => requestAnimationFrame(done));
  setTimeout(done, 1000);
});
// The viewport box of an element's first nine characters, through a range dropped after it.
const firstNine = (el) => {
  const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node && node.data.trim() === '') {
    node = walker.nextNode();
  }
  const range = document.createRange();
  range.setStart(node, 0);
  range.setEnd(node, Math.min(9, node.data.length));
  const b = range.getBoundingClientRect();
  return { text: range.toString(), left: b.left, top: b.top, right: b.right, bottom: b.bottom };
};
const textOf = (r) => {
  const range = document.createRange();
  range.setStart(r.startContainer, r.startOffset);
  range.setEnd(r.endContainer, r.endOffset);
  return range.toString();
};
const highlight = CSS.highlights.get('wolf-search');
return JSON.stringify({
  painted: firstNine(painted.el),
  clear: firstNine(clear.el),
  registry: highlight ? Array.from(highlight, textOf) : [],
  devicePixelRatio: window.devicePixelRatio,
  width: window.innerWidth,
  height: window.innerHeight,
});
"#;

/// How far from `#ff00ff` a channel of a pixel DG11 counts as the painted colour may read.
const PAINT_TOLERANCE: u8 = 8;

/// A view's snapshot as [`cage_reading_with_snapshot`] saves it, decoded to its pixels.
struct Snapshot {
    data: Vec<u8>,
    width: i32,
    height: i32,
    stride: usize,
}

/// Decodes `png`, a view's snapshot, panicking as `test`'s premise when cairo reads it in a
/// format that does not hold a pixel in four bytes.
fn decode_snapshot(test: &str, png: &[u8]) -> Snapshot {
    let mut surface = ImageSurface::create_from_png(&mut std::io::Cursor::new(png))
        .unwrap_or_else(|e| panic!("{test}: cairo could not decode the view's snapshot: {e}"));
    let format = surface.format();
    assert!(
        matches!(format, Format::ARgb32 | Format::Rgb24),
        "{test}: premise: the snapshot decoded as {format:?}, and only ARgb32 and Rgb24 hold a \
         pixel in four bytes, blue, green, red and alpha or padding"
    );
    let (width, height) = (surface.width(), surface.height());
    let stride = usize::try_from(surface.stride())
        .unwrap_or_else(|e| panic!("{test}: the snapshot has a negative stride ({e})"));
    let data = surface
        .data()
        .unwrap_or_else(|e| panic!("{test}: cairo refused to lend the snapshot's pixels ({e})"))
        .to_vec();
    Snapshot {
        data,
        width,
        height,
        stride,
    }
}

/// The snapshot's pixels a CSS px, from `boxes`' viewport `width`, asserting as `test`'s premise
/// that it is the page's `devicePixelRatio`, so a box read in CSS px is aimed at the snapshot.
fn snapshot_scale(test: &str, snapshot: &Snapshot, boxes: &serde_json::Value) -> f64 {
    let width = snapshot.width;
    let viewport = boxes["width"].as_f64().unwrap_or(f64::NAN);
    let scale = f64::from(width) / viewport;
    let ratio = boxes["devicePixelRatio"].as_f64().unwrap_or(f64::NAN);
    assert!(
        (scale - ratio).abs() < 0.05,
        "{test}: premise: the snapshot's {width} px across a viewport of {viewport} CSS px is a \
         scale of {scale}, and the page's devicePixelRatio is {ratio}: a box read in CSS px is \
         aimed at the snapshot only when the two agree"
    );
    scale
}

impl Snapshot {
    /// The pixels within [`PAINT_TOLERANCE`] of `#ff00ff`, and every pixel, of `b`, a viewport box
    /// in CSS px with `left`, `top`, `right` and `bottom`, at `scale` pixels a CSS px.
    fn magenta(&self, b: &serde_json::Value, scale: f64) -> (usize, usize) {
        let edge = |name: &str, round: fn(f64) -> f64| {
            let at = round(b[name].as_f64().unwrap_or(f64::NAN) * scale);
            // A float-to-int cast saturates, and NaN casts to 0, so a missing edge counts nothing.
            at as i32
        };
        let (left, right) = (edge("left", f64::ceil), edge("right", f64::floor));
        let (top, bottom) = (edge("top", f64::ceil), edge("bottom", f64::floor));
        let (mut magenta, mut total) = (0_usize, 0_usize);
        for y in top.max(0)..bottom.min(self.height) {
            for x in left.max(0)..right.min(self.width) {
                let at = usize::try_from(y).unwrap_or(0) * self.stride
                    + usize::try_from(x).unwrap_or(0) * 4;
                let (blue, green, red) = (self.data[at], self.data[at + 1], self.data[at + 2]);
                total += 1;
                if red >= 255 - PAINT_TOLERANCE
                    && green <= PAINT_TOLERANCE
                    && blue >= 255 - PAINT_TOLERANCE
                {
                    magenta += 1;
                }
            }
        }
        (magenta, total)
    }
}

/// DG11. In WebKitGTK a range `paint()` paints draws the search colours: at least a quarter of
/// the pixels of the painted characters' box are the root's `#ff00ff`, read from the view's own
/// snapshot, and none of an unpainted paragraph's box are (specs/edit-in-place-page.md#painting).
///
/// wolf-macos has no pair of it: in `WKWebView` no snapshot draws a highlight registered after
/// the page loads (notes/crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges).
#[test]
fn a_painted_range_draws_its_colours_under_cage() {
    const TEST: &str = "a_painted_range_draws_its_colours_under_cage";
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(TEST, &source_path, ColumnCap::uncapped(1.0), None);
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{PAINT_SCRIPT}");
    let (reading, png) =
        cage_reading_with_snapshot(TEST, "paragraphs.markdown", &page, &base, &script);
    let boxes: serde_json::Value = serde_json::from_str(&reading)
        .unwrap_or_else(|e| panic!("{TEST}: the script's answer is not JSON: {e}: {reading}"));
    let snapshot = decode_snapshot(TEST, &png);
    let (width, height) = (snapshot.width, snapshot.height);
    let scale = snapshot_scale(TEST, &snapshot, &boxes);
    let count = |key: &str| snapshot.magenta(&boxes[key], scale);
    let (painted, painted_total) = count("painted");
    let (clear, clear_total) = count("clear");
    writeln!(
        std::io::stderr(),
        "{TEST} readings: {painted} of {painted_total} #ff00ff pixel(s) in the painted box, \
         {clear} of {clear_total} in the unpainted one, snapshot {width}x{height}: {reading}"
    )
    .unwrap_or_else(|e| panic!("{TEST}: failed to write the readings to stderr: {e}"));
    assert!(
        painted_total > 0 && clear_total > 0,
        "{TEST}: premise: both boxes must lie in the snapshot of {width}x{height} px: the painted \
         box holds {painted_total} pixel(s) and the unpainted one {clear_total}: {reading}"
    );
    assert!(
        painted * 4 >= painted_total,
        "{TEST}: at least a quarter of the painted characters' {painted_total} pixel(s) must be \
         #ff00ff, the search colours on the root: {painted} are. None is a range the registry \
         holds that WebKitGTK does not draw, or one over no text; the registry's texts and both \
         boxes are {reading}"
    );
    assert!(
        clear == 0,
        "{TEST}: none of the unpainted paragraph's {clear_total} pixel(s) may be #ff00ff: {clear} \
         are, so the colour stands where no range was painted: {reading}"
    );
}

/// The file test `test` writes the line of a passing patch check to, under the target directory,
/// since a passing smoke deletes its cage log.
fn patch_readings_path(test: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("patch-readings-{test}.txt"))
}

/// Runs the script of wolf-core's patch check `group` of `patch_metrics::GROUPS`, or of its cost
/// check for `cost`, on the `paragraphs.markdown` page in a cage of its own, writes the line the
/// check judges the reading with to stderr as `{test} readings: {line}`, and to
/// [`patch_readings_path`] when it passes, and panics with it when the check fails the reading.
fn assert_patch_check(test: &str, group: &str) {
    let script = if group == "cost" {
        patch_metrics::cost_script()
    } else {
        patch_metrics::script(group)
    }
    .unwrap_or_else(|| panic!("{test}: premise: wolf-core has no patch script for {group:?}"));
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(test, &source_path, ColumnCap::uncapped(1.0), None);
    let reading = cage_reading(test, "paragraphs.markdown", &page, &base, &script);
    let judged = if group == "cost" {
        patch_metrics::cost_check(&reading)
    } else {
        patch_metrics::check(group, &reading)
    };
    let line = judged.as_ref().unwrap_or_else(|line| line);
    writeln!(std::io::stderr(), "{test} readings: {line}")
        .unwrap_or_else(|e| panic!("{test}: failed to write the readings to stderr: {e}"));
    match judged {
        Ok(line) => {
            let path = patch_readings_path(test);
            std::fs::write(&path, format!("{line}\n"))
                .unwrap_or_else(|e| panic!("{test}: failed to write {}: {e}", path.display()));
        }
        Err(line) => panic!("{test}: WebKitGTK's page logic breaks the patch check: {line}"),
    }
}

/// PG1. In WebKitGTK each edit of `patch_metrics`' `equal` group, with the range in a part the
/// patch replaces, keeps or moves, or none, and with the window shown whole, leaves the page by
/// `patch()` and its present as `swap()` of the newer body and the same present leave it.
#[test]
fn a_patch_leaves_the_page_as_a_swap_does_under_cage() {
    assert_patch_check("a_patch_leaves_the_page_as_a_swap_does_under_cage", "equal");
}

/// PG2. In WebKitGTK a node marked in a part a patch keeps, or keeps and moves, is the same node
/// after the patch, and is another after the swap of the same body.
#[test]
fn a_patch_keeps_the_nodes_of_the_parts_it_keeps_under_cage() {
    assert_patch_check(
        "a_patch_keeps_the_nodes_of_the_parts_it_keeps_under_cage",
        "kept",
    );
}

/// PG3. In WebKitGTK the page refuses, and leaves its body as it was, a patch from another
/// version, one applied twice, one for another count of parts, one to a body whose markup nests
/// a part, and one to a body of which a part carries another key.
#[test]
fn a_page_refuses_a_patch_for_another_body_under_cage() {
    assert_patch_check(
        "a_page_refuses_a_patch_for_another_body_under_cage",
        "refused",
    );
}

/// PG4. In WebKitGTK a block added after the last, one added before the first, the last deleted,
/// and an edit inside a last part the markup leaves open each leave the page by a patch as a
/// swap does, the edge blocks' margins included.
#[test]
fn a_patch_at_either_end_keeps_the_edge_margins_under_cage() {
    assert_patch_check(
        "a_patch_at_either_end_keeps_the_edge_margins_under_cage",
        "edges",
    );
}

/// PG5. In WebKitGTK a run of parts whose raw markup holds a `<frameset>`, a `</body>` or an
/// `<html lang="x">` patches the page as a swap of the whole body parses it.
#[test]
fn a_patched_run_parses_as_the_whole_body_does_under_cage() {
    assert_patch_check(
        "a_patched_run_parses_as_the_whole_body_does_under_cage",
        "parser",
    );
}

/// PG6. In WebKitGTK the ranges `paint()` registers after a patch and its present, in a part the
/// patch replaced, kept or moved, are those it registers after a swap of the same body.
#[test]
fn a_patched_page_paints_as_a_swapped_one_under_cage() {
    assert_patch_check(
        "a_patched_page_paints_as_a_swapped_one_under_cage",
        "painted",
    );
}

/// What PG7 runs after `ACTIVE_RANGE_SCRIPT` and its declarations of `older`, `patch`, `before`,
/// `after`, `from` and `to`: the older body swapped in, its fifth paragraph presented and its
/// second and fourth painted, and then, in one task, the patch, the same present and the paint of
/// the newer body's same paragraphs; it answers, two frames later, the viewport box of the first
/// nine characters of both painted paragraphs, whether each is the node it was, the registry's
/// size and the viewport's.
const PATCH_PAINT_SCRIPT: &str = r#"const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
document.documentElement.style.setProperty('--wolf-search-bg', '#ff00ff');
document.documentElement.style.setProperty('--wolf-search-fg', '#ff00ff');
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const pres = (u, version) => ({
  frame: { version, first: u[0], last: u[1], rows: 1, anchor: 0, act: 1,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false,
    land: { seq: 0, row: null } },
  lines: [[run('raw source')]],
  cursor: null,
  focused: true,
});
const paintOf = (units, version) => JSON.stringify({ version,
  sets: [{ name: 'wolf-search', ranges: units.map((u) => [u[0], u[1], 0, 9]) }] });
const frames = () => new Promise((done) => {
  requestAnimationFrame(() => requestAnimationFrame(done));
  setTimeout(done, 1000);
});
const element = (u) => document.querySelector('p[data-wolf-unit^="' + u[0] + '-' + u[1] + ' "]');
const swapped = W.swap(older, from);
W.present(pres(before[4], from), window.scrollY);
W.paint(paintOf([before[1], before[3]], from));
await frames();
const [second, fourth] = [element(before[1]), element(before[3])];
const y = window.scrollY;
const patched = W.patch(patch);
W.present(pres(after[4], to), y);
W.paint(paintOf([after[1], after[3]], to));
await frames();
// The viewport box of an element's first nine characters, through a range dropped after it.
const firstNine = (el) => {
  const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node && node.data.trim() === '') {
    node = walker.nextNode();
  }
  const range = document.createRange();
  range.setStart(node, 0);
  range.setEnd(node, Math.min(9, node.data.length));
  const b = range.getBoundingClientRect();
  return { text: range.toString(), left: b.left, top: b.top, right: b.right, bottom: b.bottom };
};
const highlight = CSS.highlights.get('wolf-search');
return JSON.stringify({
  swapped,
  patched,
  replaced: firstNine(element(after[1])),
  kept: firstNine(element(after[3])),
  secondSame: element(after[1]) === second,
  fourthSame: element(after[3]) === fourth,
  ranges: highlight ? highlight.size : 0,
  devicePixelRatio: window.devicePixelRatio,
  width: window.innerWidth,
  height: window.innerHeight,
});
"#;

/// PG7. In WebKitGTK the ranges `paint()` paints after a patch draw the search colours both in a
/// part the patch replaced and in one it kept: at least a quarter of the pixels of each painted
/// paragraph's first nine characters are the root's `#ff00ff`, read from the view's own snapshot.
///
/// wolf-macos has no pair of it, as DG11 has none.
#[test]
fn a_patched_page_draws_its_painted_ranges_under_cage() {
    const TEST: &str = "a_patched_page_draws_its_painted_ranges_under_cage";
    let older = "Alpha holds words in the first paragraph.\n\n\
                 Bravo holds words in the second paragraph.\n\n\
                 Charlie holds words in the third paragraph.\n\n\
                 Delta holds words in the fourth paragraph.\n\n\
                 Echo holds words in the fifth paragraph.\n";
    let newer = older.replacen("Bravo holds", "Bravo xholds", 1);
    let edit = patch_metrics::edit(older, &newer);
    let [before, after] = &edit.units;
    assert!(
        !edit.patch.is_null() && before.len() == 5 && after.len() == 5,
        "{TEST}: premise: core must answer a patch between two bodies of five paragraphs, each a \
         unit: the patch is {} and the bodies hold {} and {} unit(s)",
        edit.patch,
        before.len(),
        after.len()
    );
    let declarations = format!(
        "const older = {};\nconst patch = {};\nconst before = {};\nconst after = {};\n\
         const from = {};\nconst to = {};\n",
        serde_json::Value::from(edit.older.clone()),
        edit.patch,
        serde_json::json!(before),
        serde_json::json!(after),
        patch_metrics::FROM,
        patch_metrics::TO
    );
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{declarations}{PATCH_PAINT_SCRIPT}");
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page(TEST, &source_path, ColumnCap::uncapped(1.0), None);
    let (reading, png) =
        cage_reading_with_snapshot(TEST, "paragraphs.markdown", &page, &base, &script);
    let boxes: serde_json::Value = serde_json::from_str(&reading)
        .unwrap_or_else(|e| panic!("{TEST}: the script's answer is not JSON: {e}: {reading}"));
    let snapshot = decode_snapshot(TEST, &png);
    let (width, height) = (snapshot.width, snapshot.height);
    let scale = snapshot_scale(TEST, &snapshot, &boxes);
    let (replaced, replaced_total) = snapshot.magenta(&boxes["replaced"], scale);
    let (kept, kept_total) = snapshot.magenta(&boxes["kept"], scale);
    writeln!(
        std::io::stderr(),
        "{TEST} readings: {replaced} of {replaced_total} #ff00ff pixel(s) in the replaced part's \
         box, {kept} of {kept_total} in the kept part's, snapshot {width}x{height}: {reading}"
    )
    .unwrap_or_else(|e| panic!("{TEST}: failed to write the readings to stderr: {e}"));
    assert!(
        boxes["swapped"] == true
            && boxes["patched"] == true
            && boxes["secondSame"] == false
            && boxes["fourthSame"] == true,
        "{TEST}: premise: the page must take the older body and then the patch, which replaces \
         the second paragraph's part and keeps the fourth's: swapped, patched, whether the second \
         paragraph is the node it was and whether the fourth is read {reading}"
    );
    assert!(
        replaced_total > 0 && kept_total > 0,
        "{TEST}: premise: both boxes must lie in the snapshot of {width}x{height} px: the \
         replaced part's box holds {replaced_total} pixel(s) and the kept part's {kept_total}: \
         {reading}"
    );
    assert!(
        replaced * 4 >= replaced_total && kept * 4 >= kept_total,
        "{TEST}: at least a quarter of each painted paragraph's first nine characters' pixels \
         must be #ff00ff after the patch: the replaced part's box shows {replaced} of \
         {replaced_total} and the kept part's {kept} of {kept_total}. The boxes, the registry's \
         size and the premises are {reading}"
    );
}

/// PG8. In WebKitGTK the page takes `patch()` of one paragraph near the long document's top with
/// its present and a layout, the same with the lines of every later part moved, and the first
/// with a string of thousands of ranges painted again, and each takes at most
/// `patch_metrics::FRACTION` of `swap()` of the same newer body with the same present, paint and
/// layout.
#[test]
fn a_patch_costs_a_fraction_of_a_swap_under_cage() {
    assert_patch_check("a_patch_costs_a_fraction_of_a_swap_under_cage", "cost");
}
