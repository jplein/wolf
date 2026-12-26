//! The Linux program of `tools/webview-probe.sh`, which builds it and runs it under `cage` as
//! `webview_probe ANSWERS ERROR WIDTH HEIGHT KIND PAGE ROOT_STYLE THEME STEP...`.
//!
//! It loads `PAGE` into a preview web view from [`wolf_gnome::pane_view::new_preview_view`], sized
//! `WIDTH`×`HEIGHT` CSS pixels: the file's text when `KIND` is `html`, or core's page for it under
//! `ROOT_STYLE` in the theme whose [`PreviewTheme::name`] is `THEME` when `KIND` is `markdown`.
//! It then runs each `STEP` file's text in order, as the body of an async function in the view's
//! default world, and appends each answer, which must be a string, to `ANSWERS` as one line. It
//! exits `0` when every step answered; `1`, after writing one line to `ERROR`, when the page did
//! not load, a step failed or answered no string, or either outran [`STEP_TIMEOUT`]; and `2`,
//! writing `ERROR` too, on arguments, a `THEME` no theme has or a file it cannot use.

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: see crates/wolf-gnome/src/pane_view/preview.rs.
use webkit6::prelude::WebViewExt;

use wolf_core::markdown::{preview_page, render_body, PreviewTheme};

/// How long the page's load, and then each step, may take before the run fails.
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// How often the main loop wakes while it waits, so that [`STEP_TIMEOUT`] is reached when
/// nothing else wakes it.
const TICK: Duration = Duration::from_millis(100);

/// How a run ends short of every step answering: its exit status, `1` for the page or a step and
/// `2` for arguments or a file it cannot use, and the line it writes to `ERROR`.
struct Failure {
    status: u8,
    line: String,
}

impl Failure {
    fn new(status: u8, line: impl Into<String>) -> Self {
        Self {
            status,
            line: line.into(),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            if let Some(error) = args.get(1) {
                // Best effort: the wrapper reports a missing line along with the exit status.
                let _ = std::fs::write(error, format!("{}\n", failure.line));
            }
            eprintln!("webview_probe: {}", failure.line);
            ExitCode::from(failure.status)
        }
    }
}

/// Reads `path` whole, or fails with exit status `2`.
fn read(path: &str) -> Result<String, Failure> {
    std::fs::read_to_string(path).map_err(|e| Failure::new(2, format!("cannot read {path}: {e}")))
}

/// Iterates the default main context until `done` holds or [`STEP_TIMEOUT`] passes, and returns
/// `done()`.
fn wait(done: impl Fn() -> bool) -> bool {
    let tick = glib::timeout_add_local(TICK, || glib::ControlFlow::Continue);
    let context = glib::MainContext::default();
    let deadline = Instant::now() + STEP_TIMEOUT;
    while !done() && Instant::now() < deadline {
        context.iteration(true);
    }
    tick.remove();
    done()
}

fn run(args: &[String]) -> Result<(), Failure> {
    let usage = || {
        Failure::new(
            2,
            "usage: webview_probe ANSWERS ERROR WIDTH HEIGHT KIND PAGE ROOT_STYLE THEME STEP...",
        )
    };
    let [answers_path, _, width, height, kind, page_path, root_style, theme, step_paths @ ..] =
        args
    else {
        return Err(usage());
    };
    let Some(theme) = PreviewTheme::ALL
        .into_iter()
        .find(|t| t.name() == theme.as_str())
    else {
        return Err(Failure::new(2, format!("no theme is named {theme:?}")));
    };
    let size = |text: &str| text.parse::<i32>().ok().filter(|&n| n > 0);
    let (Some(width), Some(height)) = (size(width), size(height)) else {
        return Err(usage());
    };
    if step_paths.is_empty() || !matches!(kind.as_str(), "html" | "markdown") {
        return Err(usage());
    }
    let source = read(page_path)?;
    let steps = step_paths
        .iter()
        .map(|path| read(path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut answers = File::create(answers_path)
        .map_err(|e| Failure::new(2, format!("cannot write {answers_path}: {e}")))?;
    let page = if kind == "html" {
        source
    } else {
        preview_page(theme, &render_body(&source, &[]), root_style)
    };

    gtk::init().map_err(|e| Failure::new(2, format!("GTK did not initialise: {e}")))?;
    wolf_gnome::app::pin_unset_xft_dpi();
    let view = wolf_gnome::pane_view::new_preview_view();
    view.set_size_request(width, height);
    view.set_halign(gtk::Align::Start);
    view.set_valign(gtk::Align::Start);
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
        view.connect_load_failed(move |_view, _event, _uri, error| {
            if loaded.borrow().is_none() {
                loaded.replace(Some(Err(error.message().to_string())));
            }
            false
        });
    }
    view.load_html(&page, None);
    if !wait(|| loaded.borrow().is_some()) {
        let line = format!(
            "the page did not finish loading within {} s",
            STEP_TIMEOUT.as_secs()
        );
        return Err(Failure::new(1, line));
    }
    if let Some(Err(reason)) = loaded.take() {
        return Err(Failure::new(1, format!("the page did not load: {reason}")));
    }

    for (index, body) in steps.iter().enumerate() {
        let step = index + 1;
        let answer: Rc<RefCell<Option<Result<String, String>>>> = Rc::default();
        {
            let answer = Rc::clone(&answer);
            view.call_async_javascript_function(
                body,
                None,
                None,
                None,
                gio::Cancellable::NONE,
                move |result| {
                    let read = match result {
                        Ok(value) if value.is_string() => Ok(value.to_str().to_string()),
                        Ok(_) => Err(format!("step {step} answered no string")),
                        Err(e) => Err(format!("step {step}: {}", e.message())),
                    };
                    answer.replace(Some(read));
                },
            );
        }
        if !wait(|| answer.borrow().is_some()) {
            let line = format!(
                "step {step} gave no answer within {} s",
                STEP_TIMEOUT.as_secs()
            );
            return Err(Failure::new(1, line));
        }
        match answer.take() {
            Some(Ok(json)) => writeln!(answers, "{json}")
                .and_then(|()| answers.flush())
                .map_err(|e| Failure::new(2, format!("cannot write {answers_path}: {e}")))?,
            Some(Err(line)) => return Err(Failure::new(1, line)),
            None => unreachable!("wait returned with an answer"),
        }
    }
    Ok(())
}
