//! The active range's check: a [`Fixture`] lists steps, [`Fixture::scenario_script`] composes
//! the script that installs [`ACTIVE_RANGE_SCRIPT`] in a loaded preview page, runs the steps and
//! reads the page before the first and after each, and [`check`] judges those readings against
//! specs/markdown-stylesheet.md#active-range.
//!
//! Each front-end runs the scenario through its web view's call-async API, which awaits the
//! script's promise, and passes the string it returns to `check`. The rules are written here
//! once, for both front-ends; a front-end's test asserts that `check` finds no violation.
//!
//! A step may declare a premise about where its slot lies against the viewport, which `check`
//! judges too, so a viewport that does not set up the step's case fails rather than passing it.

use std::fmt;

use serde::Deserialize;
use serde_json::Value;

use super::active_range::ACTIVE_RANGE_SCRIPT;
use super::unit_table;

/// How far apart two positions may read and still be equal: below WebKit's 1/64 px layout
/// unit, as the stylesheet check's.
const TOLERANCE_PX: f64 = 0.01;

/// The opening line of a fixture's expectation block, trimmed.
const EXPECT_OPEN: &str = "<!-- expect";

/// The closing line of a fixture's expectation block, trimmed.
const EXPECT_CLOSE: &str = "-->";

/// The expectation-block word that asks the activations to cover every kind of leaf.
const EVERY_KIND: &str = "every-kind";

/// The kinds of tag `every-kind` asks the activations to cover, as [`kind_class`] names them.
const KINDS: [&str; 8] = ["p", "heading", "pre", "table", "hr", "item", "run", "raw"];

/// The scenario's code before the page logic: it keeps the pushed body and the page's own
/// `scrollTo`, and records every scroll call made through the page's scroll APIs in `calls`.
const SCENARIO_HEAD: &str = r##"await document.fonts.ready;
const pushed = document.body.innerHTML;
const rawScrollTo = window.scrollTo.bind(window);
const calls = [];
const record = (name, args) => {
  calls.push({
    name,
    args: Array.from(args, (a) => (a === undefined ? null : JSON.parse(JSON.stringify(a)))),
  });
};
for (const [target, name, label] of [
  [window, 'scrollTo', 'scrollTo'],
  [window, 'scroll', 'scroll'],
  [window, 'scrollBy', 'scrollBy'],
  [Element.prototype, 'scrollTo', 'Element.scrollTo'],
  [Element.prototype, 'scroll', 'Element.scroll'],
  [Element.prototype, 'scrollBy', 'Element.scrollBy'],
  [Element.prototype, 'scrollIntoView', 'Element.scrollIntoView'],
]) {
  const original = target[name];
  target[name] = function (...args) {
    record(label, args);
    return original.apply(this, args);
  };
}
for (const name of ['scrollTop', 'scrollLeft']) {
  const descriptor = Object.getOwnPropertyDescriptor(Element.prototype, name);
  Object.defineProperty(Element.prototype, name, {
    ...descriptor,
    set(value) {
      record('Element.' + name + '=', [value]);
      descriptor.set.call(this, value);
    },
  });
}
"##;

/// The scenario's code after the page logic: `read()` reads the page, and the loop runs each
/// step of `STEPS`, which [`Fixture::scenario_script`] defines before it.
const SCENARIO_TAIL: &str = r##"
const UNIT = /^\d+-\d+$/;
const OPENING = /^wolf-unit (\d+-\d+)$/;
// The document's origin is the corner of the root's margin box, wherever its margins put the root.
const origin = () => {
  const root = document.documentElement;
  const box = root.getBoundingClientRect();
  const style = getComputedStyle(root);
  return {
    left: box.left - parseFloat(style.marginLeft),
    top: box.top - parseFloat(style.marginTop),
  };
};
const toDoc = (r) => {
  const d = origin();
  return { top: r.top - d.top, bottom: r.bottom - d.top, left: r.left - d.left, right: r.right - d.left };
};
const rangeBox = (range) => {
  const rects = Array.from(range.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
  if (rects.length === 0) {
    return null;
  }
  return toDoc({
    top: Math.min(...rects.map((r) => r.top)),
    bottom: Math.max(...rects.map((r) => r.bottom)),
    left: Math.min(...rects.map((r) => r.left)),
    right: Math.max(...rects.map((r) => r.right)),
  });
};
const holdsOther = (node, unit) => {
  const walker = document.createTreeWalker(
    node,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT,
  );
  for (let n = walker.currentNode; n; n = walker.nextNode()) {
    const m = n.nodeType === Node.COMMENT_NODE ? OPENING.exec(n.data) : null;
    const element = n.nodeType === Node.ELEMENT_NODE;
    const name = m ? m[1] : element ? n.getAttribute('data-wolf-unit') : null;
    if (name !== null && UNIT.test(name) && name !== unit) {
      return true;
    }
  }
  return false;
};
const between = (start, unit, isEnd) => {
  const range = document.createRange();
  range.setStartAfter(start);
  let end = start.nextSibling;
  while (end && !isEnd(end) && !holdsOther(end, unit)) {
    end = end.nextSibling;
  }
  if (end) {
    range.setEndBefore(end);
  } else {
    range.setEnd(start.parentNode, start.parentNode.childNodes.length);
  }
  return range;
};
const tags = (root) => {
  const found = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
  for (let node = walker.currentNode; node; node = walker.nextNode()) {
    if (node.nodeType === Node.COMMENT_NODE) {
      const m = OPENING.exec(node.data);
      if (m) {
        const closing = '/wolf-unit ' + m[1];
        const box = rangeBox(
          between(node, m[1], (n) => n.nodeType === Node.COMMENT_NODE && n.data === closing),
        );
        found.push({ unit: m[1], kind: 'raw', tag: '#comment', displayed: box !== null, rect: box });
      }
      continue;
    }
    const unit = node.getAttribute('data-wolf-unit');
    if (unit === null || !UNIT.test(unit)) {
      continue;
    }
    const tag = node.tagName.toLowerCase();
    if (node.classList.contains('wolf-src')) {
      const box = rangeBox(
        between(
          node,
          unit,
          (n) => n.nodeType === Node.ELEMENT_NODE && n.getAttribute('data-wolf-unit-end') === unit,
        ),
      );
      found.push({ unit, kind: 'run', tag, displayed: box !== null, rect: box });
    } else if (tag === 'li') {
      const displayed = getComputedStyle(node).listStyleType !== 'none';
      found.push({
        unit,
        kind: 'item',
        tag,
        displayed,
        rect: displayed ? toDoc(node.getBoundingClientRect()) : null,
      });
    } else {
      const displayed = node.getClientRects().length > 0;
      found.push({
        unit,
        kind: 'element',
        tag,
        displayed,
        rect: displayed ? toDoc(node.getBoundingClientRect()) : null,
      });
    }
  }
  return found;
};
const read = () => {
  const body = document.body;
  const style = getComputedStyle(body);
  const outer = toDoc(body.getBoundingClientRect());
  const slots = Array.from(document.querySelectorAll('.wolf-slot'), (slot) => ({
    ...toDoc(slot.getBoundingClientRect()),
    background: getComputedStyle(slot).backgroundColor,
    empty: slot.childNodes.length === 0,
  }));
  const markers = Array.from(body.querySelectorAll('li'), (li) => {
    const first = tags(li)[0];
    return {
      first: first ? first.unit : null,
      shown: getComputedStyle(li).listStyleType !== 'none',
    };
  });
  return {
    scrollX: window.scrollX,
    scrollY: window.scrollY,
    innerHeight: window.innerHeight,
    scrollMax: document.documentElement.scrollHeight - window.innerHeight,
    column: {
      left: outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth),
      right: outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth),
    },
    background: style.backgroundColor,
    slots,
    reported: window.__wolfInPlace.slot(),
    units: tags(body),
    markers,
    calls: calls.slice(),
  };
};
const logic = window.__wolfInPlace;
const before = read();
const readings = [];
for (const step of STEPS) {
  calls.length = 0;
  if (step.op === 'activate') {
    logic.activate(step.first, step.last, step.height);
  } else if (step.op === 'deactivate') {
    logic.deactivate();
  } else if (step.op === 'swap') {
    const y = window.scrollY;
    const parsed = new DOMParser().parseFromString('<body>' + pushed, 'text/html');
    const frag = document.createDocumentFragment();
    while (parsed.body.firstChild) {
      frag.appendChild(parsed.body.firstChild);
    }
    document.body.replaceChildren(frag);
    logic.reapply(y);
  } else if (step.op === 'scroll') {
    let y = 0;
    if (step.unit !== null) {
      const tag = tags(document.body).find((t) => t.unit === step.unit && t.displayed);
      y = tag ? Math.floor(tag.rect.top) : 0;
    }
    rawScrollTo(window.scrollX, y);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  readings.push({ step: step.text, reading: read() });
}
return JSON.stringify({ before, steps: readings });
"##;

/// Where a step's premise says its slot lies against the viewport at the scroll position before
/// the step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Premise {
    /// Wholly inside the viewport.
    InView,
    /// Below the viewport's bottom, and no taller than it.
    Below,
    /// Above the viewport's top, and no taller than it.
    Above,
    /// Taller than any whole scroll position can show.
    Taller,
}

impl Premise {
    fn parse(word: &str) -> Option<Premise> {
        Some(match word {
            "in-view" => Premise::InView,
            "below" => Premise::Below,
            "above" => Premise::Above,
            "taller" => Premise::Taller,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Premise::InView => "in-view",
            Premise::Below => "below",
            Premise::Above => "above",
            Premise::Taller => "taller",
        }
    }
}

/// One step of a fixture's scenario.
#[derive(Clone, Debug)]
enum Op {
    /// `activate` or `resize`: the range of lines `first..=last` behind a slot `height` tall.
    Activate {
        first: u32,
        last: u32,
        height: f64,
        premise: Option<Premise>,
    },
    /// `scroll top` (`None`) or `scroll <label>`, to the unit's first displayed tag.
    Scroll(Option<(u32, u32)>),
    /// A body swap, then `reapply` with the scroll position read before it.
    Swap,
    /// `deactivate()`.
    Deactivate,
}

/// An active-range fixture: Markdown that a front-end's test renders whole, and the scenario of
/// steps its expectation block lists.
#[derive(Clone, Debug)]
pub struct Fixture {
    source: String,
    every_kind: bool,
    ops: Vec<Op>,
    steps: Vec<String>,
}

impl Fixture {
    /// Parses a fixture's text.
    ///
    /// The text holds one expectation block: a line that reads `<!-- expect` and a later one
    /// that reads `-->`, each trimmed. Each non-blank line between is one of:
    ///
    /// - `every-kind`, at most once, which asks that the activations together share a line
    ///   with a displayed tag of each kind: a paragraph, a heading, a code block, a table, a
    ///   thematic break, an empty item, a tight item's run and a raw-markup block;
    /// - `activate <first>[..<last>] <height> [<premise>]`, the units from the first label's
    ///   unit to the last's behind a slot `<height>` CSS px tall;
    /// - `resize <height> [<premise>]`, the range in force behind a slot of a new height, only
    ///   while an `activate` is in force;
    /// - `scroll top`, or `scroll <label>` to the top of the label's unit;
    /// - `swap`, which swaps the pushed body into the page and reapplies the range;
    /// - `deactivate`.
    ///
    /// A label is a word, a maximal run of ASCII letters and digits, that occurs on exactly one
    /// line of the text outside the block, compared case-sensitively, or `@N` for line `N`. It
    /// names the unit of [`unit_table`] holding that line. A height is a finite number above 0.
    /// A premise is `in-view`, `below`, `above` or `taller`, where the slot lies against the
    /// viewport at the scroll position before the step.
    ///
    /// No step, an unknown word, a label on no line or on several, a first label whose unit
    /// comes after the last's, a bad height, `resize` with no range in force, `every-kind` given
    /// twice, a second block or an unclosed one is an error naming it.
    pub fn parse(text: &str) -> Result<Fixture, String> {
        let mut outside: Vec<(u32, &str)> = Vec::new();
        let mut block: Vec<&str> = Vec::new();
        let mut seen_block = false;
        let mut open = false;
        let mut count: u32 = 0;
        for (index, line) in text.lines().enumerate() {
            count = u32::try_from(index + 1).map_err(|_| "a text of too many lines".to_string())?;
            let trimmed = line.trim();
            if open {
                if trimmed == EXPECT_CLOSE {
                    open = false;
                } else {
                    block.push(trimmed);
                }
                continue;
            }
            if trimmed == EXPECT_OPEN {
                if seen_block {
                    return Err("a second expectation block".to_string());
                }
                seen_block = true;
                open = true;
                continue;
            }
            outside.push((count, line));
        }
        if open {
            return Err(format!(
                "an expectation block with no closing `{EXPECT_CLOSE}`"
            ));
        }
        if !seen_block {
            return Err(format!("no expectation block opened by `{EXPECT_OPEN}`"));
        }

        let units: Vec<(u32, u32)> = unit_table(text)
            .iter()
            .map(|unit| (unit.first_line, unit.last_line))
            .collect();
        let labels = Labels {
            outside: &outside,
            units: &units,
            count,
        };
        let mut fixture = Fixture {
            source: text.to_string(),
            every_kind: false,
            ops: Vec::new(),
            steps: Vec::new(),
        };
        let mut in_force: Option<(u32, u32)> = None;
        for line in block {
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some((&first, rest)) = words.split_first() else {
                continue;
            };
            let op = match (first, rest) {
                (EVERY_KIND, []) => {
                    if fixture.every_kind {
                        return Err(format!("`{EVERY_KIND}` given twice"));
                    }
                    fixture.every_kind = true;
                    continue;
                }
                ("activate", [range, height, premise @ ..]) if premise.len() <= 1 => {
                    let (first, last) = match range.split_once("..") {
                        Some((from, to)) => {
                            let from = labels.unit(from)?;
                            let to = labels.unit(to)?;
                            if from.0 > to.0 {
                                return Err(format!(
                                    "the range `{range}` runs from unit {}-{} back to unit {}-{}",
                                    from.0, from.1, to.0, to.1
                                ));
                            }
                            (from.0, to.1)
                        }
                        None => labels.unit(range)?,
                    };
                    in_force = Some((first, last));
                    Op::Activate {
                        first,
                        last,
                        height: parse_height(height)?,
                        premise: parse_premise(premise.first().copied())?,
                    }
                }
                ("resize", [height, premise @ ..]) if premise.len() <= 1 => {
                    let Some((first, last)) = in_force else {
                        return Err(format!("`{line}` with no `activate` in force"));
                    };
                    Op::Activate {
                        first,
                        last,
                        height: parse_height(height)?,
                        premise: parse_premise(premise.first().copied())?,
                    }
                }
                ("scroll", ["top"]) => Op::Scroll(None),
                ("scroll", [label]) => Op::Scroll(Some(labels.unit(label)?)),
                ("swap", []) => Op::Swap,
                ("deactivate", []) => {
                    in_force = None;
                    Op::Deactivate
                }
                _ => return Err(format!("the unknown step `{line}`")),
            };
            fixture.steps.push(step_text(&op));
            fixture.ops.push(op);
        }
        if fixture.ops.is_empty() {
            return Err("an expectation block with no step".to_string());
        }
        Ok(fixture)
    }

    /// The fixture's whole text, the expectation block included: what the page renders.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Each step's canonical text, in order: `activate F-L H[ premise]` for an `activate` or a
    /// `resize`, `F-L` the range's first and last line and `H` the height in Rust's `{}` form,
    /// `scroll top`, `scroll F-L`, `swap` or `deactivate`. The scenario's readings name their
    /// steps by these texts.
    pub fn steps(&self) -> &[String] {
        &self.steps
    }

    /// The script a front-end runs in the fixture's loaded preview page, as the body of an async
    /// function: it awaits `document.fonts.ready`, records the page's scroll calls, installs
    /// [`ACTIVE_RANGE_SCRIPT`], reads the page, then runs each step and reads the page after it,
    /// and returns the readings as a JSON string for [`check`].
    ///
    /// A `swap` reads `window.scrollY`, parses the body the page held before the first step and
    /// swaps it in with one `replaceChildren`, then calls `reapply` with the position it read, as
    /// a front-end's own swap does. A `scroll` scrolls through the page's own `scrollTo` and
    /// waits 100 ms, never an animation frame; every other step runs and is read in one task.
    pub fn scenario_script(&self) -> String {
        let steps: Vec<Value> = self
            .ops
            .iter()
            .zip(&self.steps)
            .map(|(op, text)| match op {
                Op::Activate {
                    first,
                    last,
                    height,
                    ..
                } => serde_json::json!({
                    "text": text, "op": "activate", "first": first, "last": last, "height": height,
                }),
                Op::Scroll(unit) => serde_json::json!({
                    "text": text,
                    "op": "scroll",
                    "unit": unit.map(|(first, last)| format!("{first}-{last}")),
                }),
                Op::Swap => serde_json::json!({ "text": text, "op": "swap" }),
                Op::Deactivate => serde_json::json!({ "text": text, "op": "deactivate" }),
            })
            .collect();
        format!(
            "{SCENARIO_HEAD}{ACTIVE_RANGE_SCRIPT}const STEPS = {};\n{SCENARIO_TAIL}",
            Value::Array(steps)
        )
    }
}

/// What resolves a fixture's labels: the lines outside its expectation block, its unit table
/// and its line count.
struct Labels<'a> {
    outside: &'a [(u32, &'a str)],
    units: &'a [(u32, u32)],
    count: u32,
}

impl Labels<'_> {
    /// The unit, as its first and last line, of the line `label` names.
    fn unit(&self, label: &str) -> Result<(u32, u32), String> {
        let line = match label.strip_prefix('@') {
            Some(number) => {
                let line: u32 = number
                    .parse()
                    .map_err(|_| format!("the label `{label}` names no line number"))?;
                if line == 0 || line > self.count {
                    return Err(format!(
                        "the label `{label}` names a line outside the text's {}",
                        self.count
                    ));
                }
                line
            }
            None => {
                if label.is_empty() || !label.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(format!("the label `{label}` is not a word"));
                }
                let found: Vec<u32> = self
                    .outside
                    .iter()
                    .filter(|(_, text)| {
                        text.split(|c: char| !c.is_ascii_alphanumeric())
                            .any(|word| word == label)
                    })
                    .map(|&(number, _)| number)
                    .collect();
                match found.as_slice() {
                    [line] => *line,
                    _ => {
                        return Err(format!(
                            "the label `{label}` occurs on {} line(s), not on exactly one: \
                             {found:?}",
                            found.len()
                        ))
                    }
                }
            }
        };
        self.units
            .iter()
            .copied()
            .find(|&(first, last)| first <= line && line <= last)
            .ok_or_else(|| format!("the label `{label}`'s line {line} is in no unit"))
    }
}

fn parse_height(word: &str) -> Result<f64, String> {
    match word.parse::<f64>() {
        Ok(height) if height.is_finite() && height > 0.0 => Ok(height),
        _ => Err(format!(
            "the height `{word}` is not a finite number above 0"
        )),
    }
}

fn parse_premise(word: Option<&str>) -> Result<Option<Premise>, String> {
    match word {
        None => Ok(None),
        Some(word) => Premise::parse(word)
            .map(Some)
            .ok_or_else(|| format!("the unknown premise `{word}`")),
    }
}

/// A step's canonical text, as [`Fixture::steps`] gives it.
fn step_text(op: &Op) -> String {
    match op {
        Op::Activate {
            first,
            last,
            height,
            premise,
        } => {
            let premise = premise
                .map(|p| format!(" {}", p.word()))
                .unwrap_or_default();
            format!("activate {first}-{last} {height}{premise}")
        }
        Op::Scroll(None) => "scroll top".to_string(),
        Op::Scroll(Some((first, last))) => format!("scroll {first}-{last}"),
        Op::Swap => "swap".to_string(),
        Op::Deactivate => "deactivate".to_string(),
    }
}

/// A section of specs/markdown-stylesheet.md#active-range, or a fixture's premise, which a
/// [`Violation`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
    /// § Hidden units: the active units' nodes lay out no box, every other unit stays as it was,
    /// a list item's bullet goes with its first unit, and releasing restores every box.
    HiddenUnits,
    /// § The slot: one empty slot of the caller's height across the content column, in the
    /// body's colour, whose box `slot()` reports.
    Slot,
    /// § Page rules: what stays where across a change, the least whole scroll, and every scroll
    /// a whole-pixel `scrollTo`.
    PageRules,
    /// A fixture's premise: the page sets up the case a step or `every-kind` declares.
    Premise,
}

impl Rule {
    /// The rule's section of the spec, as a root-relative path and anchor, or `premise`.
    pub fn anchor(self) -> &'static str {
        match self {
            Rule::HiddenUnits => "specs/markdown-stylesheet.md#hidden-units",
            Rule::Slot => "specs/markdown-stylesheet.md#the-slot",
            Rule::PageRules => "specs/markdown-stylesheet.md#page-rules",
            Rule::Premise => "premise",
        }
    }
}

/// One comparison of the readings that a rule fails.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// The spec section, or the premise, the comparison belongs to.
    pub rule: Rule,
    /// The 0-based index of the step whose reading fails it, or `None` for the whole scenario.
    pub step: Option<usize>,
    /// What failed it: the value read and the value the rule wants.
    pub detail: String,
    /// The step's canonical text, for the `Display`.
    step_text: Option<String>,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.step, &self.step_text) {
            (Some(step), Some(text)) => write!(
                f,
                "{}: step {} ({text}): {}",
                self.rule.anchor(),
                step + 1,
                self.detail
            ),
            (Some(step), None) => {
                write!(
                    f,
                    "{}: step {}: {}",
                    self.rule.anchor(),
                    step + 1,
                    self.detail
                )
            }
            (None, _) => write!(f, "{}: {}", self.rule.anchor(), self.detail),
        }
    }
}

/// Why [`check`] could not judge the readings.
#[derive(Debug)]
pub enum CheckError {
    /// The readings are not the scenario script's JSON.
    Readings(serde_json::Error),
    /// The readings' steps are not the fixture's, so the page ran another scenario or none.
    Steps {
        /// The fixture's steps, as [`Fixture::steps`] gives them.
        declared: Vec<String>,
        /// The steps the readings name, in order.
        read: Vec<String>,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Readings(e) => write!(f, "the readings are not the scenario's JSON: {e}"),
            CheckError::Steps { declared, read } => write!(
                f,
                "the readings name the steps {read:?}, and the fixture declares {declared:?}"
            ),
        }
    }
}

impl std::error::Error for CheckError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CheckError::Readings(e) => Some(e),
            CheckError::Steps { .. } => None,
        }
    }
}

// `deserialize_with` makes each `Option` key required, so a key the script dropped is an error.
#[derive(Deserialize)]
struct Readings {
    before: Reading,
    steps: Vec<StepReading>,
}

#[derive(Deserialize)]
struct StepReading {
    step: String,
    reading: Reading,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reading {
    scroll_y: f64,
    inner_height: f64,
    scroll_max: f64,
    column: Column,
    background: String,
    slots: Vec<Slot>,
    #[serde(deserialize_with = "Option::deserialize")]
    reported: Option<Reported>,
    units: Vec<Tag>,
    markers: Vec<Marker>,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
struct Column {
    left: f64,
    right: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Rect {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

#[derive(Deserialize)]
struct Slot {
    #[serde(flatten)]
    rect: Rect,
    background: String,
    empty: bool,
}

#[derive(Debug, Deserialize)]
struct Reported {
    top: f64,
    left: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize)]
struct Tag {
    unit: String,
    kind: String,
    tag: String,
    displayed: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    rect: Option<Rect>,
}

impl Tag {
    /// The tag's unit as its first and last line, or `None` when its name is not `F-L`.
    fn lines(&self) -> Option<(u32, u32)> {
        unit_lines(&self.unit)
    }

    fn name(&self) -> String {
        format!("{} {} `{}`", self.kind, self.tag, self.unit)
    }
}

#[derive(Deserialize)]
struct Marker {
    #[serde(deserialize_with = "Option::deserialize")]
    first: Option<String>,
    shown: bool,
}

#[derive(Deserialize)]
struct Call {
    name: String,
    args: Vec<Value>,
}

fn unit_lines(unit: &str) -> Option<(u32, u32)> {
    let (first, last) = unit.split_once('-')?;
    Some((first.parse().ok()?, last.parse().ok()?))
}

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE_PX
}

fn same_rect(a: Option<Rect>, b: Option<Rect>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            eq(a.top, b.top) && eq(a.bottom, b.bottom) && eq(a.left, b.left) && eq(a.right, b.right)
        }
        _ => false,
    }
}

fn whole(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

/// Whether the unit `lines` shares a line with the range `range`.
fn shares(lines: Option<(u32, u32)>, range: (u32, u32)) -> bool {
    lines.is_some_and(|(first, last)| first <= range.1 && last >= range.0)
}

/// The class `every-kind` counts a tag under: its kind, or for an element its tag, a heading's
/// as `heading`.
fn kind_class(tag: &Tag) -> &str {
    match (tag.kind.as_str(), tag.tag.as_str()) {
        ("element", "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => "heading",
        ("element", element) => element,
        (kind, _) => kind,
    }
}

/// The scroll position `activate` scrolls to from `y` for a slot from `top` to `bottom` in a
/// viewport `height` tall, and the bounds `lo` and `hi` of the whole positions that show it.
fn target(y: f64, top: f64, bottom: f64, height: f64) -> (f64, f64, f64) {
    let lo = (bottom - height).ceil();
    let hi = top.floor();
    if y <= top && bottom <= y + height {
        (y, lo, hi)
    } else if lo > hi || top < y {
        (hi, lo, hi)
    } else {
        (lo, lo, hi)
    }
}

/// Collects violations against one scenario.
struct Judge<'a> {
    before: &'a Reading,
    found: Vec<Violation>,
    step: Option<usize>,
    step_text: Option<String>,
}

impl Judge<'_> {
    fn fail(&mut self, rule: Rule, detail: String) {
        self.found.push(Violation {
            rule,
            step: self.step,
            detail,
            step_text: self.step_text.clone(),
        });
    }
}

/// Judges `readings`, the scenario script's JSON, against the active range's rules for
/// `fixture`, and returns one violation per failed comparison, in step order.
///
/// Positions are in the document's coordinates and compared to within a hundredth of a pixel.
/// Readings whose steps are not the fixture's are [`CheckError::Steps`], judged by no rule;
/// readings missing a key the script writes are [`CheckError::Readings`].
pub fn check(fixture: &Fixture, readings: &str) -> Result<Vec<Violation>, CheckError> {
    let readings: Readings = serde_json::from_str(readings).map_err(CheckError::Readings)?;
    let read: Vec<String> = readings.steps.iter().map(|s| s.step.clone()).collect();
    if read != fixture.steps {
        return Err(CheckError::Steps {
            declared: fixture.steps.clone(),
            read,
        });
    }

    let before = &readings.before;
    let mut judge = Judge {
        before,
        found: Vec::new(),
        step: None,
        step_text: None,
    };
    if !whole(before.scroll_y) {
        judge.fail(
            Rule::PageRules,
            format!(
                "scrollY reads {} before the first step, wants a whole number",
                before.scroll_y
            ),
        );
    }
    if fixture.every_kind {
        check_every_kind(&mut judge, fixture);
    }

    let mut in_force: Option<(u32, u32, f64)> = None;
    let mut previous = before;
    for (index, (op, step)) in fixture.ops.iter().zip(&readings.steps).enumerate() {
        judge.step = Some(index);
        judge.step_text = Some(step.step.clone());
        let reading = &step.reading;
        let left = in_force;
        match op {
            Op::Activate {
                first,
                last,
                height,
                ..
            } => in_force = Some((*first, *last, *height)),
            Op::Deactivate => in_force = None,
            Op::Scroll(_) | Op::Swap => {}
        }
        let range = in_force.map(|(first, last, _)| (first, last));
        let tags_match = check_tags_match(&mut judge, reading);
        if tags_match {
            check_hidden(&mut judge, reading, range, matches!(op, Op::Deactivate));
        }
        check_slot(&mut judge, reading, in_force.map(|(_, _, height)| height));
        let tags_kept = tags_match && same_tags(previous, reading);
        check_page(&mut judge, op, left, previous, reading, tags_kept);
        previous = reading;
    }
    Ok(judge.found)
}

/// `Premise`: the activations together share a line with a displayed tag of each kind.
fn check_every_kind(judge: &mut Judge, fixture: &Fixture) {
    let ranges: Vec<(u32, u32)> = fixture
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Activate { first, last, .. } => Some((*first, *last)),
            _ => None,
        })
        .collect();
    for kind in KINDS {
        let covered = judge.before.units.iter().any(|tag| {
            tag.displayed
                && kind_class(tag) == kind
                && ranges.iter().any(|&range| shares(tag.lines(), range))
        });
        if !covered {
            judge.fail(
                Rule::Premise,
                format!(
                    "`{EVERY_KIND}`: no activation shares a line with a displayed tag of the kind \
                     `{kind}`"
                ),
            );
        }
    }
}

/// Whether two readings hold the same tags, tag for tag, and the same list items.
fn same_tags(a: &Reading, b: &Reading) -> bool {
    a.units.len() == b.units.len()
        && a.markers.len() == b.markers.len()
        && a.units
            .iter()
            .zip(&b.units)
            .all(|(x, y)| x.unit == y.unit && x.kind == y.kind && x.tag == y.tag)
}

/// `HiddenUnits`, H1: the reading holds the tags and list items of the reading before the first
/// step, so the others can be judged tag for tag.
fn check_tags_match(judge: &mut Judge, reading: &Reading) -> bool {
    if same_tags(judge.before, reading) {
        return true;
    }
    let names = |r: &Reading| r.units.iter().map(Tag::name).collect::<Vec<_>>();
    let detail = format!(
        "the page's tags read {:?} and {} list item(s), wants those before the first step, {:?} \
         and {} list item(s)",
        names(reading),
        reading.markers.len(),
        names(judge.before),
        judge.before.markers.len()
    );
    judge.fail(Rule::HiddenUnits, detail);
    false
}

/// `HiddenUnits`, H2 to H4: each active tag is not displayed and every other is as before the
/// first step, each list item shows its bullet unless its first unit is active, and after
/// `deactivate` every tag has its box from before the first step.
fn check_hidden(
    judge: &mut Judge,
    reading: &Reading,
    range: Option<(u32, u32)>,
    deactivated: bool,
) {
    let rule = Rule::HiddenUnits;
    let before = judge.before;
    for (tag, was) in reading.units.iter().zip(&before.units) {
        let active = range.is_some_and(|range| shares(tag.lines(), range));
        let want = !active && was.displayed;
        if tag.displayed != want {
            let detail = format!(
                "{} reads displayed {}, wants {want}{}",
                tag.name(),
                tag.displayed,
                if active {
                    ", as a unit of the active range"
                } else {
                    ", as before the first step"
                }
            );
            judge.fail(rule, detail);
        }
        if deactivated && !same_rect(tag.rect, was.rect) {
            let detail = format!(
                "{} reads the box {:?} after deactivate, wants its box before the first step, {:?}",
                tag.name(),
                tag.rect,
                was.rect
            );
            judge.fail(rule, detail);
        }
    }
    for (index, (marker, was)) in reading.markers.iter().zip(&before.markers).enumerate() {
        let active =
            range.is_some_and(|range| shares(marker.first.as_deref().and_then(unit_lines), range));
        let want = was.shown && !active;
        if marker.shown != want {
            let detail = format!(
                "list item #{index}, first unit {:?}, reads its bullet shown {}, wants {want}",
                marker.first, marker.shown
            );
            judge.fail(rule, detail);
        }
    }
}

/// `Slot`: one slot while a range is in force and none otherwise, of the height in force across
/// the content column, empty and in the body's colour, and `slot()` reports its box.
fn check_slot(judge: &mut Judge, reading: &Reading, height: Option<f64>) {
    let rule = Rule::Slot;
    let want = usize::from(height.is_some());
    if reading.slots.len() != want {
        let detail = format!("{} slot(s) read, wants {want}", reading.slots.len());
        judge.fail(rule, detail);
    }
    let [slot] = reading.slots.as_slice() else {
        if reading.slots.is_empty() {
            if let Some(reported) = &reading.reported {
                judge.fail(
                    rule,
                    format!("slot() reads {reported:?} with no slot, wants null"),
                );
            }
        }
        return;
    };
    let rect = slot.rect;
    if let Some(height) = height {
        let read = rect.bottom - rect.top;
        if !eq(read, height) {
            judge.fail(
                rule,
                format!("the slot's height reads {read}, wants {height}"),
            );
        }
    }
    for (what, read, want) in [
        ("left", rect.left, reading.column.left),
        ("right", rect.right, reading.column.right),
    ] {
        if !eq(read, want) {
            judge.fail(
                rule,
                format!("the slot's {what} edge reads {read}, wants the content column's {want}"),
            );
        }
    }
    if !slot.empty {
        judge.fail(rule, "the slot reads a child node, wants none".to_string());
    }
    if slot.background != reading.background {
        judge.fail(
            rule,
            format!(
                "the slot's background reads {:?}, wants the body's {:?}",
                slot.background, reading.background
            ),
        );
    }
    let wants = [
        ("top", rect.top),
        ("left", rect.left),
        ("width", rect.right - rect.left),
        ("height", rect.bottom - rect.top),
    ];
    match &reading.reported {
        None => judge.fail(rule, "slot() reads null with a slot standing".to_string()),
        Some(reported) => {
            let reads = [reported.top, reported.left, reported.width, reported.height];
            for ((what, want), read) in wants.into_iter().zip(reads) {
                if !eq(read, want) {
                    judge.fail(
                        rule,
                        format!("slot() reads the {what} {read}, wants the slot's {want}"),
                    );
                }
            }
        }
    }
}

/// `PageRules` and the step's `Premise`: what keeps its box across the step, the scroll position
/// after it, a whole `scrollY`, and every scroll call a whole-pixel `scrollTo`.
fn check_page(
    judge: &mut Judge,
    op: &Op,
    left: Option<(u32, u32, f64)>,
    previous: &Reading,
    reading: &Reading,
    tags_kept: bool,
) {
    let rule = Rule::PageRules;
    let s0 = previous.scroll_y;
    let slot = match reading.slots.as_slice() {
        [slot] => Some(slot.rect),
        _ => None,
    };

    let kept_above: Option<u32> = match op {
        Op::Activate { first, .. } => Some(left.map_or(*first, |(was, _, _)| was.min(*first))),
        Op::Swap | Op::Scroll(_) => Some(u32::MAX),
        Op::Deactivate => None,
    };
    if let (Some(upper), true) = (kept_above, tags_kept) {
        for (tag, was) in reading.units.iter().zip(&previous.units) {
            let above = tag.lines().is_some_and(|(_, last)| last < upper);
            if above && !same_rect(tag.rect, was.rect) {
                let detail = format!(
                    "{} reads the box {:?}, wants its box before the step, {:?}",
                    tag.name(),
                    tag.rect,
                    was.rect
                );
                judge.fail(rule, detail);
            }
        }
    }

    let height = reading.inner_height;
    let want = match (op, slot) {
        (Op::Activate { premise, .. }, Some(rect)) => {
            let (want, lo, hi) = target(s0, rect.top, rect.bottom, height);
            if let Some(premise) = premise {
                let holds = match premise {
                    Premise::InView => s0 <= rect.top && rect.bottom <= s0 + height,
                    Premise::Below => rect.bottom > s0 + height && lo <= hi,
                    Premise::Above => rect.top < s0 && lo <= hi,
                    Premise::Taller => lo > hi,
                };
                if !holds {
                    judge.fail(
                        Rule::Premise,
                        format!(
                            "the slot reads {}..{} against the viewport {s0}..{} before the \
                             step, which is not `{}`",
                            rect.top,
                            rect.bottom,
                            s0 + height,
                            premise.word()
                        ),
                    );
                }
            }
            Some(want.min(reading.scroll_max).max(0.0))
        }
        (Op::Swap, _) => Some(s0),
        (Op::Deactivate, _) => Some(s0.min(reading.scroll_max).max(0.0)),
        _ => None,
    };
    if let Some(want) = want {
        if !eq(reading.scroll_y, want) {
            judge.fail(
                rule,
                format!(
                    "scrollY reads {}, wants {want}, from {s0}",
                    reading.scroll_y
                ),
            );
        }
    }
    if !whole(reading.scroll_y) {
        judge.fail(
            rule,
            format!("scrollY reads {}, wants a whole number", reading.scroll_y),
        );
    }

    if matches!(op, Op::Scroll(_)) {
        if !reading.calls.is_empty() {
            let names: Vec<&str> = reading.calls.iter().map(|c| c.name.as_str()).collect();
            judge.fail(
                rule,
                format!("the page logic made the scroll call(s) {names:?} on a scroll, wants none"),
            );
        }
        return;
    }
    for call in &reading.calls {
        let whole_args =
            call.args.len() == 2 && call.args.iter().all(|a| a.as_f64().is_some_and(whole));
        if call.name != "scrollTo" || !whole_args {
            judge.fail(
                rule,
                format!(
                    "a scroll call reads {}({}), wants window.scrollTo with two whole numbers",
                    call.name,
                    call.args
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }
}
