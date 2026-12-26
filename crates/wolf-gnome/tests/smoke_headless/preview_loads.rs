//! The full-load smokes: what WebKitGTK reports of a full load another supersedes, in a preview
//! view the app's own constructor builds. A load handed to the view before the last one reports
//! `Started` replaces it with no event of its own; one handed after cancels that one, which
//! reports its cancel and then its `Finished` before the new load starts.
//! `preview_ui::FullLoad`'s rule rests on both, which `pane_views.rs`'s FL3 tests over the
//! sequences these smokes read.
//!
//! No app runs. Each smoke runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`load_events_payload`], which builds the view, hands it two of core's pages through
//! `load_html`, the second at once or at the first's `Started`, and writes each page handed and
//! each load event the view reports to a file in the cage's runtime directory.
//!
//! | ID | Test |
//! | --- | --- |
//! | FL1 | [`a_load_superseded_before_it_starts_reports_nothing_under_cage`] |
//! | FL2 | [`a_load_superseded_after_it_starts_still_finishes_under_cage`] |

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gtk::glib;
use gtk::prelude::*;
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::{preview_page, render_body, PreviewTheme};

use super::*;

/// The scenario each smoke runs in its cage: this binary, on its payload alone.
const FL_SCENARIO: &str = r#"set -eu
exec "$FL_BIN" --exact preview_loads::load_events_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the file the payload writes the events to; unset, the payload does nothing.
const FL_OUT_ENV: &str = "WOLF_LOADS_OUT";

/// The variable saying when the payload hands its second page: [`AT_ONCE`] or [`AT_STARTED`].
const FL_WHEN_ENV: &str = "WOLF_LOADS_WHEN";

/// The second page handed right after the first, before the view reports anything.
const AT_ONCE: &str = "at-once";

/// The second page handed at the first's `Started`.
const AT_STARTED: &str = "at-started";

/// The events file's name in the cage's runtime directory.
const FL_OUT_NAME: &str = "wolf_gnome_load_events.txt";

/// How long the payload runs at most. Widen it, never tighten it, when a loaded host misses it.
const FL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the view must report nothing after a `Finished` before the payload ends, so that a
/// load that starts after another's finish is read too.
const FL_QUIET: Duration = Duration::from_secs(2);

/// How often the payload's main loop wakes while it waits, so that [`FL_QUIET`] and
/// [`FL_DEADLINE`] are reached when nothing else wakes it.
const FL_TICK: Duration = Duration::from_millis(100);

/// The payload each smoke runs inside its cage: hands a view from
/// `wolf_gnome::pane_view::new_preview_view`, in a presented window, core's page of one document
/// and then of another through `load_html`, the second when [`FL_WHEN_ENV`] says, and writes to
/// the file [`FL_OUT_ENV`] names a line per page handed, `hand`, and per event the view reports:
/// `started`, `redirected`, `committed` or `finished` for a `load-changed`, and for a
/// `load-failed` `cancelled` when its error is `webkit6::NetworkError::Cancelled` and `failed`
/// otherwise. It writes once a `Finished` has been followed by [`FL_QUIET`] with no event, and
/// panics at [`FL_DEADLINE`].
///
/// It returns at once when [`FL_OUT_ENV`] is unset, as wolf-core's re-executed payloads do, so a
/// run of the ignored tests outside a smoke's cage passes it.
#[test]
#[ignore = "the full-load smokes' payload, run inside their cage by load_events"]
fn load_events_payload() {
    const PAYLOAD: &str = "preview_loads::load_events_payload";
    let Some(out) = std::env::var_os(FL_OUT_ENV) else {
        return;
    };
    let when = std::env::var(FL_WHEN_ENV)
        .unwrap_or_else(|e| panic!("{PAYLOAD}: {FL_WHEN_ENV} is not set beside {FL_OUT_ENV}: {e}"));
    assert!(
        when == AT_ONCE || when == AT_STARTED,
        "{PAYLOAD}: {FL_WHEN_ENV} is {when:?}, neither {AT_ONCE:?} nor {AT_STARTED:?}"
    );
    let page = |text: &str| preview_page(PreviewTheme::Traditional, &render_body(text, &[]), "");
    let first = page("# First\n\nThe first page.\n");
    let second = page("# Second\n\nThe second page.\n");

    gtk::init().unwrap_or_else(|e| panic!("{PAYLOAD}: GTK did not initialise in the cage: {e}"));
    wolf_gnome::app::pin_unset_xft_dpi();
    let view = wolf_gnome::pane_view::new_preview_view();
    let window = gtk::Window::new();
    window.set_child(Some(&view));
    window.present();

    let events: Rc<RefCell<Vec<(&'static str, Instant)>>> = Rc::default();
    let note = |events: &RefCell<Vec<(&'static str, Instant)>>, event: &'static str| {
        events.borrow_mut().push((event, Instant::now()));
    };
    {
        let events = Rc::clone(&events);
        let second = second.clone();
        let at_started = when == AT_STARTED;
        view.connect_load_changed(move |view, event| {
            let name = match event {
                webkit6::LoadEvent::Started => "started",
                webkit6::LoadEvent::Redirected => "redirected",
                webkit6::LoadEvent::Committed => "committed",
                webkit6::LoadEvent::Finished => "finished",
                _ => "other",
            };
            note(&events, name);
            let handed = events.borrow().iter().filter(|(e, _)| *e == "hand").count();
            if at_started && name == "started" && handed == 1 {
                note(&events, "hand");
                view.load_html(&second, None);
            }
        });
    }
    {
        let events = Rc::clone(&events);
        view.connect_load_failed(move |_view, _event, _uri, error| {
            let cancelled = error.matches(webkit6::NetworkError::Cancelled);
            note(&events, if cancelled { "cancelled" } else { "failed" });
            false
        });
    }
    note(&events, "hand");
    view.load_html(&first, None);
    if when == AT_ONCE {
        note(&events, "hand");
        view.load_html(&second, None);
    }

    let settled = || {
        let events = events.borrow();
        events.iter().any(|(e, _)| *e == "finished")
            && events
                .last()
                .is_some_and(|(_, at)| at.elapsed() >= FL_QUIET)
    };
    let tick = glib::timeout_add_local(FL_TICK, || glib::ControlFlow::Continue);
    let context = glib::MainContext::default();
    let deadline = Instant::now() + FL_DEADLINE;
    while !settled() && Instant::now() < deadline {
        context.iteration(true);
    }
    tick.remove();

    let names: Vec<&str> = events.borrow().iter().map(|(e, _)| *e).collect();
    assert!(
        settled(),
        "{PAYLOAD}: no Finished followed by {FL_QUIET:?} with no event within {FL_DEADLINE:?}; \
         the events were {names:?}"
    );
    let lines: String = names.iter().map(|name| format!("{name}\n")).collect();
    std::fs::write(&out, lines).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to write the events to {}: {e}",
            Path::new(&out).display()
        )
    });
}

/// Runs [`load_events_payload`] in a cage of its own with the second page handed `when`, and
/// returns the events it wrote but `committed` and `redirected`, which neither these smokes nor
/// `FullLoad` reads. A cage that fails or writes no events panics.
fn load_events(test: &str, when: &str) -> Vec<String> {
    let runtime_dir = require_smoke_env();
    let out = runtime_dir.join(FL_OUT_NAME);
    clear_evidence(&out, test);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{test}: this test binary's own path is unknown: {e}"));
    let status = cage_command(FL_SCENARIO, &make_temp_cwd(), &runtime_dir)
        .env("FL_BIN", &exe)
        .env(FL_OUT_ENV, &out)
        .env(FL_WHEN_ENV, when)
        .status()
        .unwrap_or_else(|e| panic!("{test}: failed to spawn `cage` for the load payload: {e}"));
    assert!(
        status.success(),
        "{test}: the cage running the load payload exited {status}. A 101 is the payload \
         panicking, and its message in the cage log names the deadline; any other code is the \
         cage, its bus or the scenario failing before or around the payload."
    );
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| {
        panic!(
            "{test}: the cage exited 0 but the payload wrote no events to {}: {e}. Its `--exact` \
             name matched no test, so nothing loaded a page.",
            out.display()
        )
    });
    text.lines()
        .filter(|line| *line != "committed" && *line != "redirected")
        .map(str::to_owned)
        .collect()
}

/// **A load handed to a page's view before the last one reports `Started` replaces it, which
/// reports nothing: one `Started` and one `Finished` follow the two loads.**
#[test]
fn a_load_superseded_before_it_starts_reports_nothing_under_cage() {
    const SMOKE: &str = "a_load_superseded_before_it_starts_reports_nothing_under_cage";
    let events = load_events(SMOKE, AT_ONCE);
    eprintln!("{SMOKE} readings: {events:?}");
    assert_eq!(
        events,
        ["hand", "hand", "started", "finished"],
        "{SMOKE}: two pages handed to the view at once must give one Started and one Finished, \
         the second page's. A Finished for each means a superseded load's finish is reported, \
         which FullLoad would take for the last load's; a `cancelled` or `failed` means the first \
         load reports a failure"
    );
}

/// **A load handed to a page's view after the last one reports `Started` cancels that one, which
/// still finishes: its cancel and its `Finished` come, and the new load's `Started` and
/// `Finished` after them.**
#[test]
fn a_load_superseded_after_it_starts_still_finishes_under_cage() {
    const SMOKE: &str = "a_load_superseded_after_it_starts_still_finishes_under_cage";
    let events = load_events(SMOKE, AT_STARTED);
    eprintln!("{SMOKE} readings: {events:?}");
    assert_eq!(
        events,
        [
            "hand",
            "started",
            "hand",
            "cancelled",
            "finished",
            "started",
            "finished"
        ],
        "{SMOKE}: a page handed at the first's Started must cancel the first, which reports its \
         cancel and then its Finished, then start and finish itself. A lone Finished means the \
         superseded load reports nothing after its Started, so FullLoad would wait on a Finished \
         that never comes. No `cancelled` means the first ran on to its finish, which FullLoad \
         takes alike but its doc does not describe; a `failed` means it failed another way"
    );
}
