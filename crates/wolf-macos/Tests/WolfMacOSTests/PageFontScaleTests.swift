// A page drawn at its tab's font scale, a preview's and an edit-in-place pane's, live.

import AppKit
import CoreText
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// A tab's font scale on its pages (specs/preview.md#font-size): a page in Traditional or Modern
/// is drawn at it, at once and with no reload, its content column the editor's capped columns
/// wide on the screen (specs/preview.md#content-width); a page in Manuscript follows the editor's
/// cells and is never scaled (specs/markdown-stylesheet.md#manuscript); a page loaded at a raised
/// size is at its scale; and another tab's page keeps its own. In an edit-in-place pane the rows
/// of the block being edited are drawn at the scale, the pane's grid takes the columns that fit
/// the slot as drawn, the completion popup's cell is where the page draws it, and a press on a
/// cell reaches core as that cell (specs/edit-in-place-page.md#the-cell,
/// specs/edit-in-place.md#clicks).
///
/// A test reaches the scale by the route a font size command takes, the container's
/// `applyMetrics(_:fontScale:)`, which `WolfWindowController` forwards to. Its raised size is two
/// `FontSizeSeam.increased` steps up from the fixture's font, measured as
/// `CellMetrics.measured(config:pointSize:)` measures it, and its scale is
/// `FontSizeSeam.scale(current:initial:)` of the two sizes.
///
/// ## How a size as drawn is read
///
/// A page reads every length in its own CSS pixels at any zoom, so a computed length or a box
/// alone reads the same at every scale. A test reads the points a CSS pixel is drawn at as the
/// web view's width over `visualViewport.width`, never through `innerWidth`, which is a whole
/// number, and a length as drawn as its CSS length times that ratio.
///
/// ## Premises about the components
///
/// - Under `WKWebView.pageZoom` a page's computed lengths, its boxes and the page logic's
///   `metrics()` read the CSS pixels they read at a zoom of 1, `visualViewport.width` reads the
///   view's width over the zoom, and the view draws its text that many times as large, though its
///   window is never shown. A scratch program that loaded core's Traditional page with the page
///   logic in an 800 by 600 view never shown read a paragraph at `16px` and `24px` at zooms 1 and
///   1.25, `visualViewport.width` at 800 and 640, and its snapshot's lines 24 and 30 points apart.
/// - A zoom holds across a load of the view, and a script sent after a zoom and a style change
///   reads both, so a read sent right after `applyMetrics` reads what it sent.
///
/// | ID | Test |
/// | --- | --- |
/// | FS1 | `testATraditionalPreviewIsDrawnAtTheTabsFontScaleAtOnce` |
/// | FS2 | `testAPageLoadedAtARaisedSizeIsAtItsScaleInItsTheme` |
/// | FS3 | `testAnEditInPlaceRowIsDrawnAtTheScaleAndItsGridFitsTheSlot` |
/// | FS4 | `testAnotherTabsPageKeepsItsScale` |
@MainActor
final class PageFontScaleTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// How far a drawn font size or line height may stray, in points.
  private static let sizeAccuracy = 0.01
  /// How far a drawn edge or width may stray, in points.
  private static let edgeAccuracy = 0.5
  /// How far the points a CSS pixel is drawn at may stray from a zoom other than 1.
  private static let zoomAccuracy = 1e-4
  /// How far the points a CSS pixel is drawn at may stray from 1.
  private static let unzoomedAccuracy = 1e-6

  // MARK: - Reading a page's sizes

  /// What `previewScript` reads of a page, in its CSS pixels.
  private struct Reading: Decodable, CustomStringConvertible {
    /// The first paragraph's computed `font-size` and `line-height`, `nil` for none.
    let fontSize: Double?
    let lineHeight: Double?
    /// The root's content box: its rect less its computed borders and paddings.
    let contentLeft: Double
    let contentWidth: Double
    /// The root's `scrollWidth` and `clientWidth`.
    let scrollWidth: Double
    let clientWidth: Double
    /// `visualViewport.width`.
    let viewportWidth: Double
    /// Whether `window.__wolfScaleProbe` is set, which a new document drops.
    let probe: Bool

    var description: String {
      "{font-size \(String(describing: fontSize)), line-height \(String(describing: lineHeight)),"
        + " content left \(contentLeft) width \(contentWidth), scrollWidth \(scrollWidth),"
        + " clientWidth \(clientWidth), visualViewport.width \(viewportWidth), probe \(probe)}"
    }
  }

  /// A `Reading` with the width of the web view it was read in, and its lengths as drawn.
  private struct Drawn: CustomStringConvertible {
    let reading: Reading
    let viewWidth: Double

    /// The points a CSS pixel is drawn at.
    var perPixel: Double { viewWidth / reading.viewportWidth }
    var fontSize: Double { (reading.fontSize ?? .nan) * perPixel }
    var lineHeight: Double { (reading.lineHeight ?? .nan) * perPixel }
    var contentLeft: Double { reading.contentLeft * perPixel }
    var contentWidth: Double { reading.contentWidth * perPixel }

    var description: String {
      "{\(perPixel) pt per CSS px in a view \(viewWidth) pt wide; drawn font-size \(fontSize),"
        + " line-height \(lineHeight), content left \(contentLeft) width \(contentWidth); in CSS"
        + " px \(reading)}"
    }
  }

  /// The script that answers a page's `Reading` as JSON.
  private static let previewScript = """
    const p = document.querySelector('body.wolf-markdown p');
    const pcs = p ? getComputedStyle(p) : null;
    const html = document.documentElement;
    const cs = getComputedStyle(html);
    const r = html.getBoundingClientRect();
    const side = (name) => parseFloat(cs[name]) || 0;
    const left = side('borderLeftWidth') + side('paddingLeft');
    const right = side('borderRightWidth') + side('paddingRight');
    return JSON.stringify({
      fontSize: pcs ? parseFloat(pcs.fontSize) : null,
      lineHeight: pcs ? parseFloat(pcs.lineHeight) : null,
      contentLeft: r.left + left,
      contentWidth: r.width - left - right,
      scrollWidth: html.scrollWidth,
      clientWidth: html.clientWidth,
      viewportWidth: visualViewport.width,
      probe: window.__wolfScaleProbe === 1,
    });
    """

  /// `web`'s page as `previewScript` reads it, or why there is none.
  private func drawn(_ web: WKWebView) -> Result<Drawn, PageScriptError> {
    switch runInPage(Self.previewScript, in: web) {
    case .success(let raw):
      guard let reading = try? JSONDecoder().decode(Reading.self, from: Data(raw.utf8)) else {
        return .failure(PageScriptError(description: "no reading in \(raw)"))
      }
      return .success(Drawn(reading: reading, viewWidth: Double(web.bounds.width)))
    case .failure(let error):
      return .failure(error)
    }
  }

  /// `web`'s page as `drawn` reads it, with a paragraph; `nil`, with the test failed as a premise
  /// naming `what`, when it answers none.
  private func read(
    _ web: WKWebView, _ what: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Drawn? {
    switch drawn(web) {
    case .success(let page) where page.reading.fontSize != nil && page.reading.lineHeight != nil:
      return page
    case .success(let page):
      XCTFail(
        "premise: the page must hold a paragraph with px sizes \(what); it reads \(page)",
        file: file, line: line)
    case .failure(let error):
      XCTFail("premise: the page must answer its sizes \(what): \(error)", file: file, line: line)
    }
    return nil
  }

  /// The metrics two font size steps up from `base`, the fixture's, and the tab's font scale at
  /// them; `nil`, with the test failed as a premise, when the steps change no size.
  private func raised(
    from base: CellMetrics, file: StaticString = #filePath, line: UInt = #line
  ) -> (metrics: CellMetrics, scale: Double)? {
    let size = Double(CTFontGetSize(base.font))
    let up = FontSizeSeam.increased(FontSizeSeam.increased(size))
    let scale = FontSizeSeam.scale(current: up, initial: size)
    let metrics = CellMetrics.measured(config: wolf_ffi_load_config(), pointSize: CGFloat(up))
    guard up != size, scale != 1, metrics.cellWidth != base.cellWidth else {
      XCTFail(
        "premise: two font size steps up from \(size) pt must change the size, the scale and the"
          + " cell width: they give \(up) pt, a scale of \(scale) and a cell \(metrics.cellWidth)"
          + " wide against \(base.cellWidth)", file: file, line: line)
      return nil
    }
    return (metrics, scale)
  }

  /// Runs render wakes until the preview's page has loaded in the theme `name`, as
  /// `PreviewThemeTests` waits for Manuscript; fails the test as a premise when it never does.
  private func waitForTheme(
    _ name: String, _ fixture: PreviewViewFixture, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let container = fixture.container
    let win = fixture.previewWin
    let loaded = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return fixture.appliedLoad?.theme == name
        && container.previewLiveDocuments[win]?.theme == name
        && container.pendingPreviewRestores[win] == nil
    }
    if !loaded {
      XCTFail(
        "premise: the preview's page must reload in \(name): the container last loaded"
          + " \(String(describing: fixture.appliedLoad)) and its page is"
          + " \(String(describing: container.previewLiveDocuments[win]))", file: file, line: line)
    }
    return loaded
  }

  // MARK: - FS1

  /// FS1. A Traditional preview is drawn at the tab's font scale at once, with no wake and no
  /// reload: its paragraph's text and line height grow by the scale, and its content column is the
  /// editor's capped columns at the raised cells wide on the screen, centred, with no sideways
  /// overflow. Back at a scale of 1 it is drawn as at first.
  func testATraditionalPreviewIsDrawnAtTheTabsFontScaleAtOnce() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let web = fixture.web
    guard fixture.waitForPage() else { return }
    guard fixture.appliedLoad?.theme == "traditional" else {
      XCTFail(
        "premise: the preview's page loads in Traditional, the default theme: the container last"
          + " loaded \(String(describing: fixture.appliedLoad))")
      return
    }
    guard fixture.evaluateInPage("window.__wolfScaleProbe = 1; return 'set';") == "set" else {
      return
    }
    let base = container.metrics
    guard let up = raised(from: base) else { return }
    let raisedMetrics = up.metrics
    let s = up.scale
    let viewWidth = Double(web.bounds.width)
    let cappedWidth = Double(PaneContainerView.maxGridCols) * Double(raisedMetrics.cellWidth)
    guard cappedWidth + 2 * EditorInset.padding < viewWidth else {
      XCTFail(
        "premise: the capped content at the raised cells, \(PaneContainerView.maxGridCols) columns"
          + " of \(raisedMetrics.cellWidth) pt, \(cappedWidth) pt, plus twice the padding of"
          + " \(EditorInset.padding) pt must be under the web view's \(viewWidth) pt, or the cap"
          + " never binds")
      return
    }
    guard let r0 = read(web, "before the font size change") else { return }

    container.applyMetrics(raisedMetrics, fontScale: s)
    guard let r1 = read(web, "right after applyMetrics at a scale of \(s)") else { return }
    print("PageFontScaleTests FS1 readings: at 1 \(r0); at \(s) \(r1)")
    XCTAssertEqual(
      r1.perPixel, s, accuracy: Self.zoomAccuracy,
      "right after applyMetrics at a font scale of \(s), with no wake, the page must be drawn at"
        + " \(s) pt per CSS px; it is drawn at \(r1.perPixel), and \(r0.perPixel) before. The"
        + " reading is \(r1)")
    XCTAssertEqual(
      r1.fontSize, r0.fontSize * s, accuracy: Self.sizeAccuracy,
      "the paragraph's text must be drawn \(s) times its \(r0.fontSize) pt, \(r0.fontSize * s)"
        + " pt; it is drawn at \(r1.fontSize) pt. The reading is \(r1)")
    XCTAssertEqual(
      r1.lineHeight, r0.lineHeight * s, accuracy: Self.sizeAccuracy,
      "the paragraph's lines must be drawn \(s) times their \(r0.lineHeight) pt,"
        + " \(r0.lineHeight * s) pt; they are drawn \(r1.lineHeight) pt apart. The reading is"
        + " \(r1)")
    XCTAssertEqual(
      r1.contentWidth, cappedWidth, accuracy: Self.edgeAccuracy,
      "the content column must be drawn \(PaneContainerView.maxGridCols) columns of the raised"
        + " \(raisedMetrics.cellWidth) pt cells wide, \(cappedWidth) pt; it is drawn"
        + " \(r1.contentWidth) pt wide, and \(r0.contentWidth) pt before. The reading is \(r1)")
    XCTAssertEqual(
      r1.contentLeft, (viewWidth - cappedWidth) / 2, accuracy: Self.edgeAccuracy,
      "the content column must be drawn centred, its left edge half of the \(viewWidth) pt view"
        + " less \(cappedWidth) pt, \((viewWidth - cappedWidth) / 2) pt; it is drawn at"
        + " \(r1.contentLeft) pt. The reading is \(r1)")
    XCTAssertLessThanOrEqual(
      r1.reading.scrollWidth, r1.reading.clientWidth,
      "at a scale of \(s) the page must not overflow sideways: its scrollWidth is"
        + " \(r1.reading.scrollWidth) CSS px against a clientWidth of \(r1.reading.clientWidth)")

    guard fixture.waitForSettledBody() != nil,
      let settled = read(web, "once the preview's reloads have run")
    else { return }
    XCTAssertTrue(
      settled.reading.probe,
      "the font size change must reach the page with no reload, so the window.__wolfScaleProbe"
        + " set before it stays; it is gone, so the page is a new document. The container last"
        + " loaded \(String(describing: fixture.appliedLoad))")

    container.applyMetrics(base, fontScale: 1)
    guard let r2 = read(web, "right after applyMetrics at a scale of 1") else { return }
    print("PageFontScaleTests FS1 readings: back at 1 \(r2)")
    let baseWidth = Double(PaneContainerView.maxGridCols) * Double(base.cellWidth)
    XCTAssertEqual(
      r2.perPixel, 1, accuracy: Self.unzoomedAccuracy,
      "right after applyMetrics at a font scale of 1 the page must be drawn at 1 pt per CSS px;"
        + " it is drawn at \(r2.perPixel), and \(r1.perPixel) at \(s). The reading is \(r2)")
    XCTAssertEqual(
      r2.fontSize, r0.fontSize, accuracy: Self.sizeAccuracy,
      "back at a scale of 1 the paragraph's text must be drawn at its first \(r0.fontSize) pt;"
        + " it is drawn at \(r2.fontSize) pt, and \(r1.fontSize) pt at \(s)")
    XCTAssertEqual(
      r2.lineHeight, r0.lineHeight, accuracy: Self.sizeAccuracy,
      "back at a scale of 1 the paragraph's lines must be drawn \(r0.lineHeight) pt apart, as at"
        + " first; they are drawn \(r2.lineHeight) pt apart, and \(r1.lineHeight) pt at \(s)")
    XCTAssertEqual(
      r2.contentWidth, baseWidth, accuracy: Self.edgeAccuracy,
      "back at a scale of 1 the content column must be drawn \(PaneContainerView.maxGridCols)"
        + " columns of \(base.cellWidth) pt wide, \(baseWidth) pt; it is drawn"
        + " \(r2.contentWidth) pt wide")
  }

  // MARK: - FS2

  /// FS2. A page loaded while the tab's font scale is raised is at its scale once its load
  /// finishes: Modern's and Traditional's at the scale, and Manuscript's at the editor's raised
  /// font size and cell height, not those times the scale.
  func testAPageLoadedAtARaisedSizeIsAtItsScaleInItsTheme() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let web = fixture.web
    defer { container.applyPreviewTheme(.previewThemeTraditional) }
    guard fixture.waitForPage() else { return }
    guard let up = raised(from: container.metrics) else { return }
    let raisedMetrics = up.metrics
    let s = up.scale
    container.applyMetrics(raisedMetrics, fontScale: s)

    container.applyPreviewTheme(.previewThemeModern)
    guard waitForTheme("modern", fixture), let modern = read(web, "loaded in Modern") else {
      return
    }
    XCTAssertEqual(
      modern.perPixel, s, accuracy: Self.zoomAccuracy,
      "a Modern page loaded at a font scale of \(s) must be drawn at \(s) pt per CSS px; it is"
        + " drawn at \(modern.perPixel). The reading is \(modern)")

    container.applyPreviewTheme(.previewThemeManuscript)
    guard waitForTheme("manuscript", fixture),
      let manuscript = read(web, "loaded in Manuscript")
    else { return }
    let editorSize = Double(CTFontGetSize(raisedMetrics.font))
    let cellHeight = Double(raisedMetrics.cellHeight)
    print("PageFontScaleTests FS2 readings: Modern \(modern); Manuscript \(manuscript)")
    XCTAssertEqual(
      manuscript.perPixel, 1, accuracy: Self.zoomAccuracy,
      "a Manuscript page must never be zoomed, at a font scale of \(s) too; it is drawn at"
        + " \(manuscript.perPixel) pt per CSS px. The reading is \(manuscript)")
    XCTAssertEqual(
      manuscript.fontSize, editorSize, accuracy: Self.sizeAccuracy,
      "a Manuscript paragraph must be drawn at the editor's raised \(editorSize) pt; it is drawn"
        + " at \(manuscript.fontSize) pt, where \(editorSize * s) pt is that size scaled again")
    XCTAssertEqual(
      manuscript.lineHeight, cellHeight, accuracy: Self.sizeAccuracy,
      "a Manuscript paragraph's lines must be drawn the editor's raised \(cellHeight) pt cell"
        + " height apart; they are drawn \(manuscript.lineHeight) pt apart, where"
        + " \(cellHeight * s) pt is that height scaled again")

    container.applyPreviewTheme(.previewThemeTraditional)
    guard waitForTheme("traditional", fixture),
      let traditional = read(web, "loaded in Traditional again")
    else { return }
    XCTAssertEqual(
      traditional.perPixel, s, accuracy: Self.zoomAccuracy,
      "a Traditional page loaded after Manuscript at a font scale of \(s) must be drawn at \(s)"
        + " pt per CSS px; it is drawn at \(traditional.perPixel), and 1 means it kept"
        + " Manuscript's zoom. The reading is \(traditional)")
  }

  // MARK: - FS3

  /// The long line of `editSource`: words of many letters, far longer than a row.
  private static let longLine: String = {
    let words = [
      "amber", "basil", "cedar", "dahlia", "ember", "fjord", "garnet", "harbor", "indigo",
      "juniper", "kestrel", "lantern", "meadow", "nectar", "orchid", "pebble", "quartz", "raven",
      "saffron", "thistle", "umber", "velvet", "willow", "xenon", "yarrow", "zephyr",
    ]
    return (words + words.reversed() + words.prefix(12)).joined(separator: " ")
  }()

  /// The 0-based column of `longLine` the cursor stands on: the third letter of the first word
  /// that starts at column 240 or later, so two letters of that word stand on either side.
  private static let cursorCol: Int = {
    let characters = Array(longLine)
    var col = 240
    while characters[col - 1] != " " { col += 1 }
    return col + 2
  }()

  /// The five characters of `longLine` around `cursorCol`.
  private static let cursorGlyphs: String = {
    let characters = Array(longLine)
    return String(characters[(cursorCol - 2)...(cursorCol + 2)])
  }()

  /// FS3's source: a heading, `longLine` as the paragraph of unit 3-4, then short paragraphs.
  private static let editSource =
    "# Font scale probe\n\n" + longLine + "\n\n"
    + (1...6).map { "Short paragraph \($0)." }.joined(separator: "\n\n") + "\n"

  /// What `slotScript` reads of an edit-in-place page, in its CSS pixels.
  private struct SlotReading: Decodable, CustomStringConvertible {
    /// `metrics()`'s answer, `nil` while the code face loads.
    let cell: Fixture.PageReading.Cell?
    /// `slot()`'s left edge, `nil` with no slot.
    let slotLeft: Double?
    /// The first `.wolf-row`'s height, `nil` with no row.
    let rowHeight: Double?
    /// The body's right edge, the content column's.
    let right: Double
    /// The root's `scrollWidth` and `clientWidth`.
    let scrollWidth: Double
    let clientWidth: Double
    /// `visualViewport.width`.
    let viewportWidth: Double
    /// Whether `window.__wolfScaleProbe` is set, which a new document drops.
    let probe: Bool
    /// The five characters the row under the drawn cursor holds around the cursor's column, `""`
    /// with no cursor or no row under it.
    let glyphs: String
    /// The `data-wolf-unit` units hidden behind a slot.
    let hidden: [String]

    var description: String {
      let cell = self.cell.map { "\($0.width) x \($0.height), \($0.columns) x \($0.rows)" }
      return "{cell \(cell ?? "nil"), slot left \(String(describing: slotLeft)), row height"
        + " \(String(describing: rowHeight)), right \(right), scrollWidth \(scrollWidth),"
        + " clientWidth \(clientWidth), visualViewport.width \(viewportWidth), probe \(probe),"
        + " glyphs \(glyphs.debugDescription), hidden \(hidden)}"
    }
  }

  /// The script that answers an edit-in-place page's `SlotReading` as JSON.
  private static let slotScript = """
    const logic = window.__wolfInPlace;
    const m = logic ? logic.metrics() : null;
    const slot = logic ? logic.slot() : null;
    const slotBox = document.querySelector('.wolf-slot');
    const row = document.querySelector('.wolf-slot .wolf-row');
    const html = document.documentElement;
    let glyphs = '';
    const cur = document.querySelector('.wolf-slot .wolf-cursor');
    if (cur && slotBox && m) {
      const c = cur.getBoundingClientRect();
      const mid = c.top + c.height / 2;
      const under = Array.from(slotBox.querySelectorAll('.wolf-row')).find((r) => {
        const b = r.getBoundingClientRect();
        return b.top <= mid && mid < b.bottom;
      });
      if (under) {
        const col = Math.round((c.left - slotBox.getBoundingClientRect().left) / m.width);
        glyphs = under.textContent.slice(Math.max(0, col - 2), col + 3);
      }
    }
    const first = document.body.firstChild;
    const key = first && first.nodeType === Node.ELEMENT_NODE
      ? first.getAttribute('data-wolf-key') : null;
    const hidden = Array.from(document.querySelectorAll('[data-wolf-unit]'))
      .filter((e) => getComputedStyle(e).display === 'none')
      .map((e) => /^(\\d+-\\d+) (\\S+)$/.exec(e.getAttribute('data-wolf-unit')))
      .filter((u) => u && u[2] === key).map((u) => u[1]);
    return JSON.stringify({
      cell: m,
      slotLeft: slot ? slot.left : null,
      rowHeight: row ? row.getBoundingClientRect().height : null,
      right: document.body.getBoundingClientRect().right,
      scrollWidth: html.scrollWidth,
      clientWidth: html.clientWidth,
      viewportWidth: visualViewport.width,
      probe: window.__wolfScaleProbe === 1,
      glyphs,
      hidden,
    });
    """

  /// The pane's page as `slotScript` reads it, with the web view's width, or why there is none.
  private func slotReading(_ fixture: Fixture) -> Result<(SlotReading, Double), PageScriptError> {
    guard let web = fixture.web else {
      return .failure(PageScriptError(description: "window \(fixture.win) hosts no web view"))
    }
    switch runInPage(Self.slotScript, in: web) {
    case .success(let raw):
      guard let reading = try? JSONDecoder().decode(SlotReading.self, from: Data(raw.utf8)) else {
        return .failure(PageScriptError(description: "no reading in \(raw)"))
      }
      return .success((reading, Double(web.bounds.width)))
    case .failure(let error):
      return .failure(error)
    }
  }

  /// The pane's page as `slotReading` reads it, with its cell, its slot and a row; `nil`, with the
  /// test failed as a premise naming `what`, when it answers none.
  private func readSlot(
    _ fixture: Fixture, _ what: String, file: StaticString = #filePath, line: UInt = #line
  ) -> (reading: SlotReading, cell: Fixture.PageReading.Cell, perPixel: Double)? {
    switch slotReading(fixture) {
    case .success(let (reading, viewWidth)):
      guard let cell = reading.cell, reading.slotLeft != nil, reading.rowHeight != nil else {
        XCTFail(
          "premise: the page must answer its cell, its slot and a row \(what); it reads"
            + " \(reading)", file: file, line: line)
        return nil
      }
      return (reading, cell, viewWidth / reading.viewportWidth)
    case .failure(let error):
      XCTFail("premise: the page must answer its slot \(what): \(error)", file: file, line: line)
      return nil
    }
  }

  /// The columns of the frame core presents the pane's window, `nil` while it has none.
  private func frameColumns(_ fixture: Fixture) -> Int? {
    let text = fixture.handle.in_place_frame(fixture.win, false).presentation().toString()
    guard
      let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let frame = object["frame"] as? [String: Any]
    else { return nil }
    return (frame["columns"] as? NSNumber)?.intValue
  }

  /// The presented cursor's row and column, from core's presentation of the pane's window.
  private func presentedCursor(_ fixture: Fixture) -> (row: Int64, col: Int64)? {
    let text = fixture.handle.in_place_frame(fixture.win, true).presentation().toString()
    guard
      let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let cursor = object["cursor"] as? [String: Any],
      let row = (cursor["row"] as? NSNumber)?.int64Value,
      let col = (cursor["col"] as? NSNumber)?.int64Value
    else { return nil }
    return (row, col)
  }

  /// Neovim's cursor line and column for the pane's window, from its `in_place()` row.
  private func cursor(_ fixture: Fixture) -> (line: UInt32, col: UInt32)? {
    // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
    for row in fixture.handle.in_place() where row.win() == fixture.win {
      return (row.cursor_line(), row.cursor_col())
    }
    return nil
  }

  /// The box the page's `cell(row, col)` answers, in its CSS pixels, `nil` for none.
  private func pageCell(_ fixture: Fixture, row: Int64, col: Int64) -> PagePresentationSeam.CellBox?
  {
    guard let web = fixture.web,
      case .success(let raw) = runInPage(
        "return JSON.stringify(window.__wolfInPlace.cell(\(row), \(col)));", in: web)
    else { return nil }
    return PagePresentationSeam.cellBox(answer: raw)
  }

  /// FS3. In an edit-in-place pane in Traditional, its buffer full width, a raised font size
  /// draws the slot's rows at the scale at once; the pane's grid then takes the columns the page
  /// answers, which fit between the slot's left edge and the content column's right edge as
  /// drawn, with no reload, the same block being edited and the cursor drawn on its character. A
  /// press on a cell reaches core as that cell, and the completion popup's cell is the box the
  /// page draws it in, in the view's points.
  ///
  /// The buffer is full width since its slot then spans the view, so the slot's CSS width shrinks
  /// by the whole scale and a raised size fits many fewer columns. A capped column's CSS width
  /// changes only as far as the native cell's whole-point rounding strays from the scale.
  func testAnEditInPlaceRowIsDrawnAtTheScaleAndItsGridFitsTheSlot() {
    guard let fixture = Fixture.loaded(source: Self.editSource) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    fixture.base.typeEx("set completeopt=menuone,noinsert")
    handle.toggle_full_width()
    let style = fixture.answer("return document.documentElement.getAttribute('style') ?? '';") {
      !$0.contains("max-width:")
    }
    guard !style.contains("max-width:") else {
      XCTFail(
        "premise: after Use full width for content the page's root style holds no max-width:;"
          + " it reads \(style.debugDescription)")
      return
    }

    fixture.base.typeEx("call cursor(3, \(Self.cursorCol + 1))")
    var at = cursor(fixture)
    var seen = slotReading(fixture)
    var page = fixture.pageGrid()
    let standing = fixture.base.wake(until: {
      at = cursor(fixture)
      seen = slotReading(fixture)
      page = fixture.pageGrid()
      guard case .success(let (reading, _)) = seen else { return false }
      return at?.line == 3 && at?.col == UInt32(Self.cursorCol) && reading.hidden == ["3-4"]
        && reading.glyphs == Self.cursorGlyphs && page != nil && fixture.gridCells() == page
    })
    guard standing, let cols0 = page?.cols else {
      XCTFail(
        "premise: with the cursor on line 3, column \(Self.cursorCol), the page must present the"
          + " unit 3-4 with the cursor drawn on \(Self.cursorGlyphs.debugDescription), and the"
          + " pane's grid take the page's answer; the cursor reads \(String(describing: at)), the"
          + " page \(seen), its grid \(String(describing: page)) and the pane's"
          + " \(String(describing: fixture.gridCells()))")
      return
    }
    fixture.settle()
    guard fixture.evaluateInPage("window.__wolfScaleProbe = 1; return 'set';") == "set",
      let before = readSlot(fixture, "at a scale of 1"),
      let up = raised(from: container.metrics)
    else { return }
    let raisedMetrics = up.metrics
    let s = up.scale
    let height0 = (before.reading.rowHeight ?? .nan) * before.perPixel

    container.applyMetrics(raisedMetrics, fontScale: s)
    guard let raisedRead = readSlot(fixture, "right after applyMetrics at a scale of \(s)") else {
      return
    }
    print("PageFontScaleTests FS3 readings: at 1 \(before.reading); at \(s) \(raisedRead.reading)")
    XCTAssertEqual(
      raisedRead.perPixel, s, accuracy: Self.zoomAccuracy,
      "right after applyMetrics at a font scale of \(s), with no wake, the edit-in-place page"
        + " must be drawn at \(s) pt per CSS px; it is drawn at \(raisedRead.perPixel), and"
        + " \(before.perPixel) before")
    let height1 = (raisedRead.reading.rowHeight ?? .nan) * raisedRead.perPixel
    XCTAssertEqual(
      height1, height0 * s, accuracy: 0.05,
      "a row of the slot must be drawn \(s) times its \(height0) pt, \(height0 * s) pt; it is"
        + " drawn \(height1) pt tall, from \(raisedRead.reading.rowHeight ?? .nan) CSS px")

    let cols1 = raisedRead.cell.columns
    guard cols1 != cols0 else {
      XCTFail(
        "premise: the full-width slot at a scale of \(s) must fit other columns than the"
          + " \(cols0) it fits at 1, or a grid that kept its columns reads the same; the page"
          + " answers \(cols1)")
      return
    }
    var grid = fixture.gridCells()
    var presented = frameColumns(fixture)
    let followed = fixture.base.wake(until: {
      grid = fixture.gridCells()
      presented = frameColumns(fixture)
      return grid?.cols == cols1 && presented == cols1
    })
    XCTAssertTrue(
      followed,
      "the pane's grid takes the columns the slot fits at the new scale: the page answers"
        + " \(cols1), from \(cols0) at 1, but the pane's grid reads \(String(describing: grid))"
        + " and core's frame \(String(describing: presented)) columns. \(cols0) means the grid"
        + " was never asked again")
    guard followed else { return }
    fixture.settle()

    guard let fitted = readSlot(fixture, "once the grid follows") else { return }
    let cell = fitted.cell
    let room = fitted.reading.right - (fitted.reading.slotLeft ?? .nan)
    XCTAssertEqual(
      cell.columns, cols1,
      "the page must go on answering the \(cols1) columns the grid took; it answers"
        + " \(cell.columns). The reading is \(fitted.reading)")
    XCTAssertLessThanOrEqual(
      Double(cell.columns) * cell.width, room + 0.5,
      "the \(cell.columns) columns of \(cell.width) CSS px must fit the \(room) CSS px between the"
        + " slot's left edge and the content column's right edge; they take"
        + " \(Double(cell.columns) * cell.width). The reading is \(fitted.reading)")
    XCTAssertGreaterThan(
      Double(cell.columns + 1) * cell.width, room,
      "one more column of \(cell.width) CSS px must not fit the \(room) CSS px, or the page"
        + " answers fewer columns than fit; \(cell.columns + 1) take"
        + " \(Double(cell.columns + 1) * cell.width). The reading is \(fitted.reading)")
    XCTAssertLessThanOrEqual(
      fitted.reading.scrollWidth, fitted.reading.clientWidth,
      "at a scale of \(s) the page must not overflow sideways: its scrollWidth is"
        + " \(fitted.reading.scrollWidth) CSS px against a clientWidth of"
        + " \(fitted.reading.clientWidth)")
    XCTAssertEqual(
      fitted.reading.hidden, ["3-4"],
      "the font size change must leave the block being edited, 3-4, behind the slot; the hidden"
        + " units are \(fitted.reading.hidden)")
    let after = cursor(fixture)
    XCTAssertTrue(
      after?.line == 3 && after?.col == UInt32(Self.cursorCol),
      "the font size change must leave Neovim's cursor on line 3, column \(Self.cursorCol); it"
        + " reads \(String(describing: after)), as (line, column)")
    XCTAssertEqual(
      fitted.reading.glyphs, Self.cursorGlyphs,
      "the cursor must be drawn on its character among the rows wrapped at \(cols1) columns,"
        + " amid \(Self.cursorGlyphs.debugDescription); the row under it reads"
        + " \(fitted.reading.glyphs.debugDescription) there, and \"\" is no cursor or no row"
        + " under it")
    XCTAssertTrue(
      fitted.reading.probe,
      "the font size change must reach the page with no reload, so the window.__wolfScaleProbe"
        + " set before it stays; it is gone, so the page is a new document")

    pressOffTheCursor(fixture, perPixel: fitted.perPixel)
    menuOnItsCell(fixture)
  }

  /// FS3's press: a `mousedown` and a `mouseup` at the centre of a cell of a slot row other than
  /// the cursor's, column 12, must place the presented cursor at that cell.
  private func pressOffTheCursor(_ fixture: Fixture, perPixel: Double) {
    guard let frame = fixture.coreFrame(), let from = presentedCursor(fixture) else {
      XCTFail(
        "premise: core must present the pane's frame and cursor; the frame is"
          + " \(String(describing: fixture.coreFrame()))")
      return
    }
    let top = Int64(-frame.anchor)
    let row = from.row == top ? top + 1 : top
    let col: Int64 = 12
    guard let box = pageCell(fixture, row: row, col: col) else {
      XCTFail("premise: the page must draw the cell at row \(row), column \(col) of its slot")
      return
    }
    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(
        type, x: box.left + box.width / 2, y: box.top + box.height / 2)
    }
    var now = presentedCursor(fixture)
    let placed = fixture.base.wake(until: {
      now = presentedCursor(fixture)
      return now?.row == row && now?.col == col
    })
    XCTAssertTrue(
      placed,
      "a press at the centre of the cell at row \(row), column \(col), drawn at \(perPixel) pt per"
        + " CSS px, must place the presented cursor there; it reads \(String(describing: now)),"
        + " as (row, column), and \(from) before. The same row and another column means the"
        + " press reached core at a point scaled by the zoom")
  }

  /// FS3's completion popup: opened by `A`, a space and Ctrl+N, its anchor's box must be the box
  /// the page draws the anchor's cell in, in the view's points.
  private func menuOnItsCell(_ fixture: Fixture) {
    let container = fixture.container
    fixture.type("A ")
    fixture.handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.char.rawValue, ch: UnicodeScalar("n").value, fnum: 0, ctrl: true,
        shift: false, alt: false, meta: false))
    var held: PagePresentationSeam.CellBox?
    var want: PagePresentationSeam.CellBox?
    var anchor: (row: Int64, col: Int64)?
    let near = { (a: Double, b: Double) in abs(a - b) <= Self.edgeAccuracy }
    let placed = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      let pum = fixture.handle.pum()
      guard pum.visible(), let web = fixture.web else { return false }
      anchor = (pum.anchor_row(), pum.anchor_col())
      held = container.cellAnchor.held
      guard let width = viewportWidth(web) else { return false }
      let f = Double(web.bounds.width) / width
      want = pageCell(fixture, row: pum.anchor_row(), col: pum.anchor_col()).map {
        PagePresentationSeam.CellBox(
          left: $0.left * f, top: $0.top * f, width: $0.width * f, height: $0.height * f)
      }
      guard let held, let want else { return false }
      return near(held.left, want.left) && near(held.top, want.top)
        && near(held.width, want.width) && near(held.height, want.height)
    }
    XCTAssertTrue(
      placed,
      "the completion popup's cell, anchored at \(String(describing: anchor)) as (row, column),"
        + " must be held as the box the page draws it in, in the view's points,"
        + " \(String(describing: want)); it is held as \(String(describing: held)). A box"
        + " smaller by the zoom is the page's CSS pixels taken as points, and nil no answer or"
        + " no menu")
  }

  /// `web`'s page's `visualViewport.width`, `nil` when it answers none.
  private func viewportWidth(_ web: WKWebView) -> Double? {
    guard case .success(let raw) = runInPage("return String(visualViewport.width);", in: web)
    else { return nil }
    return Double(raw)
  }

  // MARK: - FS4

  /// FS4. A font size change in one tab leaves another tab's page as it was drawn, through every
  /// wake of a settle on both.
  func testAnotherTabsPageKeepsItsScale() {
    guard let a = PreviewViewFixture(split: false) else { return }
    defer { a.shutdown() }
    guard let b = PreviewViewFixture(split: false) else { return }
    defer { b.shutdown() }
    guard a.waitForPage(), b.waitForPage(),
      let b0 = read(b.web, "in the other tab before the change"),
      let up = raised(from: a.container.metrics)
    else { return }
    let raisedMetrics = up.metrics
    let s = up.scale

    a.container.applyMetrics(raisedMetrics, fontScale: s)
    var strays: [String] = []
    _ = a.base.live.waitFor(timeout: Fixture.settle) {
      a.container.onRenderWake()
      b.container.onRenderWake()
      switch drawn(b.web) {
      case .success(let now) where abs(now.perPixel - 1) > Self.unzoomedAccuracy:
        strays.append("\(now.perPixel)")
      case .success:
        break
      case .failure(let error):
        strays.append("(\(error))")
      }
      return false
    }
    XCTAssertEqual(
      strays, [],
      "the other tab's page must stay drawn at 1 pt per CSS px at every wake of a"
        + " \(Fixture.settle) s settle after this tab's font scale became \(s); these wakes read"
        + " another")
    guard let b1 = read(b.web, "in the other tab after the change"),
      let a1 = read(a.web, "in the changed tab")
    else { return }
    print("PageFontScaleTests FS4 readings: other tab \(b0) then \(b1); changed tab \(a1)")
    XCTAssertEqual(
      b1.perPixel, 1, accuracy: Self.unzoomedAccuracy,
      "the other tab's page must stay drawn at 1 pt per CSS px; it is drawn at \(b1.perPixel),"
        + " and the changed tab's at \(a1.perPixel)")
    XCTAssertEqual(
      b1.fontSize, b0.fontSize, accuracy: Self.sizeAccuracy,
      "the other tab's paragraph must stay drawn at its \(b0.fontSize) pt; it is drawn at"
        + " \(b1.fontSize) pt")
    XCTAssertEqual(
      a1.perPixel, s, accuracy: Self.zoomAccuracy,
      "the changed tab's page must be drawn at its font scale, \(s) pt per CSS px; it is drawn at"
        + " \(a1.perPixel), so the change reached neither tab")
  }
}
