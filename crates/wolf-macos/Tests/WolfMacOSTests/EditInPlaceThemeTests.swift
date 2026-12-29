// An edit-in-place page in its pane's theme, its theme label and the Preview Theme commands, live.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The page of an edit pane that edits in place renders in its pane's theme
/// (specs/pane-model.md#preview-themes, specs/preview.md#edit-in-place-pages): a pane that never
/// showed a page loads its first in the stored default, a theme chosen from the pane's label or
/// by a Preview Theme command loads the page again in full in that theme
/// (specs/preview.md#loading-a-page), after which the page stands as after any full load: its
/// cell is the theme's, the grid fits it, the frame and the search matches are presented again
/// and a typed character reaches it (specs/edit-in-place.md#presenting-frames,
/// specs/edit-in-place.md#the-panes-grid, specs/page-search.md#search-matches). Typing presents
/// frames with no full load, the pane keeps its theme as a preview and back, and the label shows
/// exactly while the pane shows a page and arms no pane drag (specs/pane-model.md#moving-a-pane).
///
/// Each test starts from `EditInPlaceViewFixture.loaded(source:)`: its lone pane P edits in place
/// on `probe.md`, its page loaded in Traditional, the stored default. The target's tests share one
/// state directory, and with it the default theme, which an edit-in-place page follows, so a test
/// that sets a theme sets a pane that shows a page back to Traditional before it shuts down.
///
/// A navigation gives the page a new `window` in every world, so `window.__wolfThemeProbe`, set in
/// `PaneContainerView.previewWorld`, is gone after a full load and kept across a swap or a
/// present. A page's theme is read from its body's computed `fontFamily`, which names that
/// theme's face first.
///
/// No screen means no menu tracking, so a test that presses a label stands a recorder in for
/// `presentThemeMenu` and chooses with `performActionForItem(at:)`, as `PreviewThemeMenuTests`
/// does.
///
/// ## Premises
///
/// - P2: under the test config Traditional's cell height, `base.css`'s 24 px `--wolf-baseline`,
///   differs from the editor's cell height, which Manuscript's cell takes. ET2 reads both before
///   it chooses Manuscript and fails as a premise when they are equal.
/// - P3: each theme's sheet names its body face first: Traditional's `Source Serif 4`
///   (`crates/wolf-core/src/markdown/base.css`), Modern's `Source Sans 3`
///   (`crates/wolf-core/src/markdown/themes/modern.css`) and Manuscript's `iA Writer Mono S`
///   (`crates/wolf-core/src/markdown/themes/manuscript.css`), and no theme's body `font-family`
///   names another's.
/// - P4: a split of a pane that edits in place edits in place on the same file, as core's IT2 in
///   `crates/wolf-core/tests/in_place_theme.rs` asserts. ET1 and ET5 check it first.
///
/// | ID | Test |
/// | --- | --- |
/// | ET1 | `testANewPaneLoadsItsFirstPageInTheStoredDefault` |
/// | ET2 | `testAThemeChosenFromTheLabelLoadsThePageInThatTheme` |
/// | ET3 | `testTypingInModernTakesNoFullLoad` |
/// | ET4 | `testThePaneKeepsItsThemeAsAPreviewAndBack` |
/// | ET5 | `testTheLabelShowsWhileThePaneShowsItsPageAndArmsNoDrag` |
/// | ET6 | `testAPreviewThemeCommandLoadsThePageAsTheMenuDoes` |
@MainActor
final class EditInPlaceThemeTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The line of the paragraph the search starts on, the first of three that hold its word.
  private static let searchLine: UInt32 = 123

  /// The fixture's source: a heading, sixty one-line paragraphs, then three paragraphs that each
  /// hold `quagga` once, the first on `searchLine`, below the first viewport.
  private static let source =
    "# Theme probe\n\n"
    + (1...60).map { "Paragraph \($0) of the theme probe, one line of plain prose." }
    .joined(separator: "\n\n") + "\n\nThe quagga stands here.\n\nA quagga again.\n\n"
    + "The last quagga.\n"

  /// The unit of the paragraph on `searchLine`, and its rows.
  private static let searchUnit = "123-124"
  private static let searchRows = ["The quagga stands here.", ""]

  /// The search's matches outside `searchUnit`, as `registryScript` answers them.
  private static let paintedOutside = [["125-126", "quagga"], ["127-127", "quagga"]]

  /// The heading's unit, where the cursor starts, and its first row.
  private static let headingUnit = "1-2"
  private static let heading = "# Theme probe"

  /// Each theme's body face, by its name in core (P3).
  private static let faces = [
    "traditional": "Source Serif 4", "modern": "Source Sans 3", "manuscript": "iA Writer Mono S",
  ]

  /// The script that answers whether the page holds the probe, `kept` or `gone`.
  private static let probeScript =
    "return window.__wolfThemeProbe === undefined ? 'gone' : 'kept';"

  /// The script that answers the body's computed `fontFamily`.
  private static let faceScript = "return getComputedStyle(document.body).fontFamily;"

  /// The script that answers the `wolf-search` highlight's ranges as JSON, each as the `F-L` of
  /// its start's closest tagged element, `?` for none, and its text, sorted.
  private static let registryScript = """
    const h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
    const unitOf = (r) => {
      const n = r.startContainer;
      const e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
      const tagged = e ? e.closest('[data-wolf-unit]') : null;
      const m = tagged ? /^(\\d+-\\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
      return m ? m[1] : '?';
    };
    const reader = document.createRange();
    const textOf = (r) => {
      reader.setStart(r.startContainer, r.startOffset);
      reader.setEnd(r.endContainer, r.endOffset);
      return reader.toString();
    };
    return JSON.stringify(h ? Array.from(h, (r) => [unitOf(r), textOf(r)]).sort() : []);
    """

  // MARK: - Helpers

  /// The pane showing window `win`; `nil`, with the test failed as a premise, when none does.
  private func pane(
    _ fixture: Fixture, _ win: Int64, file: StaticString = #filePath, line: UInt = #line
  ) -> PaneId? {
    guard let pane = fixture.container.paneForWin(win) else {
      XCTFail("premise: window \(win) is bound to a pane", file: file, line: line)
      return nil
    }
    return pane
  }

  /// Pane `pane`'s theme name as core's layout lists it, `nil` when it has none.
  private func coreTheme(_ fixture: Fixture, of pane: PaneId) -> String? {
    let layout = fixture.handle.pane_layout()
    let ids = Array(layout.pane_ids())
    let themes = layout.pane_themes().map { $0.as_str().toString() }
    guard let index = ids.firstIndex(of: pane), index < themes.count, !themes[index].isEmpty
    else { return nil }
    return themes[index]
  }

  /// Runs `script` in window `win`'s page as `EditInPlaceViewFixture.evaluateInPage` runs it;
  /// `nil`, with the test failed as a premise, when the window hosts no web view or the script
  /// answers no string.
  private func evaluate(
    _ fixture: Fixture, _ win: Int64, _ script: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    guard let web = fixture.container.previewWebViews[win] else {
      XCTFail("premise: window \(win) hosts no web view", file: file, line: line)
      return nil
    }
    return evaluateInLoadedPage(script, in: web, file: file, line: line)
  }

  /// Window `win`'s registry as `registryScript` answers it, `nil` when it answers none.
  private func registry(_ fixture: Fixture, _ win: Int64) -> [[String]]? {
    guard let web = fixture.container.previewWebViews[win],
      case .success(let raw) = runInPage(Self.registryScript, in: web)
    else { return nil }
    return try? JSONDecoder().decode([[String]].self, from: Data(raw.utf8))
  }

  /// Sets the probe in window `win`'s page; `false`, with the test failed, when it does not land.
  private func setProbe(
    _ fixture: Fixture, _ win: Int64, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    evaluate(fixture, win, "window.__wolfThemeProbe = 1; return 'set';", file: file, line: line)
      == "set"
  }

  /// The themes whose body face window `win`'s page's computed `fontFamily` names, sorted, and
  /// that `fontFamily`.
  private func facesOf(_ fixture: Fixture, _ win: Int64) -> (themes: [String], font: String) {
    let font = evaluate(fixture, win, Self.faceScript) ?? "(no answer)"
    return (Self.faces.filter { font.contains($0.value) }.map(\.key).sorted(), font)
  }

  /// Runs render wakes until window `win`'s page has loaded in `theme`, with no navigation in
  /// flight, and has been presented a frame; answers whether it did within
  /// `PreviewViewFixture.pageTimeout`.
  private func waitForPage(_ fixture: Fixture, _ win: Int64, in theme: String) -> Bool {
    let container = fixture.container
    return fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return container.previewLiveDocuments[win]?.theme == theme
        && container.previewNavigations[win] == nil && container.presentedFrames[win] != nil
    }
  }

  /// What the container holds of window `win`'s page, for a failure message.
  private func pageState(_ fixture: Fixture, _ win: Int64) -> String {
    let container = fixture.container
    return "its live document \(String(describing: container.previewLiveDocuments[win])), its"
      + " last load \(String(describing: container.lastPreviewLoads[win])), a navigation in"
      + " flight \(container.previewNavigations[win] != nil), a frame presented"
      + " \(container.presentedFrames[win] != nil), its kind"
      + " \(String(describing: container.pageKinds[win]))"
  }

  /// Presses pane `pane`'s label at its centre with a recorder standing in for
  /// `presentThemeMenu`, and answers the menus it recorded; `nil`, with the test failed as a
  /// premise, when the pane shows no label.
  private func pressLabel(
    _ fixture: Fixture, of pane: PaneId, file: StaticString = #filePath, line: UInt = #line
  ) -> [NSMenu]? {
    let container = fixture.container
    var presented: [NSMenu] = []
    container.presentThemeMenu = { menu, _, _ in presented.append(menu) }
    guard let label = container.previewThemeLabel(ofPane: pane)?.layout.label else {
      XCTFail("premise: pane \(pane) shows its theme label", file: file, line: line)
      return nil
    }
    let at = CGPoint(x: label.x + label.w / 2, y: label.y + label.h / 2)
    guard let down = fixture.base.mouseEvent(.leftMouseDown, at: at, file: file, line: line),
      let up = fixture.base.mouseEvent(.leftMouseUp, at: at, file: file, line: line)
    else { return nil }
    container.mouseDown(with: down)
    container.mouseUp(with: up)
    return presented
  }

  /// Chooses the item titled `title` from `menu`; `false`, with the test failed as a premise,
  /// when it lists none.
  private func choose(
    _ title: String, from menu: NSMenu, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    guard let index = menu.items.firstIndex(where: { $0.title == title }) else {
      XCTFail(
        "premise: the theme menu lists \(title): \(menu.items.map(\.title))", file: file,
        line: line)
      return false
    }
    menu.performActionForItem(at: index)
    return true
  }

  /// The window of the split `<C-w>v` made from P, which edits in place on `probe.md` (P4), once
  /// its page has loaded; `nil`, with the test failed as a premise, when either does not happen.
  private func split(_ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line)
    -> Int64?
  {
    let container = fixture.container
    let handle = fixture.handle
    fixture.base.neovimChord("v")
    var other: Int64 = 0
    let published = fixture.base.wake(until: {
      other = 0
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.in_place()
      where row.win() != fixture.win && row.source_path().toString() == fixture.probePath {
        other = row.win()
      }
      return other != 0 && container.paneLayout?.leaves().count == 2
        && container.paneForWin(other) != nil
    })
    guard published else {
      XCTFail(
        "premise: <C-w>v over P, window \(fixture.win), makes a second pane that edits in place"
          + " on probe.md (P4): leaves \(String(describing: container.paneLayout?.leaves())),"
          + " the other window \(other)", file: file, line: line)
      return nil
    }
    return other
  }

  // MARK: - ET1

  /// ET1. With the default set to Modern on P, a split Q, a pane that never showed a page, loads
  /// its first page in Modern; Manuscript chosen from Q's label loads Q's page in it and leaves
  /// P's page in Modern, unreloaded.
  func testANewPaneLoadsItsFirstPageInTheStoredDefault() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let pWin = fixture.win
    guard let p = pane(fixture, pWin) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    guard coreTheme(fixture, of: p) == "modern" else {
      XCTFail(
        "premise: pane_set_theme(P, modern) sets P's theme in core: core lists"
          + " \(String(describing: coreTheme(fixture, of: p)))")
      return
    }
    guard let qWin = split(fixture), let q = pane(fixture, qWin) else { return }

    let qLoaded = waitForPage(fixture, qWin, in: "modern")
    XCTAssertTrue(
      qLoaded,
      "Q, window \(qWin), which never showed a page, must load its first page in the stored"
        + " default, Modern, and present a frame; \(pageState(fixture, qWin)). A traditional"
        + " live document means the page ignored its pane's theme")
    guard qLoaded else { return }
    let qFace = facesOf(fixture, qWin)
    XCTAssertEqual(
      qFace.themes, ["modern"],
      "Q's first page must set its body in Modern's face, Source Sans 3; left is the themes whose"
        + " face its fontFamily \(qFace.font) names")

    guard waitForPage(fixture, pWin, in: "modern") else {
      XCTFail("premise: P's page loads in Modern, its theme; \(pageState(fixture, pWin))")
      return
    }
    guard setProbe(fixture, pWin) else { return }

    guard let menus = pressLabel(fixture, of: q), let menu = menus.first, menus.count == 1 else {
      XCTFail("premise: a press on Q's label presents one theme menu")
      return
    }
    guard choose("Manuscript", from: menu) else { return }
    XCTAssertTrue(
      waitForPage(fixture, qWin, in: "manuscript"),
      "Manuscript chosen from Q's label must load Q's page in Manuscript;"
        + " \(pageState(fixture, qWin))")

    // A reload of P's page would put a navigation in flight or a new live document at some wake.
    var seen: [String] = []
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      container.onRenderWake()
      if container.previewNavigations[pWin] != nil
        || container.previewLiveDocuments[pWin]?.theme != "modern"
      {
        seen.append(pageState(fixture, pWin))
      }
      return false
    }
    XCTAssertEqual(
      seen, [],
      "a theme chosen on Q must leave P's page alone: no navigation and no live document other"
        + " than Modern at any wake of a settle; left is P's page at each wake that broke it")
    XCTAssertEqual(
      evaluate(fixture, pWin, Self.probeScript), "kept",
      "a theme chosen on Q must not reload P's page: gone means P's page took a full load")
    XCTAssertEqual(
      coreTheme(fixture, of: p), "modern",
      "a theme chosen on Q must leave P's theme in core Modern; left is P's theme")
  }

  // MARK: - ET2

  /// ET2. With the cursor below the first viewport and a search's matches painted, Manuscript
  /// chosen from P's label loads P's page in full in Manuscript; the page then answers the
  /// editor's cell, the grid fits it, the frame's rows and the matches are drawn, the cursor's
  /// row is in view and a typed character is presented. Rests on P2 and P3.
  func testAThemeChosenFromTheLabelLoadsThePageInThatTheme() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    guard fixture.moveCursor(to: Self.searchLine) else { return }
    fixture.type("/quagga")
    fixture.pressReturn()
    let searched = fixture.read {
      fixture.presents($0, unit: Self.searchUnit, rows: Self.searchRows)
    }
    if let why = fixture.notPresented(searched, unit: Self.searchUnit, rows: Self.searchRows) {
      XCTFail(
        "premise: after /quagga from line \(Self.searchLine), P's page presents"
          + " \(Self.searchUnit): \(why)")
      return
    }
    fixture.settle()
    let before = registry(fixture, win)
    guard before == Self.paintedOutside else {
      XCTFail(
        "premise: in Traditional the page paints the matches outside \(Self.searchUnit),"
          + " \(Self.paintedOutside); its registry reads \(String(describing: before))")
      return
    }
    let editorHeight = Double(container.metrics.cellHeight)
    guard let traditional = fixture.readOnce().reading?.cell else {
      XCTFail("premise: P's page in Traditional answers its cell: \(fixture.readOnce().summary)")
      return
    }
    guard abs(traditional.height - editorHeight) > Fixture.tolerance else {
      XCTFail(
        "premise (P2): Traditional's cell height \(traditional.height) px must differ from the"
          + " editor's \(editorHeight) px, or Manuscript's cell cannot be told from it")
      return
    }
    guard setProbe(fixture, win) else { return }

    guard let menus = pressLabel(fixture, of: p) else { return }
    XCTAssertEqual(menus.count, 1, "a press on P's label must present one theme menu")
    guard let menu = menus.first else { return }
    XCTAssertEqual(
      menu.items.filter { $0.state == .on }.map(\.title), ["Traditional"],
      "P's menu must check P's theme alone, Traditional; left is every item checked")
    XCTAssertEqual(
      container.activePaneId, p,
      "a press on P's label must leave P the active pane; left is the active pane")
    guard choose("Manuscript", from: menu) else { return }

    let loaded = waitForPage(fixture, win, in: "manuscript")
    XCTAssertTrue(
      loaded,
      "Manuscript chosen from P's label must load P's page in Manuscript and present a frame;"
        + " \(pageState(fixture, win)). A traditional live document means the page ignored its"
        + " pane's theme")
    guard loaded else { return }
    let face = facesOf(fixture, win)
    XCTAssertEqual(
      [evaluate(fixture, win, Self.probeScript) ?? "(no answer)"] + face.themes,
      ["gone", "manuscript"],
      "the page in Manuscript must be a new document, its probe gone, setting its body in iA"
        + " Writer Mono S; left is the probe and the themes whose face fontFamily \(face.font)"
        + " names. kept means the theme reached the page by no full load")

    let cell = fixture.read { $0.cell != nil }
    let height = cell.reading?.cell?.height ?? .nan
    XCTAssertEqual(
      height, editorHeight, accuracy: Fixture.tolerance,
      "in Manuscript the page's metrics() must answer the editor's cell height,"
        + " \(editorHeight) px; Traditional's was \(traditional.height) px, and nan means it"
        + " answered none: \(cell.summary)")

    var grids: (neovim: Fixture.GridCells?, page: Fixture.GridCells?) = (nil, nil)
    _ = fixture.base.wake(until: {
      grids = (fixture.gridCells(), fixture.pageGrid())
      return grids.page != nil && grids.neovim == grids.page
    })
    XCTAssertTrue(
      grids.page != nil && grids.neovim == grids.page,
      "once the resize settles, the grid Neovim holds for P, \(String(describing: grids.neovim)),"
        + " must be the one the Manuscript page's metrics() fits,"
        + " \(String(describing: grids.page)); nil for the page means it answered none")

    let presented = fixture.read {
      fixture.presents($0, unit: Self.searchUnit, rows: Self.searchRows)
    }
    XCTAssertNil(
      fixture.notPresented(presented, unit: Self.searchUnit, rows: Self.searchRows),
      "after the full load in Manuscript the page must present \(Self.searchUnit) in one slot"
        + " holding its rows, as tall as core's frame's rows in the page's cell")

    var painted: [[String]]?
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      painted = registry(fixture, win)
      return painted == Self.paintedOutside
    }
    XCTAssertEqual(
      painted, Self.paintedOutside,
      "after the full load in Manuscript the page must paint the matches outside"
        + " \(Self.searchUnit) again, \(Self.paintedOutside); left is its registry as"
        + " [unit, text], [] for none")

    let view = fixture.readOnce()
    if let reading = view.reading, let slot = reading.slot, let cell = reading.cell {
      let top = slot.top - reading.scroll
      XCTAssertTrue(
        top >= -Fixture.tolerance && top + cell.height <= reading.viewport + Fixture.tolerance,
        "after the full load the cursor's row, the slot's first, must lie in the viewport: its"
          + " top is \(top) px and its bottom \(top + cell.height) px in a viewport"
          + " \(reading.viewport) px tall")
    } else {
      XCTFail("after the full load the page must answer its slot and cell: \(view.summary)")
    }

    fixture.type("iZ")
    let typed = ["The Zquagga stands here.", ""]
    let afterTyping = fixture.read { fixture.presents($0, unit: Self.searchUnit, rows: typed) }
    XCTAssertNil(
      fixture.notPresented(afterTyping, unit: Self.searchUnit, rows: typed),
      "a character typed after the full load in Manuscript must be presented in the slot's row")
    fixture.pressEscape()
  }

  // MARK: - ET3

  /// ET3. In Modern, five characters typed one at a time are each presented with no full load of
  /// the page, and the reload gate still holds the page's own load in Modern.
  func testTypingInModernTakesNoFullLoad() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "pane_set_theme(P, modern) must load P's page in Modern and present a frame;"
        + " \(pageState(fixture, win))")
    guard loaded, fixture.waitForCursorLine(1) else { return }
    fixture.settle()
    guard setProbe(fixture, win) else { return }

    fixture.type("A")
    var typed = Self.heading
    for char in "vwxyz" {
      fixture.type(String(char))
      typed.append(char)
      let rows = [typed, ""]
      let read = fixture.read { fixture.presents($0, unit: Self.headingUnit, rows: rows) }
      if let why = fixture.notPresented(read, unit: Self.headingUnit, rows: rows) {
        XCTFail("premise: the character \(char) typed in Modern is presented in its row: \(why)")
        fixture.pressEscape()
        return
      }
    }
    fixture.pressEscape()
    fixture.settle()

    XCTAssertEqual(
      evaluate(fixture, win, Self.probeScript), "kept",
      "typing in Modern must take no full load of the page: gone means a navigation replaced the"
        + " document while the frames were presented")
    XCTAssertEqual(
      container.lastPreviewLoads[win]?.theme, "modern",
      "after typing, the reload gate must hold the theme of the load the page holds, Modern;"
        + " left is the theme it holds")
  }

  // MARK: - ET4

  /// ET4. In Modern, P's page renders in Modern as an edit-in-place page, as a preview after
  /// `open_preview()` and as an edit-in-place page again after `editSource()`, in one window.
  func testThePaneKeepsItsThemeAsAPreviewAndBack() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "pane_set_theme(P, modern) must load P's edit-in-place page in Modern;"
        + " \(pageState(fixture, win))")
    guard loaded else { return }
    let first = facesOf(fixture, win)
    XCTAssertEqual(
      first.themes, ["modern"],
      "P's edit-in-place page in Modern must set its body in Source Sans 3; left is the themes"
        + " whose face its fontFamily \(first.font) names")

    // The page holds its own load once nothing is in flight and the live document is that load's.
    let settledAs = { (kind: PageHostSeam.Kind) in
      container.pageKinds[win] == kind && container.previewNavigations[win] == nil
        && container.lastPreviewLoads[win] != nil
        && container.previewLiveDocuments[win]?.theme == container.lastPreviewLoads[win]?.theme
    }
    for (step, kind) in [
      ("open_preview()", PageHostSeam.Kind.preview), ("editSource()", .editInPlace),
    ] {
      if kind == .preview {
        guard handle.open_preview() > 0 else {
          XCTFail("premise: open_preview() turns P into its preview")
          return
        }
      } else {
        container.editSource()
      }
      // The reload is debounced, so a load in another theme shows at some wake of the wait or of
      // the settle after it, in the load the page was last handed or in its live document.
      var other: [String] = []
      let sample = {
        if container.lastPreviewLoads[win].map({ $0.theme != "modern" }) ?? false
          || container.previewLiveDocuments[win].map({ $0.theme != "modern" }) ?? false
        {
          other.append(self.pageState(fixture, win))
        }
      }
      let settled = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
        container.onRenderWake()
        sample()
        return settledAs(kind)
          && (kind == .preview || container.presentedFrames[win] != nil)
      }
      guard settled, container.paneForWin(win) == p else {
        XCTFail(
          "premise: after \(step) window \(win) is still P's and its page settles as \(kind);"
            + " \(pageState(fixture, win)), its pane"
            + " \(String(describing: container.paneForWin(win)))")
        return
      }
      _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
        container.onRenderWake()
        sample()
        return false
      }
      let face = facesOf(fixture, win)
      XCTAssertEqual(
        [container.previewLiveDocuments[win]?.theme ?? "(none)"] + face.themes,
        ["modern", "modern"],
        "after \(step) P's page must stay in its pane's theme, Modern: left is its live"
          + " document's theme and the themes whose face its fontFamily \(face.font) names")
      XCTAssertEqual(
        other, [],
        "after \(step) no load of P's page may be in a theme other than Modern at any wake;"
          + " left is the page at each wake that broke it")
    }
  }

  // MARK: - ET5

  /// ET5. P's label names its theme while it shows its page; a press on it, dragged to Q, arms no
  /// drag and moves no pane where a press beside it arms one; it goes when P turns plain and when
  /// P's window shows a file that is not Markdown, and comes back with the page each time.
  func testTheLabelShowsWhileThePaneShowsItsPageAndArmsNoDrag() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win), let qWin = split(fixture), let q = pane(fixture, qWin)
    else { return }
    guard
      waitForLoadedPage(
        of: qWin, in: container, live: fixture.base.live, file: #filePath, line: #line)
    else { return }
    container.onRenderWake()
    guard coreTheme(fixture, of: p) == "traditional" else {
      XCTFail(
        "premise: core lists P in Traditional, the stored default every test leaves:"
          + " \(String(describing: coreTheme(fixture, of: p)))")
      return
    }
    XCTAssertEqual(
      container.previewThemeLabel(ofPane: p)?.title, "Traditional",
      "P, which edits in place, must show its theme label naming Traditional, as core lists it;"
        + " nil means its strip shows no label")

    let rects = Dictionary(container.paneRects(), uniquingKeysWith: { first, _ in first })
    guard let pRect = rects[p], let qRect = rects[q],
      let label = container.previewThemeLabel(ofPane: p)?.layout.label
    else {
      XCTFail("premise: P and Q are shown and P shows its label: \(container.paneRects())")
      return
    }
    let labelCentre = CGPoint(x: label.x + label.w / 2, y: label.y + label.h / 2)
    let target = CGPoint(x: qRect.midX, y: qRect.midY)
    // A plain press beside the label on the same strip arms a drag, so a press that arms none
    // tells a label press from a strip that arms nothing.
    let beside = CGPoint(x: pRect.minX + CGFloat(EditorInset.padding), y: labelCentre.y)
    guard let down = fixture.base.mouseEvent(.leftMouseDown, at: beside),
      let moved = fixture.base.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: beside.x, y: beside.y + 4 * PaneDragSeam.threshold))
    else { return }
    container.mouseDown(with: down)
    container.mouseDragged(with: moved)
    guard container.paneDrag.isActive else {
      XCTFail(
        "premise: a plain press on P's strip at \(beside), left of the label, moved past"
          + " PaneDragSeam.threshold, arms a drag")
      container.resetPaneDrag()
      return
    }
    container.resetPaneDrag()

    var presented = 0
    container.presentThemeMenu = { _, _, _ in presented += 1 }
    let leaves = container.paneLayout?.leaves()
    guard let press = fixture.base.mouseEvent(.leftMouseDown, at: labelCentre),
      let over = fixture.base.mouseEvent(.leftMouseDragged, at: target),
      let release = fixture.base.mouseEvent(.leftMouseUp, at: target)
    else { return }
    container.mouseDown(with: press)
    container.mouseDragged(with: over)
    XCTAssertTrue(
      container.dragGhost.isHidden && container.dropOverlay.isHidden
        && !container.paneDrag.isActive,
      "a press on P's label at \(labelCentre), dragged to Q's centre \(target), must arm no drag:"
        + " ghost hidden \(container.dragGhost.isHidden), fill hidden"
        + " \(container.dropOverlay.isHidden), drag active \(container.paneDrag.isActive)")
    container.mouseUp(with: release)
    XCTAssertEqual(
      container.paneLayout?.leaves(), leaves,
      "the release of a press on P's label must move no pane; left is the leaves after it")
    XCTAssertEqual(presented, 1, "a press on P's label must open its theme menu once")

    container.focusClickedPane(p)
    guard fixture.base.wake(until: { container.activeWin == win }) else {
      XCTFail("premise: focusClickedPane(P) makes window \(win) active: \(container.activeWin)")
      return
    }
    let notePath = (fixture.probePath as NSString).deletingLastPathComponent + "/note.txt"
    do {
      try "A plain text note.\n".write(toFile: notePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(notePath): \(error)")
      return
    }
    let steps: [(name: String, act: () -> Bool, title: String?)] = [
      (
        "Toggle Edit in Place turns P plain",
        {
          container.toggleEditInPlace()
          return true
        }, nil
      ),
      (
        "Toggle Edit in Place turns P back in place",
        {
          container.toggleEditInPlace()
          return true
        }, "Traditional"
      ),
      ("P's window edits note.txt", { fixture.base.edit(notePath) }, nil),
      ("P's window edits probe.md again", { fixture.base.edit(fixture.probePath) }, "Traditional"),
    ]
    for step in steps {
      guard step.act() else { return }
      var title: String?
      _ = fixture.base.wake(until: {
        title = container.previewThemeLabel(ofPane: p)?.title
        return title == step.title
      })
      XCTAssertEqual(
        title, step.title,
        "once \(step.name), P's label must name \(String(describing: step.title)), nil for"
          + " none, since it shows exactly while the pane shows a page; left is the label's name")
    }
  }

  // MARK: - ET6

  /// ET6. Preview Theme: Modern on P, which edits in place, sets P's theme in core, loads its page
  /// in full in Modern and has its label name Modern, as the menu's item does.
  func testAPreviewThemeCommandLoadsThePageAsTheMenuDoes() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }
    guard container.activePaneId == p, setProbe(fixture, win) else {
      XCTFail("premise: P is the active pane and its page takes the probe")
      return
    }

    container.applyPreviewTheme(.previewThemeModern)
    XCTAssertEqual(
      coreTheme(fixture, of: p), "modern",
      "Preview Theme: Modern on P, which edits in place, must set P's theme in core; left is P's"
        + " theme, traditional meaning the command reached no pane")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "Preview Theme: Modern must load P's page in Modern and present a frame;"
        + " \(pageState(fixture, win))")
    guard loaded else { return }
    let face = facesOf(fixture, win)
    XCTAssertEqual(
      [evaluate(fixture, win, Self.probeScript) ?? "(no answer)"] + face.themes,
      ["gone", "modern"],
      "the page in Modern must be a new document, its probe gone, setting its body in Source Sans"
        + " 3; left is the probe and the themes whose face fontFamily \(face.font) names")
    XCTAssertEqual(
      container.previewThemeLabel(ofPane: p)?.title, "Modern",
      "after Preview Theme: Modern, P's label must name Modern; left is its name, nil for none")
  }
}
