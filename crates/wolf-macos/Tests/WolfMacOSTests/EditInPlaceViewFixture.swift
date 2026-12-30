// An edit pane that edits in place on a Markdown file, as the active pane, over a live core.

import AppKit
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// A `TerminalViewFixture` whose lone pane is an edit pane that edits in place on `probe.md`, a
/// Markdown file, so core publishes its window's page.
///
/// Every core of the process reads the edit-in-place setting from one `wolf.sqlite`, and a toggle
/// over an edit pane sets it to the pane's mode, so `init` turns the pane in place only when it
/// is not, and `shutdown()` puts back the setting it found. `init` waits for core's entry for the
/// window, never for a web view or a page; only a test that calls `waitForPage()` may depend on
/// the page. Every step that does not happen fails the calling test with a `premise:` message and
/// makes `init` return `nil`.
///
/// It also reads what the edit-in-place tests compare: a window's page as a `PageRead`, its
/// rendered text through `renderedText`, the frame core holds for the window as a `CoreFrame`,
/// the pane's grid as Neovim holds it, as the page's `metrics()` answers it and as the native
/// cells give it, and a highlight group's background and the slot rows' paint; and it dispatches
/// a mouse event in a page.
@MainActor
final class EditInPlaceViewFixture {
  /// The fixture the container, window and core come from.
  let base: TerminalViewFixture
  /// The pane's window handle.
  let win: Int64
  /// The absolute path of `probe.md`, the pane's file.
  let probePath: String
  /// Whether the pane edited in place before `init` turned it, which is the setting it found.
  private let settingBefore: Bool

  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }
  var window: OffscreenWindow { base.renderer.window }
  /// The web view hosting the pane's page, while there is one.
  var web: WKWebView? { container.previewWebViews[win] }

  /// Writes `source`, a Markdown source, to `probe.md`, edits it in the lone pane of a core
  /// started over `initLua` when given, turns the pane in place unless it already is, and runs
  /// render wakes until core publishes the page's entry for the pane's window.
  init?(
    source: String = PreviewViewFixture.probeSource, initLua: String? = nil,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    guard let base = TerminalViewFixture(initLua: initLua, file: file, line: line) else {
      return nil
    }
    let handle = base.handle
    let container = base.container
    var cwd = ""
    guard
      base.live.waitFor(
        timeout: TerminalViewFixture.timeout,
        {
          cwd = handle.cwd().toString()
          return !cwd.isEmpty
        })
    else {
      XCTFail("premise: Neovim never reported its working directory", file: file, line: line)
      base.shutdown()
      return nil
    }
    let probePath = (cwd as NSString).appendingPathComponent("probe.md")
    do {
      try source.write(toFile: probePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(probePath): \(error)", file: file, line: line)
      base.shutdown()
      return nil
    }
    guard base.edit(probePath, file: file, line: line) else {
      base.shutdown()
      return nil
    }

    // An edit pane is active, so the checkmark is its mode, which took the setting.
    let settingBefore = handle.is_edit_in_place_active()
    if !settingBefore {
      container.toggleEditInPlace()
    }
    var win: Int64 = 0
    var rows: [String] = []
    let published = base.wake(until: {
      let active = container.activeWin
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
      rows = []
      win = 0
      for row in handle.in_place() {
        let path = row.source_path().toString()
        rows.append("window \(row.win()) on \(path)")
        if row.win() == active, path == probePath {
          win = active
        }
      }
      return win != 0
    })
    guard published else {
      XCTFail(
        "premise: the active pane, window \(container.activeWin), must edit in place on"
          + " \(probePath) once toggled, so core publishes its entry; in_place() holds \(rows),"
          + " the pane's mode reads \(handle.is_edit_in_place_active())", file: file,
        line: line)
      Self.restore(settingBefore, base: base)
      base.shutdown()
      return nil
    }

    self.base = base
    self.win = win
    self.probePath = probePath
    self.settingBefore = settingBefore
  }

  /// Runs render wakes until the pane's page has finished loading, and returns whether it did
  /// within `PreviewViewFixture.pageTimeout`; when it did not, it fails the calling test with a
  /// `premise:` message.
  @discardableResult
  func waitForPage(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    waitForLoadedPage(of: win, in: container, live: base.live, file: file, line: line)
  }

  /// Runs `script` in the loaded page as the body of an async function, in
  /// `PaneContainerView.previewWorld`, and returns the string it answers; `nil`, with the
  /// calling test failed, when the pane hosts no web view, or the script throws, answers
  /// anything but a string, or does not settle within `PreviewViewFixture.pageTimeout`. No
  /// render wake runs meanwhile, so no reload replaces the page.
  func evaluateInPage(_ script: String, file: StaticString = #filePath, line: UInt = #line)
    -> String?
  {
    guard let web else {
      XCTFail("premise: window \(win) hosts no web view to run a script in", file: file, line: line)
      return nil
    }
    return evaluateInLoadedPage(script, in: web, file: file, line: line)
  }

  /// The `cursor_line()` of the pane's window's `in_place()` row, or `nil` when it has none.
  func cursorLine() -> UInt32? {
    // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalar out.
    for row in handle.in_place() where row.win() == win {
      return row.cursor_line()
    }
    return nil
  }

  /// Runs render wakes, running `script` in the page after each as `evaluateInPage` runs it, until
  /// its answer satisfies `done` or `PreviewViewFixture.pageTimeout` passes, and returns the last
  /// answer, or why the last run gave none.
  func answer(_ script: String, until done: (String) -> Bool) -> String {
    var last = ""
    _ = base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      guard let web else {
        last = "(no web view)"
        return false
      }
      switch runInPage(script, in: web) {
      case .success(let value):
        last = value
        return done(value)
      case .failure(let error):
        last = "(\(error))"
        return false
      }
    }
    return last
  }

  /// Puts back the setting `init` found, through a toggle over the active edit pane when its mode
  /// differs, which sets the setting to the mode after the flip.
  private static func restore(_ settingBefore: Bool, base: TerminalViewFixture) {
    if base.handle.is_edit_in_place_active() != settingBefore {
      base.container.toggleEditInPlace()
    }
  }

  /// Puts back the setting `init` found, then shuts the core down.
  func shutdown() {
    Self.restore(settingBefore, base: base)
    base.shutdown()
  }

  // MARK: - Loading and moving

  /// A fixture over `source`, its core started over `initLua` when given, whose page has loaded;
  /// `nil`, with the test failed, when either does not happen. The caller shuts the fixture down.
  static func loaded(
    source: String, initLua: String? = nil, file: StaticString = #filePath, line: UInt = #line
  ) -> EditInPlaceViewFixture? {
    guard
      let fixture = EditInPlaceViewFixture(
        source: source, initLua: initLua, file: file, line: line)
    else {
      return nil
    }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// Runs render wakes until the window's `in_place()` row reads cursor line `want`; fails the
  /// calling test with a `premise:` message and answers `false` when it never does.
  func waitForCursorLine(_ want: UInt32, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    var seen: UInt32?
    let reached = base.wake(until: {
      seen = cursorLine()
      return seen == want
    })
    if !reached {
      XCTFail(
        "premise: window \(win)'s in_place() row must read cursor line \(want); it reads"
          + " \(String(describing: seen))", file: file, line: line)
    }
    return reached
  }

  /// Moves the cursor to `line`, column 1, and waits for the row to report it.
  func moveCursor(to line: UInt32, file: StaticString = #filePath, at callLine: UInt = #line)
    -> Bool
  {
    base.typeEx("call cursor(\(line), 1)")
    return waitForCursorLine(line, file: file, line: callLine)
  }

  // MARK: - Keys

  /// Types `text` into Neovim, one printable character at a time, as an editor pane's keys go.
  func type(_ text: String) {
    for scalar in text.unicodeScalars {
      handle.send_key(
        FfiKeyEvent(
          kind: KeyKind.char.rawValue, ch: scalar.value, fnum: 0, ctrl: false, shift: false,
          alt: false, meta: false))
    }
  }

  /// Presses Return.
  func pressReturn() {
    handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.enter.rawValue, ch: 0, fnum: 0, ctrl: false, shift: false, alt: false,
        meta: false))
  }

  /// Presses Escape.
  func pressEscape() {
    handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.esc.rawValue, ch: 0, fnum: 0, ctrl: false, shift: false, alt: false,
        meta: false))
  }

  // MARK: - Reading a page

  /// How far a height or an edge may stray from the one asked, in CSS pixels: WebKit lays a
  /// height out in 1/64 px units.
  static let tolerance = 1.0 / 32

  /// How long a state that must hold is sampled for, at every wake.
  static let settle: TimeInterval = 1.5

  /// Runs render wakes for `settle`. A wait for a frame or a slot can return before the present
  /// it brings, so a test that acts on the page settles first.
  func settle() {
    _ = base.live.waitFor(timeout: Self.settle) {
      container.onRenderWake()
      return false
    }
  }

  /// The script that answers a page's rendered text: its body's text with each `.wolf-slot`
  /// removed, since the slot's rows are the raw source of the active range. A test reads the
  /// text outside the active range through it, with `evaluateInPage` or `answer`.
  static let renderedText = """
    const body = document.body.cloneNode(true);
    body.querySelectorAll('.wolf-slot').forEach((e) => e.remove());
    return body.textContent ?? '';
    """

  /// The script that answers a page's reading, as JSON. A row's text has its trailing spaces
  /// trimmed, since a row holds every cell of the grid's width. It reads an element as tagged
  /// only when its `data-wolf-unit` carries the key the body's first node declares, as the page
  /// logic does (specs/preview.md#the-key), and names it by its unit, `F-L`.
  static let readingScript = """
    const logic = window.__wolfInPlace;
    const first = document.body.firstChild;
    const key = first && first.nodeType === Node.ELEMENT_NODE
      ? first.getAttribute('data-wolf-key') : null;
    const unitOf = (e) => {
      const m = /^(\\d+-\\d+) (\\S+)$/.exec(e.getAttribute('data-wolf-unit'));
      return m && m[2] === key ? m[1] : null;
    };
    const tagged = Array.prototype.filter.call(
      document.querySelectorAll('[data-wolf-unit]'), (e) => unitOf(e) !== null
    );
    const hidden = tagged.filter((e) => getComputedStyle(e).display === 'none').map(unitOf);
    const slot = document.querySelector('.wolf-slot');
    const rows = slot
      ? Array.prototype.slice.call(slot.querySelectorAll('.wolf-row'))
          .sort((a, b) => Number(a.dataset.row) - Number(b.dataset.row))
          .map((e) => e.textContent.replace(/ +$/, ''))
      : [];
    const box = document.querySelector('.wolf-cursor');
    let cursor = null;
    if (box) {
      const style = getComputedStyle(box);
      const r = box.getBoundingClientRect();
      cursor = {
        width: r.width,
        top: r.top,
        height: r.height,
        border: style.borderTopStyle,
        background: style.backgroundColor,
      };
    }
    const units = {};
    for (const e of tagged) {
      const r = e.getBoundingClientRect();
      units[unitOf(e)] = { text: e.textContent, top: r.top, bottom: r.bottom };
    }
    return JSON.stringify({
      slot: logic ? logic.slot() : null,
      slots: document.querySelectorAll('.wolf-slot').length,
      hidden,
      rows,
      cell: logic ? logic.metrics() : null,
      scroll: -document.documentElement.getBoundingClientRect().top,
      viewport: innerHeight,
      cursor,
      units,
    });
    """

  /// One reading of a page.
  struct PageReading: Decodable {
    /// A box in the document's coordinates, as `slot()` answers it.
    struct Box: Decodable {
      let top: Double
      let left: Double
      let width: Double
      let height: Double
    }
    /// The page's cell and the grid that fits the page, as `metrics()` answers them.
    struct Cell: Decodable {
      let width: Double
      let height: Double
      let columns: Int
      let rows: Int
    }
    /// The drawn cursor: its width, its top in the viewport and its height, and its computed
    /// `borderTopStyle` and `backgroundColor`.
    struct Cursor: Decodable {
      let width: Double
      let top: Double
      let height: Double
      let border: String
      let background: String
    }
    /// A tagged element: its `textContent`, and its top and bottom in the viewport.
    struct Unit: Decodable {
      let text: String
      let top: Double
      let bottom: Double
    }
    /// `slot()`'s box, `nil` when no slot stands.
    let slot: Box?
    /// The count of `.wolf-slot` elements.
    let slots: Int
    /// The unit, `F-L`, of each tagged element whose computed `display` is `none`.
    let hidden: [String]
    /// The text of each `.wolf-row` in the slot, in `data-row` order.
    let rows: [String]
    /// `metrics()`'s answer, `nil` while the code face loads.
    let cell: Cell?
    /// How far the root's top sits above the viewport's.
    let scroll: Double
    /// `innerHeight`.
    let viewport: Double
    /// The drawn cursor, `nil` for none.
    let cursor: Cursor?
    /// Each tagged element by its unit, `F-L`.
    let units: [String: Unit]
  }

  /// A reading and its raw text, or why the script answered none.
  struct PageRead {
    let reading: PageReading?
    let raw: String

    /// The reading without its units, for a failure message, or the raw text when it is none.
    var summary: String {
      guard let r = reading else { return raw }
      let slot = r.slot.map { "{top \($0.top), height \($0.height)}" } ?? "nil"
      let cell = r.cell.map { "{\($0.width) x \($0.height), \($0.columns) x \($0.rows)}" } ?? "nil"
      let cursor = r.cursor.map { "{width \($0.width), \($0.border), \($0.background)}" } ?? "nil"
      return "{slots \(r.slots), hidden \(r.hidden), rows \(r.rows), slot \(slot), cell \(cell),"
        + " scroll \(r.scroll), viewport \(r.viewport), cursor \(cursor)}"
    }
  }

  /// One reading of window `win`'s page, the pane's own when `nil`, with no render wake.
  func readOnce(_ win: Int64? = nil) -> PageRead {
    guard let web = container.previewWebViews[win ?? self.win] else {
      return PageRead(reading: nil, raw: "(no web view)")
    }
    switch runInPage(Self.readingScript, in: web) {
    case .success(let raw):
      let reading = try? JSONDecoder().decode(PageReading.self, from: Data(raw.utf8))
      return PageRead(reading: reading, raw: raw)
    case .failure(let error):
      return PageRead(reading: nil, raw: "(\(error))")
    }
  }

  /// Runs render wakes, reading window `win`'s page after each and handing every read to `each`,
  /// until `done` holds of a reading or `timeout` passes, `PreviewViewFixture.pageTimeout` when
  /// `nil`; answers whether `done` held.
  @discardableResult
  func watch(
    _ win: Int64? = nil, for timeout: TimeInterval? = nil,
    until done: (PageReading) -> Bool = { _ in false }, each: (PageRead) -> Void = { _ in }
  ) -> Bool {
    base.live.waitFor(timeout: timeout ?? PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      let read = readOnce(win)
      each(read)
      return read.reading.map(done) ?? false
    }
  }

  /// Runs render wakes, reading window `win`'s page after each, until `done` holds of a reading
  /// or `PreviewViewFixture.pageTimeout` passes; answers the last read.
  func read(_ win: Int64? = nil, until done: (PageReading) -> Bool) -> PageRead {
    var last = PageRead(reading: nil, raw: "(no read)")
    watch(win, until: done) { last = $0 }
    return last
  }

  /// Why `read` is not window `win`'s page presented `unit` with `rows`, or `nil` when it is:
  /// exactly `unit` hidden behind one slot holding `rows`, as tall as the rows of the frame core
  /// holds for the window, in the page's cells.
  func notPresented(_ read: PageRead, unit: String, rows: [String], win: Int64? = nil) -> String? {
    guard let reading = read.reading else { return "no reading: \(read.raw)" }
    var wrong: [String] = []
    if reading.hidden != [unit] {
      wrong.append("the hidden units are \(reading.hidden), not [\(unit)]")
    }
    if reading.slots != 1 {
      wrong.append("\(reading.slots) slots stand, not 1")
    }
    if reading.rows != rows {
      wrong.append("the slot's rows are \(reading.rows), not \(rows)")
    }
    let frame = coreFrame(win)
    if let slot = reading.slot, let cell = reading.cell, let frame {
      let want = Double(frame.rows) * cell.height
      if abs(slot.height - want) > Self.tolerance {
        wrong.append(
          "the slot is \(slot.height) px tall, not the frame's \(frame.rows) rows of"
            + " \(cell.height) px, \(want) px")
      }
    } else {
      wrong.append(
        "the slot, the page's cell or core's frame is missing: slot \(String(describing: reading.slot)),"
          + " cell \(String(describing: reading.cell)), frame \(String(describing: frame))")
    }
    return wrong.isEmpty ? nil : wrong.joined(separator: "; ") + ". The reading is \(read.summary)"
  }

  /// Whether `reading` is window `win`'s page presented `unit` with `rows`, as `notPresented`
  /// judges it.
  func presents(_ reading: PageReading, unit: String, rows: [String], win: Int64? = nil) -> Bool {
    notPresented(PageRead(reading: reading, raw: ""), unit: unit, rows: rows, win: win) == nil
  }

  // MARK: - The rows' paint

  /// The computed background of an element that paints none.
  static let transparent = "rgba(0, 0, 0, 0)"

  /// `Visual`'s background as `background(of:)` reads it. It types a command line, so it runs
  /// before any selection.
  func visualBackground(file: StaticString = #filePath, line: UInt = #line) -> String? {
    background(of: "Visual", file: file, line: line)
  }

  /// The background of the highlight group `group`, its links followed, as the page computes a
  /// run's, `rgb(r, g, b)`, read from Neovim through a typed `writefile`; `nil`, with the test
  /// failed as a premise, when it never lands or is no `#rrggbb`. It types a command line, so it
  /// runs before any selection.
  func background(of group: String, file: StaticString = #filePath, line: UInt = #line)
    -> String?
  {
    let path = (probePath as NSString).deletingLastPathComponent + "/background.txt"
    try? FileManager.default.removeItem(atPath: path)
    base.typeEx("call writefile([synIDattr(synIDtrans(hlID('\(group)')), 'bg#')], '\(path)')")
    var hex = ""
    _ = base.wake(until: {
      hex =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      return !hex.isEmpty
    })
    let digits = hex.dropFirst()
    guard hex.hasPrefix("#"), digits.count == 6, let value = Int(digits, radix: 16) else {
      XCTFail(
        "premise: Neovim must write \(group)'s background as #rrggbb; it wrote \(hex)",
        file: file, line: line)
      return nil
    }
    return "rgb(\(value >> 16), \((value >> 8) & 0xff), \(value & 0xff))"
  }

  /// Each slot row's `data-row` and the computed background of each of its runs that paints one,
  /// read from the page with no wake; `nil` when the page answers no such list.
  func paintedRows() -> [(row: String, backgrounds: [String])]? {
    guard
      let raw = evaluateInPage(
        "return JSON.stringify(Array.from(document.querySelectorAll('.wolf-slot .wolf-row'),"
          + " (row) => [row.getAttribute('data-row'), Array.from(row.children,"
          + " (run) => getComputedStyle(run).backgroundColor).filter((bg) => bg !== '"
          + Self.transparent + "')]));"),
      let rows = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[Any]]
    else { return nil }
    var painted: [(row: String, backgrounds: [String])] = []
    for entry in rows {
      guard entry.count == 2, let row = entry[0] as? String, let backgrounds = entry[1] as? [String]
      else { return nil }
      painted.append((row, backgrounds))
    }
    return painted
  }

  // MARK: - The page's mouse

  /// Dispatches a `MouseEvent` of `type`, `mousedown`, `mousemove` or `mouseup`, of `button`, `0`
  /// for the primary, `1` the middle and `2` the secondary, at the point `x`, `y` of window `win`'s
  /// viewport, the pane's own when `nil`, on the element `elementFromPoint` answers there, or on
  /// `document` when it answers none. It holds that button but for a `mouseup`, has the click
  /// count `detail`, and holds Shift when `shift` is set and Option when `alt` is.
  ///
  /// Answers `dispatchEvent`'s answer, `false` when a listener cancelled the event, or `nil`,
  /// with the calling test failed as a premise, when the page answers none. A dispatched event
  /// runs no default action, so it starts no selection and follows no link.
  @discardableResult
  func dispatchMouse(
    _ type: String, x: Double, y: Double, button: Int = 0, detail: Int = 1, shift: Bool = false,
    alt: Bool = false, win: Int64? = nil, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool? {
    let win = win ?? self.win
    guard let web = container.previewWebViews[win] else {
      XCTFail(
        "premise: window \(win) hosts no web view to dispatch a \(type) in", file: file, line: line)
      return nil
    }
    // `buttons` holds a bit per button held, the secondary's 2 and the middle's 4.
    let held = [0: 1, 1: 4, 2: 2][button] ?? 0
    let buttons = type == "mouseup" ? 0 : held
    let script = """
      const target = document.elementFromPoint(\(x), \(y)) ?? document;
      const event = new MouseEvent('\(type)', {
        clientX: \(x), clientY: \(y), button: \(button), buttons: \(buttons), detail: \(detail),
        shiftKey: \(shift), altKey: \(alt), bubbles: true, cancelable: true, view: window,
      });
      return String(target.dispatchEvent(event));
      """
    guard let answer = evaluateInLoadedPage(script, in: web, file: file, line: line) else {
      return nil
    }
    return answer == "true"
  }

  // MARK: - Core's frame

  /// The frame core holds for a window, as its presentation carries it.
  struct CoreFrame: Equatable {
    /// The version of the body the frame names.
    let version: UInt64
    /// The range's first line in that body's unit table.
    let first: Int
    /// The range's last line.
    let last: Int
    /// The screen rows the range takes.
    let rows: Int
    /// How many of those rows lie above the window's first row.
    let anchor: Int
  }

  /// The frame of window `win`, the pane's own when `nil`, decoded from
  /// `in_place_frame(win, false).presentation()`; `nil` while it has none.
  func coreFrame(_ win: Int64? = nil) -> CoreFrame? {
    let text = handle.in_place_frame(win ?? self.win, false).presentation().toString()
    guard
      let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let frame = object["frame"] as? [String: Any],
      let version = (frame["version"] as? NSNumber)?.uint64Value,
      let first = (frame["first"] as? NSNumber)?.intValue,
      let last = (frame["last"] as? NSNumber)?.intValue,
      let rows = (frame["rows"] as? NSNumber)?.intValue,
      let anchor = (frame["anchor"] as? NSNumber)?.intValue
    else { return nil }
    return CoreFrame(version: version, first: first, last: last, rows: rows, anchor: anchor)
  }

  // MARK: - The grid

  /// A grid's size in cells.
  struct GridCells: Equatable, CustomStringConvertible {
    let cols: Int
    let rows: Int

    var description: String { "\(cols) x \(rows)" }
  }

  /// The grid bound to window `win`'s pane, the pane's own when `nil`; `nil` when unbound.
  func boundGrid(_ win: Int64? = nil) -> UInt64? {
    container.paneForWin(win ?? self.win).flatMap { container.panes[$0]?.boundGrid }
  }

  /// The size Neovim holds for window `win`'s grid; `nil` when the pane has none.
  func gridCells(_ win: Int64? = nil) -> GridCells? {
    guard let grid = boundGrid(win) else { return nil }
    let size = handle.grid_size(grid)
    return GridCells(cols: Int(size.cols), rows: Int(size.rows))
  }

  /// The size the native cells give window `win`'s grid, as the container sizes a plain grid.
  func nativeGrid(_ win: Int64? = nil) -> GridCells? {
    guard let pane = container.paneForWin(win ?? self.win), let grid = boundGrid(win),
      let rect = container.paneRects().first(where: { $0.0 == pane })?.1
    else { return nil }
    let geometry = container.geometry(
      for: container.gridRect(ofPane: rect), fullWidth: container.fullWidth(forGrid: grid))
    return GridCells(cols: geometry.cols, rows: geometry.rows)
  }

  /// The grid window `win`'s page answers through `metrics()`, its columns and rows, asked again
  /// once the fonts settle while it answers `null`; `nil` when it answers none.
  func pageGrid(_ win: Int64? = nil) -> GridCells? {
    guard let web = container.previewWebViews[win ?? self.win] else { return nil }
    let script = """
      const logic = window.__wolfInPlace;
      if (!logic) { return ''; }
      let m = logic.metrics();
      if (m === null) {
        await document.fonts.ready;
        m = logic.metrics();
      }
      return m === null ? '' : m.columns + ' ' + m.rows;
      """
    guard case .success(let answer) = runInPage(script, in: web) else { return nil }
    let parts = answer.split(separator: " ").compactMap { Int($0) }
    guard parts.count == 2 else { return nil }
    return GridCells(cols: parts[0], rows: parts[1])
  }
}
