//! The page logic's cost checks, as specs/edit-in-place-page.md#active-range says: each a script
//! a front-end runs through its web view's call-async API in a preview page that has finished
//! loading, and a judge of the string the script returns.
//!
//! [`cost_script`] times each call [`BOUNDS`] names in the long document's body and in the body of
//! the long document of a tenth of its lines, and [`cost_check`] judges each call's ratio of the
//! two bodies' least times against its bound. [`swap_script`] times a `swap()` of the long
//! document's body before and after the calls that could leave a live range, and [`swap_check`]
//! judges the least time of each later swap against [`SWAP_BOUND`] times that of the first.
//!
//! A call that walks the body costs ten times as much in the long body or more, and one that
//! reads by halves and lays out what it changes costs less: the layout of a change still grows
//! with the parts, so each call has a bound of its own. Both bodies are timed in one page, and a
//! call that changes the page is timed once in each of [`RUNS`] rounds of both bodies, so that a
//! slow or busy spell of the machine meets the runs of both rather than those of one.

use serde::Deserialize;
use std::collections::BTreeMap;

use super::active_range::ACTIVE_RANGE_SCRIPT;
use super::long_document::{generate, DEFAULT_LINES};
use super::render_body;

/// How far down each body's paragraphs the timed range stands, as a fraction of their count.
pub const FRACTION: f64 = 0.5;

/// The source lines, its blank line included, of the paragraph [`cost_script`] makes active,
/// between two paragraphs of one line each, so that both bodies time ranges of one shape.
pub const SPAN: usize = 14;

/// How many paragraphs below the active one the landing [`cost_script`] times makes active.
pub const LANDING_BELOW: usize = 50;

/// How many runs [`cost_script`] times of each call in each body: of a call that changes the page,
/// one in each of as many rounds of both bodies, each after a call it does not time, and of a call
/// that reads it, as many in a row after one it does not time.
pub const RUNS: usize = 5;

/// The least time a counted run reads, but one of [`MOST_CALLS`] calls: a run that reads less
/// doubles its call's loop and runs again, and each later run of the call loops at least as many
/// times, so that the page's clock, which reads whole milliseconds in `WKWebView`, reads every
/// counted run to a few percent.
pub const LEAST_MS: f64 = 40.0;

/// The most calls a run's loop makes, however short one call reads.
pub const MOST_CALLS: usize = 1 << 16;

/// Each call [`cost_script`] times, and the most its least time in the long body may be, in
/// multiples of its least time in the body of a tenth of the lines.
pub const BOUNDS: &[(&str, f64)] = &[
    ("typed", 5.0),
    ("view", 4.0),
    ("after", 5.5),
    ("before", 5.5),
    ("fewer", 8.0),
    ("cycle", 5.5),
    ("past", 2.0),
    ("turns", 3.5),
    ("landing", 4.5),
    ("paint", 4.0),
    ("hit-slot", 2.0),
    ("hit-text", 3.5),
];

/// How many `view()` calls [`swap_script`] makes before the swaps it times after them.
pub const VIEWS: usize = 100;

/// How many ranges the string [`swap_script`] paints holds.
pub const RANGES: usize = 5000;

/// How many times [`swap_script`] times each swap, after one swap it does not time.
pub const SWAP_RUNS: usize = 3;

/// The most a swap after the calls may take, in multiples of the swap before them.
pub const SWAP_BOUND: f64 = 2.0;

/// The helpers both scripts declare after the page logic: each body's paragraphs, a presentation
/// of one, a layout, a clock and a front-end's present, as `tools/page-cost.js` composes them.
const HELPERS: &str = r#"const W = window.__wolfInPlace;
const layout = () => document.documentElement.scrollHeight;
const cell = parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
const clock = (f) => {
  const start = performance.now();
  f();
  return performance.now() - start;
};
const paragraphs = () =>
  Array.from(document.querySelectorAll('p[data-wolf-unit]'), (el) => {
    const [first, last] = el.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
    return { first, last, el };
  });
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
let land = 0;
const pres = (u, rows, typed, extra) => ({
  frame: { version: 1, first: u.first, last: u.last, rows, anchor: 0, act,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 },
    whole: false, land: { seq: land, row: null }, ...extra },
  lines: Array.from({ length: rows }, (_, k) =>
    [run((k === 0 ? typed : '') + 'row ' + k + ' of the raw source')]),
  cursor: { row: 0, col: typed.length, shape: 'Block', percentage: 100, text: 'r', bold: false,
    italic: false, fill: null, glyph: null },
  focused: true,
});
const present = (u, rows, typed, extra) => {
  W.present(pres(u, rows, typed, extra), window.scrollY);
  layout();
};
const show = (u, rows) => {
  act += 1;
  present(u, rows, '');
  window.scrollTo(0, Math.round(W.slot().top - 200));
  layout();
};
W.metrics();
await document.fonts.ready;
"#;

/// What [`cost_script`] runs after it declares `bodies`, `fraction`, `span`, `below`, `runs`,
/// `least` and `most`.
const COST_SCRIPT: &str = r#"const lines = (u) => u.last - u.first + 1;
// The first paragraph from `fraction` of the way down whose unit spans `span` lines, between two
// paragraphs of one line.
const pick = (units, from) => {
  for (let k = Math.max(from, 1); k < units.length - 1; k += 1) {
    const [a, u, b] = [units[k - 1], units[k], units[k + 1]];
    const spans = lines(a) === 2 && lines(u) === span && lines(b) === 2;
    if (spans && a.last + 1 === u.first && u.last + 1 === b.first) {
      return k;
    }
  }
  return -1;
};
// The rows that make a unit's slot as tall as its rendered form, so no part below it moves.
const fit = (u) => {
  act += 1;
  present(u, 4, '');
  return Math.max(1, Math.round(4 - JSON.parse(W.view()).grown));
};
// Each timed call's loop length, by its place among the calls the script times, kept from one
// round to the next.
const loops = [];
let place = 0;
// `count` runs of `call` after one untimed, each a loop's time over `per` times its length. A run
// under `least` ms doubles the loop and runs again, unless the loop has reached `most` calls.
const timed = (call, count, per = 1) => {
  call();
  const loop = (n) => clock(() => { for (let i = 0; i < n; i += 1) call(); });
  let n = loops[place] || 1;
  const ms = [];
  while (ms.length < count) {
    const took = loop(n);
    if (took < least && n < most) {
      n *= 2;
    } else {
      ms.push(took / (n * per));
    }
  }
  loops[place] = n;
  place += 1;
  return ms;
};
// Swaps `body` in and makes active its paragraph, beside its neighbours and the landing's unit.
const setup = (body, times) => {
  W.deactivate();
  W.swap(body);
  layout();
  const key = document.body.firstChild.getAttribute('data-wolf-key');
  const children = Array.from(document.body.children).slice(1);
  const parts = children.filter((c) => c.localName === 'wolf-part' &&
    c.getAttribute('data-wolf-part') === key).length;
  const units = paragraphs();
  const k = pick(units, Math.floor(units.length * fraction));
  const shape = { children: children.length, parts, paragraph: k, times };
  if (k < 0) {
    return { shape };
  }
  const [mid, after, before] = [units[k], units[k + 1], units[k - 1]];
  const far = units[Math.min(k + below, units.length - 1)];
  shape.rows = [mid, after, before, far].map(fit);
  show(mid, shape.rows[0]);
  return { shape, mid, after, before, far };
};
// The calls that change the page, each body's timed before any read that could leave a live range,
// so that no range a read leaves makes a change dearer.
const changes = ({ shape, mid, after, before, far }) => {
  const { times } = shape;
  const [rows, rowsAfter, rowsBefore, rowsFar] = shape.rows;
  let typed = 0;
  times.typed = timed(() => {
    act += 1;
    typed = (typed % 30) + 1;
    present(mid, rows, 'x'.repeat(typed));
  }, 1);
  const there = (u, n) => () => {
    act += 1;
    present(u, n, '');
    act += 1;
    present(mid, rows, '');
  };
  times.after = timed(there(after, rowsAfter), 1, 2);
  times.before = timed(there(before, rowsBefore), 1, 2);
  show(mid, rows + 1);
  times.fewer = timed(() => {
    act += 1;
    present(mid, rows, '');
    act += 1;
    present(mid, rows + 1, '');
  }, 1, 2);
  times.cycle = timed(() => {
    W.deactivate();
    layout();
    W.activate(mid.first, mid.last, rows * cell);
    layout();
  }, 1, 2);
  // A range past the document's end, which no unit holds: the call changes nothing, so it times
  // finding the range's parts.
  times.past = timed(() => present({ first: 1e6, last: 1e6 }, rows, ''), 1);
  show(mid, rows);
  const whole = (word) => pres(mid, 29, word, { whole: true });
  times.turns = timed(() => {
    W.present(whole('whole'), window.scrollY);
    layout();
    W.present(whole('typed'), window.scrollY);
    layout();
    land += 1;
    present(mid, rows, 'range');
  }, 1, 3);
  times.landing = timed(() => {
    W.present(whole('whole'), window.scrollY);
    layout();
    land += 1;
    present(far, rowsFar, 'range', { land: { seq: land, row: 10 } });
    act += 1;
    present(mid, rows, '');
  }, 1, 3);
};
// The calls that read the page, `view()` after a typed character's presentation.
const reads = ({ shape, mid, after }) => {
  const { times } = shape;
  act += 1;
  present(mid, shape.rows[0], 'x');
  times.view = timed(() => W.view(), runs);
  const one = JSON.stringify({ version: 1,
    sets: [{ name: 'wolf-search', ranges: [[after.first, after.last, 0, 5]] }] });
  times.paint = timed(() => W.paint(one), runs);
  W.paint('');
  const slot = W.slot();
  const slotTop = slot.top - window.scrollY;
  times['hit-slot'] = timed(() => W.hit(slot.left + 40, slotTop + 5), runs);
  const text = after.el.getBoundingClientRect();
  times['hit-text'] = timed(() => W.hit(text.left + 40, text.top + 5), runs);
};
// Each call's runs in each body: those that change the page once in each of `runs` rounds of both
// bodies, all before those that read it, so that a busy spell meets both bodies' runs alike.
const timesOf = bodies.map(() => ({}));
const keep = (i, times) => {
  for (const [name, ms] of Object.entries(times)) {
    timesOf[i][name] = (timesOf[i][name] || []).concat(ms);
  }
};
let shapes = null;
for (let r = 0; r < runs; r += 1) {
  place = 0;
  const round = bodies.map((body, i) => {
    const s = setup(body, {});
    if (s.mid) {
      changes(s);
    }
    keep(i, s.shape.times);
    return s.shape;
  });
  shapes = shapes || round;
}
bodies.forEach((body, i) => {
  const s = setup(body, {});
  if (s.mid) {
    reads(s);
  }
  keep(i, s.shape.times);
});
W.deactivate();
const [short, long] = shapes.map((shape, i) => ({ ...shape, times: timesOf[i] }));
return JSON.stringify({ short, long });
"#;

/// What [`swap_script`] runs after it declares `body`, `runs`, `views` and `ranges`.
const SWAP_SCRIPT: &str = r#"const swaps = () => {
  W.swap(body);
  void document.body.offsetHeight;
  return Array.from({ length: runs }, () => {
    const start = performance.now();
    W.swap(body);
    const ms = performance.now() - start;
    void document.body.offsetHeight;
    return ms;
  });
};
const before = swaps();
const units = paragraphs();
const k = Math.floor(units.length / 2);
show(units[k], 8);
for (let i = 0; i < views; i += 1) {
  W.view();
}
const afterViews = swaps();
show(paragraphs()[k], 8);
const text = paragraphs()[k + 1].el.getBoundingClientRect();
const answered = W.hit(text.left + 40, text.top + 5) !== null;
const afterHit = swaps();
const all = paragraphs();
show(all[k], 8);
W.paint(JSON.stringify({ version: 1, sets: [{ name: 'wolf-search', ranges: Array.from(
  { length: ranges }, (_, i) => [all[i % all.length].first, all[i % all.length].last, 0, 3]) }] }));
act += 1;
present(all[k + 3], 8, '');
const highlight = CSS.highlights.get('wolf-search');
const painted = highlight ? highlight.size : 0;
const afterPaint = swaps();
return JSON.stringify({ before, views: afterViews, hit: afterHit, paint: afterPaint, answered,
  painted });
"#;

/// The body [`render_body`] renders of the long document of `lines` lines, as a JavaScript string.
fn body(lines: usize) -> String {
    serde_json::Value::from(render_body(&generate(lines), &[])).to_string()
}

/// The cost check's script, as the body of an async function.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`] and, for the body [`render_body`] renders of the long
/// document of [`DEFAULT_LINES`] lines divided by ten and then of [`DEFAULT_LINES`], swaps the body
/// in and makes active the first paragraph from [`FRACTION`] of the way down whose unit spans
/// [`SPAN`] lines between two paragraphs of one line, each in a slot as tall as its rendered form.
/// It times each call [`BOUNDS`] names, each followed by a layout, in [`RUNS`] runs of a loop of
/// calls, each run at least [`LEAST_MS`] long: a shorter one doubles the loop, to at most
/// [`MOST_CALLS`] calls, and runs again. It times the calls that change the page in [`RUNS`]
/// rounds, each a run of every such call in both bodies, the shorter first, with each body swapped
/// in anew, and then those that read it, [`RUNS`] runs in a row in each body. It returns
/// `{"short":…,"long":…}`, each `{children, parts, paragraph, rows, times}`: the body's children
/// after the key's span, the parts among them, the active paragraph's index, the rows of its slot,
/// its neighbours' and the landing's, and each call's runs, their times in milliseconds, as a JSON
/// string for [`cost_check`].
#[must_use]
pub fn cost_script() -> String {
    format!(
        "{ACTIVE_RANGE_SCRIPT}\n{HELPERS}const bodies = [{}, {}];\nconst fraction = {FRACTION};\n\
         const span = {SPAN};\nconst below = {LANDING_BELOW};\nconst runs = {RUNS};\n\
         const least = {LEAST_MS};\nconst most = {MOST_CALLS};\n{COST_SCRIPT}",
        body(DEFAULT_LINES / 10),
        body(DEFAULT_LINES)
    )
}

/// The swap check's script, as the body of an async function.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`] and times [`SWAP_RUNS`] runs, after one untimed, each with
/// a layout after it, of a `swap()` of the body [`render_body`] renders of the long document of
/// [`DEFAULT_LINES`] lines: before any call, after [`VIEWS`] `view()` calls with a range active,
/// after a `hit()` on rendered text, and after a paint of a string of [`RANGES`] ranges and a
/// `present()` that makes another range active. It returns `{before, views, hit, paint, answered,
/// painted}`, each swap's runs, their times in milliseconds, whether the hit answered and how many
/// ranges the registry held after the present, as a JSON string for [`swap_check`].
#[must_use]
pub fn swap_script() -> String {
    format!(
        "{ACTIVE_RANGE_SCRIPT}\n{HELPERS}const body = {};\nconst runs = {SWAP_RUNS};\n\
         const views = {VIEWS};\nconst ranges = {RANGES};\n{SWAP_SCRIPT}",
        body(DEFAULT_LINES)
    )
}

/// What [`cost_script`] returns of one body.
#[derive(Deserialize)]
struct Body {
    children: usize,
    parts: usize,
    paragraph: i64,
    times: BTreeMap<String, Vec<f64>>,
}

/// What [`cost_script`] returns.
#[derive(Deserialize)]
struct Costs {
    short: Body,
    long: Body,
}

/// Judges `reading`, the string [`cost_script`] returned, by the least of each call's runs in
/// each body. It answers `Ok` with a line that gives each call's least times, ratio and bound
/// when each call [`BOUNDS`] names took at most its bound times as long in the long body, and
/// `Err` with a line naming each call past its bound, or saying why it judged nothing: a reading
/// that is not the script's, a body whose children are not all parts or that holds no paragraph
/// to time, a call without [`RUNS`] runs in a body, or one whose least run in the short body reads
/// zero.
pub fn cost_check(reading: &str) -> Result<String, String> {
    let Costs { short, long } = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the cost script's: {e}: {reading}"))?;
    for (name, body) in [("short", &short), ("long", &long)] {
        if body.parts == 0 || body.parts != body.children {
            return Err(format!(
                "the {name} body holds {} part(s) among its {} children, so the calls read no \
                 parts: {reading}",
                body.parts, body.children
            ));
        }
        if body.paragraph < 0 {
            return Err(format!(
                "the {name} body holds no paragraph whose unit and neighbours span {SPAN} lines \
                 from {FRACTION} of the way down: {reading}"
            ));
        }
    }
    let mut lines = Vec::new();
    let mut past = Vec::new();
    for &(name, bound) in BOUNDS {
        let least = |which: &str, body: &Body| match body.times.get(name) {
            Some(runs) if runs.len() == RUNS => {
                Ok(runs.iter().copied().fold(f64::INFINITY, f64::min))
            }
            runs => Err(format!(
                "the call `{name}` has {} run(s) in the {which} body, not {RUNS}: {reading}",
                runs.map_or(0, Vec::len)
            )),
        };
        let (small, large) = (least("short", &short)?, least("long", &long)?);
        if small <= 0.0 {
            return Err(format!(
                "the call `{name}` reads {small} ms in the short body, so no ratio reads: \
                 {reading}"
            ));
        }
        let ratio = large / small;
        let line = format!("`{name}` {large:.3} ms against {small:.3} ms, {ratio:.2} of {bound}");
        if ratio > bound {
            past.push(line.clone());
        }
        lines.push(line);
    }
    let all = lines.join("; ");
    if past.is_empty() {
        Ok(all)
    } else {
        Err(format!(
            "a call past its bound does work in proportion to the document's length \
             (specs/edit-in-place-page.md#active-range): {}; every call: {all}",
            past.join("; ")
        ))
    }
}

/// What [`swap_script`] returns.
#[derive(Deserialize)]
struct Swaps {
    before: Vec<f64>,
    views: Vec<f64>,
    hit: Vec<f64>,
    paint: Vec<f64>,
    answered: bool,
    painted: usize,
}

/// Judges `reading`, the string [`swap_script`] returned, by the least of each swap's runs. It
/// answers `Ok` with a line that gives each swap's least time when each swap after the calls took
/// at most [`SWAP_BOUND`] times the swap before them, and `Err` with a line naming each that took
/// longer, or saying why it judged nothing: a reading that is not the script's, a swap without
/// [`SWAP_RUNS`] runs, a swap before the calls that reads none, a hit that answered nothing or a
/// paint that left no range.
pub fn swap_check(reading: &str) -> Result<String, String> {
    let Swaps {
        before,
        views,
        hit,
        paint,
        answered,
        painted,
    } = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the swap script's: {e}: {reading}"))?;
    let runs = [
        ("before", &before),
        ("views", &views),
        ("hit", &hit),
        ("paint", &paint),
    ];
    if let Some((name, ms)) = runs.iter().find(|(_, ms)| ms.len() != SWAP_RUNS) {
        return Err(format!(
            "the swap {name:?} has {} run(s), not {SWAP_RUNS}, so nothing reads: {reading}",
            ms.len()
        ));
    }
    let least = |ms: &[f64]| ms.iter().copied().fold(f64::INFINITY, f64::min);
    let (before, views, hit, paint) = (least(&before), least(&views), least(&hit), least(&paint));
    if before <= 0.0 || !answered || painted == 0 {
        return Err(format!(
            "the swap before the calls reads {before} ms, the hit answered {answered} and the \
             registry holds {painted} range(s), so nothing reads: {reading}"
        ));
    }
    let after = [("views", views), ("hit", hit), ("paint", paint)];
    let line = after
        .iter()
        .map(|(name, ms)| format!("after `{name}` {ms} ms"))
        .collect::<Vec<_>>()
        .join(", ");
    let line = format!("a swap before the calls took {before} ms, {line}, against {SWAP_BOUND}");
    let past: Vec<&str> = after
        .iter()
        .filter(|(_, ms)| *ms > SWAP_BOUND * before)
        .map(|(name, _)| *name)
        .collect();
    if past.is_empty() {
        Ok(line)
    } else {
        Err(format!(
            "{line}: a swap after {past:?} costs more, so a call left a live range behind \
             (specs/edit-in-place-page.md#page-rules)"
        ))
    }
}
