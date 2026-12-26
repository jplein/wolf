//! The swap check: [`script`] times the page logic's `swap()` in a loaded preview page for a body
//! of [`PARAGRAPHS`] paragraphs and for one of four times as many, and [`check`] judges the ratio
//! of the two times, as specs/markdown-stylesheet.md#selector-cost says.
//!
//! A swap that costs time in proportion to the body's children makes the ratio about four, and
//! one that costs in proportion to their square about sixteen, which a rule of an embedded sheet
//! can make it; [`RATIO_BOUND`] lies between the two. The two readings are taken one after the
//! other in one page, so a slow or busy machine moves both. Each front-end runs [`script`] through
//! its web view's call-async API in a preview page that has finished loading, and passes the
//! string it returns to [`check`].

use serde::Deserialize;

use super::active_range::ACTIVE_RANGE_SCRIPT;
use super::render_body;

/// The paragraphs of the smaller body [`script`] swaps in; the larger holds four times as many.
pub const PARAGRAPHS: usize = 1000;

/// How many times [`script`] times each body's swap, after one swap it does not time.
pub const RUNS: usize = 3;

/// The most the larger body's least swap time may be, in multiples of the smaller's.
pub const RATIO_BOUND: f64 = 8.0;

/// What [`script`] runs after it installs the page logic and declares `runs` and `bodies`.
const SWAP_SCRIPT: &str = r#"const wolf = window.__wolfInPlace;
const times = (body) => {
  wolf.swap(body);
  void document.body.offsetHeight;
  const took = [];
  for (let i = 0; i < runs; i += 1) {
    const start = performance.now();
    wolf.swap(body);
    took.push(performance.now() - start);
    void document.body.offsetHeight;
  }
  return took;
};
const [small, large] = bodies.map((body) => times(body));
return JSON.stringify({ small, large });
"#;

/// The Markdown of `count` paragraphs, each one line of words, some of them emphasized.
fn paragraphs(count: usize) -> String {
    (1..=count)
        .map(|n| {
            format!(
                "Paragraph *{n}* of *the* **body**, *a* _short_ *line* of *plain* **words**.\n\n"
            )
        })
        .collect()
}

/// The script a front-end runs in a loaded preview page, as the body of an async function.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`], then swaps in the body [`render_body`] renders of
/// [`PARAGRAPHS`] paragraphs, and then the one of four times as many: each once untimed and then
/// [`RUNS`] times timed, over itself, with a layout after each swap. It returns
/// `{"small":[…],"large":[…]}`, each body's times in milliseconds, as a JSON string for
/// [`check`].
#[must_use]
pub fn script() -> String {
    let body = |count| serde_json::Value::from(render_body(&paragraphs(count), &[])).to_string();
    format!(
        "{ACTIVE_RANGE_SCRIPT}\nconst runs = {RUNS};\nconst bodies = [{}, {}];\n{SWAP_SCRIPT}",
        body(PARAGRAPHS),
        body(4 * PARAGRAPHS)
    )
}

/// What [`script`] returns: each body's swap times, in milliseconds.
#[derive(Deserialize)]
struct Reading {
    small: Vec<f64>,
    large: Vec<f64>,
}

/// Judges `reading`, the string [`script`] returned. It answers `Ok` with a line that gives each
/// body's least swap time and their ratio when that ratio is at most [`RATIO_BOUND`], and `Err`
/// with a line saying why not: a ratio past the bound, a reading that is not [`script`]'s, a
/// body with no time, or a smaller body whose least time reads none.
pub fn check(reading: &str) -> Result<String, String> {
    let Reading { small, large } = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the swap script's: {e}: {reading}"))?;
    fn least(times: &[f64]) -> Option<f64> {
        times.iter().copied().reduce(f64::min)
    }
    let (Some(least_small), Some(least_large)) = (least(&small), least(&large)) else {
        return Err(format!(
            "a body has no swap time: the smaller's {small:?}, the larger's {large:?}"
        ));
    };
    if least_small <= 0.0 {
        return Err(format!(
            "the smaller body's least swap reads {least_small} ms, so no ratio reads: its times \
             {small:?}, the larger's {large:?}"
        ));
    }
    let ratio = least_large / least_small;
    let line = format!(
        "the larger body's least swap took {least_large} ms, {ratio:.2} times the smaller's \
         {least_small} ms, against a bound of {RATIO_BOUND}; the times {small:?} and {large:?}"
    );
    if ratio <= RATIO_BOUND {
        Ok(line)
    } else {
        Err(format!(
            "{line}: a rule of an embedded sheet makes a change to the body's children cost \
             time in proportion to their count (specs/markdown-stylesheet.md#selector-cost)"
        ))
    }
}
