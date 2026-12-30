// The preview stylesheet's rules hold in a preview's loaded page, as WebKit lays it out.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The preview stylesheet's DOM tests (specs/markdown-stylesheet.md): each previews a fixture of
/// wolf-core's `tests/testdata/stylesheet/` alone in a pane, through the app's own path from the
/// source buffer to the preview's `WKWebView`, and waits for the page. It then runs wolf-core's
/// `MEASURE_SCRIPT` in `PaneContainerView.previewWorld`, with page script off as the app sets
/// it, and asserts that `wolf_ffi_dom_check` answers no line for the reading. The page is
/// measured with the active range's page logic, `ACTIVE_RANGE_SCRIPT`, installed and nothing
/// active, so the rules hold on a page that can edit in place before any unit is active.
///
/// A loaded page also shows that WebKit asked about the container's `loadHTMLString` as `.other`
/// at its base URL, since `PreviewNavigationDelegate` cancels every other navigation.
///
/// The app's path renders a test's preview in its pane's theme, Traditional while nothing stores
/// another default, and a page of another theme differs from it in its head's style alone. So
/// before it measures a fixture's page, a test puts the style of the head of the fixture's theme,
/// as `wolf_ffi_dom_fixture_style` answers it, into the page the app loaded, and waits for that
/// style's faces.
///
/// The check judges each coloured element and each link against the custom properties the
/// container's root style carries for it, or against the theme's palette for the page's colour
/// scheme when the root carries none. D7, D8 and D10 set up each case on the `colours` fixture,
/// which holds every coloured element. D11 puts the editor's cells on the Manuscript fixture's
/// root. D12 and D13 preview `links` once and judge its page as each link fixture, whose sources
/// differ only in their expectation comment, which renders no block, with the pointer off the
/// links and then over the first.
///
/// D14 runs wolf-core's swap check in the page instead, which times the page logic's `swap()` of
/// two bodies, and asserts that `wolf_ffi_swap_check` answers no line for what it read; D30 and
/// D31 run it on a page whose style is Modern's and Manuscript's, put in as the `modern` and
/// `manuscript` fixtures' theme. D15 to D17
/// run wolf-core's parts checks there (specs/markdown-stylesheet.md#parts), each the script
/// `wolf_ffi_parts_script` gives, and assert that `wolf_ffi_parts_check` answers no line.
///
/// D18 and D19 run wolf-core's call checks (specs/edit-in-place-page.md#active-range), each the
/// script `wolf_ffi_calls_script` gives, and assert that `wolf_ffi_calls_check` answers no line:
/// D18 times each call of the page logic in the long document against a tenth of it, and D19 a
/// `swap()` after the calls that could leave a live range against one before them. D20 reads the
/// cell across a `present()` and a root style, D32 reads it in Manuscript's style under the
/// editor's cells and without them, and D21 measures every fixture with the cell's
/// probe in place.
///
/// D22 to D28 run wolf-core's patch checks (specs/edit-in-place-page.md#the-patch) through the
/// same bridge, as `patch-<group>` and `patch-cost`: D22 to D27 each play a group of cases by
/// `patch()` and by `swap()` of the same newer body and judge that the patch left the page as the
/// swap did, or that the page refused a patch it cannot apply and changed nothing, and D28 times
/// a patch against a swap in the long document. D29 plays the `preview` group, whose newer body
/// comes in by the preview's patch rule, `PREVIEW_PATCH_JS`, in place of `patch()`, and judges
/// too that the rule kept the key's span and the parts the patch keeps. No test here reads a painted range's pixels
/// (notes/crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges).
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testEveryFixtureHoldsInThePreview` | each `wolf_ffi_dom_fixture_names()` gives |
/// | D7 | `testThePageTakesNeovimsColours` | `colours` |
/// | D8 | `testThePageKeepsThePaletteWithoutNeovimsColours` | `colours` |
/// | D10 | `testThePageKeepsTheDarkPaletteWithoutNeovimsColours` | `colours` |
/// | D11 | `testManuscriptTakesTheEditorsCells` | `manuscript` |
/// | D12 | `testLinksTakeLighthousesFace` | `links`, `links-modern`, `links-manuscript` |
/// | D13 | `testLinksTakeABoldItalicUndercurlFace` | `links`, `links-modern`, `links-manuscript` |
/// | D14 | `testASwapCostsInProportionToItsBody` | `paragraphs` |
/// | D15 | `testABodysPartsNestItsMarkupAsNoneDo` | `paragraphs` |
/// | D16 | `testTheLongDocumentLaysOutWithPartsAsWithNone` | `paragraphs` |
/// | D17 | `testAChangeNearTheTopCostsAFractionOfALayout` | `paragraphs` |
/// | D18 | `testPageCallsCostAlikeInALongDocument` | `paragraphs` |
/// | D19 | `testASwapAfterTheCallsCostsWhatOneBeforeDoes` | `paragraphs` |
/// | D20 | `testTheCellHoldsAcrossAPresentAndFollowsTheRootStyle` | `paragraphs` |
/// | D21 | `testEveryFixtureHoldsWithTheCellsProbe` | each `wolf_ffi_dom_fixture_names()` gives |
/// | D22 | `testAPatchLeavesThePageAsASwapDoes` | `paragraphs` |
/// | D23 | `testAPatchKeepsTheNodesOfThePartsItKeeps` | `paragraphs` |
/// | D24 | `testAPageRefusesAPatchForAnotherBody` | `paragraphs` |
/// | D25 | `testAPatchAtEitherEndKeepsTheEdgeMargins` | `paragraphs` |
/// | D26 | `testAPatchedRunParsesAsTheWholeBodyDoes` | `paragraphs` |
/// | D27 | `testAPatchedPagePaintsAsASwappedOne` | `paragraphs` |
/// | D28 | `testAPatchCostsAFractionOfASwap` | `paragraphs` |
/// | D29 | `testThePreviewRuleLeavesThePageAsASwapDoes` | `paragraphs` |
/// | D30 | `testASwapCostsInProportionToItsBodyInModern` | `paragraphs` in Modern |
/// | D31 | `testASwapCostsInProportionToItsBodyInManuscript` | `paragraphs` in Manuscript |
/// | D32 | `testTheManuscriptCellFollowsTheEditorsCells` | `paragraphs` in Manuscript |
@MainActor
final class PreviewStylesheetDomTests: XCTestCase {

  /// Every fixture the bridge names, each previewed alone in a pane of its own, keeps the
  /// stylesheet's rules, its top-level blocks included, so a new fixture is loaded with no test
  /// written for it. XCTest goes on past a failing fixture, so each failure names its own.
  func testEveryFixtureHoldsInThePreview() {
    let names = wolf_ffi_dom_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_names() named no fixture, so this test would load none")
      return
    }
    for name in names {
      assertFixtureHolds(name)
    }
  }

  /// D21. Every fixture the bridge names keeps the stylesheet's rules with the cell's probe in
  /// place in the key's span after `metrics()`, and its body is as tall as before the probe: the
  /// probe lays out nothing, and its `pre`, the page's first, takes the colours the sheets give
  /// every `pre` (specs/edit-in-place-page.md#the-cell).
  func testEveryFixtureHoldsWithTheCellsProbe() {
    let names = wolf_ffi_dom_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_names() named no fixture, so this test would load none")
      return
    }
    for name in names {
      assertFixtureHolds(name, prefix: Self.probePrefix)
    }
  }

  /// D7's colours: each group a chain reads first, with `Normal`, the attributes the test sets on
  /// it, and the root-style declarations they give. Every colour is distinct from every other
  /// and from both palettes', so an element that ignores its property shows another colour. The
  /// link label gives a link a background, a strike and a dotted underline in an `sp` of its own.
  private static let neovimColours: [(group: String, attributes: String, declarations: [String])] =
    [
      (
        "Normal", "fg = 0xe1e3eb, bg = 0x15171c",
        ["--wolf-normal-fg:#e1e3eb", "--wolf-normal-bg:#15171c"]
      ),
      ("@markup.heading.1.markdown", "fg = 0xf10101", ["--wolf-h1:#f10101"]),
      ("@markup.heading.2.markdown", "fg = 0xf20202", ["--wolf-h2:#f20202"]),
      ("@markup.heading.3.markdown", "fg = 0xf30303", ["--wolf-h3:#f30303"]),
      ("@markup.heading.4.markdown", "fg = 0xf40404", ["--wolf-h4:#f40404"]),
      ("@markup.heading.5.markdown", "fg = 0xf50505", ["--wolf-h5:#f50505"]),
      ("@markup.heading.6.markdown", "fg = 0xf60606", ["--wolf-h6:#f60606"]),
      (
        "@markup.link.label.markdown_inline",
        "fg = 0x4a7001, bg = 0x4a7011, sp = 0x4a7021, strikethrough = true, underdotted = true",
        [
          "--wolf-link:#4a7001", "--wolf-link-bg:#4a7011",
          "--wolf-link-decoration-line:underline line-through",
          "--wolf-link-decoration-style:dotted", "--wolf-link-decoration-color:#4a7021",
        ]
      ),
      (
        "@markup.raw.markdown_inline", "fg = 0x6dce01, bg = 0x2d2e01",
        ["--wolf-code-fg:#6dce01", "--wolf-code-bg:#2d2e01"]
      ),
      ("OrlandoCodeBlock", "bg = 0x252501", ["--wolf-pre-bg:#252501"]),
      ("@markup.quote.markdown", "fg = 0xffde01", ["--wolf-quote:#ffde01"]),
      ("WinSeparator", "fg = 0x7f7f8c", ["--wolf-rule:#7f7f8c"]),
      ("StatusLine", "bg = 0xc2bfa5", ["--wolf-th-bg:#c2bfa5"]),
      (
        "Search", "fg = 0x5a5a03, bg = 0x1a1a03",
        ["--wolf-search-fg:#5a5a03", "--wolf-search-bg:#1a1a03"]
      ),
      (
        "CurSearch", "fg = 0x5b5b04, bg = 0x1b1b04",
        ["--wolf-cur-search-fg:#5b5b04", "--wolf-cur-search-bg:#1b1b04"]
      ),
    ]

  /// With a colour set on `Normal` and on each chain's first group, the container's root style
  /// carries each under its property, and every coloured element of the page takes it.
  func testThePageTakesNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    let script = (fixture.probePath as NSString).deletingLastPathComponent + "/colours.lua"
    let lua = Self.neovimColours.map {
      "vim.api.nvim_set_hl(0, \"\($0.group)\", { \($0.attributes) })"
    }
    do {
      try lua.joined(separator: "\n").write(toFile: script, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(script): \(error)")
      return
    }
    fixture.base.typeEx("luafile \(script)")
    fixture.base.typeEx("doautocmd ColorScheme")
    let wanted = Self.neovimColours.flatMap(\.declarations)
    var style = ""
    let carried = fixture.base.wake(until: {
      style = fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? ""
      return Self.missing(wanted, from: style).isEmpty
    })
    XCTAssertTrue(
      carried,
      "the preview's root style must carry each colour set in Neovim under its property, as"
        + " wolf-core writes them; it lacks \(Self.missing(wanted, from: style)) in"
        + " \(style.debugDescription). All of them missing means the container sends no colours")
    guard carried, let measured = measure(fixture) else { return }
    let root = (measured.reading["root"] as? [String: Any])?["style"] as? String ?? ""
    XCTAssertTrue(
      Self.missing(wanted, from: root).isEmpty,
      "premise: the measured page's root must carry the colours the container sent, or the check"
        + " judges it against others; it lacks \(Self.missing(wanted, from: root)) in"
        + " \(root.debugDescription)")
    assertNoLine("colours", measured.metrics)
  }

  /// With every colour property taken off the page's root, as before Neovim reports any, every
  /// coloured element takes the theme's palette for the page's colour scheme.
  func testThePageKeepsThePaletteWithoutNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    guard takeColoursOff(fixture), let measured = measure(fixture) else { return }
    assertNoLine("colours", measured.metrics)
  }

  /// With every colour property taken off the page's root and the hosting window in Dark Aqua,
  /// every coloured element takes the theme's dark palette.
  func testThePageKeepsTheDarkPaletteWithoutNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    guard takeColoursOff(fixture) else { return }
    fixture.window.appearance = NSAppearance(named: .darkAqua)
    guard let measured = measure(fixture) else { return }
    let scheme = measured.reading["scheme"] as? String
    guard scheme == "dark" else {
      XCTFail(
        "premise: with the hosting window in Dark Aqua the page must render in its dark colour"
          + " scheme, but the reading's scheme is \(scheme.map { "'\($0)'" } ?? "missing"), so"
          + " the check would judge the light palette again")
      return
    }
    assertNoLine("colours", measured.metrics)
  }

  /// D11's root-style declarations: the editor's font size and cell height, off Manuscript's
  /// defaults, so a page that ignores the root's cells shows the defaults' lines.
  private static let editorCells = [
    "--wolf-editor-font-size:13px", "--wolf-editor-cell-height:21px",
  ]

  /// With the editor's cells on the root of the Manuscript fixture's page, every element is set
  /// at their font size on lines of their cell height, which the check reads from the root.
  func testManuscriptTakesTheEditorsCells() {
    guard let fixture = loadedFixture("manuscript") else { return }
    defer { fixture.shutdown() }
    guard fixture.putFixtureStyle("manuscript") else { return }
    guard
      fixture.base.wake(until: {
        (fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? "")
          .contains("--wolf-")
      })
    else {
      XCTFail(
        "premise: the preview's root style never carried the container's colours, so the"
          + " container could still replace the root's style after the cells are put on it")
      return
    }
    guard
      fixture.evaluateInPage(
        """
        const root = document.documentElement;
        root.setAttribute('style', (root.getAttribute('style') ?? '') + cells);
        return root.getAttribute('style') ?? '';
        """, arguments: ["cells": ";" + Self.editorCells.joined(separator: ";")]) != nil,
      let measured = measure(fixture)
    else { return }
    let root = (measured.reading["root"] as? [String: Any])?["style"] as? String ?? ""
    XCTAssertTrue(
      Self.missing(Self.editorCells, from: root).isEmpty,
      "premise: the measured page's root must carry the editor's cells put on it, or the check"
        + " judges it against Manuscript's defaults; it lacks"
        + " \(Self.missing(Self.editorCells, from: root)) in \(root.debugDescription)")
    assertNoLine("manuscript", measured.metrics)
  }

  /// The link fixtures D12 and D13 judge the previewed `links` page as: one body in each theme.
  private static let linkFixtures = ["links", "links-modern", "links-manuscript"]

  /// Under the vendored Lighthouse, whose link label sets an underline in its `commentFG` and no
  /// colour, every link of each link fixture is in `Normal`'s foreground with a solid underline
  /// in `commentFG`, in each theme, with the pointer off the links and over the first.
  func testLinksTakeLighthousesFace() throws {
    guard let lighthouse = try stageLighthouse() else { return }
    let foreground = try lighthouse.colours.colour(.dark, "foreground")
    let comment = try lighthouse.colours.colour(.dark, "commentFG")
    guard let fixture = loadedFixture("links", initLua: lighthouse.initLua) else { return }
    defer { fixture.shutdown() }
    let wanted = [
      String(format: "--wolf-link:#%06x", foreground),
      String(format: "--wolf-link-decoration-color:#%06x", comment),
      "--wolf-link-decoration-style:solid",
    ]
    guard waitForRootStyle(wanted, in: fixture, what: "Lighthouse's link label") else { return }
    assertLinksHoldOffAndUnderThePointer(fixture)
  }

  /// D13's link label: bold, italic and undercurl, in a colour and an `sp` distinct from each
  /// other and from both palettes'.
  private static let boldItalicUndercurl =
    "fg = 0x3c9a01, sp = 0xb32c02, bold = true, italic = true, undercurl = true"

  /// With the link label set bold, italic and undercurl in a colour and an `sp` of its own, every
  /// link of each link fixture takes that face, Manuscript's on its cells, in each theme, with
  /// the pointer off the links and over the first.
  func testLinksTakeABoldItalicUndercurlFace() {
    guard let fixture = loadedFixture("links") else { return }
    defer { fixture.shutdown() }
    let script = (fixture.probePath as NSString).deletingLastPathComponent + "/label.lua"
    let lua =
      "vim.api.nvim_set_hl(0, \"@markup.link.label.markdown_inline\", { \(Self.boldItalicUndercurl) })"
    do {
      try lua.write(toFile: script, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(script): \(error)")
      return
    }
    fixture.base.typeEx("luafile \(script)")
    fixture.base.typeEx("doautocmd ColorScheme")
    let wanted = [
      "--wolf-link:#3c9a01", "--wolf-link-font-weight:bold", "--wolf-link-font-style:italic",
      "--wolf-link-decoration-style:wavy", "--wolf-link-decoration-color:#b32c02",
    ]
    guard waitForRootStyle(wanted, in: fixture, what: "the bold italic undercurl label") else {
      return
    }
    assertLinksHoldOffAndUnderThePointer(fixture)
  }

  /// D14. A swap of a body four times another's size takes at most `RATIO_BOUND` times as long in
  /// WebKit, every sheet core embeds loaded: no rule of them makes a change to the body's
  /// children cost time in proportion to their count.
  func testASwapCostsInProportionToItsBody() {
    assertSwapCheck(theme: nil)
  }

  /// D30. D14 on a page whose style is Modern's: no rule of Modern's sheets makes a change to the
  /// body's children cost time in proportion to their count.
  func testASwapCostsInProportionToItsBodyInModern() {
    assertSwapCheck(theme: "modern")
  }

  /// D31. D14 on a page whose style is Manuscript's: no rule of Manuscript's sheets makes a change
  /// to the body's children cost time in proportion to their count.
  func testASwapCostsInProportionToItsBodyInManuscript() {
    assertSwapCheck(theme: "manuscript")
  }

  /// D15. The body of every stylesheet, active-range and parts fixture, parsed in WebKit with each
  /// part replaced by its children, is the tree of the same body with no part, and its parts
  /// stand among the body's children alone.
  func testABodysPartsNestItsMarkupAsNoneDo() {
    assertPartsCheck("tree")
  }

  /// D16. The long document's page is as tall with its parts as with each part replaced by its
  /// children, and every element that carries a `data-wolf-unit` keeps its box.
  func testTheLongDocumentLaysOutWithPartsAsWithNone() {
    assertPartsCheck("layout")
  }

  /// D17. A spacer near the long document's top that loses a row, a paragraph there hidden, and
  /// the body's child that holds it replaced by a parse of itself each cost at most `FRACTION` of
  /// a layout of the whole body.
  func testAChangeNearTheTopCostsAFractionOfALayout() {
    assertPartsCheck("cost")
  }

  /// D18. Each call `call_metrics::BOUNDS` names takes at most its bound times as long in the
  /// long document as in the long document of a tenth of its lines: no call but `swap()` does
  /// work in proportion to the document's length.
  func testPageCallsCostAlikeInALongDocument() {
    assertCallCheck("cost", timeout: PreviewViewFixture.callMetricsTimeout)
  }

  /// D19. A `swap()` of the long document's body after a hundred `view()` calls, after a `hit()`
  /// and after a paint of thousands of ranges takes at most `SWAP_BOUND` times one before them:
  /// no call leaves a live range behind it.
  func testASwapAfterTheCallsCostsWhatOneBeforeDoes() {
    assertCallCheck("swap", timeout: PreviewViewFixture.callMetricsTimeout)
  }

  /// D22. Each edit of wolf-core's `equal` group, with the range in a part the patch replaces,
  /// keeps or moves, or none, and with the window shown whole, leaves the page by `patch()` and
  /// its present as `swap()` of the newer body and the same present leave it.
  func testAPatchLeavesThePageAsASwapDoes() {
    assertCallCheck("patch-equal")
  }

  /// D23. A node marked in a part a patch keeps, or keeps and moves, is the same node after the
  /// patch, and another after the swap of the same body.
  func testAPatchKeepsTheNodesOfThePartsItKeeps() {
    assertCallCheck("patch-kept")
  }

  /// D24. The page refuses, and leaves its body as it was, a patch from another version, one
  /// applied twice, one for another count of parts, one to a body whose markup nests a part, and
  /// one to a body of which a part carries another key.
  func testAPageRefusesAPatchForAnotherBody() {
    assertCallCheck("patch-refused")
  }

  /// D25. A block added after the last, one added before the first, the last deleted, and an edit
  /// inside a last part the markup leaves open each leave the page by a patch as a swap does, the
  /// edge blocks' margins included.
  func testAPatchAtEitherEndKeepsTheEdgeMargins() {
    assertCallCheck("patch-edges")
  }

  /// D26. A run of parts whose raw markup holds a `<frameset>`, a `</body>` or an
  /// `<html lang="x">` patches the page as a swap of the whole body parses it.
  func testAPatchedRunParsesAsTheWholeBodyDoes() {
    assertCallCheck("patch-parser")
  }

  /// D27. The ranges `paint()` registers after a patch and its present, in a part the patch
  /// replaced, kept or moved, are those it registers after a swap of the same body, read from
  /// `CSS.highlights`. The markers the painted strings' points draw stand at their text after the
  /// patch and after the swap, and none of the older body's stands after `patch()`.
  func testAPatchedPagePaintsAsASwappedOne() {
    assertCallCheck("patch-painted")
  }

  /// D28. The page takes `patch()` of one paragraph near the long document's top with its present
  /// and a layout, the same with the lines of every later part moved, and the first with a string
  /// of thousands of ranges painted again, and each takes at most `patch_metrics::FRACTION` of
  /// `swap()` of the same newer body with the same present, paint and layout. A paint of
  /// `patch_metrics::POINTS` points with no rendered text takes no longer than the typed
  /// character's patch, and marks fewer than a tenth of them.
  func testAPatchCostsAFractionOfASwap() {
    assertCallCheck("patch-cost", timeout: PreviewViewFixture.patchCostTimeout)
  }

  /// D29. Each edit of wolf-core's `preview` group, brought in by the preview's patch rule and
  /// then a unit of the newer body presented, leaves the page as `swap()` of the same body and the
  /// same present leave it, with the key's span and each part the patch keeps the same node.
  func testThePreviewRuleLeavesThePageAsASwapDoes() {
    assertCallCheck("patch-preview")
  }

  /// D20. `metrics()` answers the body's cell with nothing active, the code face's advance at the
  /// body's font size wide and its line tall, and after a `present()` the presented paragraph's,
  /// at its own size and line; a cell 2 px wider under a root `letter-spacing` of 2px, and the
  /// first cell again once it is gone; and a presentation drawn whole under it draws with the
  /// wider cell: the page measures the cell at each call and keeps none
  /// (specs/edit-in-place-page.md#the-cell). Each advance is read by a span of the script's own at
  /// that size, in a code block in a holder of no class.
  func testTheCellHoldsAcrossAPresentAndFollowsTheRootStyle() {
    guard let fixture = loadedFixture("paragraphs") else { return }
    defer { fixture.shutdown() }
    let script = wolf_ffi_active_range_script().toString() + "\n" + Self.cellScript
    guard let reading = fixture.evaluateInPage(script) else { return }
    print("PreviewStylesheetDomTests cell readings: \(reading)")
    guard
      let cells = (try? JSONSerialization.jsonObject(with: Data(reading.utf8))) as? [String: Any]
    else {
      XCTFail("premise: the script's answer is no JSON object: \(reading)")
      return
    }
    let cell = { (key: String) in cells[key] as? [String: Any] }
    let width = { (key: String) in (cell(key)?["width"] as? Double) ?? .nan }
    let w1 = width("m1")
    guard w1 > 0 else {
      XCTFail(
        "premise: metrics() must answer a cell of some width once the faces have loaded: m1"
          + " reads \(String(describing: cells["m1"]))")
      return
    }
    let number = { (key: String) in (cells[key] as? Double) ?? .nan }
    let field = { (key: String, name: String) in (cell(key)?[name] as? Double) ?? .nan }
    let (bodySize, blockSize) = (cells["bodySize"] as? String, cells["blockSize"] as? String)
    guard bodySize != nil, bodySize == blockSize, number("bodyLine") == number("blockLine") else {
      XCTFail(
        "premise: the presented paragraph must be set at the body's font size on its lines, so"
          + " the cells before and after the present() are alike; the body reads"
          + " \(String(describing: bodySize)) on \(number("bodyLine")) px lines and the paragraph"
          + " \(String(describing: blockSize)) on \(number("blockLine")) px lines")
      return
    }
    XCTAssertEqual(
      w1, number("bodyAdvance"), accuracy: 0.01,
      "metrics() with nothing active must answer a cell as wide as the code face's advance at the"
        + " body's \(String(describing: bodySize)), \(number("bodyAdvance")): m1 reads"
        + " \(String(describing: cells["m1"])). NaN on the right is no advance read")
    XCTAssertEqual(
      field("m1", "height"), number("bodyLine"), accuracy: 0.01,
      "metrics() with nothing active must answer a cell as tall as the body's line,"
        + " \(number("bodyLine")): m1 reads \(String(describing: cells["m1"]))")
    XCTAssertEqual(
      field("m2", "width"), number("blockAdvance"), accuracy: 0.01,
      "metrics() after a present() of the paragraph must answer a cell as wide as the code face's"
        + " advance at its \(String(describing: blockSize)), \(number("blockAdvance")): m2 reads"
        + " \(String(describing: cells["m2"]))")
    XCTAssertEqual(
      field("m2", "height"), number("blockLine"), accuracy: 0.01,
      "metrics() after a present() of the paragraph must answer a cell as tall as its line,"
        + " \(number("blockLine")): m2 reads \(String(describing: cells["m2"]))")
    let w3 = width("m3")
    XCTAssertEqual(
      w3, w1 + 2, accuracy: 0.01,
      "metrics() under a root letter-spacing of 2px must answer a cell 2 px wider than \(w1), the"
        + " cell before it: it reads \(w3). \(w1) again is a cell the page kept and did not measure"
        + " again; NaN is no cell")
    let drawn = width("whole")
    XCTAssertEqual(
      drawn, w3, accuracy: 0.01,
      "a presentation drawn whole under the root letter-spacing must draw with \(w3), the cell"
        + " metrics() answers under it: cell(0, 0) reads \(drawn) wide. \(w1) is the cell of the"
        + " presentation before the turn; NaN is no cell drawn")
    XCTAssertEqual(
      cell("m4").map { NSDictionary(dictionary: $0) },
      cell("m1").map { NSDictionary(dictionary: $0) },
      "metrics() once the root letter-spacing is gone must answer the first cell again, first m4,"
        + " second m1")
  }

  /// D32. On a page in Manuscript's style, `metrics()` answers a cell as tall as the page's own
  /// `--wolf-baseline` on a root carrying no editor cell, the editor's cell height and the code
  /// face's advance at the body's font size under the editor's cells on the root, and the first
  /// cell again once they are gone: the cell's height and width follow the theme's rows, as
  /// wolf-gnome's DG17 reads them (specs/edit-in-place-page.md#the-cell).
  func testTheManuscriptCellFollowsTheEditorsCells() {
    let cellHeight = 30.0
    let cells = wolf_ffi_editor_cell_properties("manuscript", 17, cellHeight).toString()
    guard !cells.isEmpty else {
      XCTFail("premise: wolf_ffi_editor_cell_properties gave Manuscript no editor cells")
      return
    }
    guard let fixture = loadedFixture("paragraphs") else { return }
    defer { fixture.shutdown() }
    guard fixture.putFixtureStyle("manuscript") else { return }
    let script = wolf_ffi_active_range_script().toString() + "\n" + Self.manuscriptCellScript
    guard let reading = fixture.evaluateInPage(script, arguments: ["cells": cells]) else {
      return
    }
    print("PreviewStylesheetDomTests Manuscript cell readings, the cells \(cells): \(reading)")
    guard
      let read = (try? JSONSerialization.jsonObject(with: Data(reading.utf8))) as? [String: Any]
    else {
      XCTFail("premise: the script's answer is no JSON object: \(reading)")
      return
    }
    let cell = { (key: String) in read[key] as? [String: Any] }
    let field = { (key: String, name: String) in (cell(key)?[name] as? Double) ?? .nan }
    let baseline = read["baseline"] as? Double ?? .nan
    XCTAssertEqual(
      field("m1", "height"), baseline, accuracy: 0.01,
      "metrics() on a root carrying no editor cell must answer the page's own --wolf-baseline,"
        + " \(baseline): m1 reads \(String(describing: read["m1"])). NaN is no cell, a null"
        + " meaning the code face's load never settled")
    XCTAssertEqual(
      field("m2", "height"), cellHeight, accuracy: 0.01,
      "metrics() under the editor's cells \(cells) must answer their cell height, \(cellHeight):"
        + " m2 reads \(String(describing: read["m2"])). \(baseline) is Manuscript's own height,"
        + " kept over the root's")
    let advance = read["advance"] as? Double ?? .nan
    let size = read["size"] as? String ?? "(none)"
    XCTAssertGreaterThan(
      advance, 0,
      "premise: the code face's advance at the body's \(size) under the editor's cells reads"
        + " \(advance)")
    XCTAssertEqual(
      field("m2", "width"), advance, accuracy: 0.01,
      "metrics() under the editor's cells \(cells) must answer a cell as wide as the code face's"
        + " advance at the body's font size there, \(size), \(advance), read by a span of that size"
        + " in a holder of no class: m2 reads \(String(describing: read["m2"]))")
    XCTAssertEqual(
      cell("m3").map { NSDictionary(dictionary: $0) },
      cell("m1").map { NSDictionary(dictionary: $0) },
      "metrics() once the editor's cells are gone must answer the first cell again, first m3,"
        + " second m1")
  }

  // MARK: - Helpers

  /// Runs render wakes until the preview's root style carries each of `wanted`, and returns
  /// whether it did; when it did not, it fails the test naming `what` set them.
  private func waitForRootStyle(
    _ wanted: [String], in fixture: PreviewViewFixture, what: String,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    var style = ""
    let carried = fixture.base.wake(until: {
      style = fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? ""
      return Self.missing(wanted, from: style).isEmpty
    })
    XCTAssertTrue(
      carried,
      "the preview's root style must carry the link face \(what) gives, as wolf-core writes it;"
        + " it lacks \(Self.missing(wanted, from: style)) in \(style.debugDescription)",
      file: file, line: line)
    return carried
  }

  /// Sends `fixture`'s web view a `leftMouseDragged` at `point`, in the view's own top-left
  /// coordinates: the event that moves the page's pointer, since WebKit never hands the page a
  /// synthetic `mouseMoved`. False, with the test failed, when AppKit cannot make it.
  private func movePointer(
    _ fixture: PreviewViewFixture, to point: NSPoint, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let web = fixture.web
    guard
      let event = NSEvent.mouseEvent(
        with: .leftMouseDragged, location: web.convert(point, to: nil), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: web.window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1,
        pressure: 1)
    else {
      XCTFail("premise: could not synthesize a leftMouseDragged event", file: file, line: line)
      return false
    }
    web.mouseDragged(with: event)
    return true
  }

  /// The `hovered` flag of each link a reading holds.
  private static func hoveredLinks(_ reading: [String: Any]) -> [Bool] {
    (reading["links"] as? [[String: Any]] ?? []).map { $0["hovered"] as? Bool ?? false }
  }

  /// For each of `linkFixtures`, puts its theme's style into `fixture`'s page, and asserts that
  /// the check answers no line for the page with the pointer parked at the view's far corner,
  /// below the page's links, and again with it at the first link's centre.
  private func assertLinksHoldOffAndUnderThePointer(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) {
    for name in Self.linkFixtures {
      guard fixture.putFixtureStyle(name, file: file, line: line) else { return }
      let bounds = fixture.web.bounds
      let corner = NSPoint(x: bounds.maxX - 2, y: bounds.maxY - 2)
      guard movePointer(fixture, to: corner, file: file, line: line),
        let off = measure(fixture, file: file, line: line)
      else { return }
      let parked = Self.hoveredLinks(off.reading)
      guard !parked.isEmpty, !parked.contains(true) else {
        XCTFail(
          "premise: \(name)'s page must hold links, none under the pointer parked at"
            + " \(corner), but its links read hovered \(parked)", file: file, line: line)
        return
      }
      assertNoLine(name, off.metrics, file: file, line: line)

      guard
        let centre = fixture.evaluateInPage(
          """
          const r = document.querySelector('a').getBoundingClientRect();
          return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2]);
          """, file: file, line: line),
        let xy = (try? JSONSerialization.jsonObject(with: Data(centre.utf8))) as? [Double],
        xy.count == 2
      else {
        XCTFail(
          "premise: \(name)'s first link has no centre to put the pointer on", file: file,
          line: line)
        return
      }
      let point = NSPoint(x: xy[0], y: xy[1])
      guard movePointer(fixture, to: point, file: file, line: line) else { return }
      var over = ""
      let deadline = Date().addingTimeInterval(PreviewViewFixture.pageTimeout)
      repeat {
        over =
          fixture.evaluateInPage(
            "return String(document.querySelector('a').matches(':hover'));", file: file,
            line: line) ?? ""
      } while over != "true" && Date() < deadline
      guard over == "true", let on = measure(fixture, file: file, line: line) else {
        XCTFail(
          "premise: with a leftMouseDragged at \(name)'s first link's centre \(point) the link"
            + " must match :hover, but it reads \(over.debugDescription)", file: file, line: line)
        return
      }
      XCTAssertEqual(
        Self.hoveredLinks(on.reading).first, true,
        "premise: \(name)'s reading with the pointer over its first link must read that link"
          + " hovered, or it judges the page the pointer left alone; its links read"
          + " \(Self.hoveredLinks(on.reading))", file: file, line: line)
      assertNoLine(name, on.metrics, file: file, line: line)
    }
  }

  /// Runs wolf-core's swap check on the `paragraphs` fixture's loaded page, with the style of the
  /// theme the stylesheet fixture `theme` names put in first when `theme` is not `nil`, prints its
  /// reading, and asserts that `wolf_ffi_swap_check` answers no line for it.
  private func assertSwapCheck(
    theme: String?, file: StaticString = #filePath, line: UInt = #line
  ) {
    guard let fixture = loadedFixture("paragraphs", file: file, line: line) else { return }
    defer { fixture.shutdown() }
    if let theme {
      guard fixture.putFixtureStyle(theme, file: file, line: line) else { return }
    }
    guard
      let reading = fixture.evaluateInPage(
        wolf_ffi_swap_script().toString(), file: file, line: line)
    else { return }
    let lines = wolf_ffi_swap_check(reading).map { $0.as_str().toString() }
    let name = theme ?? "traditional"
    print("PreviewStylesheetDomTests swap readings in \(name): \(reading)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's swaps in \(name)'s style break the swap check,"
        + " specs/markdown-stylesheet.md#selector-cost. Each line gives each body's least swap"
        + " time against the bound, or why no ratio reads:\n" + lines.joined(separator: "\n"),
      file: file, line: line)
  }

  /// Runs the script of wolf-core's call check `name` on the `paragraphs` fixture's loaded page,
  /// under the bound `timeout`, prints its reading, and asserts that `wolf_ffi_calls_check`
  /// answers no line for it.
  private func assertCallCheck(
    _ name: String, timeout: TimeInterval = PreviewViewFixture.pageTimeout,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    let script = wolf_ffi_calls_script(name).toString()
    guard !script.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_calls_script(\"\(name)\") answered nothing, so no call check is named"
          + " so", file: file, line: line)
      return
    }
    guard let fixture = loadedFixture("paragraphs", file: file, line: line) else { return }
    defer { fixture.shutdown() }
    guard
      let reading = fixture.evaluateInPage(script, timeout: timeout, file: file, line: line)
    else { return }
    let lines = wolf_ffi_calls_check(name, reading).map { $0.as_str().toString() }
    print("PreviewStylesheetDomTests calls \(name) readings: \(reading)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page logic breaks the call check \(name), specs/edit-in-place-page.md#active-range"
        + " or #the-patch. Each line names a call, a swap or a patch past its bound, a case the"
        + " patch left otherwise than the swap, or why the check judged nothing:\n"
        + lines.joined(separator: "\n"), file: file, line: line)
  }

  /// What D20 runs after `ACTIVE_RANGE_SCRIPT`, as wolf-gnome's DG12 runs it: `metrics()` once the
  /// faces have loaded; the computed font size and line height of the body and of the first
  /// paragraph, and the code face's advance at each size, read by a span of that size in a code
  /// block in a holder of no class among the body's children; `metrics()` after a `present()` of
  /// that paragraph with no cursor, under a root `letter-spacing` of 2px, the cell of a
  /// presentation of the same range drawn whole under it, and once the property is gone.
  private static let cellScript = """
    const W = window.__wolfInPlace;
    W.metrics();
    await document.fonts.ready;
    const m1 = W.metrics();
    const p = document.querySelector('p[data-wolf-unit]');
    const advanceAt = (size) => {
      const holder = document.createElement('div');
      holder.setAttribute('style', 'position: absolute; top: 0; left: 0; width: 0; height: 0; ' +
        'overflow: hidden');
      const pre = document.createElement('pre');
      const code = document.createElement('code');
      const span = document.createElement('span');
      span.style.setProperty('font-size', size);
      span.textContent = '0'.repeat(100);
      code.appendChild(span);
      pre.appendChild(code);
      holder.appendChild(pre);
      document.body.appendChild(holder);
      const advance = span.getBoundingClientRect().width / 100;
      holder.remove();
      return advance;
    };
    const body = getComputedStyle(document.body);
    const block = getComputedStyle(p);
    const bodySize = body.fontSize;
    const blockSize = block.fontSize;
    const bodyLine = parseFloat(body.lineHeight);
    const blockLine = parseFloat(block.lineHeight);
    const bodyAdvance = advanceAt(bodySize);
    const blockAdvance = advanceAt(blockSize);
    const [first, last] = p.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
    const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
      bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
    const presentation = (rows, whole) => ({
      frame: { version: 1, first, last, rows, anchor: 0, act: 1,
        scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole,
        land: { seq: 0, row: null } },
      lines: Array.from({ length: rows }, (_, k) => [run('row ' + k)]),
      cursor: null,
      focused: true,
    });
    W.present(presentation(2, false), window.scrollY);
    const m2 = W.metrics();
    document.documentElement.style.setProperty('letter-spacing', '2px');
    const m3 = W.metrics();
    W.present(presentation(12, true), window.scrollY);
    const whole = W.cell(0, 0);
    document.documentElement.style.removeProperty('letter-spacing');
    const m4 = W.metrics();
    return JSON.stringify({ m1, m2, m3, whole, m4, bodySize, blockSize, bodyLine, blockLine,
      bodyAdvance, blockAdvance });
    """

  /// What D32 runs after `ACTIVE_RANGE_SCRIPT`, as wolf-gnome's DG17 runs it, with `cells` the
  /// root-style declarations of the editor's cells: the page's `--wolf-baseline` and `metrics()`
  /// once the faces have loaded; once the root carries `cells`, `metrics()`, the body's computed
  /// font size and the code face's advance at it, read by a span of that size in a code block in
  /// a holder of no class among the body's children; and `metrics()` once they are gone.
  private static let manuscriptCellScript = """
    const W = window.__wolfInPlace;
    W.metrics();
    await document.fonts.ready;
    const baseline =
      parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
    const m1 = W.metrics();
    const root = document.documentElement.style;
    const declared = cells.split(';').map((d) => d.split(':'));
    for (const [name, value] of declared) {
      root.setProperty(name, value);
    }
    const m2 = W.metrics();
    const holder = document.createElement('div');
    holder.setAttribute('style', 'position: absolute; top: 0; left: 0; width: 0; height: 0; ' +
      'overflow: hidden');
    const pre = document.createElement('pre');
    const code = document.createElement('code');
    const span = document.createElement('span');
    const size = getComputedStyle(document.body).fontSize;
    span.style.setProperty('font-size', size);
    span.textContent = '0'.repeat(100);
    code.appendChild(span);
    pre.appendChild(code);
    holder.appendChild(pre);
    document.body.appendChild(holder);
    const advance = span.getBoundingClientRect().width / 100;
    holder.remove();
    for (const [name] of declared) {
      root.removeProperty(name);
    }
    const m3 = W.metrics();
    return JSON.stringify({ baseline, m1, m2, size, advance, m3 });
    """

  /// What D21 runs between `ACTIVE_RANGE_SCRIPT` and `MEASURE_SCRIPT`, as wolf-gnome's DG10 runs
  /// it: `metrics()` once, and in place of the metrics `{"probePremise": why}` when no
  /// `pre > code` stands in the key's span after it, or when the body's height changed across it.
  private static let probePrefix = """
    const probeHeightBefore = document.body.getBoundingClientRect().height;
    window.__wolfInPlace.metrics();
    await document.fonts.ready;
    const probeHeightAfter = document.body.getBoundingClientRect().height;
    if (document.body.firstChild.querySelector('pre > code') === null) {
      return JSON.stringify({ probePremise: "no `pre > code` stands in the key's span after " +
        "metrics(), so the cell's probe is not in place" });
    }
    if (probeHeightAfter !== probeHeightBefore) {
      return JSON.stringify({ probePremise: 'the body is ' + probeHeightAfter + ' px tall with ' +
        "the cell's probe in place, against " + probeHeightBefore + ' px before metrics()' });
    }

    """

  /// Runs the script of wolf-core's parts check `name` on the `paragraphs` fixture's loaded page,
  /// prints its reading, and asserts that `wolf_ffi_parts_check` answers no line for it.
  private func assertPartsCheck(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let script = wolf_ffi_parts_script(name).toString()
    guard !script.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_parts_script(\"\(name)\") answered nothing, so no parts check is"
          + " named so", file: file, line: line)
      return
    }
    guard let fixture = loadedFixture("paragraphs", file: file, line: line) else { return }
    defer { fixture.shutdown() }
    guard let reading = fixture.evaluateInPage(script, file: file, line: line) else { return }
    let lines = wolf_ffi_parts_check(name, reading).map { $0.as_str().toString() }
    print("PreviewStylesheetDomTests parts \(name) readings: \(reading.prefix(2000))")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page breaks the parts' \(name) check, specs/markdown-stylesheet.md#parts. Each"
        + " line names a source whose tree differs, a box or a height that moved, or a cost past"
        + " its fraction, or why the check judged nothing:\n" + lines.joined(separator: "\n"),
      file: file, line: line)
  }

  /// The script `measure(_:)` runs on a page: wolf-core's `ACTIVE_RANGE_SCRIPT`, which
  /// installs the active range's page logic and activates nothing, then `MEASURE_SCRIPT`.
  private static var measureScript: String {
    wolf_ffi_active_range_script().toString() + "\n" + wolf_ffi_dom_measure_script().toString()
  }

  /// Previews the stylesheet fixture `name` alone in a pane, over `initLua` when given, and waits
  /// for its page; `nil`, with the test failed, when either does not happen. The caller shuts the
  /// fixture down.
  private func loadedFixture(
    _ name: String, initLua: String? = nil, file: StaticString = #filePath, line: UInt = #line
  ) -> PreviewViewFixture? {
    let source = wolf_ffi_dom_fixture(name).toString()
    guard !source.isEmpty,
      let fixture = PreviewViewFixture(
        initLua: initLua, split: false, source: source, file: file, line: line)
    else {
      if source.isEmpty {
        XCTFail(
          "premise: wolf_ffi_dom_fixture(\"\(name)\") answered nothing", file: file, line: line)
      }
      return nil
    }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// `MEASURE_SCRIPT`'s reading of `fixture`'s loaded page, as the script answered it and
  /// decoded; `nil`, with the test failed, when the script does not answer JSON.
  private func measure(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> (metrics: String, reading: [String: Any])? {
    guard
      let metrics = fixture.evaluateInPage(
        Self.measureScript, file: file, line: line)
    else { return nil }
    guard
      let reading = (try? JSONSerialization.jsonObject(with: Data(metrics.utf8)))
        as? [String: Any]
    else {
      XCTFail(
        "premise: the reading is no JSON object: \(metrics.prefix(500))", file: file, line: line)
      return nil
    }
    return (metrics, reading)
  }

  /// Waits for the container to put a `--wolf-` colour property on `fixture`'s page root, then
  /// takes every one off, as the page is before Neovim reports a colour; false, with the test
  /// failed, when there is none to take off.
  private func takeColoursOff(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    guard
      fixture.base.wake(until: {
        (fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? "")
          .contains("--wolf-")
      })
    else {
      XCTFail(
        "premise: the preview's root style never carried a colour property to take off, so this"
          + " reading would be the page the container loaded", file: file, line: line)
      return false
    }
    guard
      let removed = fixture.evaluateInPage(
        """
        const root = document.documentElement;
        const declarations = (root.getAttribute('style') ?? '').split(';');
        const kept = declarations.filter((d) => !d.trim().startsWith('--wolf-'));
        root.setAttribute('style', kept.join(';'));
        return String(declarations.length - kept.length);
        """, file: file, line: line)
    else { return false }
    guard (Int(removed) ?? 0) > 0 else {
      XCTFail(
        "premise: the page's root carried no --wolf- declaration to take off (\(removed)), so"
          + " this reading would be the page the container loaded", file: file, line: line)
      return false
    }
    return true
  }

  /// Asserts that `wolf_ffi_dom_check` answers no line for the fixture `name` and `metrics`.
  private func assertNoLine(
    _ name: String, _ metrics: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let lines = wolf_ffi_dom_check(name, metrics).map { $0.as_str().toString() }
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page of \(name).markdown breaks the stylesheet's rules. Each line is a rule's"
        + " anchor, the element or block and what it read against what the rule wants, or why the"
        + " check judged nothing:\n\(lines.joined(separator: "\n"))", file: file, line: line)
  }

  /// The declarations of `wanted` that `style`, `;`-separated, does not hold.
  private static func missing(_ wanted: [String], from style: String) -> [String] {
    let declared = Set(style.split(separator: ";").map(String.init))
    return wanted.filter { !declared.contains($0) }
  }

  /// Previews the stylesheet fixture `name` alone in a pane, measures its loaded page and
  /// asserts that the check answers no line. `prefix` runs between `ACTIVE_RANGE_SCRIPT` and
  /// `MEASURE_SCRIPT`; when it answers `{"probePremise": why}` in place of the metrics, that `why`
  /// fails the fixture.
  private func assertFixtureHolds(
    _ name: String, prefix: String = "", file: StaticString = #filePath, line: UInt = #line
  ) {
    let source = wolf_ffi_dom_fixture(name).toString()
    guard !source.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture(\"\(name)\") answered nothing, so the bridge compiles in"
          + " no stylesheet fixture by that name", file: file, line: line)
      return
    }
    guard let fixture = PreviewViewFixture(split: false, source: source, file: file, line: line)
    else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(file: file, line: line),
      fixture.putFixtureStyle(name, file: file, line: line),
      let metrics = fixture.evaluateInPage(
        wolf_ffi_active_range_script().toString() + "\n" + prefix
          + wolf_ffi_dom_measure_script().toString(), file: file, line: line)
    else { return }

    let reading =
      (try? JSONSerialization.jsonObject(with: Data(metrics.utf8))) as? [String: Any] ?? [:]
    if let why = reading["probePremise"] as? String {
      XCTFail("\(name).markdown: premise: \(why)", file: file, line: line)
      return
    }
    let blocks = reading["blocks"] as? [[String: Any]] ?? []

    let lines = wolf_ffi_dom_check(name, metrics).map { $0.as_str().toString() }
    let body = reading["body"] as? [String: Any] ?? [:]
    let used = (reading["used"] as? [[String: Any]] ?? []).map {
      "\($0["family"] as? String ?? "?") \($0["style"] as? String ?? "?")"
    }
    print(
      "PreviewStylesheetDomTests \(name) readings: \(blocks.count) block(s); body background"
        + " \(body["background"] ?? "?"), colour \(body["color"] ?? "?"); used faces \(used);"
        + " \(lines.count) line(s)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's layout of \(name).markdown in the preview breaks the stylesheet's rules. Each"
        + " line is a rule's anchor, the block and what it read against what the rule wants, or"
        + " why the check judged nothing:\n\(lines.joined(separator: "\n"))", file: file,
      line: line)
  }
}
