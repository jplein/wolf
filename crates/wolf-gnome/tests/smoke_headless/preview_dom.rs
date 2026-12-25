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
//! against a layout of the whole body.
//!
//! No app runs. Each fixture runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`measure_page_payload`], which builds the view, loads the fixture's page as
//! `preview_page` composes it, runs the script its test gives it, and writes the JSON the script
//! answers into the cage's runtime directory; the test then judges that JSON against the
//! fixture's expectations, its top-level blocks included. Nothing is captured or OCRed. The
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
use wolf_core::markdown::{part_metrics, swap_metrics};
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

/// The page file's name in the cage's runtime directory.
const DOM_PAGE_NAME: &str = "wolf_gnome_dom_page.html";

/// The JSON file's name in the cage's runtime directory.
const DOM_OUT_NAME: &str = "wolf_gnome_dom_metrics.json";

/// The script file's name in the cage's runtime directory.
const DOM_SCRIPT_NAME: &str = "wolf_gnome_dom_script.js";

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
        Some(Ok(json)) => std::fs::write(&out, json).unwrap_or_else(|e| {
            panic!(
                "{PAYLOAD}: failed to write the metrics to {}: {e}",
                Path::new(&out).display()
            )
        }),
        Some(Err(e)) => panic!("{PAYLOAD}: {e}"),
        None => panic!(
            "{PAYLOAD}: no answer within {DOM_DEADLINE:?}: the page never finished loading, or the \
             script never settled"
        ),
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
    let runtime_dir = require_smoke_env();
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

    let status = cage_command(DOM_SCENARIO, &make_temp_cwd(), &runtime_dir)
        .env("DOM_BIN", &exe)
        .env(DOM_PAGE_ENV, &page_path)
        .env(DOM_BASE_ENV, base)
        .env(DOM_SCRIPT_ENV, &script_path)
        .env(DOM_OUT_ENV, &out)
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
    std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", out.display()))
}

/// Loads `fixture`'s page in its own cage through [`cage_reading`], measures it with
/// `MEASURE_SCRIPT` after installing `ACTIVE_RANGE_SCRIPT` with nothing active, and returns why
/// `check` does not pass the metrics, if it does not: its violations, judging each element's
/// colour against `colours` on the root, or against the theme's palette when it is `None`, or
/// the error that left it judging nothing, with the metrics.
fn fixture_failure(test: &str, fixture: &str, colours: Option<&PreviewColours>) -> Option<String> {
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
    let (text, page, base) = fixture_page(test, &source_path, ColumnCap::uncapped(1.0), colours);
    let parsed = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("{test}: {fixture}.markdown does not parse: {e}"));
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{MEASURE_SCRIPT}");
    let metrics = cage_reading(test, &format!("{fixture}.markdown"), &page, &base, &script);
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
    const TEST: &str = "stylesheet_fixtures_hold_in_the_dom_under_cage";
    let dir = fixture_dir();
    let mut stems: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{TEST}: failed to list {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("{TEST}: failed to read {}: {e}", dir.display()))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("{TEST}: {} has no UTF-8 stem", path.display()))
                .to_string()
        })
        .collect();
    stems.sort();
    assert!(
        !stems.is_empty(),
        "{TEST}: premise: {} holds no `.markdown` fixture, so this test would load none",
        dir.display()
    );

    let failures: Vec<String> = stems
        .iter()
        .filter_map(|stem| fixture_failure(TEST, stem, None))
        .collect();
    assert!(
        failures.is_empty(),
        "{TEST}: {} of the {} fixture(s) {stems:?} fail in WebKitGTK:\n\n{}",
        failures.len(),
        stems.len(),
        failures.join("\n\n")
    );
}

/// DG1. A page whose root carries a colour for every element paints each element in its own.
#[test]
fn stylesheet_colours_hold_in_the_dom_under_cage() {
    const TEST: &str = "stylesheet_colours_hold_in_the_dom_under_cage";
    let failure = fixture_failure(TEST, "colours", Some(&FULL));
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
    let failure = fixture_failure(TEST, "colours", Some(&underlined));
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
