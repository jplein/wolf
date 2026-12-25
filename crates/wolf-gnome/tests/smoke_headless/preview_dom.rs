//! The preview stylesheet's DOM tests: each loads a fixture of wolf-core's
//! `tests/testdata/stylesheet/` into a preview web view built by the app's own constructor,
//! reads the laid-out page with `MEASURE_SCRIPT`, and asserts that `check` finds no violation of
//! specs/markdown-stylesheet.md in it, its colours included: each coloured element in the colour
//! the root style carries for it, or in the theme's palette when the root carries none. Each
//! fixture's page renders in the theme its expectation block names, Traditional, Modern or
//! Manuscript. One test loads every fixture of the directory with no colour and no editor cell on
//! the root, DG1 loads the colours fixture under given root colours, and DG3 loads the
//! Manuscript fixture with editor cells of its own on the root. DG4 and DG5 load each link
//! fixture under Lighthouse's link face and under a bold italic undercurl one, and read it with
//! the pointer off its links and again with it over the first.
//!
//! No app runs. Each fixture runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`measure_page_payload`], which builds the view, loads the fixture's page as
//! `preview_page` composes it, and writes the script's JSON into the cage's runtime directory;
//! the test then judges that JSON against the fixture's expectations, its top-level blocks
//! included. Nothing is captured or OCRed.

use std::cell::RefCell;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_core::markdown::{preview_page, render_body};
use wolf_core::preview::link::base_uri_for;
use wolf_core::{LinkFace, PreviewColours, Rgb, UnderlineStyle};
use wolf_gnome::editor_inset::{ColumnCap, EDITOR_PADDING_PX};
use wolf_gnome::preview_width::root_style;

use super::lighthouse::{Background, Lighthouse};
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

/// The variable naming the file the payload writes the script's JSON to with the pointer over
/// the page's first link; unset, the payload drives no pointer.
const DOM_HOVER_ENV: &str = "WOLF_DOM_HOVER";

/// The page file's name in the cage's runtime directory.
const DOM_PAGE_NAME: &str = "wolf_gnome_dom_page.html";

/// The JSON file's name in the cage's runtime directory.
const DOM_OUT_NAME: &str = "wolf_gnome_dom_metrics.json";

/// The name, in the cage's runtime directory, of the JSON read with the pointer over a link.
const DOM_HOVER_NAME: &str = "wolf_gnome_dom_metrics_hovered.json";

/// The pointer helper the payload drives, as the pointer smokes name it.
const POINTER_HELPER: &str = "wolf-pointer-inject";

/// The script that answers the page's first link's centre, in the view's coordinates, as JSON.
const LINK_CENTRE_SCRIPT: &str = "const a = document.querySelector('a');\n\
     if (!a) { return 'null'; }\n\
     const r = a.getBoundingClientRect();\n\
     return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2]);";

/// The script that answers whether the pointer is over the page's first link.
const FIRST_LINK_HOVERED_SCRIPT: &str =
    "return String(document.querySelector('a')?.matches(':hover') ?? false);";

/// How long the payload waits for the page to load and the script to answer. The page's faces
/// are inline `data:` URIs, so nothing waits on a network; widen it, never tighten it, when a
/// loaded host misses it.
const DOM_DEADLINE: Duration = Duration::from_secs(60);

/// How often the payload's main loop wakes while it waits, so a load that never finishes still
/// reaches [`DOM_DEADLINE`].
const DOM_TICK: Duration = Duration::from_millis(100);

/// The page's colours DG1 puts on the root, each distinct from every other and from both
/// palettes' colours, so an element that ignores its property shows another colour, and a link
/// with a background, struck through and with a dotted underline in a colour of its own.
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
    link: LinkFace {
        text: rgb(0x4a, 0x70, 0x01),
        background: Some(rgb(0x4a, 0x70, 0x11)),
        bold: false,
        italic: false,
        underline: UnderlineStyle::Dotted,
        underline_colour: rgb(0x4a, 0x70, 0x21),
        strikethrough: true,
    },
    code_text: rgb(0x6d, 0xce, 0x01),
    code_background: rgb(0x2d, 0x2e, 0x01),
    block_background: rgb(0x25, 0x25, 0x01),
    quote: rgb(0xff, 0xde, 0x01),
    rule: rgb(0x7f, 0x7f, 0x8c),
    header_background: rgb(0xc2, 0xbf, 0xa5),
    dark: true,
};

/// DG5's link face: bold, italic and a wavy underline, in a colour and an underline colour
/// distinct from every other of [`FULL`]'s, with no background or strike.
const BOLD_ITALIC_UNDERCURL: LinkFace = LinkFace {
    text: rgb(0x3c, 0x9a, 0x01),
    background: None,
    bold: true,
    italic: true,
    underline: UnderlineStyle::Wavy,
    underline_colour: rgb(0xb3, 0x2c, 0x02),
    strikethrough: false,
};

/// The link fixtures DG4 and DG5 load: one body in each theme.
const LINK_FIXTURES: [&str; 3] = ["links", "links-modern", "links-manuscript"];

/// The editor's cells DG3 gives the root style: a font size and a cell height off Manuscript's
/// defaults, so a page that ignores the root's cells shows the defaults' lines.
const EDITOR_CELLS: &str = "--wolf-editor-font-size:13px;--wolf-editor-cell-height:21px";

/// An [`Rgb`] of three channels.
const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// The pointer helper, started for the payload's hover leg: its stdin, its acks, the output's
/// extents it reported, and how many commands it has acked.
struct Pointer {
    child: Child,
    commands: ChildStdin,
    acks: BufReader<ChildStdout>,
    extents: (u32, u32),
    sent: u32,
}

impl Pointer {
    /// Starts [`POINTER_HELPER`] and waits for its `ready extents=<W>x<H> …` line. Panics, as a
    /// premise, when it does not start or never reports its extents.
    fn start(payload: &str) -> Self {
        let mut child = std::process::Command::new(POINTER_HELPER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("{payload}: premise: {POINTER_HELPER} did not start: {e}"));
        let commands = child.stdin.take().expect("the helper's stdin is piped");
        let mut acks = BufReader::new(child.stdout.take().expect("the helper's stdout is piped"));
        let mut ready = String::new();
        acks.read_line(&mut ready).unwrap_or_else(|e| {
            panic!("{payload}: premise: failed to read {POINTER_HELPER}'s ready line: {e}")
        });
        let extents = ready
            .strip_prefix("ready extents=")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|size| size.split_once('x'))
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .unwrap_or_else(|| {
                panic!(
                    "{payload}: premise: {POINTER_HELPER}'s first line is {ready:?}, not `ready \
                     extents=<W>x<H> …`"
                )
            });
        Self {
            child,
            commands,
            acks,
            extents,
            sent: 0,
        }
    }

    /// Sends `command` and waits for its `ok <n>`. Panics, as a premise, on any other answer.
    fn send(&mut self, payload: &str, command: &str) {
        writeln!(self.commands, "{command}")
            .and_then(|()| self.commands.flush())
            .unwrap_or_else(|e| panic!("{payload}: premise: failed to send {command:?}: {e}"));
        self.sent += 1;
        let mut ack = String::new();
        self.acks.read_line(&mut ack).unwrap_or_else(|e| {
            panic!("{payload}: premise: failed to read the ack of {command:?}: {e}")
        });
        assert!(
            ack.trim_end() == format!("ok {}", self.sent),
            "{payload}: premise: {POINTER_HELPER} answered {ack:?} to {command:?}, command {}, \
             not its `ok`",
            self.sent
        );
    }

    /// Sends `quit` and waits for the helper to exit.
    fn quit(mut self, payload: &str) {
        self.send(payload, "quit");
        let status = self
            .child
            .wait()
            .unwrap_or_else(|e| panic!("{payload}: failed to wait for {POINTER_HELPER}: {e}"));
        assert!(
            status.success(),
            "{payload}: {POINTER_HELPER} exited {status} after `quit`"
        );
    }
}

/// Runs the main loop until `done` holds or [`DOM_DEADLINE`] passes, and returns whether it held.
fn spin_until(done: impl Fn() -> bool) -> bool {
    let tick = glib::timeout_add_local(DOM_TICK, || glib::ControlFlow::Continue);
    let context = glib::MainContext::default();
    let deadline = Instant::now() + DOM_DEADLINE;
    while !done() && Instant::now() < deadline {
        context.iteration(true);
    }
    tick.remove();
    done()
}

/// Runs `script` in `view` as the body of an async function and returns the string it answers.
/// Panics with `payload` and `what` when it fails, answers anything else, or does not settle
/// within [`DOM_DEADLINE`].
fn run_script(view: &webkit6::WebView, payload: &str, what: &str, script: &str) -> String {
    let answer: Rc<RefCell<Option<Result<String, String>>>> = Rc::default();
    {
        let answer = Rc::clone(&answer);
        view.call_async_javascript_function(
            script,
            None,
            None,
            None,
            gio::Cancellable::NONE,
            move |result| {
                let read = match result {
                    Ok(value) if value.is_string() => Ok(value.to_str().to_string()),
                    Ok(value) => Err(format!(
                        "returned a value that is not a string: {}",
                        value.to_str()
                    )),
                    Err(e) => Err(format!("failed: {e}")),
                };
                answer.replace(Some(read));
            },
        );
    }
    spin_until(|| answer.borrow().is_some());
    let read = answer.borrow_mut().take();
    match read {
        Some(Ok(text)) => text,
        Some(Err(e)) => panic!("{payload}: the script {what} {e}"),
        None => panic!("{payload}: the script {what} did not settle within {DOM_DEADLINE:?}"),
    }
}

/// Writes `json` to `out`, or panics with `payload`.
fn write_reading(payload: &str, out: &std::ffi::OsStr, json: &str) {
    std::fs::write(out, json).unwrap_or_else(|e| {
        panic!(
            "{payload}: failed to write the metrics to {}: {e}",
            Path::new(out).display()
        )
    });
}

/// The `hovered` flag of each link a [`MEASURE_SCRIPT`] reading holds, or a panic naming the
/// reading that is no such JSON.
fn hovered_links(payload: &str, json: &str) -> Vec<bool> {
    let reading: serde_json::Value = serde_json::from_str(json)
        .unwrap_or_else(|e| panic!("{payload}: the metrics are not JSON: {e}"));
    reading["links"]
        .as_array()
        .unwrap_or_else(|| panic!("{payload}: the metrics hold no `links` list: {json}"))
        .iter()
        .map(|link| link["hovered"] == serde_json::Value::Bool(true))
        .collect()
}

/// The payload each DOM test runs inside its cage: loads the page `WOLF_DOM_PAGE` names under
/// the base URI `WOLF_DOM_BASE` into a view from `wolf_gnome::pane_view::new_preview_view`, in a
/// presented window, runs `MEASURE_SCRIPT` once the load finishes, and writes the JSON it returns
/// to `WOLF_DOM_OUT`. It panics naming the failed load, the script's error or the deadline.
///
/// With `WOLF_DOM_HOVER` set it starts [`POINTER_HELPER`] before GTK, so the seat has a pointer
/// when GTK binds it, and parks the pointer at the output's last pixel before that reading,
/// which must find no link under the pointer. It then moves the pointer to the first link's
/// centre, mapped from the page through the view's point in the window and the window's surface
/// transform, since the view sits below the window's titlebar. Once that link matches `:hover`
/// it writes a second reading to `WOLF_DOM_HOVER`. That a motion there makes it match was
/// measured under cage with WebKitGTK; a link that never does panics as a premise.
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
    let hovered_out = std::env::var_os(DOM_HOVER_ENV);
    let page = std::fs::read_to_string(&page_path).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to read the page {}: {e}",
            Path::new(&page_path).display()
        )
    });

    let mut pointer = hovered_out.as_ref().map(|_| Pointer::start(PAYLOAD));
    gtk::init().unwrap_or_else(|e| panic!("{PAYLOAD}: GTK did not initialise in the cage: {e}"));
    wolf_gnome::app::pin_unset_xft_dpi();
    let view = wolf_gnome::pane_view::new_preview_view();
    let window = gtk::Window::new();
    window.set_child(Some(&view));
    window.present();

    let loaded: Rc<RefCell<Option<Result<(), String>>>> = Rc::default();
    {
        let loaded = Rc::clone(&loaded);
        view.connect_load_changed(move |_view, event| {
            if event == webkit6::LoadEvent::Finished && loaded.borrow().is_none() {
                loaded.replace(Some(Ok(())));
            }
        });
    }
    {
        let loaded = Rc::clone(&loaded);
        view.connect_load_failed(move |_view, _event, uri, error| {
            loaded.replace(Some(Err(format!(
                "the page failed to load at {uri}: {error}"
            ))));
            false
        });
    }
    view.load_html(&page, Some(&base));
    spin_until(|| loaded.borrow().is_some());
    let state = loaded.borrow_mut().take();
    match state {
        Some(Ok(())) => {}
        Some(Err(e)) => panic!("{PAYLOAD}: {e}"),
        None => panic!("{PAYLOAD}: the page did not finish loading within {DOM_DEADLINE:?}"),
    }

    if let Some(pointer) = pointer.as_mut() {
        let (w, h) = pointer.extents;
        pointer.send(PAYLOAD, &format!("motion {} {}", w - 1, h - 1));
    }
    let json = run_script(&view, PAYLOAD, "MEASURE_SCRIPT", MEASURE_SCRIPT);
    if pointer.is_some() {
        let hovered = hovered_links(PAYLOAD, &json);
        assert!(
            !hovered.contains(&true),
            "{PAYLOAD}: premise: with the pointer parked at the output's last pixel no link is \
             under it, but the links read hovered {hovered:?}"
        );
    }
    write_reading(PAYLOAD, &out, &json);

    let (Some(mut pointer), Some(hovered_out)) = (pointer, hovered_out) else {
        return;
    };
    let centre = run_script(
        &view,
        PAYLOAD,
        "for the first link's centre",
        LINK_CENTRE_SCRIPT,
    );
    let (x, y): (f64, f64) = serde_json::from_str(&centre).unwrap_or_else(|e| {
        panic!("{PAYLOAD}: premise: the page's first link's centre reads {centre:?}: {e}")
    });
    let in_window = view
        .compute_point(&window, &gtk::graphene::Point::new(x as f32, y as f32))
        .unwrap_or_else(|| panic!("{PAYLOAD}: premise: the view's ({x}, {y}) has no window point"));
    let (dx, dy) = window.surface_transform();
    let output = (f64::from(in_window.x()) + dx, f64::from(in_window.y()) + dy);
    let (w, h) = pointer.extents;
    assert!(
        output.0 >= 0.0 && output.1 >= 0.0 && output.0 < f64::from(w) && output.1 < f64::from(h),
        "{PAYLOAD}: premise: the first link's centre, page ({x}, {y}), maps to output {output:?}, \
         outside the output's {w}x{h}"
    );
    let (ox, oy) = (output.0.round() as u32, output.1.round() as u32);
    pointer.send(PAYLOAD, &format!("motion {ox} {oy}"));
    let deadline = Instant::now() + DOM_DEADLINE;
    let mut over = run_script(&view, PAYLOAD, "for :hover", FIRST_LINK_HOVERED_SCRIPT);
    while over != "true" && Instant::now() < deadline {
        over = run_script(&view, PAYLOAD, "for :hover", FIRST_LINK_HOVERED_SCRIPT);
    }
    assert!(
        over == "true",
        "{PAYLOAD}: premise: with the pointer at output ({ox}, {oy}), the first link's centre at \
         page ({x}, {y}), the link never matched :hover within {DOM_DEADLINE:?}; it last read \
         {over:?}"
    );
    let json = run_script(&view, PAYLOAD, "MEASURE_SCRIPT", MEASURE_SCRIPT);
    write_reading(PAYLOAD, &hovered_out, &json);
    pointer.quit(PAYLOAD);
}

/// wolf-core's stylesheet fixtures, the directory every fixture is read from.
fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../wolf-core/tests/testdata/stylesheet")
}

/// Why `check` does not pass `metrics`, the reading of `fixture` that `when` names, if it does
/// not: its violations, or the error that left it judging nothing, with the metrics.
fn judged(
    test: &str,
    fixture: &str,
    parsed: &Fixture,
    when: &str,
    metrics: &str,
) -> Option<String> {
    let violations = match check(parsed, metrics) {
        Ok(violations) => violations,
        Err(e) => {
            return Some(format!(
                "{fixture}.markdown, {when}: check could not judge the payload's metrics: \
                 {e}\n{metrics}"
            ))
        }
    };

    let readings: serde_json::Value = serde_json::from_str(metrics)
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
        "{test} {fixture} readings, {when}: {} block(s); scheme {}; body background {}, colour \
         {}; used faces {used:?}; links {}; {} violation(s)",
        readings["blocks"].as_array().map_or(0, Vec::len),
        readings["scheme"],
        readings["body"]["background"],
        readings["body"]["color"],
        readings["links"],
        violations.len()
    );
    if violations.is_empty() {
        return None;
    }
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    Some(format!(
        "WebKitGTK's layout of {fixture}.markdown, {when}, breaks the stylesheet's rules, each \
         line a rule's anchor, the block and what it read against what the rule wants:\n{}",
        listed.join("\n")
    ))
}

/// Loads `fixture`'s page in its own cage through [`measure_page_payload`] and returns why
/// `check` does not pass the metrics the payload wrote, if it does not: its violations, judging
/// each element's colour against `colours` on the root, or against the theme's palette when it
/// is `None`, or the error that left it judging nothing, with the metrics. With `hover` it judges
/// the reading with the pointer over the page's first link as well, which must read that link
/// hovered. A cage that fails or writes no metrics panics.
///
/// The page is the app's: `preview_page` in the fixture's theme around `render_body` of the
/// whole fixture, the root style an uncapped pane gives with `cells` (`""` for none) and
/// `colours`, and the base URI of the fixture's own path, so the content security
/// policy, the inlined faces and the stylesheet are those a preview of that theme loads. The
/// cage's slot is taken here and freed on return, so a caller holds none between fixtures.
fn fixture_failure(
    test: &str,
    fixture: &str,
    colours: Option<&PreviewColours>,
    cells: &str,
    hover: bool,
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
    let root = root_style(ColumnCap::uncapped(1.0), EDITOR_PADDING_PX, cells, colours);
    let page = preview_page(parsed.theme(), &render_body(parsed.source(), &[]), &root);

    let page_path = runtime_dir.join(DOM_PAGE_NAME);
    std::fs::write(&page_path, &page)
        .unwrap_or_else(|e| panic!("{test}: failed to write {}: {e}", page_path.display()));
    let out = runtime_dir.join(DOM_OUT_NAME);
    clear_evidence(&out, test);
    let hovered_out = runtime_dir.join(DOM_HOVER_NAME);
    clear_evidence(&hovered_out, test);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{test}: this test binary's own path is unknown: {e}"));

    let mut command = cage_command(DOM_SCENARIO, &make_temp_cwd(), &runtime_dir);
    command
        .env("DOM_BIN", &exe)
        .env(DOM_PAGE_ENV, &page_path)
        .env(DOM_BASE_ENV, &base)
        .env(DOM_OUT_ENV, &out);
    if hover {
        command.env(DOM_HOVER_ENV, &hovered_out);
    }
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the DOM payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the DOM payload on {fixture}.markdown exited {status}. A 101 \
         is the payload panicking, and its message in the cage log names a failed load, a script \
         error, the pointer helper or the deadline; any other code is the cage, its bus or the \
         scenario failing before or around the payload."
    );
    let mut readings = vec![("the pointer off its links", out)];
    if hover {
        readings.push(("the pointer over its first link", hovered_out));
    }
    let mut failures = Vec::new();
    for (i, (when, path)) in readings.into_iter().enumerate() {
        assert!(
            path.exists(),
            "{test}: the cage exited 0 but the payload wrote no metrics of {fixture}.markdown \
             with {when} to {}: its `--exact` name matched no test, so nothing loaded the page, \
             or it drove no pointer.",
            path.display()
        );
        let metrics = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", path.display()));
        if i == 1 {
            let reading: serde_json::Value = serde_json::from_str(&metrics)
                .unwrap_or_else(|e| panic!("{test}: the hovered metrics are not JSON: {e}"));
            assert!(
                reading["links"][0]["hovered"] == serde_json::Value::Bool(true),
                "{test}: {fixture}.markdown's reading with {when} must read that link hovered, \
                 or it judges the page the pointer left alone; its links read {}",
                reading["links"]
            );
        }
        failures.extend(judged(test, fixture, &parsed, when, &metrics));
    }
    if failures.is_empty() {
        None
    } else {
        Some(failures.join("\n\n"))
    }
}

/// Each of `fixtures` in a cage of its own through [`fixture_failure`], every failure collected,
/// so one fixture's failure leaves the others still judged; asserted empty, naming `test`.
fn assert_fixtures_hold(
    test: &str,
    fixtures: &[&str],
    colours: Option<&PreviewColours>,
    cells: &str,
    hover: bool,
) {
    let failures: Vec<String> = fixtures
        .iter()
        .filter_map(|fixture| fixture_failure(test, fixture, colours, cells, hover))
        .collect();
    assert!(
        failures.is_empty(),
        "{test}: {} of the {} fixture(s) {fixtures:?} fail in WebKitGTK:\n\n{}",
        failures.len(),
        fixtures.len(),
        failures.join("\n\n")
    );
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
    let stems: Vec<&str> = stems.iter().map(String::as_str).collect();
    assert_fixtures_hold(TEST, &stems, None, "", false);
}

/// DG1. A page whose root carries a colour for every element paints each element in its own, and
/// its links in a face with a background, a strike and a dotted underline in a colour of its own.
#[test]
fn stylesheet_colours_hold_in_the_dom_under_cage() {
    const TEST: &str = "stylesheet_colours_hold_in_the_dom_under_cage";
    let failure = fixture_failure(TEST, "colours", Some(&FULL), "", false);
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}

/// DG3. A Manuscript page whose root carries the editor's cells sets every element at their font
/// size on lines of their cell height, which the check reads from the root.
#[test]
fn stylesheet_manuscript_takes_the_editors_cells_under_cage() {
    const TEST: &str = "stylesheet_manuscript_takes_the_editors_cells_under_cage";
    let failure = fixture_failure(TEST, "manuscript", None, EDITOR_CELLS, false);
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}

/// DG4. Under the colours the pinned Lighthouse gives a dark page, its label's link face among
/// them, `Normal`'s foreground with a solid underline in its `commentFG`, every link of each
/// link fixture takes that face, in each theme, with the pointer off the links and over the
/// first. The page's other colours are [`FULL`]'s.
#[test]
fn stylesheet_links_take_lighthouses_face_under_cage() {
    const TEST: &str = "stylesheet_links_take_lighthouses_face_under_cage";
    let lighthouse = Lighthouse::from_env(TEST);
    let colour = |key: &str| Rgb::from_packed(lighthouse.colour(Background::Dark, key));
    let (foreground, background) = (colour("foreground"), colour("background"));
    let colours = PreviewColours {
        text: foreground,
        background,
        link: LinkFace {
            text: foreground,
            background: None,
            bold: false,
            italic: false,
            underline: UnderlineStyle::Solid,
            underline_colour: colour("commentFG"),
            strikethrough: false,
        },
        ..FULL
    };
    assert_fixtures_hold(TEST, &LINK_FIXTURES, Some(&colours), "", true);
}

/// DG5. Under a link face that is bold, italic and undercurl in colours of its own, every link of
/// each link fixture takes that face, Manuscript's on its cells, in each theme, with the pointer
/// off the links and over the first.
#[test]
fn stylesheet_links_take_a_bold_italic_undercurl_face_under_cage() {
    const TEST: &str = "stylesheet_links_take_a_bold_italic_undercurl_face_under_cage";
    let colours = PreviewColours {
        link: BOLD_ITALIC_UNDERCURL,
        ..FULL
    };
    assert_fixtures_hold(TEST, &LINK_FIXTURES, Some(&colours), "", true);
}
