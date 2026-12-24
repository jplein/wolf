//! The preview stylesheet's DOM tests: each loads a fixture of wolf-core's
//! `tests/testdata/stylesheet/` into a preview web view built by the app's own constructor,
//! reads the laid-out page with `MEASURE_SCRIPT`, and asserts that `check` finds no violation of
//! specs/markdown-stylesheet.md in it, its colours included: each coloured element in the colour
//! the root style carries for it, or in the theme's palette when the root carries none. Each
//! fixture's page renders in the theme its expectation block names, Traditional, Modern or
//! Manuscript. One test loads every fixture of the directory with no colour and no editor cell on
//! the root, DG1 and DG2 load the colours fixture under given root colours, and DG3 loads the
//! Manuscript fixture with editor cells of its own on the root.
//!
//! No app runs. Each fixture runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`measure_page_payload`], which builds the view, loads the fixture's page as
//! `preview_page` composes it, and writes the script's JSON into the cage's runtime directory;
//! the test then judges that JSON against the fixture's expectations, its top-level blocks
//! included. Nothing is captured or OCRed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_core::markdown::{preview_page, render_body};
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

/// The page file's name in the cage's runtime directory.
const DOM_PAGE_NAME: &str = "wolf_gnome_dom_page.html";

/// The JSON file's name in the cage's runtime directory.
const DOM_OUT_NAME: &str = "wolf_gnome_dom_metrics.json";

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
    dark: true,
};

/// The editor's cells DG3 appends to the root style: a font size and a cell height off
/// Manuscript's defaults, so a page that ignores the root's cells shows the defaults' lines.
const EDITOR_CELLS: &str = ";--wolf-editor-font-size:13px;--wolf-editor-cell-height:21px";

/// An [`Rgb`] of three channels.
const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// The payload each DOM test runs inside its cage: loads the page `WOLF_DOM_PAGE` names under
/// the base URI `WOLF_DOM_BASE` into a view from `wolf_gnome::pane_view::new_preview_view`, in a
/// presented window, runs `MEASURE_SCRIPT` once the load finishes, and writes the JSON it returns
/// to `WOLF_DOM_OUT`. It panics naming the failed load, the script's error or the deadline.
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
                MEASURE_SCRIPT,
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

/// Loads `fixture`'s page in its own cage through [`measure_page_payload`] and returns why
/// `check` does not pass the metrics the payload wrote, if it does not: its violations, judging
/// each element's colour against `colours` on the root, or against the theme's palette when it
/// is `None`, or the error that left it judging nothing, with the metrics. A cage that fails or
/// writes no metrics panics.
///
/// The page is the app's: `preview_page` in the fixture's theme around `render_body` of the
/// whole fixture, the root style an uncapped pane gives with `colours` followed by `root_extra`
/// (`""` for nothing), and the base URI of the fixture's own path, so the content security
/// policy, the inlined faces and the stylesheet are those a preview of that theme loads. The
/// cage's slot is taken here and freed on return, so a caller holds none between fixtures.
fn fixture_failure(
    test: &str,
    fixture: &str,
    colours: Option<&PreviewColours>,
    root_extra: &str,
) -> Option<String> {
    let runtime_dir = require_smoke_env();
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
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
    let parsed = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("{test}: {fixture}.markdown does not parse: {e}"));
    let source_str = source_path
        .to_str()
        .unwrap_or_else(|| panic!("{test}: {} is not UTF-8", source_path.display()));
    let base = base_uri_for(source_str)
        .unwrap_or_else(|| panic!("{test}: {source_str} gives no preview base URI"));
    let root = root_style(ColumnCap::uncapped(1.0), EDITOR_PADDING_PX, colours);
    let page = preview_page(
        parsed.theme(),
        &render_body(parsed.source(), &[]),
        &format!("{root}{root_extra}"),
    );

    let page_path = runtime_dir.join(DOM_PAGE_NAME);
    std::fs::write(&page_path, &page)
        .unwrap_or_else(|e| panic!("{test}: failed to write {}: {e}", page_path.display()));
    let out = runtime_dir.join(DOM_OUT_NAME);
    clear_evidence(&out, test);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{test}: this test binary's own path is unknown: {e}"));

    let status = cage_command(DOM_SCENARIO, &make_temp_cwd(), &runtime_dir)
        .env("DOM_BIN", &exe)
        .env(DOM_PAGE_ENV, &page_path)
        .env(DOM_BASE_ENV, &base)
        .env(DOM_OUT_ENV, &out)
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the DOM payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the DOM payload on {fixture}.markdown exited {status}. A 101 \
         is the payload panicking, and its message in the cage log names a failed load, a script \
         error or the deadline; any other code is the cage, its bus or the scenario failing \
         before or around the payload."
    );
    assert!(
        out.exists(),
        "{test}: the cage exited 0 but the payload wrote no metrics of {fixture}.markdown to {}: \
         its `--exact` name matched no test, so nothing loaded the page.",
        out.display()
    );
    let metrics = std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", out.display()));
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
        .filter_map(|stem| fixture_failure(TEST, stem, None, ""))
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

/// DG3. A Manuscript page whose root carries the editor's cells sets every element at their font
/// size on lines of their cell height, which the check reads from the root.
#[test]
fn stylesheet_manuscript_takes_the_editors_cells_under_cage() {
    const TEST: &str = "stylesheet_manuscript_takes_the_editors_cells_under_cage";
    let failure = fixture_failure(TEST, "manuscript", None, EDITOR_CELLS);
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}
