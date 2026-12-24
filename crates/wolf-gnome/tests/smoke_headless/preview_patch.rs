//! The typing path's DOM tests: each loads a page core renders into a preview web view built by
//! the app's own constructor, updates it in place with `wolf_gnome::pane_view::preview_patch_script`
//! over core's body for one edit, evaluated as the app evaluates it, and asserts what the page
//! kept: which top-level elements and images are the same nodes as before, that the body equals
//! core's new body, and where the scroll offset stays.
//!
//! No app runs. Each test runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`patch_page_payload`], which builds the view, loads the case's start page, marks the
//! page, applies the update, reads it again and writes both readings into the cage's runtime
//! directory. Nothing is captured or OCRed. The images are `data:` URIs, since a view that
//! belongs to no pane gets no image through the `wolf-preview:` scheme.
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

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::{preview_page, render_body, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_gnome::editor_inset::{ColumnCap, EDITOR_PADDING_PX};
use wolf_gnome::preview_width::root_style;

use super::*;

/// The scenario every patch test runs in its cage: this binary, on its payload alone.
const PATCH_SCENARIO: &str = r#"set -eu
exec "$PATCH_BIN" --exact preview_patch::patch_page_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the case the payload runs, a key of [`patch_case`]; unset, the payload
/// does nothing.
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

/// The offset GP7 scrolls the long page to before the edit: far enough down that paragraph 3
/// sits wholly above the viewport, and short of the bottom, so the offset is free to move either
/// way. Measured on the Linux worker, the long page in the cage's window scrolls to under a
/// thousand pixels; GP7's premise checks that this offset is reached.
const PATCH_SCROLL_Y: f64 = 600.0;

/// How long GP7 waits after scrolling, and again after the update, before it reads the offset.
/// Measured on the Linux worker, WebKitGTK's scroll anchoring moved the offset in the update's
/// own task and held it from then to this long after, so a second reading here catches an
/// offset that moves late.
const PATCH_SETTLE: Duration = Duration::from_millis(500);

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
var equal = live.innerHTML === parsed.innerHTML;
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

/// One edit a test applies: the source the page loads, the source core renders for the update,
/// the text the child read before the update starts with, the text the child read after it
/// starts with (`""` for none), and whether the page is scrolled to [`PATCH_SCROLL_Y`] first.
struct PatchCase {
    start: String,
    end: String,
    locator: &'static str,
    after_locator: &'static str,
    scrolled: bool,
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
    }
}

/// A step's answer: the string a script returned, or why there is none.
type Answer = Rc<RefCell<Option<Result<String, String>>>>;

/// The payload's view and the deadline every step waits against.
struct Payload {
    view: webkit6::WebView,
    deadline: Instant,
}

impl Payload {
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
            Some(Err(e)) => panic!("preview_patch::patch_page_payload: {step}: {e}"),
            None => panic!(
                "preview_patch::patch_page_payload: {step}: no answer within {PATCH_DEADLINE:?}"
            ),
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
    let Ok(name) = std::env::var(PATCH_CASE_ENV) else {
        return;
    };
    let base = std::env::var(PATCH_BASE_ENV).unwrap_or_else(|e| {
        panic!("{PAYLOAD}: {PATCH_BASE_ENV} is not set beside {PATCH_CASE_ENV}: {e}")
    });
    let out = std::env::var_os(PATCH_OUT_ENV)
        .unwrap_or_else(|| panic!("{PAYLOAD}: {PATCH_OUT_ENV} is not set beside {PATCH_CASE_ENV}"));
    let case = patch_case(&name);
    let page = preview_page(
        PreviewTheme::Traditional,
        &render_body(&case.start, &[]),
        &root_style(ColumnCap::uncapped(1.0), EDITOR_PADDING_PX, "", None),
    );
    let end_body = render_body(&case.end, &[]);
    let script = wolf_gnome::pane_view::preview_patch_script(&end_body)
        .unwrap_or_else(|e| panic!("{PAYLOAD}: preview_patch_script did not encode the body: {e}"));

    gtk::init().unwrap_or_else(|e| panic!("{PAYLOAD}: GTK did not initialise in the cage: {e}"));
    wolf_gnome::app::pin_unset_xft_dpi();
    let payload = Payload {
        view: wolf_gnome::pane_view::new_preview_view(),
        deadline: Instant::now() + PATCH_DEADLINE,
    };
    let window = gtk::Window::new();
    window.set_child(Some(&payload.view));
    window.present();
    let tick = glib::timeout_add_local(PATCH_TICK, || glib::ControlFlow::Continue);

    let loaded: Answer = Rc::default();
    {
        let loaded = Rc::clone(&loaded);
        payload.view.connect_load_changed(move |_view, event| {
            if event == webkit6::LoadEvent::Finished && loaded.borrow().is_none() {
                loaded.replace(Some(Ok(String::new())));
            }
        });
    }
    {
        let loaded = Rc::clone(&loaded);
        payload
            .view
            .connect_load_failed(move |_view, _event, uri, error| {
                loaded.replace(Some(Err(format!(
                    "the page failed to load at {uri}: {error}"
                ))));
                false
            });
    }
    payload.view.load_html(&page, Some(&base));
    payload.wait("the start page's load", &loaded);

    let settle_ms = PATCH_SETTLE.as_secs_f64() * 1000.0;
    let prepare = glib::VariantDict::new(None);
    let scroll = if case.scrolled { PATCH_SCROLL_Y } else { -1.0 };
    prepare.insert_value("scroll", &scroll.to_variant());
    prepare.insert_value("settle", &settle_ms.to_variant());
    payload.call("the wait for the faces", PREPARE_SCRIPT, &prepare);

    let mark = glib::VariantDict::new(None);
    mark.insert_value("locator", &case.locator.to_variant());
    let before = payload.call("the mark", MARK_SCRIPT, &mark);

    let patched: Answer = Rc::default();
    {
        let patched = Rc::clone(&patched);
        payload.view.evaluate_javascript(
            &script,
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
    payload.wait("the update", &patched);

    let read = glib::VariantDict::new(None);
    read.insert_value("expected", &end_body.to_variant());
    read.insert_value("afterLocator", &case.after_locator.to_variant());
    read.insert_value("settle", &settle_ms.to_variant());
    let after = payload.call("the read", READ_SCRIPT, &read);
    tick.remove();

    let parse = |what: &str, text: &str| -> serde_json::Value {
        serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("{PAYLOAD}: {what} returned no JSON ({e}): {text}"))
    };
    let readings = serde_json::json!({
        "before": parse("the mark", &before),
        "after": parse("the read", &after),
    });
    std::fs::write(&out, readings.to_string()).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to write the readings to {}: {e}",
            Path::new(&out).display()
        )
    });
}

/// Runs case `case` in its own cage through [`patch_page_payload`], prints the readings on a
/// `<test> readings:` line and returns them. A cage that fails or writes no readings panics.
///
/// The page is the app's: `preview_page` around `render_body` of the case's start source, the
/// root style an uncapped pane gives, under the base URI of a source in the test's temp cwd. The
/// cage's slot is taken here and freed on return.
fn patch_readings(test: &str, case: &str) -> serde_json::Value {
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

    let status = cage_command(PATCH_SCENARIO, &cwd, &runtime_dir)
        .env("PATCH_BIN", &exe)
        .env(PATCH_CASE_ENV, case)
        .env(PATCH_BASE_ENV, &base)
        .env(PATCH_OUT_ENV, &out)
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the patch payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the patch payload on case {case:?} exited {status}. A 101 is \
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

/// GP7. A paragraph wholly above the viewport that grows by many lines leaves the scroll offset
/// where it was, both at once and after [`PATCH_SETTLE`], so the content below the edit moves
/// down by the height it adds.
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
