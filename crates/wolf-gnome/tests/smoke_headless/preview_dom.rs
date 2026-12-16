//! The preview stylesheet's DOM tests: each loads one fixture of wolf-core's
//! `tests/testdata/stylesheet/` into a preview web view built by the app's own constructor,
//! reads the laid-out page with `MEASURE_SCRIPT`, and asserts that `check` finds no violation of
//! specs/markdown-stylesheet.md in it, and that the body's background is the `Normal` background
//! the root style carries, or the theme's own when it carries none.
//!
//! No app runs. Each test runs this binary again inside its cage, on the `#[ignore]`d payload
//! [`measure_page_payload`], which builds the view, loads the fixture's page as `preview_page`
//! composes it, and writes the script's JSON into the cage's runtime directory; the test then
//! judges that JSON against the fixture's expectations. Nothing is captured or OCRed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_core::markdown::{preview_page, render_body, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_core::Rgb;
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

/// The body's computed background in the theme's dark palette with no `Normal` background on the
/// root, `#1b1b1b` as WebKitGTK writes it: re-typed from `themes/default.css`, never read from it,
/// so the assertion is no comparison of the stylesheet with itself.
const THEME_DARK_BACKGROUND: &str = "rgb(27, 27, 27)";

/// The same in the light palette, `#f4f4f4`. See [`THEME_DARK_BACKGROUND`].
const THEME_LIGHT_BACKGROUND: &str = "rgb(244, 244, 244)";

/// The `Normal` background [`stylesheet_page_takes_normals_background_under_cage`] puts on the
/// root: Lighthouse's light one, which is neither palette's own.
const NORMAL_BACKGROUND: Rgb = Rgb {
    r: 0xf6,
    g: 0xf6,
    b: 0xf6,
};

/// The payload each DOM test runs inside its cage: loads the page `WOLF_DOM_PAGE` names under
/// the base URI `WOLF_DOM_BASE` into a view from `wolf_gnome::pane_view::new_preview_view`, in a
/// presented window, runs `MEASURE_SCRIPT` once the load finishes, and writes the JSON it returns
/// to `WOLF_DOM_OUT`. It panics naming the failed load, the script's error or the deadline.
///
/// It returns at once when `WOLF_DOM_PAGE` is unset, as wolf-core's re-executed payloads do, so
/// a run of the ignored tests outside a DOM test's cage passes it.
#[test]
#[ignore = "the DOM tests' payload, run inside their cage by assert_fixture_holds"]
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

/// Loads `fixture`'s page in its own cage through [`measure_page_payload`] and asserts that
/// `check` finds no violation in the metrics the payload wrote, and that the body's background is
/// `normal`, or the theme's own for the page's colour scheme when `normal` is `None`.
///
/// The page is the app's: `preview_page` around `render_body` of the whole fixture, the root
/// style an uncapped pane gives with `normal` as its background, and the base URI of the
/// fixture's own path, so the content security policy, the inlined faces and the stylesheet are
/// those a preview loads.
fn assert_fixture_holds(test: &str, fixture: &str, normal: Option<Rgb>) {
    let runtime_dir = require_smoke_env();
    let source_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../wolf-core/tests/testdata/stylesheet")
        .join(format!("{fixture}.markdown"));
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
    let page = preview_page(
        PreviewTheme::Default,
        &render_body(parsed.source(), &[]),
        &root_style(ColumnCap::uncapped(1.0), EDITOR_PADDING_PX, normal),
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
        "{test}: the cage running the DOM payload exited {status}. A 101 is the payload \
         panicking, and its message in the cage log names a failed load, a script error or the \
         deadline; any other code is the cage, its bus or the scenario failing before or around \
         the payload."
    );
    assert!(
        out.exists(),
        "{test}: the cage exited 0 but the payload wrote no metrics to {}: its `--exact` name \
         matched no test, so nothing loaded the page.",
        out.display()
    );
    let metrics = std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", out.display()));
    let violations = check(&parsed, &metrics).unwrap_or_else(|e| {
        panic!("{test}: check could not judge the payload's metrics: {e}\n{metrics}")
    });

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
        "{test} readings: {} block(s); scheme {}; body background {}, colour {}; used faces \
         {used:?}; {} violation(s)",
        readings["blocks"].as_array().map_or(0, Vec::len),
        readings["scheme"],
        readings["body"]["background"],
        readings["body"]["color"],
        violations.len()
    );
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    assert!(
        violations.is_empty(),
        "{test}: WebKitGTK's layout of {fixture}.markdown breaks the stylesheet's rules, each \
         line a rule's anchor, the block and what it read against what the rule wants:\n{}",
        listed.join("\n")
    );

    let background = readings["body"]["background"].as_str().unwrap_or_default();
    let scheme = readings["scheme"].as_str().unwrap_or_default();
    let want = match (normal, scheme) {
        (Some(Rgb { r, g, b }), _) => format!("rgb({r}, {g}, {b})"),
        (None, "dark") => THEME_DARK_BACKGROUND.to_owned(),
        (None, "light") => THEME_LIGHT_BACKGROUND.to_owned(),
        (None, other) => panic!(
            "{test}: the metrics give the colour scheme {other:?}, neither dark nor light, so the \
             theme's own background cannot be chosen: MEASURE_SCRIPT reports no `scheme`"
        ),
    };
    let source = if normal.is_some() {
        "the root style's Normal background, which the theme's body reads as --wolf-normal-bg"
    } else {
        "the theme's own for the page's scheme, as the root carries no Normal background"
    };
    assert_eq!(
        background, want,
        "{test}: the body's background reads {background:?} where it must be {want:?}, {source}. \
         The theme's own colour beside a Normal background means the body does not read the \
         property; `rgba(0, 0, 0, 0)` means its background resolved to nothing."
    );
}

/// Every heading level after a paragraph and after another heading, one line below the block
/// before it, on the grid and in its face.
#[test]
fn stylesheet_headings_hold_in_the_dom_under_cage() {
    assert_fixture_holds(
        "stylesheet_headings_hold_in_the_dom_under_cage",
        "headings",
        None,
    );
}

/// The paragraph rule: indents, closed gaps and kept space after every other block kind, inside
/// a quote and a list item, and across a comment.
#[test]
fn stylesheet_paragraphs_hold_in_the_dom_under_cage() {
    assert_fixture_holds(
        "stylesheet_paragraphs_hold_in_the_dom_under_cage",
        "paragraphs",
        None,
    );
}

/// Scene markers centred on one line, and scene ends closing their gaps across comments.
#[test]
fn stylesheet_scenes_hold_in_the_dom_under_cage() {
    assert_fixture_holds(
        "stylesheet_scenes_hold_in_the_dom_under_cage",
        "scenes",
        None,
    );
}

/// Inline code in paragraphs, headings and a list item grows no line box.
#[test]
fn stylesheet_inline_code_holds_in_the_dom_under_cage() {
    assert_fixture_holds(
        "stylesheet_inline_code_holds_in_the_dom_under_cage",
        "inline-code",
        None,
    );
}

/// Tables and rules keep the grid below them through their compensation.
#[test]
fn stylesheet_borders_hold_in_the_dom_under_cage() {
    assert_fixture_holds(
        "stylesheet_borders_hold_in_the_dom_under_cage",
        "borders",
        None,
    );
}

/// Every bundled face, upright and italic, is used and loaded from its inlined file.
#[test]
fn stylesheet_faces_hold_in_the_dom_under_cage() {
    assert_fixture_holds("stylesheet_faces_hold_in_the_dom_under_cage", "faces", None);
}

/// A page whose root carries a `Normal` background paints its body in it, whichever palette the
/// page renders in.
#[test]
fn stylesheet_page_takes_normals_background_under_cage() {
    assert_fixture_holds(
        "stylesheet_page_takes_normals_background_under_cage",
        "headings",
        Some(NORMAL_BACKGROUND),
    );
}
