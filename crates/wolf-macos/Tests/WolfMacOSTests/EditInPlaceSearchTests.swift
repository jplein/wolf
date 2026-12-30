// The search matches an edit-in-place page paints, in a real web view over a core.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// The search matches the page of an edit pane that edits in place paints
/// (`specs/page-search.md#search-matches`, `specs/page-projection.md#painting`): after a
/// search the page's highlight registry holds the matches outside the active range and the
/// slot's rows draw the one inside it, `n` into another unit moves which matches are painted,
/// `:nohlsearch` clears them, a page that becomes a preview's paints every match of its text and
/// one that comes back paints its own again, and a preview beside the pane paints every match of
/// its text with no current match (`specs/preview-navigation.md#the-matches`). A match in a link's
/// address,
/// which renders no text, is marked after the link's text in a unit outside the active range
/// (`specs/page-search.md#a-match-with-no-rendered-text`), and its marker follows `n` and a
/// resize.
///
/// ES1 to ES5 build an `EditInPlaceViewFixture` over `source`, nine lines whose units are 1-2,
/// 3-4, 5-6, 7-8 and 9-9, which fits the viewport unscrolled, and type `/alpha` and Return from
/// line 1, which lands on line 3, so the unit 3-4 is active. ES6 to ES8 build one over
/// `linkedSource`, whose units are 1-2, 3-4 and 5-5, and type `/quebec` and Return from line 1,
/// which lands on line 3 too. Each settles after its waits through the fixture's `settle()`. "The
/// registry" is `CSS.highlights.get('wolf-search')`, and ES5 reads `wolf-cur-search`'s too, each
/// read as each range's unit, the `F-L` of its start's closest tagged element, and its text,
/// sorted.
///
/// A marker is read as its box and computed background, never a pixel, against the caret a
/// collapsed range answers after the link's text, which the page logic does not compute.
///
/// ## Premises about the components
///
/// - Neovim draws the match under the cursor in `CurSearch` and another in `Search`, whose
///   backgrounds differ, so ES1 reads `Search` on the unit's second match, at column 14, and reads
///   its colour live. `nix develop --command tools/nvim-probe.sh --ui 30x3 --wolf --hl --only
///   grid_line --ex 'call setline(1, ["Alpha alpha"])' --ex 'set ignorecase smartcase' --keys
///   '/Alpha<CR>' --eval '"after /Alpha"' --keys '0*' --eval '"after *"'` printed
///   `[["Alpha",36],[" ",0],["alpha",19]]` after `*`, the cursor's match in its own id; the same
///   command with `--only '' --eval "[synIDattr(synIDtrans(hlID('Search')),'bg#'),
///   synIDattr(synIDtrans(hlID('CurSearch')),'bg#')]"` printed `["#6b5300","#fce094"]`.
/// - A root of 160 px moves the caret after 5-5's link: `tools/webview-probe.sh --size 800x600`
///   over `linkedSource` under a 720 px root, the caret read as `marksScript` reads it, printed
///   `[194, 113.03]` before `maxWidth = '160px'` and `[388, 137.03]` after, at 16 px. ES8 asserts
///   that its caret moved as a premise, since the pane's width differs from the probe's.
///
/// | ID | Test |
/// | --- | --- |
/// | ES1 | `testASearchPaintsTheMatchesOutsideTheRangeAndTheRowsDrawTheOneInside` |
/// | ES2 | `testNIntoAnotherUnitPaintsTheUnitLeftAndNotTheUnitEntered` |
/// | ES3 | `testNohlsearchClearsTheRegistry` |
/// | ES4 | `testAPageThatBecomesAPreviewsPaintsItsScratchsMatchesAndOneThatComesBackPaintsAgain` |
/// | ES5 | `testAPreviewBesideThePanePaintsItsScratchsMatches` |
/// | ES6 | `testAMatchInALinksAddressIsMarkedAfterTheLinkOnTheUnitItDidNotLandOn` |
/// | ES7 | `testNMovesTheMarkerToTheUnitLeft` |
/// | ES8 | `testAResizeMovesTheMarkerWithItsText` |
@MainActor
final class EditInPlaceSearchTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The fixture's source: a heading, then one-line paragraphs, `alpha` in three of them.
  private static let source =
    "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\nalpha three\n\n"
    + "A last unit without the word.\n"

  /// The registry's ranges while the unit 3-4 is active, as `registryScript` answers them.
  private let paintedOn34 = [["5-6", "alpha"], ["7-8", "alpha"]]

  /// The registry's ranges while the unit 5-6 is active.
  private let paintedOn56 = [["3-4", "alpha"], ["3-4", "alpha"], ["7-8", "alpha"]]

  /// The registry's ranges on a preview's page of `source`: every `alpha` of its text, since a
  /// preview has no active range.
  private let paintedOnPreview = [
    ["3-4", "alpha"], ["3-4", "alpha"], ["5-6", "alpha"], ["7-8", "alpha"],
  ]

  /// The script that answers the registry as JSON: each range of the highlight `name` as its
  /// unit, `F-L` or `?` when its start lies in no tagged element, and its text, sorted.
  private static let registryScript = """
    const h = window.CSS && CSS.highlights ? CSS.highlights.get(name) : undefined;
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

  /// The script that answers each slot row's `data-row` and its runs, each as its first column,
  /// its text and its computed background, as JSON.
  private static let runsScript = """
    const logic = window.__wolfInPlace;
    const m = logic ? logic.metrics() : null;
    const col = (run) => m ? String(Math.round(parseFloat(run.style.left) / m.width)) : '?';
    return JSON.stringify(Array.from(document.querySelectorAll('.wolf-slot .wolf-row'),
      (row) => [row.getAttribute('data-row'), Array.from(row.children,
        (run) => [col(run), run.textContent, getComputedStyle(run).backgroundColor])]));
    """

  // MARK: - Helpers

  /// A fixture over `source` whose page has loaded, with `/alpha` and Return typed and the page
  /// presenting the unit 3-4, settled; `nil`, with the test failed as a premise, when any of it
  /// does not happen. `before` runs first, while no command line ends the search's highlight.
  private func searched(
    before: (Fixture) -> Void = { _ in }, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForCursorLine(1, file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    before(fixture)
    fixture.type("/alpha")
    fixture.pressReturn()
    guard awaitHidden(fixture, ["3-4"], "after /alpha and Return", file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// Runs render wakes until the pane's page hides exactly `units`, then settles; fails the test
  /// as a premise and answers `false` when it never does.
  private func awaitHidden(
    _ fixture: Fixture, _ units: [String], _ step: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let read = fixture.read { $0.hidden == units && $0.slots == 1 }
    guard read.reading?.hidden == units, read.reading?.slots == 1 else {
      XCTFail(
        "premise: \(step), the page must hide exactly \(units) behind one slot; the reading is"
          + " \(read.summary)", file: file, line: line)
      return false
    }
    fixture.settle()
    return true
  }

  /// One reading of window `win`'s registry of the highlight `name`, the pane's own when `nil`,
  /// with no render wake: its ranges, `nil` when it answers none, and a description of the
  /// reading or of why there is none.
  private func registry(_ fixture: Fixture, _ win: Int64? = nil, name: String = "wolf-search")
    -> (ranges: [[String]]?, described: String)
  {
    guard let web = fixture.container.previewWebViews[win ?? fixture.win] else {
      return (nil, "(no web view)")
    }
    switch runInPage(Self.registryScript, in: web, arguments: ["name": name]) {
    case .success(let raw):
      guard let ranges = try? JSONDecoder().decode([[String]].self, from: Data(raw.utf8)) else {
        return (nil, "(the registry read \(raw))")
      }
      return (ranges, ranges.description)
    case .failure(let error):
      return (nil, "(\(error))")
    }
  }

  /// Runs render wakes until window `win`'s registry of the highlight `name`, the pane's own
  /// when `nil`, reads `want` or `PreviewViewFixture.pageTimeout` passes, then settles and
  /// answers the registry after the settle, described.
  private func settledRegistry(
    _ fixture: Fixture, _ win: Int64? = nil, name: String = "wolf-search", want: [[String]]
  ) -> String {
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      return registry(fixture, win, name: name).ranges == want
    }
    fixture.settle()
    return registry(fixture, win, name: name).described
  }

  /// A highlight group's background as the page computes a run's, `rgb(r, g, b)`, read from
  /// Neovim through a typed `writefile`; `nil`, with the test failed as a premise, when it never
  /// lands or is no `#rrggbb`. It types a command line, so it runs before the search.
  private func background(of group: String, _ fixture: Fixture) -> String? {
    let path = (fixture.probePath as NSString).deletingLastPathComponent + "/\(group).txt"
    try? FileManager.default.removeItem(atPath: path)
    fixture.base.typeEx(
      "call writefile([synIDattr(synIDtrans(hlID('\(group)')), 'bg#')], '\(path)')")
    var hex = ""
    _ = fixture.base.wake(until: {
      hex =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      return !hex.isEmpty
    })
    let digits = hex.dropFirst()
    guard hex.hasPrefix("#"), digits.count == 6, let value = Int(digits, radix: 16) else {
      XCTFail("premise: Neovim must write `\(group)`'s background as #rrggbb; it wrote \(hex)")
      return nil
    }
    return "rgb(\(value >> 16), \((value >> 8) & 0xff), \(value & 0xff))"
  }

  /// Each slot row's `data-row` and its runs as `[column, text, background]`, read with no wake;
  /// `nil` when the page answers no such list.
  private func runs(_ fixture: Fixture) -> [(row: String, runs: [[String]])]? {
    guard let raw = fixture.evaluateInPage(Self.runsScript),
      let rows = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[Any]]
    else { return nil }
    var read: [(row: String, runs: [[String]])] = []
    for entry in rows {
      guard entry.count == 2, let row = entry[0] as? String, let runs = entry[1] as? [[String]]
      else { return nil }
      read.append((row, runs))
    }
    return read
  }

  // MARK: - ES1

  /// ES1. After the search, the registry holds the matches of 5-6 and 7-8, each reading `alpha`,
  /// and the slot's first row draws the unit's second match, at column 14, in `Search`'s
  /// background.
  func testASearchPaintsTheMatchesOutsideTheRangeAndTheRowsDrawTheOneInside() {
    var search: String?
    guard let fixture = searched(before: { search = background(of: "Search", $0) }) else {
      return
    }
    defer { fixture.shutdown() }
    guard let search else { return }

    let painted = settledRegistry(fixture, want: paintedOn34)
    XCTAssertEqual(
      painted, paintedOn34.description,
      "with 3-4 active, the registry must hold a range in 5-6 and one in 7-8, each reading"
        + " alpha, and none in 3-4, whose matches the rows draw; left is the registry after a"
        + " settle as [unit, text], [] for none")

    let rows = runs(fixture)
    let atFourteen = rows?.first { $0.row == "0" }?.runs.filter { $0.first == "14" } ?? []
    XCTAssertTrue(
      atFourteen.contains { $0.count == 3 && $0[2] == search },
      "the slot's row 0, line 3, must draw a run from column 14, the unit's second alpha, in"
        + " `Search`'s background \(search); its runs from column 14 are \(atFourteen), of the"
        + " rows \(String(describing: rows)), each run as [column, text, background]")
  }

  // MARK: - ES2

  /// ES2. `n` twice moves the cursor into 5-6: the registry then holds 3-4's two matches and
  /// 7-8's, and none of 5-6's.
  func testNIntoAnotherUnitPaintsTheUnitLeftAndNotTheUnitEntered() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    fixture.type("nn")
    guard awaitHidden(fixture, ["5-6"], "after n twice") else { return }
    let painted = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      painted, paintedOn56.description,
      "with 5-6 active, the registry must hold 3-4's two alphas and 7-8's, and none of 5-6's;"
        + " left is the registry after a settle as [unit, text], [] for none")
  }

  // MARK: - ES3

  /// ES3. `:nohlsearch` after the search clears the registry.
  func testNohlsearchClearsTheRegistry() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    fixture.base.typeEx("nohlsearch")
    let painted = settledRegistry(fixture, want: [])
    XCTAssertEqual(
      painted, "[]",
      "after :nohlsearch the registry must hold no range; left is the registry after a settle"
        + " as [unit, text]")
  }

  // MARK: - ES4

  /// ES4. With 5-6 active after the search, a page that becomes a preview's paints every `alpha`
  /// of its text, 3-4's two, 5-6's and 7-8's, and once the pane shows its preview it holds
  /// neither the match string nor the view asks it recorded for the page in place; one that comes
  /// back in place paints 3-4's and 7-8's matches again.
  func testAPageThatBecomesAPreviewsPaintsItsScratchsMatchesAndOneThatComesBackPaintsAgain() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    fixture.type("nn")
    guard awaitHidden(fixture, ["5-6"], "after n twice") else { return }
    let before = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      before, paintedOn56.description,
      "with 5-6 active, the registry must hold 3-4's two alphas and 7-8's before the pane shows"
        + " its preview; left is the registry after a settle as [unit, text], [] for none")

    let scratch = handle.open_preview()
    guard scratch > 0, fixture.waitForPage() else {
      XCTFail("premise: open_preview() must show the pane's preview; it answered \(scratch)")
      return
    }
    let preview = settledRegistry(fixture, want: paintedOnPreview)
    XCTAssertEqual(
      preview, paintedOnPreview.description,
      "once the pane shows its preview, its page must paint every alpha of its text, since a"
        + " preview has no active range; left is the registry after a settle as [unit, text], []"
        + " for none. [] means the preview's page was handed no match string, or painted one for"
        + " another body")
    XCTAssertNil(
      fixture.container.pagePaints[fixture.win],
      "once the pane shows its preview, the container must hold no match string for window"
        + " \(fixture.win)'s page; it holds"
        + " \(String(describing: fixture.container.pagePaints[fixture.win]))")
    XCTAssertNil(
      fixture.container.pageViews[fixture.win],
      "once the pane shows its preview, the container must hold no view asks for window"
        + " \(fixture.win)'s page; it holds"
        + " \(String(describing: fixture.container.pageViews[fixture.win]))")

    let changed = handle.edit_in_place()
    guard changed, fixture.waitForPage(),
      awaitHidden(fixture, ["5-6"], "back in place after edit_in_place()")
    else {
      XCTFail("premise: edit_in_place() must bring the pane back in place; it answered \(changed)")
      return
    }
    let back = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      back, paintedOn56.description,
      "back in place with 5-6 active, the page must paint 3-4's two alphas and 7-8's again;"
        + " left is the registry after a settle as [unit, text], [] for none")
  }

  // MARK: - ES5

  /// ES5. After the search, a preview of the source beside the pane paints every `alpha` of its
  /// text and no current match, while the pane's page paints its own matches.
  func testAPreviewBesideThePanePaintsItsScratchsMatches() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let probePath = fixture.probePath
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    let previewed = handle.preview_in_other(0)
    var other: Int64 = 0
    let shown = fixture.base.wake(until: {
      other = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        other = row.win()
      }
      return other != 0
    })
    guard previewed > 0, shown,
      waitForLoadedPage(
        of: other, in: fixture.container, live: fixture.base.live, file: #filePath, line: #line)
    else {
      XCTFail(
        "premise: preview_in_other(0) must preview probe.md beside window \(fixture.win); it"
          + " answered \(previewed), the preview's window being \(other)")
      return
    }
    let beside = settledRegistry(fixture, other, want: paintedOnPreview)
    let current = settledRegistry(fixture, other, name: "wolf-cur-search", want: [])
    let pane = settledRegistry(fixture, want: paintedOn34)
    XCTAssertEqual(
      [beside, current, pane], [paintedOnPreview.description, "[]", paintedOn34.description],
      "the preview beside the pane, window \(other), must paint every alpha of its text in"
        + " wolf-search and nothing in wolf-cur-search, since it is not the current window, while"
        + " the pane's page paints 5-6's and 7-8's alphas; left is each registry after a settle as"
        + " [unit, text], [] for none. A first [] means the preview's page was handed no match"
        + " string")
  }

  // MARK: - Markers

  /// A source of two links in different blocks whose addresses hold `quebec`, which neither
  /// block renders: units 1-2, 3-4 and 5-5.
  private static let linkedSource =
    "# Marks\n\nSee [the first](#quebec) link.\n\nAnd [the second](#quebec) link.\n"

  /// The point of 3-4's `quebec`, after `See the first`, as a marker names it.
  private static let firstPoint = "3-4 13"

  /// The point of 5-5's `quebec`, after `And the second`.
  private static let secondPoint = "5-5 14"

  /// One `div.wolf-mark` as `marksScript` reads it: its point, its viewport box and its computed
  /// background.
  private struct Marker: Decodable {
    let at: String
    let left: Double
    let top: Double
    let width: Double
    let height: Double
    let background: String
  }

  /// Where a link's marker must stand, read without the page logic: the caret at offset 0 of the
  /// text node after the unit's `a`, and the computed `font-size` of that node's element.
  private struct Caret: Decodable {
    let left: Double
    let top: Double
    let height: Double
    let em: Double
  }

  /// What `marksScript` answers: every marker, and the caret after each unit's link, `nil` where
  /// the page lays out no such text.
  private struct Marks: Decodable {
    let marks: [Marker]
    let first: Caret?
    let second: Caret?
  }

  /// The script that answers `Marks` as JSON. It finds a unit by the `data-wolf-unit` the key
  /// the body's first node declares carries, as the page logic does.
  private static let marksScript = """
    const head = document.body.firstChild;
    const key = head && head.nodeType === Node.ELEMENT_NODE
      ? head.getAttribute('data-wolf-key') : null;
    const reader = document.createRange();
    const caret = (unit) => {
      const e = Array.from(document.querySelectorAll('[data-wolf-unit]'))
        .find((x) => x.getAttribute('data-wolf-unit') === unit + ' ' + key);
      const a = e ? e.querySelector('a') : null;
      const t = a ? a.nextSibling : null;
      if (!t || t.nodeType !== Node.TEXT_NODE) {
        return null;
      }
      reader.setStart(t, 0);
      reader.collapse(true);
      const c = reader.getClientRects()[0];
      return c ? { left: c.left, top: c.top, height: c.height,
        em: parseFloat(getComputedStyle(t.parentElement).fontSize) } : null;
    };
    const marks = Array.from(document.querySelectorAll('.wolf-mark'), (m) => {
      const b = m.getBoundingClientRect();
      return { at: m.getAttribute('data-wolf-at'), left: b.left, top: b.top, width: b.width,
        height: b.height, background: getComputedStyle(m).backgroundColor };
    });
    return JSON.stringify({ marks, first: caret('3-4'), second: caret('5-5') });
    """

  /// How far a marker's edge or size may stray from its caret's, in CSS pixels.
  private static let markTolerance = 0.5

  /// `raw` decoded as `Marks`, or `nil`.
  private func decodeMarks(_ raw: String) -> Marks? {
    try? JSONDecoder().decode(Marks.self, from: Data(raw.utf8))
  }

  /// Runs render wakes until the page's markers stand at exactly `points`, then settles and
  /// answers its reading after the settle, `nil` with the reading described when it decodes none.
  private func settledMarks(_ fixture: Fixture, _ points: [String]) -> (
    marks: Marks?, described: String
  ) {
    _ = fixture.answer(Self.marksScript) { decodeMarks($0)?.marks.map(\.at) == points }
    fixture.settle()
    let raw = fixture.evaluateInPage(Self.marksScript) ?? "(no answer)"
    return (decodeMarks(raw), raw)
  }

  /// A fixture over `linkedSource` whose page has loaded, with `/quebec` and Return typed from
  /// line 1, which lands on line 3, and the page presenting 3-4, settled; `nil`, with the test
  /// failed as a premise, when any of it does not happen. `before` runs first.
  private func linked(
    before: (Fixture) -> Void = { _ in }, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.linkedSource, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForCursorLine(1, file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    before(fixture)
    fixture.type("/quebec")
    fixture.pressReturn()
    guard awaitHidden(fixture, ["3-4"], "after /quebec and Return", file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// The ways `marker` stands off `caret`: its left, top and height against the caret's, its
  /// width against the caret's em, each past `markTolerance`; empty when it stands there.
  private func offsets(_ marker: Marker, _ caret: Caret) -> [String] {
    let compared = [
      ("left", marker.left, caret.left), ("top", marker.top, caret.top),
      ("height", marker.height, caret.height), ("width", marker.width, caret.em),
    ]
    return compared.filter { abs($0.1 - $0.2) > Self.markTolerance }.map {
      "\($0.0) \($0.1) against \($0.2)"
    }
  }

  // MARK: - ES6

  /// ES6. After `/quebec` lands in 3-4, whose rows show its match, one marker stands, at 5-5's
  /// point after its link's text, at the caret there, an em wide, in `Search`'s background, and
  /// none at 3-4's point.
  func testAMatchInALinksAddressIsMarkedAfterTheLinkOnTheUnitItDidNotLandOn() {
    var search: String?
    guard let fixture = linked(before: { search = background(of: "Search", $0) }) else { return }
    defer { fixture.shutdown() }
    guard let search else { return }

    let read = settledMarks(fixture, [Self.secondPoint])
    guard let marks = read.marks, let caret = marks.second else {
      XCTFail(
        "premise: the page must answer its markers and 5-5's caret; it read \(read.described)")
      return
    }
    let points = marks.marks.map(\.at)
    XCTAssertFalse(
      points.contains(Self.firstPoint),
      "with 3-4 active, whose rows draw its quebec, no marker may stand at \(Self.firstPoint);"
        + " the markers stand at \(points)")
    XCTAssertEqual(
      points, [Self.secondPoint],
      "with 3-4 active, exactly one marker must stand, at 5-5's point after its link's text;"
        + " left is every marker's point, [] for none")
    guard let marker = marks.marks.first(where: { $0.at == Self.secondPoint }) else { return }
    XCTAssertEqual(
      offsets(marker, caret), [],
      "5-5's marker must stand at the caret after its link's text, as tall as it and an em wide,"
        + " within \(Self.markTolerance) px; left is each edge or size off it, the marker being"
        + " \(marker) and the caret \(caret)")
    XCTAssertEqual(
      marker.background, search,
      "5-5's marker must take `Search`'s background, \(search); left is its computed background")
  }

  // MARK: - ES7

  /// ES7. `n` lands in 5-5: the marker then stands at 3-4's point, at its caret, and none at
  /// 5-5's.
  func testNMovesTheMarkerToTheUnitLeft() {
    guard let fixture = linked() else { return }
    defer { fixture.shutdown() }
    guard settledMarks(fixture, [Self.secondPoint]).marks?.marks.map(\.at) == [Self.secondPoint]
    else {
      XCTFail("premise: with 3-4 active one marker must stand, at \(Self.secondPoint)")
      return
    }

    fixture.type("n")
    guard awaitHidden(fixture, ["5-5"], "after n") else { return }
    let read = settledMarks(fixture, [Self.firstPoint])
    guard let marks = read.marks, let caret = marks.first else {
      XCTFail(
        "premise: the page must answer its markers and 3-4's caret; it read \(read.described)")
      return
    }
    XCTAssertEqual(
      marks.marks.map(\.at), [Self.firstPoint],
      "with 5-5 active, exactly one marker must stand, at 3-4's point after its link's text;"
        + " left is every marker's point, [] for none")
    guard let marker = marks.marks.first(where: { $0.at == Self.firstPoint }) else { return }
    XCTAssertEqual(
      offsets(marker, caret), [],
      "3-4's marker must stand at the caret after its link's text within \(Self.markTolerance)"
        + " px; left is each edge or size off it, the marker being \(marker) and the caret"
        + " \(caret)")
  }

  // MARK: - ES8

  /// ES8. A root narrowed so 5-5's text wraps elsewhere, and the window's `resize`, move 5-5's
  /// marker to its caret's new place.
  func testAResizeMovesTheMarkerWithItsText() {
    guard let fixture = linked() else { return }
    defer { fixture.shutdown() }
    let read = settledMarks(fixture, [Self.secondPoint])
    guard let before = read.marks?.second, read.marks?.marks.map(\.at) == [Self.secondPoint] else {
      XCTFail(
        "premise: with 3-4 active one marker must stand, at \(Self.secondPoint), beside 5-5's"
          + " caret; the page read \(read.described)")
      return
    }

    // The root's width that moved 5-5's caret under webview-probe; see the class doc.
    let narrowed = fixture.evaluateInPage(
      "document.documentElement.style.maxWidth = '160px';"
        + " window.dispatchEvent(new Event('resize'));\n" + Self.marksScript)
    guard let raw = narrowed, let marks = decodeMarks(raw), let after = marks.second else {
      XCTFail(
        "premise: the narrowed page must answer its markers and 5-5's caret; it read"
          + " \(String(describing: narrowed))")
      return
    }
    guard
      abs(after.left - before.left) > Self.markTolerance
        || abs(after.top - before.top) > Self.markTolerance
    else {
      XCTFail(
        "premise: narrowing the root must move 5-5's caret, which stands at \(after), as"
          + " before at \(before)")
      return
    }
    guard let marker = marks.marks.first(where: { $0.at == Self.secondPoint }) else {
      XCTFail("after the resize a marker must stand at \(Self.secondPoint); the page read \(raw)")
      return
    }
    XCTAssertEqual(
      offsets(marker, after), [],
      "after the resize, 5-5's marker must stand at its caret's new place within"
        + " \(Self.markTolerance) px; left is each edge or size off it, the marker being \(marker),"
        + " the caret \(after) and the caret before the resize \(before)")
  }
}
