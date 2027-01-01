//! The preview stylesheet's DOM tests: each loads a fixture of wolf-core's
//! `tests/testdata/stylesheet/` into a preview web view built by the app's own constructor,
//! reads the laid-out page with `MEASURE_SCRIPT`, and asserts that `check` finds no violation of
//! specs/markdown-stylesheet.md in it, its colours included: each coloured element in the colour
//! the root style carries for it, or in the theme's palette when the root carries none. Each
//! fixture's page renders in the theme its expectation block names, Traditional, Modern or
//! Manuscript, and is measured with the active range's page logic, `ACTIVE_RANGE_SCRIPT`,
//! installed and nothing active, so the rules hold on a page that can edit in place before any
//! unit is active. One test loads every fixture of the directory with no colour and no editor
//! cell on the root, DG1 loads the colours fixture under given root colours, and DG3 loads the
//! Manuscript fixture with editor cells of its own on the root. DG4 and DG5 load each link
//! fixture under Lighthouse's link face and under a bold italic undercurl one, and read it with
//! the pointer off its links and again with it over the first.
//!
//! DG6 runs wolf-core's swap check on such a page instead, which times the page logic's
//! `swap()` of two bodies and judges the ratio of their times
//! (specs/markdown-stylesheet.md#selector-cost), and DG15 and DG16 run it on the page in Modern
//! and in Manuscript. DG7 to DG9 run wolf-core's parts checks
//! (specs/markdown-stylesheet.md#parts) on the same page: DG7 parses the body of every fixture of
//! wolf-core's stylesheet, active-range and parts directories with its parts and with none, DG8
//! lays out the long document with its parts and with none, and DG9 times changes near its top
//! against a layout of the whole body. DG10 and DG11 run wolf-core's call checks there
//! (specs/edit-in-place-page.md#active-range): DG10 times each call of the page logic in the long
//! document against a tenth of it, and DG11 a `swap()` after the calls that could leave a live
//! range against one before them. DG12 reads the cell across a `present()` and a root style,
//! DG17 reads it in Manuscript under the editor's cells and without them, DG13 loads every
//! stylesheet fixture with the cell's probe in place, and DG14 reads a painted range's colour
//! from the view's own snapshot. PG1 to PG6 and PG8 run wolf-core's patch checks
//! there (specs/edit-in-place-page.md#the-patch), each group of cases played by `patch()` and by
//! `swap()` and the cost check timing one against the other in the long document, and PG7 reads
//! a patched page's painted ranges from the snapshot. PG9 plays the `preview` group, whose newer
//! body comes in by the preview's patch rule, `PREVIEW_PATCH_JS`, in place of `patch()`.
//!
//! No app runs. Each fixture runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`measure_page_payload`], which builds the view, loads the fixture's page as
//! `preview_page` composes it, runs the script its test gives it, and writes the JSON the script
//! answers into the cage's runtime directory; the test then judges that JSON against the
//! fixture's expectations, its top-level blocks included. Nothing is OCRed, and only DG14 and
//! PG7 ask the payload for a snapshot, which the view itself takes once the script has
//! answered. The `preview_active_range` tests run their scenarios through the same payload, by
//! [`fixture_page`] and [`cage_reading`].

use std::cell::RefCell;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::dom_metrics::{check, Fixture, MANUSCRIPT_CELL_HEIGHT_PX, MEASURE_SCRIPT};
use wolf_core::markdown::{call_metrics, part_metrics, patch_metrics, swap_metrics};
use wolf_core::markdown::{editor_cell_properties, preview_page, render_body, PreviewTheme};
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

/// The script file's name in the cage's runtime directory.
const DOM_SCRIPT_NAME: &str = "wolf_gnome_dom_script.js";

/// The snapshot's name in the cage's runtime directory.
const DOM_SNAPSHOT_NAME: &str = "wolf_gnome_dom_snapshot.png";

/// How long the payload waits for the page to load and the script to answer. The page's faces
/// are inline `data:` URIs, so nothing waits on a network; widen it, never tighten it, when a
/// loaded host misses it.
const DOM_DEADLINE: Duration = Duration::from_secs(90);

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
    search_text: rgb(0x5a, 0x5a, 0x03),
    search_background: rgb(0x1a, 0x1a, 0x03),
    current_text: rgb(0x5b, 0x5b, 0x04),
    current_background: rgb(0x1b, 0x1b, 0x04),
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

/// The payload each DOM test and active-range test runs inside its cage: loads the page
/// `WOLF_DOM_PAGE` names under the base URI `WOLF_DOM_BASE` into a view from
/// `wolf_gnome::pane_view::new_preview_view`, in a presented window, runs the script the file
/// `WOLF_DOM_SCRIPT` names once the load finishes, and writes the string it returns to
/// `WOLF_DOM_OUT`, saving the view's snapshot of its visible region to `WOLF_DOM_SNAPSHOT` first
/// when that is set. It panics naming the failed load, the script's error or the deadline.
///
/// With `WOLF_DOM_HOVER` set it starts [`POINTER_HELPER`] before GTK, so the seat has a pointer
/// when GTK binds it, and parks the pointer at the output's last pixel before that reading,
/// which must find no link under the pointer. It then moves the pointer to the first link's
/// centre, mapped from the page through the view's point in the window and the window's surface
/// transform, since the view sits below the window's titlebar. Once that link matches `:hover`
/// it runs `MEASURE_SCRIPT` again and writes that reading to `WOLF_DOM_HOVER`. That a motion there makes it match was
/// measured under cage with WebKitGTK; a link that never does panics as a premise.
///
/// It returns at once when `WOLF_DOM_PAGE` is unset, as wolf-core's re-executed payloads do, so
/// a run of the ignored tests outside a DOM test's cage passes it.
#[test]
#[ignore = "the DOM tests' payload, run inside their cage by cage_run"]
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
    let script_path = std::env::var_os(DOM_SCRIPT_ENV)
        .unwrap_or_else(|| panic!("{PAYLOAD}: {DOM_SCRIPT_ENV} is not set beside {DOM_PAGE_ENV}"));
    let script = std::fs::read_to_string(&script_path).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to read the script {}: {e}",
            Path::new(&script_path).display()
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
    let json = run_script(&view, PAYLOAD, "WOLF_DOM_SCRIPT names", &script);
    if pointer.is_some() {
        let hovered = hovered_links(PAYLOAD, &json);
        assert!(
            !hovered.contains(&true),
            "{PAYLOAD}: premise: with the pointer parked at the output's last pixel no link is \
             under it, but the links read hovered {hovered:?}"
        );
    }
    if let Some(png) = std::env::var_os(DOM_SNAPSHOT_ENV) {
        save_snapshot(
            PAYLOAD,
            &view,
            Path::new(&png),
            Instant::now() + DOM_DEADLINE,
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

/// Why `check` does not pass `metrics`, the reading of `fixture` that `when` names, if it does
/// not: the premise the script's prefix answered in place of the metrics, its violations, or the
/// error that left it judging nothing, with the metrics.
fn judged(
    test: &str,
    fixture: &str,
    parsed: &Fixture,
    when: &str,
    metrics: &str,
) -> Option<String> {
    let premise = serde_json::from_str::<serde_json::Value>(metrics)
        .ok()
        .and_then(|v| v["probePremise"].as_str().map(str::to_owned));
    if let Some(why) = premise {
        return Some(format!("{fixture}.markdown, {when}: premise: {why}"));
    }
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

/// The fixture at `source_path` as a preview loads it: its text and the base URI of its own
/// path.
fn fixture_source(test: &str, source_path: &Path) -> (String, String) {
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
    (text, base)
}

/// The app's page of `text`: `preview_page` in `theme` around `render_body` of the whole text,
/// with the root style a pane under `cap` gives with `cells` (`""` for none) and `colours` at
/// a font scale of 1.
fn page_of(
    theme: PreviewTheme,
    text: &str,
    cap: ColumnCap,
    cells: &str,
    colours: Option<&PreviewColours>,
) -> String {
    let root = root_style(cap, EDITOR_PADDING_PX, cells, colours, 1.0);
    preview_page(theme, &render_body(text, &[]), &root)
}

/// The fixture at `source_path` as a preview in Traditional loads it: [`fixture_page_in`]
/// Traditional.
pub(crate) fn fixture_page(
    test: &str,
    source_path: &Path,
    cap: ColumnCap,
    colours: Option<&PreviewColours>,
) -> (String, String, String) {
    fixture_page_in(PreviewTheme::Traditional, test, source_path, cap, colours)
}

/// The fixture at `source_path` as a preview in `theme` loads it: its text, the page and the
/// base URI.
///
/// The page is the app's: [`page_of`] the whole fixture in `theme` under `cap` and `colours` with
/// no editor cell, and the base URI of the fixture's own path, so the content security policy,
/// the inlined faces and the stylesheet are those a preview loads.
pub(crate) fn fixture_page_in(
    theme: PreviewTheme,
    test: &str,
    source_path: &Path,
    cap: ColumnCap,
    colours: Option<&PreviewColours>,
) -> (String, String, String) {
    let (text, base) = fixture_source(test, source_path);
    let page = page_of(theme, &text, cap, "", colours);
    (text, page, base)
}

/// Loads `page` under `base` in a cage of its own through [`measure_page_payload`], runs
/// `script` there once the page has loaded, and returns the string the script answered. `what`
/// names the page in a failure. A cage that fails or writes no answer panics.
///
/// The cage's slot is taken here and freed on return, so a caller holds none between pages.
pub(crate) fn cage_reading(test: &str, what: &str, page: &str, base: &str, script: &str) -> String {
    cage_run(test, what, page, base, script, false, false).reading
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
    let run = cage_run(test, what, page, base, script, true, false);
    let png = run
        .snapshot
        .unwrap_or_else(|| panic!("{test}: the payload saved no snapshot of {what}"));
    (run.reading, png)
}

/// What one run of the payload answered.
struct CageRun {
    /// The string the script answered.
    reading: String,
    /// The PNG bytes of the view's snapshot, when the run asked for one.
    snapshot: Option<Vec<u8>>,
    /// `MEASURE_SCRIPT`'s reading with the pointer over the page's first link, when the run
    /// asked the payload to drive the pointer.
    hovered: Option<String>,
}

/// Runs the payload as [`cage_reading`] documents it. With `snapshot` it has the payload save the
/// view's snapshot, and with `hover` drive the pointer as [`measure_page_payload`] documents, and
/// it reads what each wrote before the cage's runtime directory goes.
fn cage_run(
    test: &str,
    what: &str,
    page: &str,
    base: &str,
    script: &str,
    snapshot: bool,
    hover: bool,
) -> CageRun {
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
    let hovered_out = runtime_dir.join(DOM_HOVER_NAME);
    clear_evidence(&hovered_out, test);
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
    if hover {
        command.env(DOM_HOVER_ENV, &hovered_out);
    }
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the DOM payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the DOM payload on {what} exited {status}. A 101 is the payload \
         panicking, and its message in the cage log names a failed load, a script error, the \
         pointer helper or the deadline; any other code is the cage, its bus or the scenario \
         failing before or around the payload."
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
    let hovered = hover.then(|| {
        assert!(
            hovered_out.exists(),
            "{test}: the payload answered for {what} but wrote no reading with the pointer over \
             its first link to {}: it drove no pointer.",
            hovered_out.display()
        );
        std::fs::read_to_string(&hovered_out)
            .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", hovered_out.display()))
    });
    CageRun {
        reading,
        snapshot: saved,
        hovered,
    }
}

/// Loads `fixture`'s page in its own cage through [`cage_run`], measures it with
/// `MEASURE_SCRIPT` after installing `ACTIVE_RANGE_SCRIPT` with nothing active, and returns why
/// `check` does not pass the metrics, if it does not: its violations, judging each element's
/// colour against `colours` on the root, or against the theme's palette when it is `None`, or
/// the error that left it judging nothing, with the metrics. With `hover` it judges the reading
/// with the pointer over the page's first link as well, which must read that link hovered.
///
/// The page is [`page_of`] the whole fixture in the theme its expectation block names, uncapped,
/// with `cells` (`""` for none) and `colours`. `prefix` runs between the two scripts. When it
/// returns `{"probePremise": why}` in place of the metrics, that `why` is the failure.
fn fixture_failure(
    test: &str,
    fixture: &str,
    colours: Option<&PreviewColours>,
    cells: &str,
    prefix: &str,
    hover: bool,
) -> Option<String> {
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
    let (text, base) = fixture_source(test, &source_path);
    let parsed = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("{test}: {fixture}.markdown does not parse: {e}"));
    let page = page_of(
        parsed.theme(),
        &text,
        ColumnCap::uncapped(1.0),
        cells,
        colours,
    );
    let script = format!("{ACTIVE_RANGE_SCRIPT}\n{prefix}{MEASURE_SCRIPT}");
    let what = format!("{fixture}.markdown");
    let run = cage_run(test, &what, &page, &base, &script, false, hover);
    let mut failures: Vec<String> = judged(
        test,
        fixture,
        &parsed,
        "the pointer off its links",
        &run.reading,
    )
    .into_iter()
    .collect();
    if let Some(metrics) = run.hovered {
        let when = "the pointer over its first link";
        let reading: serde_json::Value = serde_json::from_str(&metrics)
            .unwrap_or_else(|e| panic!("{test}: the hovered metrics are not JSON: {e}"));
        assert!(
            reading["links"][0]["hovered"] == serde_json::Value::Bool(true),
            "{test}: {fixture}.markdown's reading with {when} must read that link hovered, or it \
             judges the page the pointer left alone; its links read {}",
            reading["links"]
        );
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
    prefix: &str,
    hover: bool,
) {
    let failures: Vec<String> = fixtures
        .iter()
        .filter_map(|fixture| fixture_failure(test, fixture, colours, cells, prefix, hover))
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
    assert_every_fixture_holds("stylesheet_fixtures_hold_in_the_dom_under_cage", "");
}

/// Loads every fixture of wolf-core's stylesheet directory through [`fixture_failure`] with
/// `prefix`, each in a cage of its own with no colour and no editor cell on the root, and asserts
/// none fails.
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
    let stems: Vec<&str> = stems.iter().map(String::as_str).collect();
    assert_fixtures_hold(test, &stems, None, "", prefix, false);
}

/// DG1. A page whose root carries a colour for every element paints each element in its own, and
/// its links in a face with a background, a strike and a dotted underline in a colour of its own.
#[test]
fn stylesheet_colours_hold_in_the_dom_under_cage() {
    const TEST: &str = "stylesheet_colours_hold_in_the_dom_under_cage";
    let failure = fixture_failure(TEST, "colours", Some(&FULL), "", "", false);
    assert!(failure.is_none(), "{TEST}: {}", failure.unwrap_or_default());
}

/// DG3. A Manuscript page whose root carries the editor's cells sets every element at their font
/// size on lines of their cell height, which the check reads from the root.
#[test]
fn stylesheet_manuscript_takes_the_editors_cells_under_cage() {
    const TEST: &str = "stylesheet_manuscript_takes_the_editors_cells_under_cage";
    let failure = fixture_failure(TEST, "manuscript", None, EDITOR_CELLS, "", false);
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
    assert_fixtures_hold(TEST, &LINK_FIXTURES, Some(&colours), "", "", true);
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
    assert_fixtures_hold(TEST, &LINK_FIXTURES, Some(&colours), "", "", true);
}

/// DG6. A swap of a body four times another's size takes at most `RATIO_BOUND` times as long in
/// WebKitGTK, every sheet core embeds loaded: no rule of them makes a change to the body's
/// children cost time in proportion to their count.
#[test]
fn a_swap_costs_in_proportion_to_its_body_under_cage() {
    assert_swap_check(
        "a_swap_costs_in_proportion_to_its_body_under_cage",
        PreviewTheme::Traditional,
    );
}

/// DG15. DG6 on the page in Modern: no rule of Modern's sheets makes a change to the body's
/// children cost time in proportion to their count.
#[test]
fn a_swap_costs_in_proportion_to_its_body_in_modern_under_cage() {
    assert_swap_check(
        "a_swap_costs_in_proportion_to_its_body_in_modern_under_cage",
        PreviewTheme::Modern,
    );
}

/// DG16. DG6 on the page in Manuscript: no rule of Manuscript's sheets makes a change to the
/// body's children cost time in proportion to their count.
#[test]
fn a_swap_costs_in_proportion_to_its_body_in_manuscript_under_cage() {
    assert_swap_check(
        "a_swap_costs_in_proportion_to_its_body_in_manuscript_under_cage",
        PreviewTheme::Manuscript,
    );
}

/// Runs wolf-core's swap check on the `paragraphs.markdown` page in `theme`, built as
/// [`fixture_page`] builds Traditional's, in a cage of its own, writes the line the check judges
/// the reading with to stderr as `{test} readings: {line}`, and panics with it when the check
/// fails the reading.
fn assert_swap_check(test: &str, theme: PreviewTheme) {
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (text, base) = fixture_source(test, &source_path);
    let page = page_of(theme, &text, ColumnCap::uncapped(1.0), "", None);
    let reading = cage_reading(
        test,
        "paragraphs.markdown",
        &page,
        &base,
        &swap_metrics::script(),
    );
    let judged = swap_metrics::check(&reading);
    let line = judged.as_ref().unwrap_or_else(|line| line);
    writeln!(std::io::stderr(), "{test} readings: {line}")
        .unwrap_or_else(|e| panic!("{test}: failed to write the readings to stderr: {e}"));
    if let Err(line) = judged {
        panic!(
            "{test}: WebKitGTK's swaps in {} break the swap check: {line}",
            theme.name()
        );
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

/// DG7. The body of every fixture of wolf-core's stylesheet, active-range and parts directories,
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

/// DG8. The long document's page in WebKitGTK is as tall with its parts as with each part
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

/// DG9. In WebKitGTK a spacer near the long document's top that loses a row, a paragraph there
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

/// DG10. In WebKitGTK each call `call_metrics::BOUNDS` names takes at most its bound times as long
/// in the long document as in the long document of a tenth of its lines: no call but `swap()`
/// does work in proportion to the document's length.
#[test]
fn page_calls_cost_alike_in_a_long_document_under_cage() {
    const TEST: &str = "page_calls_cost_alike_in_a_long_document_under_cage";
    assert_call_check(TEST, &call_metrics::cost_script(), call_metrics::cost_check);
}

/// DG11. In WebKitGTK a `swap()` of the long document's body after a hundred `view()` calls,
/// after a `hit()` and after a paint of thousands of ranges takes at most `SWAP_BOUND` times one
/// before them: no call leaves a live range behind it.
#[test]
fn a_swap_after_the_calls_costs_what_one_before_does_under_cage() {
    const TEST: &str = "a_swap_after_the_calls_costs_what_one_before_does_under_cage";
    assert_call_check(TEST, &call_metrics::swap_script(), call_metrics::swap_check);
}

/// What DG12 runs after `ACTIVE_RANGE_SCRIPT`: `metrics()` once the faces have loaded; the
/// computed font size and line height of the body and of the first paragraph, and the code face's
/// advance at each size, read by a span of that size in a code block in a holder of no class
/// among the body's children; `metrics()` after a `present()` of that paragraph with no cursor,
/// under a root `letter-spacing` of 2px, the cell of a presentation of the same range drawn whole
/// under it, and once the property is gone.
const CELL_SCRIPT: &str = r#"const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
const m1 = W.metrics();
const p = document.querySelector('p[data-wolf-unit]');
const advanceAt = (size) => {
  const holder = document.createElement('div');
  holder.setAttribute('style', 'position: absolute; top: 0; left: 0; width: 0; height: 0; ' +
    'overflow: hidden');
  const pre = document.createElement('pre');
  const code = document.createElement('code');
  const span = document.createElement('span');
  span.style.setProperty('font-size', size);
  span.textContent = '0'.repeat(100);
  code.appendChild(span);
  pre.appendChild(code);
  holder.appendChild(pre);
  document.body.appendChild(holder);
  const advance = span.getBoundingClientRect().width / 100;
  holder.remove();
  return advance;
};
const body = getComputedStyle(document.body);
const block = getComputedStyle(p);
const bodySize = body.fontSize;
const blockSize = block.fontSize;
const bodyLine = parseFloat(body.lineHeight);
const blockLine = parseFloat(block.lineHeight);
const bodyAdvance = advanceAt(bodySize);
const blockAdvance = advanceAt(blockSize);
const [first, last] = p.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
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
return JSON.stringify({ m1, m2, m3, whole, m4, bodySize, blockSize, bodyLine, blockLine,
  bodyAdvance, blockAdvance });
"#;

/// DG12. In WebKitGTK `metrics()` answers the body's cell with nothing active, the code face's
/// advance at the body's font size wide and its line tall, and after a `present()` the presented
/// paragraph's, at its own size and line; a cell 2 px wider under a root `letter-spacing` of 2px,
/// and the first cell again once it is gone; and a presentation drawn whole under it draws with
/// the wider cell: the page measures the cell at each call and keeps none
/// (specs/edit-in-place-page.md#the-cell). Each advance is read by a span of the script's own at
/// that size, in a code block in a holder of no class.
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
    let number = |key: &str| cells[key].as_f64().unwrap_or(f64::NAN);
    let field = |key: &str, name: &str| cells[key][name].as_f64().unwrap_or(f64::NAN);
    let (body_size, block_size) = (&cells["bodySize"], &cells["blockSize"]);
    assert!(
        body_size.is_string()
            && body_size == block_size
            && number("bodyLine") == number("blockLine"),
        "{TEST}: premise: the presented paragraph must be set at the body's font size on its \
         lines, so the cells before and after the present() are alike; the body reads \
         {body_size} on {} px lines and the paragraph {block_size} on {} px lines",
        number("bodyLine"),
        number("blockLine")
    );
    for (what, read, want) in [
        (
            "m1's width, with nothing active, against the code face's advance at the body's size",
            w1,
            number("bodyAdvance"),
        ),
        (
            "m1's height, with nothing active, against the body's line",
            field("m1", "height"),
            number("bodyLine"),
        ),
        (
            "m2's width, after the present(), against the code face's advance at the paragraph's \
             size",
            field("m2", "width"),
            number("blockAdvance"),
        ),
        (
            "m2's height, after the present(), against the paragraph's line",
            field("m2", "height"),
            number("blockLine"),
        ),
    ] {
        assert!(
            (read - want).abs() < 0.01,
            "{TEST}: {what}: reads {read}, wants {want}, NaN being none read. m1 is {}, m2 {}",
            cells["m1"],
            cells["m2"]
        );
    }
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

/// What DG17 runs after `ACTIVE_RANGE_SCRIPT`, with `CELLS` the root-style declarations of the
/// editor's cells: `metrics()` once the faces have loaded; once the root carries `CELLS`,
/// `metrics()`, the body's computed font size and the code face's advance at it, read by a span
/// of that size in a code block in a holder of no class among the body's children; and
/// `metrics()` once they are gone.
const MANUSCRIPT_CELL_SCRIPT: &str = r#"const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
const m1 = W.metrics();
const root = document.documentElement.style;
const cells = CELLS.split(';').map((d) => d.split(':'));
for (const [name, value] of cells) {
  root.setProperty(name, value);
}
const m2 = W.metrics();
const holder = document.createElement('div');
holder.setAttribute('style', 'position: absolute; top: 0; left: 0; width: 0; height: 0; ' +
  'overflow: hidden');
const pre = document.createElement('pre');
const code = document.createElement('code');
const span = document.createElement('span');
const size = getComputedStyle(document.body).fontSize;
span.style.setProperty('font-size', size);
span.textContent = '0'.repeat(100);
code.appendChild(span);
pre.appendChild(code);
holder.appendChild(pre);
document.body.appendChild(holder);
const advance = span.getBoundingClientRect().width / 100;
holder.remove();
for (const [name] of cells) {
  root.removeProperty(name);
}
const m3 = W.metrics();
return JSON.stringify({ m1, m2, size, advance, m3 });
"#;

/// DG17. In WebKitGTK a Manuscript page's `metrics()` answers a cell of Manuscript's own height
/// on a root carrying no editor cell, the editor's cell height and the code face's advance at the
/// body's font size under the editor's cells on the root, and the first cell again once they are
/// gone: the cell's height and width follow the theme's rows
/// (specs/edit-in-place-page.md#the-cell).
#[test]
fn the_manuscript_cell_follows_the_editors_cells_under_cage() {
    const TEST: &str = "the_manuscript_cell_follows_the_editors_cells_under_cage";
    const CELL_HEIGHT: f64 = 30.0;
    let source_path = fixture_dir().join("paragraphs.markdown");
    let (_, page, base) = fixture_page_in(
        PreviewTheme::Manuscript,
        TEST,
        &source_path,
        ColumnCap::uncapped(1.0),
        None,
    );
    let cells = editor_cell_properties(PreviewTheme::Manuscript, 17.0, CELL_HEIGHT);
    let script =
        format!("{ACTIVE_RANGE_SCRIPT}\nconst CELLS = {cells:?};\n{MANUSCRIPT_CELL_SCRIPT}");
    let reading = cage_reading(
        TEST,
        "paragraphs.markdown in Manuscript",
        &page,
        &base,
        &script,
    );
    writeln!(
        std::io::stderr(),
        "{TEST} readings, the cells {cells}: {reading}"
    )
    .unwrap_or_else(|e| panic!("{TEST}: failed to write the readings to stderr: {e}"));
    let read: serde_json::Value = serde_json::from_str(&reading)
        .unwrap_or_else(|e| panic!("{TEST}: the script's answer is not JSON: {e}: {reading}"));
    let field = |key: &str, name: &str| read[key][name].as_f64().unwrap_or(f64::NAN);
    let h1 = field("m1", "height");
    assert!(
        (h1 - MANUSCRIPT_CELL_HEIGHT_PX).abs() < 0.01,
        "{TEST}: metrics() on a root carrying no editor cell must answer Manuscript's cell \
         height, {MANUSCRIPT_CELL_HEIGHT_PX}: m1 reads {}. NaN is no cell, a null meaning the \
         code face's load never settled",
        read["m1"]
    );
    let (h2, w2) = (field("m2", "height"), field("m2", "width"));
    assert!(
        (h2 - CELL_HEIGHT).abs() < 0.01,
        "{TEST}: metrics() under the editor's cells {cells} must answer their cell height, \
         {CELL_HEIGHT}: m2 reads {}. {MANUSCRIPT_CELL_HEIGHT_PX} is Manuscript's own height, kept \
         over the root's",
        read["m2"]
    );
    let advance = read["advance"].as_f64().unwrap_or(f64::NAN);
    assert!(
        advance > 0.0 && (w2 - advance).abs() < 0.01,
        "{TEST}: metrics() under the editor's cells {cells} must answer a cell as wide as the \
         code face's advance at the body's font size there, {}, {advance}, read by a span of that \
         size in a holder of no class: m2 reads {} wide. NaN on the right is no advance read",
        read["size"],
        read["m2"]
    );
    assert_eq!(
        read["m3"], read["m1"],
        "{TEST}: metrics() once the editor's cells are gone must answer the first cell again, \
         left m3, right m1"
    );
}

/// What DG13 runs between `ACTIVE_RANGE_SCRIPT` and `MEASURE_SCRIPT`: `metrics()` once, and in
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

/// DG13. In WebKitGTK every stylesheet fixture keeps every rule with the cell's probe in place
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

/// What DG14 runs after `ACTIVE_RANGE_SCRIPT`: with the search colours `#ff00ff` on the root, it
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

/// How far from `#ff00ff` a channel of a pixel DG14 counts as the painted colour may read.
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

/// DG14. In WebKitGTK a range `paint()` paints draws the search colours: at least a quarter of
/// the pixels of the painted characters' box are the root's `#ff00ff`, read from the view's own
/// snapshot, and none of an unpainted paragraph's box are (specs/page-projection.md#painting).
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
/// patch replaced, kept or moved, are those it registers after a swap of the same body. The
/// markers the painted strings' points draw stand at their text after the patch and after the
/// swap, and none of the older body's stands after `patch()`.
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
/// wolf-macos has no pair of it, as DG14 has none.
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
/// layout. A paint of `patch_metrics::POINTS` points with no rendered text takes no longer than
/// the typed character's patch, and marks fewer than a tenth of them.
#[test]
fn a_patch_costs_a_fraction_of_a_swap_under_cage() {
    assert_patch_check("a_patch_costs_a_fraction_of_a_swap_under_cage", "cost");
}

/// PG9. In WebKitGTK each edit of `patch_metrics`' `preview` group, brought in by the preview's
/// patch rule and then a unit of the newer body presented, leaves the page as `swap()` of the
/// same body and the same present leave it, with the key's span and each part the patch keeps the
/// same node.
#[test]
fn the_preview_rule_leaves_the_page_as_a_swap_does_under_cage() {
    assert_patch_check(
        "the_preview_rule_leaves_the_page_as_a_swap_does_under_cage",
        "preview",
    );
}
