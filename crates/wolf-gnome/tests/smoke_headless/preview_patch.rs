//! The typing path's DOM tests: each loads a page core renders into a preview web view built by
//! the app's own constructor, updates it in place with `wolf_gnome::pane_view::preview_patch_script`
//! over core's body for an edit, evaluated as the app evaluates it, and asserts what the page
//! kept: which top-level elements and images are the same nodes as before, that the body equals
//! core's new body, where the scroll offset and the cursor's anchor stay, and the offset the page
//! reports after the update.
//!
//! No app runs. Each test runs this binary again inside a cage of its own, on an `#[ignore]`d
//! payload, which builds the view, loads the case's start page, reads it, applies the update,
//! reads it again and writes the readings into the cage's runtime directory:
//! [`patch_page_payload`] marks the page's nodes for one update, and [`anchor_page_payload`]
//! reads the cursor's anchor across an update that grows a paragraph and one that shrinks it
//! back. Nothing is captured or OCRed. The images are `data:` URIs, since a view that belongs to
//! no pane gets no image through the `wolf-preview:` scheme.
//!
//! | ID | test | kind |
//! | --- | --- | --- |
//! | GP1 | `an_edit_to_one_paragraph_keeps_every_other_element_under_cage` | behaviour |
//! | GP2 | `an_insertion_keeps_every_element_and_matches_cores_body_under_cage` | behaviour |
//! | GP3 | `a_deletion_matches_cores_body_under_cage` | behaviour |
//! | GP4 | `a_join_of_two_paragraphs_matches_cores_body_under_cage` | behaviour |
//! | GP5 | `an_edit_of_the_first_line_matches_cores_body_under_cage` | behaviour |
//! | GP6 | `an_edit_of_the_last_line_matches_cores_body_under_cage` | behaviour |
//! | GP7 | `an_edit_above_the_viewport_keeps_the_scroll_offset_under_cage` | behaviour |
//! | GP8 | `an_edit_above_the_viewport_keeps_the_cursors_anchor_under_cage` | behaviour |
//! | GP9 | `an_edit_above_the_cursor_in_view_keeps_its_anchor_under_cage` | behaviour |

use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::{preview_page, render_body, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_core::MarkdownCursor;
use wolf_gnome::editor_inset::{ColumnCap, EDITOR_PADDING_PX};
use wolf_gnome::preview_ui::SCROLL_REPORT_HANDLER;
use wolf_gnome::preview_width::root_style;

use super::*;

/// The scenario every patch test runs in its cage: this binary, on [`patch_page_payload`] alone.
const PATCH_SCENARIO: &str = r#"set -eu
exec "$PATCH_BIN" --exact preview_patch::patch_page_payload --ignored --nocapture --test-threads=1
"#;

/// The scenario every anchor test runs in its cage: this binary, on [`anchor_page_payload`]
/// alone.
const ANCHOR_SCENARIO: &str = r#"set -eu
exec "$PATCH_BIN" --exact preview_patch::anchor_page_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the case the payload runs, a key of [`patch_case`] or of
/// [`anchor_case`]; unset, the payload does nothing.
const PATCH_CASE_ENV: &str = "WOLF_PATCH_CASE";

/// The variable holding the base URI the payload loads the page under.
const PATCH_BASE_ENV: &str = "WOLF_PATCH_BASE";

/// The variable naming the file the payload writes its readings to.
const PATCH_OUT_ENV: &str = "WOLF_PATCH_OUT";

/// The readings file's name in the cage's runtime directory.
const PATCH_OUT_NAME: &str = "wolf_gnome_patch_readings.json";

/// The source file's name in the test's temp cwd, which only the base URI names: nothing reads
/// it, since the payload renders the case's source itself.
const PATCH_SOURCE_NAME: &str = "patch_probe.md";

/// A 4×3 PNG, as base64, which WebKitGTK decodes `complete` at its natural width when the page
/// loads under core's head (measured on the Linux worker), so an image's identity is read on a
/// decoded image.
const PATCH_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAAEElEQVR42mP4z8AARww4OQD1MQv13XpUDQAAAABJRU5ErkJggg==";

/// [`PATCH_PNG`]'s width in pixels, exact from its header.
const PATCH_PNG_WIDTH: u64 = 4;

/// The offset GP7, GP8 and GP9 scroll the long page to before the edit: far enough down that
/// paragraph 3 sits wholly above the viewport, and short of the bottom, so the offset is free to
/// move either way. Measured on the Linux worker, the long page in the cage's window scrolls to
/// under a thousand pixels; each test's premise checks that this offset is reached.
const PATCH_SCROLL_Y: f64 = 600.0;

/// How long GP7, GP8 and GP9 wait after scrolling, and again after an update, before they read
/// the page a second time. Measured on the Linux worker, WebKitGTK's scroll anchoring moved the
/// offset in the update's own task and held it from then to this long after, so a second
/// reading here catches an offset that moves late.
const PATCH_SETTLE: Duration = Duration::from_millis(500);

/// The paragraph of the long page that GP8 grows: paragraph 3, the one GP7 grows, wholly above
/// the viewport at [`PATCH_SCROLL_Y`].
const ANCHOR_ABOVE_PARAGRAPH: u32 = 3;

/// The paragraph of the long page that GP9 grows, which sits in the viewport at
/// [`PATCH_SCROLL_Y`] below its top edge and above [`ANCHOR_CURSOR_LINE`]'s paragraph, as GP9's
/// premise checks. Measured on the Linux worker, it sits a few hundred pixels from either.
const ANCHOR_INSIDE_PARAGRAPH: u32 = 30;

/// The line GP8's and GP9's cursor sits on: paragraph 40's, which sits in the viewport at
/// [`PATCH_SCROLL_Y`], as their premise checks. Measured on the Linux worker, its anchor sits
/// in the viewport's lower half, a few hundred pixels from either edge.
const ANCHOR_CURSOR_LINE: u32 = 81;

/// How far, in CSS pixels, the cursor's anchor may move in the viewport across an update and
/// still count as kept: the request's "within a pixel".
const ANCHOR_TOLERANCE_PX: f64 = 1.0;

/// How far a scroll report may lie from the fraction the page reads after an update and still
/// count as that fraction: both come from the same formula over the same layout, so only
/// floating-point noise separates them.
const REPORT_TOLERANCE: f64 = 1e-9;

/// How long the payload waits for the page to load and every step to answer. The page's faces
/// and images are inline `data:` URIs, so nothing waits on a network; widen it, never tighten
/// it, when a loaded host misses it.
const PATCH_DEADLINE: Duration = Duration::from_secs(60);

/// How often the payload's main loop wakes while it waits, so a step that never answers still
/// reaches [`PATCH_DEADLINE`].
const PATCH_TICK: Duration = Duration::from_millis(100);

/// The script the payload runs before it marks the page: waits for the faces, and, when `scroll`
/// is not negative, scrolls there and waits `settle` milliseconds.
const PREPARE_SCRIPT: &str = "await document.fonts.ready;
if (scroll >= 0) {
  window.scrollTo(0, scroll);
  await new Promise(function (resolve) { setTimeout(resolve, settle); });
}
return 'ready';";

/// The script that marks the page before the update: keeps the body's children and images in
/// globals and returns the children's count, the index and rect of the child whose text starts
/// with `locator` (`-1` and `null` for none), each image's `[complete, naturalWidth]` and the
/// offset.
const MARK_SCRIPT: &str = "var kids = Array.prototype.slice.call(document.body.children);
var imgs = Array.prototype.slice.call(document.images);
window.patchMarkedChildren = kids;
window.patchMarkedImages = imgs;
var at = locator === '' ? -1 : kids.findIndex(function (c) {
  return c.textContent.trimStart().startsWith(locator);
});
var rect = at < 0 ? null : kids[at].getBoundingClientRect();
return JSON.stringify({
  children: kids.length,
  located: at,
  rect: rect && { top: rect.top, bottom: rect.bottom, height: rect.height },
  images: imgs.map(function (im) { return [im.complete, im.naturalWidth]; }),
  scroll_y: window.scrollY
});";

/// The script that reads the page after the update: the indices of the marked children no
/// longer in the body, per marked image whether the page's image at its index is the same node
/// and that image's `complete` and `naturalWidth`, whether the body's html equals `expected`
/// parsed as a document's, the offset at once and after `settle` milliseconds, and the height
/// of the child whose text starts with `afterLocator` (`null` for none).
///
/// The comparison reads the body without the cell's probe, which the page logic keeps in the
/// key's span (specs/edit-in-place-page.md#the-cell) and core's body does not hold: it drops each
/// child of the body's first node that holds a `pre > code`, when that node declares the key.
const READ_SCRIPT: &str = "var kids = window.patchMarkedChildren;
var imgs = window.patchMarkedImages;
var live = document.body;
var changed = [];
kids.forEach(function (c, k) { if (c.parentNode !== live) { changed.push(k); } });
var images = imgs.map(function (im, k) {
  var now = document.images[k];
  return {
    same: now === im,
    complete: now ? now.complete : null,
    natural_width: now ? now.naturalWidth : null
  };
});
var parsed = new DOMParser().parseFromString(expected, 'text/html').body;
var mine = live.cloneNode(true);
var head = mine.firstElementChild;
if (head && head === mine.firstChild && head.hasAttribute('data-wolf-key')) {
  Array.prototype.slice.call(head.children).forEach(function (c) {
    if (c.querySelector('pre > code')) { head.removeChild(c); }
  });
}
var equal = mine.innerHTML === parsed.innerHTML;
var scrollAfter = window.scrollY;
var found = afterLocator === '' ? null : Array.prototype.find.call(live.children, function (c) {
  return c.textContent.trimStart().startsWith(afterLocator);
});
var height = found ? found.getBoundingClientRect().height : null;
await new Promise(function (resolve) { setTimeout(resolve, settle); });
return JSON.stringify({
  changed: changed,
  children: live.children.length,
  images: images,
  image_count: document.images.length,
  equal: equal,
  scroll_after: scrollAfter,
  scroll_settled: window.scrollY,
  after_height: height
});";

/// The script the anchor payload reads the page with, at once and again after `settle`
/// milliseconds: the viewport top of the `wl-<line>-0` marker (`null` for none), the rect of
/// the element after the `wl-<grown>-0` marker, which is that line's paragraph (`null` for
/// none), the offset and the viewport's height, then the marker's top, the offset and the
/// scroll fraction by `wolf_gnome::preview_ui::SCROLL_REPORT_JS`'s formula after the settle.
const ANCHOR_SCRIPT: &str = "var read = function () {
  var anchor = document.getElementById('wl-' + line + '-0');
  var marker = document.getElementById('wl-' + grown + '-0');
  var block = marker ? marker.nextElementSibling : null;
  var rect = block ? block.getBoundingClientRect() : null;
  return {
    top: anchor ? anchor.getBoundingClientRect().top : null,
    grown_rect: rect && { top: rect.top, bottom: rect.bottom, height: rect.height },
    scroll_y: window.scrollY,
    inner_height: window.innerHeight
  };
};
var now = read();
await new Promise(function (resolve) { setTimeout(resolve, settle); });
var later = read();
var el = document.scrollingElement || document.documentElement;
var range = el.scrollHeight - window.innerHeight;
now.top_settled = later.top;
now.scroll_y_settled = later.scroll_y;
now.fraction_settled = range > 0 ? window.scrollY / range : 0;
return JSON.stringify(now);";

/// One edit a test applies: the source the page loads, the source core renders for the update,
/// the text the child read before the update starts with, the text the child read after it
/// starts with (`""` for none), whether the page is scrolled to [`PATCH_SCROLL_Y`] first, and
/// the cursor the update is handed.
struct PatchCase {
    start: String,
    end: String,
    locator: &'static str,
    after_locator: &'static str,
    scrolled: bool,
    cursor: MarkdownCursor,
}

/// One edit an anchor test applies to the long page, which it then undoes: the source core
/// renders for the grown step, the line whose paragraph grows, and the cursor both updates are
/// handed.
struct AnchorCase {
    grown: String,
    grown_line: u32,
    cursor: MarkdownCursor,
}

/// The short source's lines, line 1 first: a heading, paragraphs, two images, display math and
/// a code block, with a blank line between blocks. Lines 7 and 21 run past one hundred
/// characters, so core marks a column inside them too.
fn short_lines() -> Vec<String> {
    let image = format!("![dot](data:image/png;base64,{PATCH_PNG})");
    [
        "# Patch probe",
        "",
        "The opening paragraph sits above everything else.",
        "",
        image.as_str(),
        "",
        "A long paragraph whose single line runs on well past one hundred characters, so that \
         core marks a column in it too.",
        "",
        "The second plain paragraph, which one test edits.",
        "",
        "The third plain paragraph, which another test deletes.",
        "",
        image.as_str(),
        "",
        "$$e^{i\\pi}+1=0$$",
        "",
        "```rust",
        "fn main() {}",
        "```",
        "",
        "The closing paragraph ends the document, and its line too runs on past one hundred \
         characters, for a column marker.",
    ]
    .iter()
    .map(ToString::to_string)
    .collect()
}

/// The long source's lines: a heading, then sixty one-line paragraphs, so paragraph 3 is on
/// line 7.
fn long_lines() -> Vec<String> {
    let mut lines = vec!["# Long probe".to_string()];
    for i in 1..=60 {
        lines.push(String::new());
        lines.push(format!(
            "Paragraph {i} of the long probe, one line of plain prose."
        ));
    }
    lines
}

/// `lines` as a source, ending with a newline.
fn source_of(lines: &[String]) -> String {
    let mut source = lines.join("\n");
    source.push('\n');
    source
}

/// The case `name` names; any other name panics.
fn patch_case(name: &str) -> PatchCase {
    let short = short_lines();
    let mut end = short.clone();
    let mut locator = "";
    let mut after_locator = "";
    let mut scrolled = false;
    let start = match name {
        "edit" => {
            end[8] = "An edited second paragraph.".to_string();
            locator = "The second plain paragraph";
            short
        }
        "insert" => {
            end.splice(9..9, [String::new(), "An inserted paragraph.".to_string()]);
            short
        }
        "delete" => {
            end.drain(9..11);
            short
        }
        "join" => {
            end.remove(9);
            short
        }
        "first" => {
            end[0] = "# Patch probe, edited".to_string();
            short
        }
        "last" => {
            end[20].push_str(" More.");
            short
        }
        "above" => {
            let long = long_lines();
            end = long.clone();
            end[6] = ["Paragraph 3 grows into many wrapped lines of prose."; 30].join(" ");
            locator = "Paragraph 3 of the long probe";
            after_locator = "Paragraph 3 grows";
            scrolled = true;
            long
        }
        other => panic!("preview_patch: no patch case is named {other:?}"),
    };
    PatchCase {
        start: source_of(&start),
        end: source_of(&end),
        locator,
        after_locator,
        scrolled,
        cursor: MarkdownCursor::default(),
    }
}

/// The anchor case `name` names, on the long page with the cursor on [`ANCHOR_CURSOR_LINE`];
/// any other name panics.
fn anchor_case(name: &str) -> AnchorCase {
    let paragraph = match name {
        "anchor-above" => ANCHOR_ABOVE_PARAGRAPH,
        "anchor-inside" => ANCHOR_INSIDE_PARAGRAPH,
        other => panic!("preview_patch: no anchor case is named {other:?}"),
    };
    let grown_line = 2 * paragraph + 1;
    let mut grown = long_lines();
    grown[grown_line as usize - 1] =
        vec![format!("Paragraph {paragraph} grows into many wrapped lines of prose."); 30]
            .join(" ");
    AnchorCase {
        grown: source_of(&grown),
        grown_line,
        cursor: MarkdownCursor {
            line: ANCHOR_CURSOR_LINE,
            col: 0,
        },
    }
}

/// The case, base URI and readings path a payload's cage hands it, or `None` outside a cage,
/// where `WOLF_PATCH_CASE` is unset; panics naming `payload` when the case is set alone.
fn payload_env(payload: &str) -> Option<(String, String, OsString)> {
    let name = std::env::var(PATCH_CASE_ENV).ok()?;
    let base = std::env::var(PATCH_BASE_ENV).unwrap_or_else(|e| {
        panic!("{payload}: {PATCH_BASE_ENV} is not set beside {PATCH_CASE_ENV}: {e}")
    });
    let out = std::env::var_os(PATCH_OUT_ENV)
        .unwrap_or_else(|| panic!("{payload}: {PATCH_OUT_ENV} is not set beside {PATCH_CASE_ENV}"));
    Some((name, base, out))
}

/// The page a payload loads for `source`: core's page around its body in the Traditional theme,
/// with the root style an uncapped pane gives.
fn page_of(source: &str) -> String {
    preview_page(
        PreviewTheme::Traditional,
        &render_body(source, &[]),
        &root_style(ColumnCap::uncapped(1.0), EDITOR_PADDING_PX, "", None, 1.0),
    )
}

/// `text`, a script's answer at `step`, as JSON; panics naming `payload` otherwise.
fn parse_answer(payload: &str, step: &str, text: &str) -> serde_json::Value {
    serde_json::from_str(text)
        .unwrap_or_else(|e| panic!("{payload}: {step} returned no JSON ({e}): {text}"))
}

/// Writes `readings` to `out`; panics naming `payload` otherwise.
fn write_readings(payload: &str, out: &OsString, readings: &serde_json::Value) {
    std::fs::write(out, readings.to_string()).unwrap_or_else(|e| {
        panic!(
            "{payload}: failed to write the readings to {}: {e}",
            Path::new(out).display()
        )
    });
}

/// A step's answer: the string a script returned, or why there is none.
type Answer = Rc<RefCell<Option<Result<String, String>>>>;

/// A payload's view, presented in a window of its own, the deadline every step waits against,
/// and the tick that wakes its main loop.
struct Payload {
    name: &'static str,
    view: webkit6::WebView,
    deadline: Instant,
    _window: gtk::Window,
    tick: glib::SourceId,
}

impl Payload {
    /// Initialises GTK, builds a view with `wolf_gnome::pane_view::new_preview_view` and
    /// presents it in a window, for the payload `name`, which names it in every panic.
    fn open(name: &'static str) -> Self {
        gtk::init().unwrap_or_else(|e| panic!("{name}: GTK did not initialise in the cage: {e}"));
        wolf_gnome::app::pin_unset_xft_dpi();
        let view = wolf_gnome::pane_view::new_preview_view();
        let window = gtk::Window::new();
        window.set_child(Some(&view));
        window.present();
        let tick = glib::timeout_add_local(PATCH_TICK, || glib::ControlFlow::Continue);
        Payload {
            name,
            view,
            deadline: Instant::now() + PATCH_DEADLINE,
            _window: window,
            tick,
        }
    }

    /// Loads `page` under `base` and waits for the load to finish; panics on a failed load.
    fn load(&self, page: &str, base: &str) {
        let loaded: Answer = Rc::default();
        {
            let loaded = Rc::clone(&loaded);
            self.view.connect_load_changed(move |_view, event| {
                if event == webkit6::LoadEvent::Finished && loaded.borrow().is_none() {
                    loaded.replace(Some(Ok(String::new())));
                }
            });
        }
        {
            let loaded = Rc::clone(&loaded);
            self.view
                .connect_load_failed(move |_view, _event, uri, error| {
                    loaded.replace(Some(Err(format!(
                        "the page failed to load at {uri}: {error}"
                    ))));
                    false
                });
        }
        self.view.load_html(page, Some(base));
        self.wait("the start page's load", &loaded);
    }

    /// Runs [`PREPARE_SCRIPT`], scrolled to `scroll` when it is not negative.
    fn prepare(&self, scroll: f64) {
        let prepare = glib::VariantDict::new(None);
        prepare.insert_value("scroll", &scroll.to_variant());
        prepare.insert_value("settle", &settle_ms().to_variant());
        self.call("the wait for the faces", PREPARE_SCRIPT, &prepare);
    }

    /// Evaluates `script`, a `preview_patch_script`, in the default world as the app's in-place
    /// update does, and waits for it; panics naming `step` when it fails.
    fn evaluate(&self, step: &str, script: &str) {
        let patched: Answer = Rc::default();
        {
            let patched = Rc::clone(&patched);
            self.view.evaluate_javascript(
                script,
                None,
                None,
                gio::Cancellable::NONE,
                move |result| {
                    patched.replace(Some(
                        result
                            .map(|_| String::new())
                            .map_err(|e| format!("preview_patch_script's script failed: {e}")),
                    ));
                },
            );
        }
        self.wait(step, &patched);
    }

    /// Stops the tick.
    fn close(self) {
        self.tick.remove();
    }

    /// Iterates the main context until `answer` holds a result, and returns the string it
    /// carries; panics naming `step` on an error or the deadline.
    fn wait(&self, step: &str, answer: &Answer) -> String {
        let context = glib::MainContext::default();
        while answer.borrow().is_none() && Instant::now() < self.deadline {
            context.iteration(true);
        }
        let read = answer.borrow_mut().take();
        match read {
            Some(Ok(text)) => text,
            Some(Err(e)) => panic!("{}: {step}: {e}", self.name),
            None => panic!("{}: {step}: no answer within {PATCH_DEADLINE:?}", self.name),
        }
    }

    /// Runs `body` as an async function in the page's default world with `arguments` as its
    /// locals, and returns the string it resolves to; panics naming `step` otherwise.
    fn call(&self, step: &str, body: &str, arguments: &glib::VariantDict) -> String {
        let answer: Answer = Rc::default();
        let slot = Rc::clone(&answer);
        self.view.call_async_javascript_function(
            body,
            Some(&arguments.end()),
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
                slot.replace(Some(read));
            },
        );
        self.wait(step, &answer)
    }
}

/// [`PATCH_SETTLE`] in milliseconds, as the scripts take it.
fn settle_ms() -> f64 {
    PATCH_SETTLE.as_secs_f64() * 1000.0
}

/// The payload each patch test runs inside its cage: builds a view with
/// `wolf_gnome::pane_view::new_preview_view` in a presented window, loads the start page of the
/// case `WOLF_PATCH_CASE` names under the base URI `WOLF_PATCH_BASE`, marks it, evaluates
/// `preview_patch_script` over core's body of the case's end source in the default world, as
/// the app's in-place update does, reads the page again and writes `{"before", "after"}` to
/// `WOLF_PATCH_OUT`. It panics naming the failed load, the step that failed or the deadline.
///
/// It returns at once when `WOLF_PATCH_CASE` is unset, as wolf-core's re-executed payloads do,
/// so a run of the ignored tests outside a patch test's cage passes it.
#[test]
#[ignore = "the patch tests' payload, run inside their cage by patch_readings"]
fn patch_page_payload() {
    const PAYLOAD: &str = "preview_patch::patch_page_payload";
    let Some((name, base, out)) = payload_env(PAYLOAD) else {
        return;
    };
    let case = patch_case(&name);
    let page = page_of(&case.start);
    let end_body = render_body(&case.end, &[]);
    let script = wolf_gnome::pane_view::preview_patch_script(&end_body, case.cursor)
        .unwrap_or_else(|e| panic!("{PAYLOAD}: preview_patch_script did not encode the body: {e}"));

    let payload = Payload::open(PAYLOAD);
    payload.load(&page, &base);
    payload.prepare(if case.scrolled { PATCH_SCROLL_Y } else { -1.0 });

    let mark = glib::VariantDict::new(None);
    mark.insert_value("locator", &case.locator.to_variant());
    let before = payload.call("the mark", MARK_SCRIPT, &mark);

    payload.evaluate("the update", &script);

    let read = glib::VariantDict::new(None);
    read.insert_value("expected", &end_body.to_variant());
    read.insert_value("afterLocator", &case.after_locator.to_variant());
    read.insert_value("settle", &settle_ms().to_variant());
    let after = payload.call("the read", READ_SCRIPT, &read);
    payload.close();

    let readings = serde_json::json!({
        "before": parse_answer(PAYLOAD, "the mark", &before),
        "after": parse_answer(PAYLOAD, "the read", &after),
    });
    write_readings(PAYLOAD, &out, &readings);
}

/// The payload each anchor test runs inside its cage: builds a view as [`patch_page_payload`]
/// does, keeps every scroll report the page posts to the app's handler, loads the long page
/// under the base URI `WOLF_PATCH_BASE` and scrolls it to [`PATCH_SCROLL_Y`]. It then reads the
/// page with [`ANCHOR_SCRIPT`], evaluates `preview_patch_script` over core's body of the grown
/// source the case `WOLF_PATCH_CASE` names, reads again, evaluates it over the long page's own
/// body, which shrinks the paragraph back, and reads a third time, each update handed the
/// case's cursor. It writes `{"before", "grown", "shrunk"}` to `WOLF_PATCH_OUT`, each reading
/// with `report`, the last scroll report the page posted from the update before it to the end
/// of the reading's settle (`null` for none).
///
/// It returns at once when `WOLF_PATCH_CASE` is unset, as [`patch_page_payload`] does.
#[test]
#[ignore = "the anchor tests' payload, run inside their cage by anchor_readings"]
fn anchor_page_payload() {
    const PAYLOAD: &str = "preview_patch::anchor_page_payload";
    let Some((name, base, out)) = payload_env(PAYLOAD) else {
        return;
    };
    let case = anchor_case(&name);
    let long = source_of(&long_lines());
    let page = page_of(&long);
    let grown_body = render_body(&case.grown, &[]);
    let long_body = render_body(&long, &[]);
    let encode = |body: &str| {
        wolf_gnome::pane_view::preview_patch_script(body, case.cursor).unwrap_or_else(|e| {
            panic!("{PAYLOAD}: preview_patch_script did not encode the body: {e}")
        })
    };
    let grown_script = encode(&grown_body);
    let shrunk_script = encode(&long_body);

    let payload = Payload::open(PAYLOAD);
    let reports: Rc<RefCell<Vec<f64>>> = Rc::default();
    let content = payload.view.user_content_manager().unwrap_or_else(|| {
        panic!("{PAYLOAD}: the preview view has no user content manager to report scrolls to")
    });
    {
        let reports = Rc::clone(&reports);
        content.connect_script_message_received(
            Some(SCROLL_REPORT_HANDLER),
            move |_content, value| reports.borrow_mut().push(value.to_double()),
        );
    }
    payload.load(&page, &base);
    payload.prepare(PATCH_SCROLL_Y);

    let read = |step: &str, since: usize| -> serde_json::Value {
        let arguments = glib::VariantDict::new(None);
        arguments.insert_value("line", &f64::from(ANCHOR_CURSOR_LINE).to_variant());
        arguments.insert_value("grown", &f64::from(case.grown_line).to_variant());
        arguments.insert_value("settle", &settle_ms().to_variant());
        let text = payload.call(step, ANCHOR_SCRIPT, &arguments);
        let mut reading = parse_answer(PAYLOAD, step, &text);
        reading["report"] = serde_json::json!(reports.borrow()[since..].last().copied());
        reading
    };
    let before = read("the read before the updates", 0);
    let since = reports.borrow().len();
    payload.evaluate("the grown update", &grown_script);
    let grown = read("the read after the grown update", since);
    let since = reports.borrow().len();
    payload.evaluate("the shrunk update", &shrunk_script);
    let shrunk = read("the read after the shrunk update", since);
    payload.close();

    let readings = serde_json::json!({ "before": before, "grown": grown, "shrunk": shrunk });
    write_readings(PAYLOAD, &out, &readings);
}

/// Runs case `case` in its own cage through [`patch_page_payload`], prints the readings on a
/// `<test> readings:` line and returns them, as [`cage_readings`] does.
fn patch_readings(test: &str, case: &str) -> serde_json::Value {
    cage_readings(test, PATCH_SCENARIO, "patch", case)
}

/// Runs anchor case `case` in its own cage through [`anchor_page_payload`], prints the readings
/// on a `<test> readings:` line and returns them, as [`cage_readings`] does.
fn anchor_readings(test: &str, case: &str) -> serde_json::Value {
    cage_readings(test, ANCHOR_SCENARIO, "anchor", case)
}

/// Runs `scenario`, which runs the payload `kind` names, in its own cage on case `case`, prints
/// the readings on a `<test> readings:` line and returns them. A cage that fails or writes no
/// readings panics.
///
/// The page is the app's: `preview_page` around `render_body` of the case's start source, the
/// root style an uncapped pane gives, under the base URI of a source in the test's temp cwd. The
/// cage's slot is taken here and freed on return.
fn cage_readings(test: &str, scenario: &str, kind: &str, case: &str) -> serde_json::Value {
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let source_path = cwd.join(PATCH_SOURCE_NAME);
    let source_str = source_path
        .to_str()
        .unwrap_or_else(|| panic!("{test}: {} is not UTF-8", source_path.display()));
    let base = base_uri_for(source_str)
        .unwrap_or_else(|| panic!("{test}: {source_str} gives no preview base URI"));
    let out = runtime_dir.join(PATCH_OUT_NAME);
    clear_evidence(&out, test);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{test}: this test binary's own path is unknown: {e}"));

    let status = cage_command(scenario, &cwd, &runtime_dir)
        .env("PATCH_BIN", &exe)
        .env(PATCH_CASE_ENV, case)
        .env(PATCH_BASE_ENV, &base)
        .env(PATCH_OUT_ENV, &out)
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the {kind} payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the {kind} payload on case {case:?} exited {status}. A 101 is \
         the payload panicking, and its message in the cage log names a failed load, the step \
         whose script failed, preview_patch_script's own error or the deadline; any other code is \
         the cage, its bus or the scenario failing before or around the payload."
    );
    assert!(
        out.exists(),
        "{test}: the cage exited 0 but the payload wrote no readings of case {case:?} to {}: its \
         `--exact` name matched no test, so nothing loaded the page.",
        out.display()
    );
    let text = std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", out.display()));
    eprintln!("{test} readings: {text}");
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{test}: the payload's readings are not JSON: {e}\n{text}"))
}

/// Asserts that the page's body after the update equals core's new body as a document parses
/// it: a page that kept a node it should have replaced, dropped one, or placed the new ones
/// elsewhere has a body that differs.
fn assert_body_equals_cores(test: &str, readings: &serde_json::Value) {
    assert_eq!(
        readings["after"]["equal"],
        serde_json::Value::Bool(true),
        "{test}: after the update the page's body html is not that of core's new body parsed as \
         a document (`equal` read {}): the page holds a node core's body does not, lacks one it \
         does, or holds them in another order. The page has {} top-level element(s) after the \
         update against {} before.",
        readings["after"]["equal"],
        readings["after"]["children"],
        readings["before"]["children"]
    );
}

/// The marked children the update removed from the body, by index.
fn changed(test: &str, readings: &serde_json::Value) -> Vec<u64> {
    readings["after"]["changed"]
        .as_array()
        .unwrap_or_else(|| panic!("{test}: the read returned no `changed` array: {readings}"))
        .iter()
        .map(|k| {
            k.as_u64()
                .unwrap_or_else(|| panic!("{test}: `changed` holds a non-index {k}"))
        })
        .collect()
}

/// GP1. An edit to one paragraph leaves every other top-level element the same node, and both
/// images the same decoded nodes, while the body comes to equal core's.
#[test]
fn an_edit_to_one_paragraph_keeps_every_other_element_under_cage() {
    const TEST: &str = "an_edit_to_one_paragraph_keeps_every_other_element_under_cage";
    let readings = patch_readings(TEST, "edit");
    let before = &readings["before"];
    let located = before["located"].as_i64().unwrap_or(-1);
    assert!(
        located >= 0,
        "{TEST}: premise: no top-level element of the start page starts with \"The second plain \
         paragraph\" (`located` read {}), so there is no edited element to tell from the others. \
         The start page has {} top-level element(s).",
        before["located"],
        before["children"]
    );
    let decoded = serde_json::json!([true, PATCH_PNG_WIDTH]);
    let images_before = before["images"].as_array().cloned().unwrap_or_default();
    assert!(
        images_before.len() == 2 && images_before.iter().all(|im| *im == decoded),
        "{TEST}: premise: the start page's images read {images_before:?} as [complete, \
         naturalWidth], against two of {decoded}: an image the page has not decoded, or a page \
         with another count of images, cannot show whether the update kept them."
    );
    assert_body_equals_cores(TEST, &readings);
    let changed = changed(TEST, &readings);
    assert_eq!(
        changed,
        vec![located as u64],
        "{TEST}: the update removed the start page's top-level elements {changed:?} of {}, \
         against only the edited paragraph's index {located}. Extra indices before {located} are \
         elements above the edit replaced, extra indices after it elements below, and a missing \
         {located} an edited paragraph kept in place.",
        before["children"]
    );
    let images_after = readings["after"]["images"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let kept = serde_json::json!({
        "same": true,
        "complete": true,
        "natural_width": PATCH_PNG_WIDTH,
    });
    assert!(
        images_after.len() == 2 && images_after.iter().all(|im| *im == kept),
        "{TEST}: after the update the page's images read {images_after:?}, against two of \
         {kept}: `same` false is an image replaced by a new node, `complete` false or another \
         `natural_width` an image not decoded after the update."
    );
}

/// GP2. A paragraph inserted mid-document, which moves every line below it, keeps every
/// top-level element the start page had, and the body comes to equal core's.
#[test]
fn an_insertion_keeps_every_element_and_matches_cores_body_under_cage() {
    const TEST: &str = "an_insertion_keeps_every_element_and_matches_cores_body_under_cage";
    let readings = patch_readings(TEST, "insert");
    assert_body_equals_cores(TEST, &readings);
    let changed = changed(TEST, &readings);
    assert!(
        changed.is_empty(),
        "{TEST}: the update removed the start page's top-level elements {changed:?} of {}, \
         against none: an insertion adds elements and replaces nothing, and an element below it \
         differs from core's new one only in the line numbers it carries.",
        readings["before"]["children"]
    );
}

/// GP3. Deleting a paragraph and the blank line before it leaves the body equal to core's.
#[test]
fn a_deletion_matches_cores_body_under_cage() {
    const TEST: &str = "a_deletion_matches_cores_body_under_cage";
    let readings = patch_readings(TEST, "delete");
    assert_body_equals_cores(TEST, &readings);
}

/// GP4. Deleting the blank line between two paragraphs, which joins them into one, leaves the
/// body equal to core's.
#[test]
fn a_join_of_two_paragraphs_matches_cores_body_under_cage() {
    const TEST: &str = "a_join_of_two_paragraphs_matches_cores_body_under_cage";
    let readings = patch_readings(TEST, "join");
    assert_body_equals_cores(TEST, &readings);
}

/// GP5. An edit of the document's first line, its heading, leaves the body equal to core's.
#[test]
fn an_edit_of_the_first_line_matches_cores_body_under_cage() {
    const TEST: &str = "an_edit_of_the_first_line_matches_cores_body_under_cage";
    let readings = patch_readings(TEST, "first");
    assert_body_equals_cores(TEST, &readings);
}

/// GP6. An edit of the document's last line leaves the body equal to core's.
#[test]
fn an_edit_of_the_last_line_matches_cores_body_under_cage() {
    const TEST: &str = "an_edit_of_the_last_line_matches_cores_body_under_cage";
    let readings = patch_readings(TEST, "last");
    assert_body_equals_cores(TEST, &readings);
}

/// GP7. With the cursor-unknown sentinel, under which no anchor resolves, a paragraph wholly
/// above the viewport that grows by many lines leaves the scroll offset where it was, both at
/// once and after [`PATCH_SETTLE`], so the content below the edit moves down by the height it
/// adds.
///
/// Premise, measured on the Linux worker: WebKitGTK's CSS scroll anchoring is on, so a page
/// that keeps the nodes in view moves the offset by the added height unless the update holds
/// it, and a page whose body is replaced whole keeps it.
#[test]
fn an_edit_above_the_viewport_keeps_the_scroll_offset_under_cage() {
    const TEST: &str = "an_edit_above_the_viewport_keeps_the_scroll_offset_under_cage";
    let readings = patch_readings(TEST, "above");
    let before = &readings["before"];
    let after = &readings["after"];
    let scroll_before = before["scroll_y"].as_f64();
    assert_eq!(
        scroll_before,
        Some(PATCH_SCROLL_Y),
        "{TEST}: premise: the long page read `scrollY` {} after scrolling to {PATCH_SCROLL_Y}: \
         a lower offset is a page too short in this window to reach it, which leaves the page at \
         its bottom, where the offset cannot move down whatever the update does.",
        before["scroll_y"]
    );
    let bottom = before["rect"]["bottom"].as_f64();
    assert!(
        bottom.is_some_and(|b| b <= 0.0),
        "{TEST}: premise: paragraph 3's bottom read {} px from the viewport's top (`located` {}), \
         against at most 0: a paragraph in or below the viewport, or none found, is not an edit \
         above it.",
        before["rect"]["bottom"],
        before["located"]
    );
    let old_height = before["rect"]["height"].as_f64().unwrap_or(f64::NAN);
    let new_height = after["after_height"].as_f64().unwrap_or(f64::NAN);
    assert!(
        new_height > old_height,
        "{TEST}: premise: the edited paragraph 3 is {new_height} px tall after the update against \
         {old_height} px before (NaN for none found): an edit that adds no height cannot move the \
         offset, so the test would pass whatever the update does to it."
    );
    assert!(
        after["scroll_after"].as_f64() == scroll_before
            && after["scroll_settled"].as_f64() == scroll_before,
        "{TEST}: the update moved the scroll offset: {} before it, {} just after it and {} after \
         {PATCH_SETTLE:?}. An offset that grew is one carried down with the kept content, an \
         offset that differs only after the settle one that moved late.",
        before["scroll_y"],
        after["scroll_after"],
        after["scroll_settled"]
    );
}

/// Asserts the premises GP8 and GP9 share, on the reading before the updates: the page reached
/// [`PATCH_SCROLL_Y`], and the cursor's anchor sits inside the viewport.
fn assert_anchor_premises(test: &str, readings: &serde_json::Value) {
    let before = &readings["before"];
    assert_eq!(
        before["scroll_y"].as_f64(),
        Some(PATCH_SCROLL_Y),
        "{test}: premise: the long page read `scrollY` {} after scrolling to {PATCH_SCROLL_Y}: a \
         lower offset is a page too short in this window to reach it, which leaves the page at \
         its bottom, where the offset cannot move down whatever the update does.",
        before["scroll_y"]
    );
    let top = before["top"].as_f64();
    let inner = before["inner_height"].as_f64();
    assert!(
        top.zip(inner).is_some_and(|(t, h)| (0.0..=h).contains(&t)),
        "{test}: premise: the cursor's anchor wl-{ANCHOR_CURSOR_LINE}-0 read {} px from the \
         viewport's top in a viewport {} px tall, against inside it: null is no such marker on \
         the page, and a value outside the viewport an anchor the person could not see move.",
        before["top"],
        before["inner_height"]
    );
}

/// Asserts what GP8 and GP9 share once their own premise holds: that the update grows the
/// paragraph and the second update shrinks it back, then that the cursor's anchor keeps its
/// viewport offset within [`ANCHOR_TOLERANCE_PX`] across each update, at once and after
/// [`PATCH_SETTLE`], then that after each update the page's last scroll report is the fraction
/// the page reads after the settle.
///
/// A report that is `null` is no scroll reported after the update, so the app keeps the offset
/// the page had before it; a report that is a number off the fraction is the report of an
/// offset the page no longer has.
fn assert_anchor_holds(test: &str, readings: &serde_json::Value, line: u32) {
    let height = |step: &str| {
        readings[step]["grown_rect"]["height"]
            .as_f64()
            .unwrap_or(f64::NAN)
    };
    let (before, grown, shrunk) = (height("before"), height("grown"), height("shrunk"));
    assert!(
        grown - before > ANCHOR_TOLERANCE_PX,
        "{test}: premise: line {line}'s paragraph is {grown} px tall after the grown update \
         against {before} px before (NaN for none found): an edit that adds no more than \
         {ANCHOR_TOLERANCE_PX} px cannot move the anchor past the tolerance, so the test would \
         pass whatever the update does."
    );
    assert!(
        (shrunk - before).abs() <= ANCHOR_TOLERANCE_PX,
        "{test}: premise: line {line}'s paragraph is {shrunk} px tall after the shrunk update against \
         {before} px before the grown one (NaN for none found): a shrink that does not undo the \
         growth is not the edit the test reads the anchor across."
    );
    let anchor_before = readings["before"]["top"].as_f64().unwrap_or(f64::NAN);
    for step in ["grown", "shrunk"] {
        let reading = &readings[step];
        let now = reading["top"].as_f64().unwrap_or(f64::NAN);
        let settled = reading["top_settled"].as_f64().unwrap_or(f64::NAN);
        assert!(
            (now - anchor_before).abs() <= ANCHOR_TOLERANCE_PX
                && (settled - anchor_before).abs() <= ANCHOR_TOLERANCE_PX,
            "{test}: after the {step} update the cursor's anchor wl-{ANCHOR_CURSOR_LINE}-0 is \
             {now} px from the viewport's top at once and {settled} px after {PATCH_SETTLE:?}, \
             against {anchor_before} px before the updates and a tolerance of \
             {ANCHOR_TOLERANCE_PX} px (NaN for no marker). The offset read {} before and {} \
             just after, and line {line}'s paragraph went from {before} to {grown} px tall and \
             back to {shrunk}.",
            readings["before"]["scroll_y"],
            reading["scroll_y"]
        );
    }
    for step in ["grown", "shrunk"] {
        let reading = &readings[step];
        let fraction = reading["fraction_settled"].as_f64().unwrap_or(f64::NAN);
        let report = reading["report"].as_f64();
        assert!(
            report.is_some_and(|r| (r - fraction).abs() <= REPORT_TOLERANCE),
            "{test}: after the {step} update the page's last scroll report read {}, against the \
             fraction {fraction} the page reads after {PATCH_SETTLE:?}, at `scrollY` {}, within \
             {REPORT_TOLERANCE}. Null is no report after the update, and a number off the \
             fraction the report of another offset.",
            reading["report"],
            reading["scroll_y_settled"]
        );
    }
}

/// GP8, the counterpart of PreviewPatchTests' PP7. With the cursor on a line in view, a
/// paragraph wholly above the viewport that grows by many lines, and then shrinks back, leaves
/// the cursor's anchor at its viewport offset within a pixel, at once and after
/// [`PATCH_SETTLE`], and the page reports the offset each update leaves.
///
/// Premise, measured on the Linux worker: WebKitGTK's CSS scroll anchoring is on and, for an
/// edit wholly above the viewport, keeps the nodes in view where they were by itself, so this
/// test tells an update that keeps the anchor from one that restores the old offset, and GP9
/// tells it from one that leaves the page to WebKit.
#[test]
fn an_edit_above_the_viewport_keeps_the_cursors_anchor_under_cage() {
    const TEST: &str = "an_edit_above_the_viewport_keeps_the_cursors_anchor_under_cage";
    const CASE: &str = "anchor-above";
    let readings = anchor_readings(TEST, CASE);
    assert_anchor_premises(TEST, &readings);
    let line = anchor_case(CASE).grown_line;
    let bottom = readings["before"]["grown_rect"]["bottom"].as_f64();
    assert!(
        bottom.is_some_and(|b| b <= 0.0),
        "{TEST}: premise: line {line}'s paragraph's bottom read {} px from the viewport's top, \
         against at most 0: a paragraph in or below the viewport, or none found, is not an edit \
         above it.",
        readings["before"]["grown_rect"]["bottom"]
    );
    assert_anchor_holds(TEST, &readings, line);
}

/// GP9. With the cursor on a line in view, a paragraph inside the viewport and above the
/// cursor's line that grows by many lines, and then shrinks back, leaves the cursor's anchor at
/// its viewport offset within a pixel, at once and after [`PATCH_SETTLE`], and the page reports
/// the offset each update leaves.
///
/// Premise, measured on the Linux worker: WebKitGTK's CSS scroll anchoring keeps a node near the
/// viewport's top in place, so an edit below that node and above the cursor's line moves the
/// cursor's anchor down unless the update re-anchors it, whether or not the update restores the
/// old offset.
#[test]
fn an_edit_above_the_cursor_in_view_keeps_its_anchor_under_cage() {
    const TEST: &str = "an_edit_above_the_cursor_in_view_keeps_its_anchor_under_cage";
    const CASE: &str = "anchor-inside";
    let readings = anchor_readings(TEST, CASE);
    assert_anchor_premises(TEST, &readings);
    let line = anchor_case(CASE).grown_line;
    let rect = &readings["before"]["grown_rect"];
    let top = rect["top"].as_f64();
    let bottom = rect["bottom"].as_f64();
    let anchor = readings["before"]["top"].as_f64();
    assert!(
        top.is_some_and(|t| t > 0.0) && bottom.zip(anchor).is_some_and(|(b, a)| b < a),
        "{TEST}: premise: line {line}'s paragraph spans {} to {} px from the viewport's top, \
         against a top over 0 and a bottom short of the cursor's anchor at {} px: a paragraph \
         reaching the viewport's top edge is where WebKit's own anchoring holds the page, one \
         reaching the anchor is no edit above it, and null is none found.",
        rect["top"],
        rect["bottom"],
        readings["before"]["top"]
    );
    assert_anchor_holds(TEST, &readings, line);
}
