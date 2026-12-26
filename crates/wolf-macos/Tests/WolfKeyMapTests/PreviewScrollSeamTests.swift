// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import JavaScriptCore
import XCTest

@testable import WolfKeyMap

final class PreviewScrollSeamTests: XCTestCase {

  /// The exact textual form the seam must interpolate a `Double` tuning constant or
  /// coordinate into the generated JS as (`String(format: "%.2f", v)`,
  /// no locale argument => non-localized => always a `.` decimal separator).
  private func jsDouble(_ v: Double) -> String {
    String(format: "%.2f", v)
  }

  /// A viewport height tall enough that the 15% fraction (not the 48px floor and not
  /// the 35% cap) decides the edge threshold, so the follow-decision tests exercise
  /// the interesting branch.
  private let tallViewport: Double = 1000

  // MARK: - captureDecision fixtures

  /// The source buffer a preview window was already showing.
  private let sourceBufnr: Int64 = 7
  /// A DIFFERENT source buffer — what a cross-file link navigation binds the same
  /// preview window to.
  private let otherBufnr: Int64 = 9

  /// A known cursor, deliberately with a column past one marker stride so the
  /// carried-through assertion cannot be satisfied by a zero-valued default.
  private let knownCursor = PreviewScrollSeam.CursorPos(line: 12, col: 250)

  /// Exactly what the new document's `.atDocumentStart` seeding `post()` pushes:
  /// `__wolfLine` is still 0, so `resolve` returns null and `window.scrollY` is 0.
  /// This value must NEVER be allowed to overwrite an in-flight restore.
  private let seedState = PreviewScrollSeam.ScrollState(anchorTop: nil, scrollY: 0)

  /// A real, live scroll state: the cursor's anchor resolved 320px down a viewport
  /// that is itself scrolled 1500px into the document.
  private let liveState = PreviewScrollSeam.ScrollState(anchorTop: 320, scrollY: 1500)

  /// A restore already captured by an earlier reload and not yet consumed by
  /// `previewDidFinishLoad`. Deliberately carries values that appear NOWHERE else,
  /// so a test can tell "the pending one survived" from "a new one was built".
  private let inFlightRestore = PreviewScrollSeam.RestoreRequest(
    cursor: PreviewScrollSeam.CursorPos(line: 4, col: 0),
    targetY: 777,
    fallbackScrollY: 888)

  /// The `(sourceBufnr, bodyVersion, theme)` a preview window's web view was last loaded at.
  private func load(
    bufnr: Int64, version: UInt64, theme: String = "traditional"
  ) -> PreviewSeam.PreviewLoad {
    PreviewSeam.PreviewLoad(sourceBufnr: bufnr, bodyVersion: version, theme: theme)
  }

  /// The `RestoreRequest` inside a `.capture`, or `nil` (with a failure) otherwise.
  private func captured(
    _ decision: PreviewScrollSeam.CaptureDecision,
    file: StaticString = #filePath,
    line: UInt = #line
  ) -> PreviewScrollSeam.RestoreRequest? {
    guard case .capture(let request) = decision else {
      XCTFail("expected a .capture decision, got \(decision)", file: file, line: line)
      return nil
    }
    return request
  }

  // MARK: - the tuning constants are the documented values

  func testTuningConstantsAreTheDocumentedValues() {
    XCTAssertEqual(
      PreviewScrollSeam.minEdgeThreshold, 48, accuracy: 1e-9,
      "the 48px floor is two rows of base.css's 24px baseline grid")
    XCTAssertEqual(
      PreviewScrollSeam.edgeThresholdFraction, 0.15, accuracy: 1e-9,
      "the comfort band is 15% of the viewport height")
    XCTAssertEqual(
      PreviewScrollSeam.maxEdgeThresholdFraction, 0.35, accuracy: 1e-9,
      "the 35% cap keeps a SHORT pane from having no comfort band at all")
    XCTAssertEqual(
      PreviewScrollSeam.restPositionFraction, 0.33, accuracy: 1e-9,
      "a required scroll lands the anchor one third down (biased ABOVE center)")
    XCTAssertEqual(
      PreviewScrollSeam.maxAnchorScanLines, 200,
      "the nearest-preceding-line scan is bounded at 200 steps")
  }

  // MARK: - the marker stride is core's, read across the bridge

  func testTheMarkerStrideIsCores() {
    let cores = UInt32(wolf_ffi_marker_column_stride())
    XCTAssertEqual(
      PreviewScrollSeam.markerColumnStride, cores,
      "markerColumnStride must be wolf_core::markdown::MARKER_COLUMN_STRIDE as the bridge reports "
        + "it, \(cores); another value rounds a cursor column to a marker core never emits")
  }

  // MARK: - the patch rule is core's, read across the bridge

  /// `stateScriptJS` holds core's `PREVIEW_PATCH_JS` verbatim, the rule wolf-gnome's
  /// `preview_patch_script` embeds too, so a rule of the script's own, which could drift from
  /// core's, fails here.
  func testStateScriptJSCarriesCoresPatchRule() {
    let rule = wolf_ffi_preview_patch_js().toString()
    XCTAssertTrue(
      rule.contains("var patch = function"),
      "premise: the bridge's patch rule must declare `patch`; an empty one is the bridge's"
        + " neutral value, which every script holds: \(rule)")
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertTrue(
      js.contains(rule),
      "stateScriptJS must hold core's patch rule verbatim, so __wolfUpdate patches by the rule"
        + " wolf-gnome embeds; a copy of its own can drift from it: \(js)")
  }

  // MARK: - anchorColumn rounds DOWN to a multiple of the marker stride

  func testAnchorColumnRoundsDownToStride() {
    let cases: [(UInt32, UInt32)] = [
      (0, 0), (1, 0), (99, 0),
      (100, 100), (101, 100), (199, 100),
      (200, 200), (250, 200),
    ]
    for (input, expected) in cases {
      XCTAssertEqual(
        PreviewScrollSeam.anchorColumn(input), expected,
        "column \(input) must round DOWN to the marker multiple \(expected)")
    }
  }

  // MARK: - anchorIds: a column inside the first stride yields ONE id (deduped)

  func testAnchorIdsColumnZeroYieldsSingleId() {
    XCTAssertEqual(
      PreviewScrollSeam.anchorIds(line: 7, col: 0), ["wl-7-0"],
      "column 0 rounds to 0, so the exact-column id IS the line id — never emitted twice")
  }

  func testAnchorIdsSubStrideColumnYieldsSingleId() {
    XCTAssertEqual(
      PreviewScrollSeam.anchorIds(line: 7, col: 99), ["wl-7-0"],
      "a column below the stride rounds to 0, so the two candidates dedupe to one")
  }

  // MARK: - anchorIds: exact-column id FIRST, then the line-0 fallback

  func testAnchorIdsOrdersExactColumnBeforeLineFallback() {
    XCTAssertEqual(
      PreviewScrollSeam.anchorIds(line: 7, col: 250), ["wl-7-200", "wl-7-0"],
      "the rounded exact-column anchor is preferred, with the line's col-0 marker next")
    XCTAssertEqual(
      PreviewScrollSeam.anchorIds(line: 7, col: 100), ["wl-7-100", "wl-7-0"],
      "a column exactly ON a stride boundary still falls back to the line's col-0 marker")
  }

  // MARK: - anchorIds: an UNKNOWN cursor (line 0) yields no candidates at all

  func testAnchorIdsUnknownLineYieldsNoCandidates() {
    XCTAssertEqual(
      PreviewScrollSeam.anchorIds(line: 0, col: 5), [String](),
      "line 0 means the cursor was never reported — there is nothing to scroll to")
  }

  // MARK: - CursorPos.isKnown gates on a 1-based line

  func testCursorPosIsKnown() {
    XCTAssertFalse(
      PreviewScrollSeam.CursorPos(line: 0, col: 0).isKnown,
      "line 0 is the `cursor unknown` sentinel (no wolf_markdown_cursor yet, or no editor "
        + "pane shows the source)")
    XCTAssertFalse(
      PreviewScrollSeam.CursorPos(line: 0, col: 250).isKnown,
      "a non-zero column cannot rescue an unknown line")
    XCTAssertTrue(
      PreviewScrollSeam.CursorPos(line: 1, col: 0).isKnown,
      "line 1 is the FIRST real line (the marker scheme's L is 1-based)")
  }

  // MARK: - edgeThreshold: the fraction wins on a tall pane

  func testEdgeThresholdFractionWinsOnTallViewport() {
    XCTAssertEqual(
      PreviewScrollSeam.edgeThreshold(viewportHeight: 1000), 150, accuracy: 1e-9,
      "1000 * 0.15 = 150 is above the 48px floor and below the 350 cap")
  }

  // MARK: - edgeThreshold: the 48px floor wins on a mid-height pane

  func testEdgeThresholdFloorWinsOnMidViewport() {
    XCTAssertEqual(
      PreviewScrollSeam.edgeThreshold(viewportHeight: 200), 48, accuracy: 1e-9,
      "200 * 0.15 = 30 is below the 48px floor, and 48 is below the 70 cap")
  }

  // MARK: - edgeThreshold: the 35% cap wins on a SHORT pane

  func testEdgeThresholdCapWinsOnShortViewport() {
    XCTAssertEqual(
      PreviewScrollSeam.edgeThreshold(viewportHeight: 100), 35, accuracy: 1e-9,
      "on a 100px pane the 48px floor would leave a 4px comfort band, so the 35% cap wins")
  }

  // MARK: - edgeThreshold: a zero-height viewport yields zero

  func testEdgeThresholdZeroViewport() {
    XCTAssertEqual(
      PreviewScrollSeam.edgeThreshold(viewportHeight: 0), 0, accuracy: 1e-9,
      "a zero-height viewport has no comfort band (the cap is 0 and the result floors at 0)")
  }

  // MARK: - edgeThreshold invariant: 0 <= t <= vh * maxEdgeThresholdFraction

  func testEdgeThresholdStaysWithinTheCapForASpreadOfHeights() {
    for vh: Double in [0, 1, 50, 100, 137, 200, 480, 1000, 2400] {
      let t = PreviewScrollSeam.edgeThreshold(viewportHeight: vh)
      XCTAssertGreaterThanOrEqual(t, 0, "the threshold must never be negative (vh=\(vh))")
      XCTAssertLessThanOrEqual(
        t, vh * PreviewScrollSeam.maxEdgeThresholdFraction + 1e-9,
        "the threshold must never exceed the \(PreviewScrollSeam.maxEdgeThresholdFraction) "
          + "cap (vh=\(vh))")
    }
  }

  // MARK: - followDecision: an anchor comfortably mid-viewport does NOT scroll

  func testFollowDecisionStaysWhenAnchorIsMidViewport() {
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: 500, viewportHeight: tallViewport), .stay,
      "an anchor in the comfort band must NOT scroll — otherwise the preview twitches "
        + "on every keystroke")
  }

  // MARK: - followDecision: an anchor ABOVE the viewport scrolls to the rest position

  func testFollowDecisionScrollsWhenAnchorIsAboveTheViewport() {
    let expected = tallViewport * PreviewScrollSeam.restPositionFraction
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: -50, viewportHeight: tallViewport),
      .scroll(toViewportY: expected),
      "an off-screen-above anchor scrolls back so it lands one third down")
  }

  // MARK: - followDecision: an anchor BELOW the viewport scrolls to the rest position

  func testFollowDecisionScrollsWhenAnchorIsBelowTheViewport() {
    let expected = tallViewport * PreviewScrollSeam.restPositionFraction
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: 1200, viewportHeight: tallViewport),
      .scroll(toViewportY: expected),
      "an off-screen-below anchor scrolls so it lands one third down")
  }

  // MARK: - followDecision: the boundaries are INCLUSIVE (pins the convention)

  func testFollowDecisionBoundariesAreInclusive() {
    let t = PreviewScrollSeam.edgeThreshold(viewportHeight: tallViewport)
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: t, viewportHeight: tallViewport), .stay,
      "an anchor sitting EXACTLY on the top threshold is inside the band (inclusive)")
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: tallViewport - t, viewportHeight: tallViewport),
      .stay,
      "an anchor sitting EXACTLY on the bottom threshold is inside the band (inclusive)")
  }

  // MARK: - followDecision: just OUTSIDE the top threshold scrolls

  func testFollowDecisionJustAboveTheTopThresholdScrolls() {
    let t = PreviewScrollSeam.edgeThreshold(viewportHeight: tallViewport)
    let expected = tallViewport * PreviewScrollSeam.restPositionFraction
    XCTAssertEqual(
      PreviewScrollSeam.followDecision(anchorTop: t - 1, viewportHeight: tallViewport),
      .scroll(toViewportY: expected),
      "one pixel past the top threshold leaves the comfort band and must scroll")
  }

  // MARK: - winsNeedingScroll: a first bind (no `applied` entry) is returned

  func testWinsNeedingScrollFirstBind() {
    let current: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: current, applied: [:])),
      Set<Int64>([10]),
      "a preview win with no applied cursor yet must be followed on first bind")
  }

  // MARK: - winsNeedingScroll: an unchanged cursor is NOT returned

  func testWinsNeedingScrollUnchangedCursorIsNoOp() {
    let same: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 100)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: same, applied: same)),
      Set<Int64>(),
      "an unchanged cursor must NOT re-evaluate JS (that is the anti-twitch gate)")
  }

  // MARK: - winsNeedingScroll: a changed LINE is returned

  func testWinsNeedingScrollChangedLine() {
    let applied: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    let current: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 4, col: 0)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: current, applied: applied)),
      Set<Int64>([10]),
      "moving to another hard line changes the anchor and must be followed")
  }

  // MARK: - winsNeedingScroll: a changed COLUMN on the SAME line is returned

  func testWinsNeedingScrollChangedColumnSameLine() {
    let applied: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    let current: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 250)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: current, applied: applied)),
      Set<Int64>([10]),
      "a column move can cross a marker stride, so the gate keys on (line, col)")
  }

  // MARK: - winsNeedingScroll: wins are judged independently

  func testWinsNeedingScrollJudgesWinsIndependently() {
    let applied: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0),
      11: PreviewScrollSeam.CursorPos(line: 9, col: 0),
    ]
    let current: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0),
      11: PreviewScrollSeam.CursorPos(line: 10, col: 0),
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: current, applied: applied)),
      Set<Int64>([11]),
      "only the win whose cursor changed is followed; the unchanged win is left alone")
  }

  // MARK: - winsNeedingScroll: a win present only in `applied` is never returned

  func testWinsNeedingScrollDroppedWinNotReturned() {
    let applied: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0),
      99: PreviewScrollSeam.CursorPos(line: 7, col: 0),
    ]
    let current: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: current, applied: applied)),
      Set<Int64>(),
      "only `current` is iterated; a closed preview win is never returned")
  }

  // MARK: - winsNeedingScroll: an empty `current` scrolls nothing

  func testWinsNeedingScrollEmptyCurrent() {
    let applied: [Int64: PreviewScrollSeam.CursorPos] = [
      10: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: [:], applied: applied)),
      Set<Int64>(),
      "no current previews means nothing to follow regardless of prior cursors")
  }

  // MARK: - THE design-question-6 regression guard: the two gates are independent

  func testCursorOnlyChangeDoesNotArmReload() {
    // Same window and (sourceBufnr, bodyVersion), moved cursor. `PreviewLoad` has no cursor fields,
    // so a cursor-only change cannot arm the HTML-reload coalescer, only the scroll one.
    let win: Int64 = 10
    let loads: [Int64: PreviewSeam.PreviewLoad] = [
      win: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: loads, loaded: loads)),
      Set<Int64>(),
      "a cursor move must NEVER trigger a full loadHTMLString reload (that is the "
        + "jump-to-top bug this feature exists to fix)")

    let appliedCursors: [Int64: PreviewScrollSeam.CursorPos] = [
      win: PreviewScrollSeam.CursorPos(line: 3, col: 0)
    ]
    let currentCursors: [Int64: PreviewScrollSeam.CursorPos] = [
      win: PreviewScrollSeam.CursorPos(line: 42, col: 0)
    ]
    XCTAssertEqual(
      Set(PreviewScrollSeam.winsNeedingScroll(current: currentCursors, applied: appliedCursors)),
      Set<Int64>([win]),
      "the same cursor move DOES arm the scroll gate — the two gates are independent")
  }

  // MARK: - a SOURCE SWITCH is a navigation, so the restore is DROPPED

  func testCaptureDecisionDropsWhenTheSourceBufferSwitched() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: otherBufnr, version: 5),
      cursor: PreviewScrollSeam.CursorPos(line: 0, col: 0),
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertEqual(
      decision, .drop,
      "a changed sourceBufnr means the window navigated to ANOTHER FILE, so the "
        + "previous file's scroll offset must not be restored into it — otherwise "
        + "clicking [appendix](appendix.md) from a guide.md scrolled to y=3000 opens "
        + "appendix.md 3000px into its middle")
  }

  /// The version is IRRELEVANT to rule 1: only the bufnr may decide a navigation.
  func testCaptureDecisionDropsOnASourceSwitchAtAnEqualVersion() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 2),
      currentLoad: load(bufnr: otherBufnr, version: 2),
      cursor: knownCursor,
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertEqual(
      decision, .drop,
      "a version-equal source switch is still a navigation")
  }

  // MARK: - rule 1 WINS over rule 2 (the ordering is load-bearing)

  func testCaptureDecisionSourceSwitchWinsOverAPendingRestore() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: otherBufnr, version: 6),
      cursor: knownCursor,
      cachedState: seedState,
      pendingRestore: inFlightRestore)
    XCTAssertEqual(
      decision, .drop,
      "the rules are ORDERED: a source switch must drop even when a restore is in "
        + "flight and the cache is the document-start seed. Keeping the pending "
        + "restore here would apply the OLD file's offset to the NEW file — exactly "
        + "what the source-switch reset prevents, reintroduced through rule 2")
  }

  // MARK: - a FIRST BIND is not a navigation

  func testCaptureDecisionFirstBindIsNotANavigation() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: nil,
      currentLoad: load(bufnr: sourceBufnr, version: 1),
      cursor: knownCursor,
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertNotEqual(
      decision, .drop,
      "rule 1 requires a PREVIOUS load to compare against; `previousLoad == nil` is a "
        + "first bind, not a switch away from something")
    XCTAssertEqual(
      captured(decision),
      PreviewScrollSeam.RestoreRequest(
        cursor: knownCursor, targetY: liveState.anchorTop, fallbackScrollY: liveState.scrollY),
      "a first bind with a real cached state captures it like any other reload")
  }

  // MARK: - the document-start SEED must not clobber an in-flight restore

  func testCaptureDecisionKeepsAnInFlightRestoreAgainstTheDocumentStartSeed() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: seedState,
      pendingRestore: inFlightRestore)
    XCTAssertEqual(
      decision, .keepPending,
      "reload N+1 can be armed before load N's didFinish arrives, and by then the new "
        + "document's atDocumentStart post() has already reset the cache to (nil, 0). "
        + "Capturing that seed would overwrite the GOOD pending restore with a "
        + "no-target one and the page would stay at the top — the original "
        + "jump-to-top bug, returned")
  }

  // MARK: - the seed with NOTHING in flight has nothing to protect

  func testCaptureDecisionCapturesTheSeedWhenNoRestoreIsInFlight() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: seedState,
      pendingRestore: nil)
    XCTAssertEqual(
      captured(decision),
      PreviewScrollSeam.RestoreRequest(cursor: knownCursor, targetY: nil, fallbackScrollY: 0),
      "rule 2 exists ONLY to protect an in-flight restore; with nothing pending the "
        + "seed is simply the current truth and is captured normally")
  }

  // MARK: - a REAL scroll position still overwrites an in-flight restore

  /// The boundary that stops the seed-clobber guard from OVER-applying. If `.keepPending` were
  /// returned for any non-nil `pendingRestore`, a preview whose `didFinish` was slow
  /// would freeze on the first captured offset and ignore every subsequent scroll.
  func testCaptureDecisionARealScrollPositionOverwritesAnInFlightRestore() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: liveState,
      pendingRestore: inFlightRestore)
    XCTAssertEqual(
      captured(decision),
      PreviewScrollSeam.RestoreRequest(
        cursor: knownCursor, targetY: liveState.anchorTop, fallbackScrollY: liveState.scrollY),
      "rule 2 keys on the cache being the SEED, not on a restore merely being in "
        + "flight: a live cache is fresher than the pending capture and must win, or "
        + "the restore would freeze at a stale offset")
    XCTAssertNotEqual(
      decision, .keepPending,
      "over-applying the seed-clobber guard to every pending restore would trade one "
        + "freeze for another")
  }

  // MARK: - the ordinary edit — same buffer, a later body

  func testCaptureDecisionCapturesAnOrdinaryEdit() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertEqual(
      captured(decision),
      PreviewScrollSeam.RestoreRequest(
        cursor: knownCursor, targetY: liveState.anchorTop, fallbackScrollY: liveState.scrollY),
      "a keystroke in the SAME buffer is the whole reason this feature exists: the "
        + "pre-reload anchor offset is captured so the edited region stays stationary")
  }

  // MARK: - a THEME CHANGE of one source is no navigation, so the scroll is kept (S3a)

  func testCaptureDecisionCapturesAThemeChangeOfOneSource() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5, theme: "traditional"),
      currentLoad: load(bufnr: sourceBufnr, version: 5, theme: "manuscript"),
      cursor: knownCursor,
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertEqual(
      captured(decision),
      PreviewScrollSeam.RestoreRequest(
        cursor: knownCursor, targetY: liveState.anchorTop, fallbackScrollY: liveState.scrollY),
      "a theme chosen for a pane reloads the same source, which must keep its place: the live"
        + " state is captured for the reload. `.drop` opens the page at its top, as a switch to"
        + " another file would")
  }

  // MARK: - no cached state yet — an empty request, never a crash

  func testCaptureDecisionWithNoCachedStateCapturesAnEmptyRequest() {
    // Reachable before the first post() and after a `.drop`. Pins only the `pendingRestore == nil`
    // half; the other is `testCaptureDecisionNilCacheWithAPendingRestoreKeepsIt`.
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: nil,
      pendingRestore: nil)
    guard let request = captured(decision) else { return }
    XCTAssertEqual(
      request,
      PreviewScrollSeam.RestoreRequest(cursor: knownCursor, targetY: nil, fallbackScrollY: 0),
      "with no cached state there is no anchor to aim at (targetY nil => the JS's "
        + "hasTarget flag is 0) and the raw scrollY fallback is 0")
    XCTAssertNil(
      request.targetY,
      "an absent cache must NOT be papered over with a 0 target — a 0 target would "
        + "pin the anchor to the very top of the viewport")
  }

  // MARK: - a nil cache must not clobber an in-flight restore

  /// The second sub-case of rule 2, and a reachable one.
  ///
  /// A `nil` `cachedState` carries NO information about scroll position — exactly
  /// like the document-start seed — so it must not overwrite a good in-flight
  /// restore either. Under a rule 2 that keyed LITERALLY on the seed shape
  /// (`anchorTop == nil && scrollY == 0`), a `nil` state is not the seed, so this
  /// combination would fall through to rule 3 and `.capture` an empty request,
  /// defeating the seed-clobber guard (the page would sit at the top with
  /// `hasTarget == 0`).
  ///
  /// It is REACHABLE in production, and precisely BECAUSE of the `.drop` branch this
  /// same feature added: `.drop` nils `previewScrollStates[win]`, so every reload for
  /// that window until the new document's first `post()` arrives sees a `nil` cache —
  /// while the first of those reloads has already installed its own capture as
  /// `pendingPreviewRestores[win]`. The very next reload in that window (the
  /// coalescer serializes to one per ~33ms, and does NOT wait for `didFinish`) hits
  /// `cachedState == nil` together with a non-nil `pendingRestore`.
  func testCaptureDecisionNilCacheWithAPendingRestoreKeepsIt() {
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: knownCursor,
      cachedState: nil,
      pendingRestore: inFlightRestore)
    XCTAssertEqual(
      decision, .keepPending,
      "a nil cache carries no position at all, so it must be treated exactly like the "
        + "document-start seed: the in-flight restore is the better capture and must "
        + "survive. Capturing here would replace it with a target-less request and "
        + "the preview would jump to the top, through the door `.drop` opened. "
        + "Do NOT `simplify` rule 2 back to the literal seed check")
  }

  // MARK: - the built request carries the PASSED cursor through unchanged

  func testCaptureDecisionCarriesTheCursorThrough() {
    let cursor = PreviewScrollSeam.CursorPos(line: 4321, col: 199)
    let decision = PreviewScrollSeam.captureDecision(
      previousLoad: load(bufnr: sourceBufnr, version: 5),
      currentLoad: load(bufnr: sourceBufnr, version: 6),
      cursor: cursor,
      cachedState: liveState,
      pendingRestore: nil)
    XCTAssertEqual(
      captured(decision)?.cursor, cursor,
      "the capture must carry the cursor VERBATIM — restoreJS passes the raw column "
        + "on to the JS, which does its own rounding to a marker stride, so any "
        + "rounding or defaulting here would silently disagree with the page")
  }

  // MARK: - the seed needs BOTH conditions, not either one

  func testCaptureDecisionSeedRequiresBothAnUnresolvedAnchorAndZeroScrollY() {
    // An unresolvable anchor partway down a scrolled document: the cursor's line was
    // deleted, but scrollY 1500 is a REAL user-visible position worth restoring.
    let unresolvedButScrolled = PreviewScrollSeam.ScrollState(anchorTop: nil, scrollY: 1500)
    XCTAssertEqual(
      captured(
        PreviewScrollSeam.captureDecision(
          previousLoad: load(bufnr: sourceBufnr, version: 5),
          currentLoad: load(bufnr: sourceBufnr, version: 6),
          cursor: knownCursor,
          cachedState: unresolvedButScrolled,
          pendingRestore: inFlightRestore)),
      PreviewScrollSeam.RestoreRequest(cursor: knownCursor, targetY: nil, fallbackScrollY: 1500),
      "anchorTop == nil ALONE is not the document-start seed — a non-zero scrollY "
        + "proves the page really is scrolled, so this must still be captured")

    // The mirror case: an anchor resolved at the very top of an unscrolled document.
    let resolvedAtTop = PreviewScrollSeam.ScrollState(anchorTop: 0, scrollY: 0)
    XCTAssertEqual(
      captured(
        PreviewScrollSeam.captureDecision(
          previousLoad: load(bufnr: sourceBufnr, version: 5),
          currentLoad: load(bufnr: sourceBufnr, version: 6),
          cursor: knownCursor,
          cachedState: resolvedAtTop,
          pendingRestore: inFlightRestore)),
      PreviewScrollSeam.RestoreRequest(cursor: knownCursor, targetY: 0, fallbackScrollY: 0),
      "scrollY == 0 ALONE is not the seed either — the seed post() cannot resolve an "
        + "anchor at all (__wolfLine is still 0), so a NON-nil anchorTop proves the "
        + "state came from a real follow or scroll event")
  }

  // MARK: - arrives: a first load or a source switch, unless a fragment waits

  /// T15's table on `PreviewScrollSeam.arrives`, as `pane_views.rs`'s
  /// `a_load_arrives_on_a_first_load_or_a_source_switch` runs it on wolf-gnome.
  func testArrivesOnAFirstLoadOrASourceSwitch() {
    let current = load(bufnr: sourceBufnr, version: 3)
    let rows:
      [(row: Int, previous: PreviewSeam.PreviewLoad?, fragment: Bool, want: Bool, why: String)] = [
        (1, nil, false, true, "a first load is an arrival"),
        (
          2, load(bufnr: sourceBufnr, version: 4), false, false,
          "another body of the same source is no arrival, so an edit's reload keeps the page"
        ),
        (
          3, load(bufnr: otherBufnr, version: 3), false, true,
          "a switch from another source is an arrival"
        ),
        (
          4, nil, true, false,
          "a first load with a fragment waiting is no arrival: the fragment wins"
        ),
        (
          5, load(bufnr: otherBufnr, version: 3), true, false,
          "a source switch with a fragment waiting is no arrival: the fragment wins"
        ),
        (
          6, load(bufnr: sourceBufnr, version: 3, theme: "modern"), false, false,
          "the same source in another theme is no arrival, so a theme change keeps the page's place"
        ),
      ]
    for row in rows {
      let got = PreviewScrollSeam.arrives(
        previousLoad: row.previous, currentLoad: current, hasPendingFragment: row.fragment)
      XCTAssertEqual(
        got, row.want,
        "row \(row.row): arrives(previous \(String(describing: row.previous)), current "
          + "\(current), fragment \(row.fragment)) is \(got), want \(row.want): \(row.why)")
    }
  }

  // MARK: - the state handler name is distinct from the click-focus handler name

  func testStateHandlerNameIsDistinct() {
    XCTAssertEqual(
      PreviewScrollSeam.stateHandlerName, "wolfPreviewScroll",
      "the scroll-state message handler must be named `wolfPreviewScroll`")
    XCTAssertNotEqual(
      PreviewScrollSeam.stateHandlerName, PreviewSeam.clickFocusHandlerName,
      "both handlers are registered on the SAME WKUserContentController, so their "
        + "names must differ")
  }

  // MARK: - followJS calls __wolfFollow with the raw (line, col) scalars

  func testFollowJSShape() {
    let js = PreviewScrollSeam.followJS(line: 7, col: 200)
    XCTAssertTrue(
      js.contains("__wolfFollow"),
      "the follow JS must call the injected `__wolfFollow` entry point: \(js)")
    XCTAssertTrue(
      js.contains("(7,200)"),
      "the follow JS must pass the RAW 1-based line and 0-based CHARACTER column as "
        + "two bare integers with no spaces: \(js)")
    XCTAssertFalse(
      js.contains("7.00"),
      "line/col are UInt32 and must NOT be rendered through the Double formatter: \(js)")
  }

  // MARK: - followJS is a no-op guard when the script has not been injected

  func testFollowJSGuardsOnTheEntryPointExisting() {
    let js = PreviewScrollSeam.followJS(line: 1, col: 0)
    XCTAssertTrue(
      js.contains("&&"),
      "the follow JS must short-circuit when `window.__wolfFollow` is absent (a web "
        + "view whose document-start script has not run yet): \(js)")
  }

  // MARK: - restoreJS with a target carries the target and the hasTarget flag 1

  func testRestoreJSWithTargetCarriesTargetAndFlag() {
    let request = PreviewScrollSeam.RestoreRequest(
      cursor: PreviewScrollSeam.CursorPos(line: 12, col: 250),
      targetY: 123.5,
      fallbackScrollY: 40)
    let js = PreviewScrollSeam.restoreJS(request)
    XCTAssertTrue(
      js.contains("__wolfRestore"),
      "the restore JS must call the injected `__wolfRestore` entry point: \(js)")
    XCTAssertTrue(
      js.contains("12"),
      "the restore JS must carry the cursor LINE: \(js)")
    XCTAssertTrue(
      js.contains("250"),
      "the restore JS must carry the RAW cursor column (the JS rounds it down): \(js)")
    XCTAssertTrue(
      js.contains("123.50"),
      "the captured pre-reload anchor offset must be interpolated as %.2f: \(js)")
    XCTAssertTrue(
      js.contains(",1)"),
      "a present targetY must set the trailing hasTarget flag to 1: \(js)")
    XCTAssertFalse(
      js.contains(",0)"),
      "a present targetY must NOT emit the no-target flag: \(js)")
  }

  // MARK: - restoreJS with NO target still emits a call, with the flag 0

  func testRestoreJSWithoutTargetStillEmitsACallWithFlagZero() {
    let request = PreviewScrollSeam.RestoreRequest(
      cursor: PreviewScrollSeam.CursorPos(line: 12, col: 0),
      targetY: nil,
      fallbackScrollY: 55)
    let js = PreviewScrollSeam.restoreJS(request)
    XCTAssertTrue(
      js.contains("__wolfRestore"),
      "an unresolved anchor must STILL emit a restore call (the raw scrollY fallback "
        + "is the whole point): \(js)")
    XCTAssertTrue(
      js.contains(jsDouble(55)),
      "the restore JS must carry the fallback window.scrollY: \(js)")
    XCTAssertTrue(
      js.contains(",0)"),
      "an absent targetY must set the trailing hasTarget flag to 0: \(js)")
    XCTAssertFalse(
      js.contains(",1)"),
      "an absent targetY must NOT emit the has-target flag: \(js)")
  }

  // MARK: - restoreJS re-applies late, guarded by the user-scroll flag

  func testRestoreJSReAppliesLateUnderTheUserScrollGuard() {
    let request = PreviewScrollSeam.RestoreRequest(
      cursor: PreviewScrollSeam.CursorPos(line: 3, col: 0),
      targetY: 10,
      fallbackScrollY: 0)
    let js = PreviewScrollSeam.restoreJS(request)
    XCTAssertTrue(
      js.contains("requestAnimationFrame"),
      "didFinish can fire before layout settles, so the restore must re-apply on the "
        + "next frame: \(js)")
    XCTAssertTrue(
      js.contains("__wolfUserScrolled"),
      "the late re-applies must be guarded so they never yank a user who scrolled in "
        + "the interim: \(js)")
    XCTAssertTrue(
      js.contains("fonts"),
      "the inlined base64 @font-face faces settle layout after didFinish, so the "
        + "restore must also re-apply on document.fonts.ready: \(js)")
  }

  // MARK: - stateScriptJS: the injected document-start script's shape

  func testStateScriptJSShape() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertTrue(
      js.contains(PreviewScrollSeam.stateHandlerName),
      "the script must post to the `\(PreviewScrollSeam.stateHandlerName)` message handler")
    XCTAssertTrue(
      js.contains("getElementById"),
      "anchor resolution is an O(1) id lookup, not a selector scan: \(js)")
    XCTAssertTrue(
      js.contains("'wl-'"),
      "the script must assemble the `wl-{L}-{C}` marker ids from the numeric line/col")
    XCTAssertTrue(
      js.contains("data-col"),
      "the deep fallback walks the `.wolf-src[data-col=\"0\"]` markers backwards")
    XCTAssertTrue(
      js.contains("requestAnimationFrame"),
      "the scroll listener must be rAF-throttled so it cannot flood the Swift side")
    XCTAssertTrue(
      js.contains("passive"),
      "the scroll listener must be registered passively so it never blocks scrolling")
    XCTAssertTrue(
      js.contains("scrollTo"),
      "the script scrolls with window.scrollTo(0, y): \(js)")
  }

  // MARK: - stateScriptJS must NEVER request smooth scrolling

  func testStateScriptJSNeverUsesSmoothScrolling() {
    XCTAssertFalse(
      PreviewScrollSeam.stateScriptJS().contains("behavior"),
      "a smooth animation would still be running when the next keystroke's follow "
        + "fires, making the restore inexact — the script must scroll instantly")
  }

  // MARK: - the Swift tuning constants actually REACH the generated JS

  func testStateScriptJSCarriesTheSwiftTuningConstants() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertTrue(
      js.contains(jsDouble(PreviewScrollSeam.minEdgeThreshold)),
      "minEdgeThreshold must be INTERPOLATED into the JS, not duplicated as a literal")
    XCTAssertTrue(
      js.contains(jsDouble(PreviewScrollSeam.edgeThresholdFraction)),
      "edgeThresholdFraction must be INTERPOLATED into the JS")
    XCTAssertTrue(
      js.contains(jsDouble(PreviewScrollSeam.maxEdgeThresholdFraction)),
      "maxEdgeThresholdFraction must be INTERPOLATED into the JS")
    XCTAssertTrue(
      js.contains(jsDouble(PreviewScrollSeam.restPositionFraction)),
      "restPositionFraction must be INTERPOLATED into the JS")
    XCTAssertTrue(
      js.contains(String(PreviewScrollSeam.markerColumnStride)),
      "markerColumnStride must be INTERPOLATED into the JS's Math.floor(col/N)*N")
    XCTAssertTrue(
      js.contains(String(PreviewScrollSeam.maxAnchorScanLines)),
      "maxAnchorScanLines must be INTERPOLATED into the JS's bounded backward scan")
  }

  // MARK: - the programmatic-scroll flag is ARMED before every programmatic scroll

  /// Half of the programmatic-scroll guard: every scroll the script performs ITSELF must first set
  /// `window.__wolfProgrammatic`, because a `window.scrollTo` fires a real `scroll`
  /// event that is otherwise indistinguishable from a user's wheel.
  func testStateScriptJSArmsTheProgrammaticFlagBeforeScrolling() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertTrue(
      js.contains("__wolfProgrammatic"),
      "the injected script must carry the programmatic-scroll suppression flag: \(js)")
    XCTAssertTrue(
      js.contains("__wolfProgrammatic = false;"),
      "the flag must be INITIALIZED false at document start, beside __wolfUserScrolled, "
        + "so the first genuine user scroll is not swallowed: \(js)")
    guard let armed = js.range(of: "__wolfProgrammatic = true"),
      let scrolled = js.range(of: "scrollTo(0, y)")
    else {
      return XCTFail(
        "the script must funnel every programmatic scroll through one helper that sets "
          + "__wolfProgrammatic and then calls window.scrollTo(0, y): \(js)")
    }
    XCTAssertLessThan(
      armed.lowerBound, scrolled.lowerBound,
      "the flag must be set BEFORE the scrollTo, not after — the scroll event can be "
        + "dispatched synchronously: \(js)")
  }

  // MARK: - a programmatic scroll must NOT set the user-scrolled flag

  /// The other half, and the actual regression this pins. `restoreJS` re-applies the
  /// restore on the next animation frame and again on `document.fonts.ready`, both
  /// guarded by `!window.__wolfUserScrolled`. `__wolfRestore`'s OWN `scrollTo` fires a
  /// `scroll` event; if the throttled listener treated that as a user scroll, the flag
  /// would already be true by the time either late re-apply ran, so BOTH would always
  /// be skipped — silently killing the exact font-settling mitigation they exist for
  /// while every test stayed green. The listener must therefore CONSUME
  /// `__wolfProgrammatic` and only mark `__wolfUserScrolled` in the `else` branch.
  func testStateScriptJSDoesNotTreatAProgrammaticScrollAsAUserScroll() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertEqual(
      js.components(separatedBy: "__wolfUserScrolled = true").count - 1, 1,
      "there must be exactly ONE place that marks a scroll as the user's, so this test "
        + "can prove it is unreachable for a programmatic scroll: \(js)")

    guard let listener = js.range(of: "addEventListener('scroll'") else {
      return XCTFail("the script must install a `scroll` listener to keep the cache fresh: \(js)")
    }
    let body = js[listener.lowerBound...]
    guard let consumed = body.range(of: "__wolfProgrammatic"),
      let userScrolled = body.range(of: "__wolfUserScrolled = true")
    else {
      return XCTFail(
        "the scroll listener must consult __wolfProgrammatic before deciding a scroll was "
          + "the user's: \(js)")
    }
    XCTAssertLessThan(
      consumed.lowerBound, userScrolled.lowerBound,
      "the listener must check (and clear) __wolfProgrammatic FIRST; marking "
        + "__wolfUserScrolled unconditionally would make restoreJS's rAF and "
        + "document.fonts.ready re-applies ALWAYS skip: \(js)")
    XCTAssertTrue(
      body.contains("else"),
      "the __wolfUserScrolled assignment must sit in the ELSE branch of the "
        + "programmatic-flag check, so a genuine user scroll still sets it: \(js)")
    XCTAssertTrue(
      body.contains("__wolfProgrammatic = false"),
      "the flag must be CONSUMED (cleared) by the scroll it suppressed, so the next "
        + "scroll is judged on its own merits: \(js)")
  }

  // MARK: - the flag is armed ONLY when the offset actually changes

  /// The third half of the programmatic-scroll guard, and the fix for the unchanged-offset arm.
  ///
  /// `__wolfProgrammatic` is armed by `moveTo` and CONSUMED by the scroll listener's
  /// rAF callback — but `window.scrollTo(0, y)` to the offset the page is ALREADY at
  /// fires no `scroll` event at all, so an unconditionally armed flag is never
  /// consumed and stays `true`. That is reachable on every restore whose computed
  /// target is 0 (an anchor near the top of the document, or `moveTo(fallbackY)` with
  /// `fallbackY == 0`). The next GENUINE user scroll's first throttled callback then
  /// eats the stale flag and skips setting `__wolfUserScrolled`, so if
  /// `document.fonts.ready` resolves inside that one-frame window the late re-apply
  /// yanks the user back to the restore target. The flag must therefore be armed only
  /// when a `scroll` event will actually follow: `y !== W.scrollY`.
  func testStateScriptJSArmsTheProgrammaticFlagOnlyOnAnActualOffsetChange() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertEqual(
      js.components(separatedBy: "__wolfProgrammatic = true").count - 1, 1,
      "there must be exactly ONE place that arms the flag, so this test can prove "
        + "that place is guarded: \(js)")

    guard let helper = js.range(of: "moveTo = function") else {
      return XCTFail(
        "every programmatic scroll must funnel through a single `moveTo` helper, which "
          + "is where the arming guard lives: \(js)")
    }
    let body = js[helper.upperBound...]
    guard let armed = body.range(of: "__wolfProgrammatic = true"),
      let scrolled = body.range(of: "scrollTo(0, y)")
    else {
      return XCTFail(
        "the `moveTo` helper must both arm the flag and perform the scroll: \(js)")
    }

    let preamble = body[body.startIndex..<armed.lowerBound]
    XCTAssertFalse(
      preamble.contains("function"),
      "the arming must stay INSIDE the `moveTo` helper — a `function` token between "
        + "moveTo's start and the arming means the arming migrated into some later "
        + "helper, where this test's guard analysis would not apply: \(js)")
    XCTAssertLessThan(
      armed.lowerBound, scrolled.lowerBound,
      "the flag must still be armed BEFORE the scrollTo — the scroll event can be "
        + "dispatched synchronously: \(js)")
    XCTAssertTrue(
      preamble.contains("if"),
      "the arming must be CONDITIONAL, not a straight-line statement: \(js)")

    // Whitespace-insensitive so reformatting the JS string cannot break this, but
    // still exact about WHAT is compared to what.
    let squeezed = preamble.filter { !$0.isWhitespace }
    var accepted: [String] = []
    for offset in ["W.scrollY", "window.scrollY"] {
      for op in ["!==", "!="] {
        accepted.append("y\(op)\(offset)")
        accepted.append("\(offset)\(op)y")
      }
    }
    XCTAssertTrue(
      accepted.contains { squeezed.contains($0) },
      "the guard must compare the REQUESTED offset against the CURRENT one (any of "
        + "\(accepted) ignoring whitespace) — scrolling to where the page already is "
        + "fires no scroll event, so an unconditionally armed flag is never consumed "
        + "and swallows the next genuine user scroll: \(js)")
  }

  // MARK: - the arming guard compares the CLAMPED offset, not the raw one

  /// The fix for the unchanged-offset arm (`y !== W.scrollY`) is bounded, not total —
  /// this is the SECOND instance of the same bug class, and the reason the clamp sits
  /// inside `moveTo`.
  ///
  /// `__wolfRestore`'s no-anchor branch calls `moveTo(fallbackY)` with the RAW captured
  /// `window.scrollY`. When the reloaded document is SHORTER than the one that offset
  /// came from (text deleted, a fenced block collapsed), the request exceeds the new
  /// document's max scroll; WebKit clamps it, the page ends up somewhere other than the
  /// requested `y`, and if that clamped destination is where the page already sits, NO
  /// `scroll` event is dispatched. The unconsumed `__wolfProgrammatic` then stays armed
  /// and swallows the next GENUINE user scroll — exactly the unchanged-offset arm,
  /// reached through a different door. `scrollAnchorTo` already clamps to the document's
  /// max scroll before it calls `moveTo`; the raw-`fallbackY` path is the one still
  /// exposed, so the clamp belongs INSIDE `moveTo`, AHEAD of the comparison, where every
  /// programmatic scroll must pass through it.
  ///
  /// Clamping AFTER the comparison would not help: the comparison would still be judging
  /// an offset the page will never actually reach.
  ///
  /// This test and `testStateScriptJSArmsTheProgrammaticFlagOnlyOnAnActualOffsetChange`
  /// must both hold simultaneously. That one pins the comparison's operand as `y`, so
  /// the clamp must REASSIGN `y` (`y = Math.min(...)`) rather than introduce a second,
  /// differently named variable that the guard and the `scrollTo` would then disagree
  /// about.
  func testStateScriptJSClampsAProgrammaticScrollBeforeArming() {
    let js = PreviewScrollSeam.stateScriptJS()
    guard let helper = js.range(of: "moveTo = function") else {
      return XCTFail(
        "every programmatic scroll must funnel through a single `moveTo` helper, which "
          + "is where the clamp belongs: \(js)")
    }
    let body = js[helper.upperBound...]
    guard let armed = body.range(of: "__wolfProgrammatic = true") else {
      return XCTFail("the `moveTo` helper must arm the programmatic-scroll flag: \(js)")
    }
    let preamble = body[body.startIndex..<armed.lowerBound]
    XCTAssertFalse(
      preamble.contains("function"),
      "the arming must stay INSIDE `moveTo` — a `function` token before it means the "
        + "arming migrated into some later helper, and the clamp this test then finds "
        + "would not be moveTo's: \(js)")

    // Whitespace-insensitive so reformatting the JS string cannot break this, but still
    // exact about WHAT is compared to what, and in which order.
    let squeezed = String(preamble.filter { !$0.isWhitespace })
    var accepted: [String] = []
    for offset in ["W.scrollY", "window.scrollY"] {
      for op in ["!==", "!="] {
        accepted.append("y\(op)\(offset)")
        accepted.append("\(offset)\(op)y")
      }
    }
    var comparisonAt: String.Index?
    for form in accepted {
      guard let at = squeezed.range(of: form)?.lowerBound else { continue }
      if let best = comparisonAt, best <= at { continue }
      comparisonAt = at
    }
    guard let guardAt = comparisonAt else {
      return XCTFail(
        "the arming guard must compare the offset `moveTo` is about to scroll to against "
          + "the current one (any of \(accepted), ignoring whitespace). The clamp must "
          + "REASSIGN `y` so both this guard and the trailing scrollTo(0, y) see the "
          + "clamped value: \(js)")
    }
    guard let clampAt = squeezed.range(of: "Math.min")?.lowerBound,
      let heightAt = squeezed.range(of: "scrollHeight")?.lowerBound
    else {
      return XCTFail(
        "`moveTo` must clamp its argument to the document's max scroll — a Math.min "
          + "against a scrollHeight-derived bound — before it decides whether a scroll "
          + "event will follow: \(js)")
    }
    XCTAssertLessThan(
      clampAt, guardAt,
      "the Math.min clamp must sit BEFORE the offset comparison: comparing the RAW "
        + "target leaves the flag armed whenever WebKit clamps an over-target scroll "
        + "into a no-op, which swallows the next genuine user scroll: \(js)")
    XCTAssertLessThan(
      heightAt, guardAt,
      "the clamp's upper bound must be derived from the document's scrollHeight, and "
        + "computed before the comparison — an arbitrary Math.min would not bound the "
        + "over-target case this test is about: \(js)")
    XCTAssertTrue(
      squeezed.contains("innerHeight") || squeezed.contains("clientHeight"),
      "the max scroll is scrollHeight MINUS the viewport height, so moveTo's bound must "
        + "subtract innerHeight (or clientHeight) — clamping to scrollHeight alone would "
        + "still leave every bottom-of-document restore over-target: \(js)")
  }

  // MARK: - EVERY scroll the script performs funnels through the single `moveTo`

  /// The structural pin the other three programmatic-scroll guards are missing.
  ///
  /// They assert that the ONE `__wolfProgrammatic = true` sits inside `moveTo`, that it
  /// is guarded, and that the guard sees the clamped offset — but nothing stops a future
  /// edit from adding a SECOND, direct `W.scrollTo(...)` somewhere else in the script
  /// (say, straight inside `__wolfRestore`'s no-anchor branch, or a new "jump to top"
  /// helper). Such an edit would keep every existing test green: there would still be
  /// exactly one arming site, still inside `moveTo`, still guarded and clamped. Yet the
  /// bypassing scroll would fire a `scroll` event with the flag NOT armed, the throttled
  /// listener would classify the script's OWN scroll as the user's, `__wolfUserScrolled`
  /// would go `true`, and `restoreJS`'s `requestAnimationFrame` and
  /// `document.fonts.ready` re-applies would both be skipped — defeating the
  /// programmatic-scroll guard, silently, with a green suite.
  ///
  /// So the invariant is not "the arming is correct" but "there is exactly ONE scroll,
  /// and it is `moveTo`'s". Only that composes: `scrollAnchorTo`, `__wolfFollow` and
  /// `__wolfRestore` must all reach the viewport through `moveTo`.
  ///
  /// Scope note: this is about `stateScriptJS` ONLY. `PreviewLinkSeam.scrollIntoViewJS`
  /// emits `e.scrollIntoView(true)` — a DIFFERENT function in a DIFFERENT seam that
  /// legitimately bypasses `moveTo`, because a fragment jump SHOULD be recorded as a user
  /// scroll so a late restore re-apply does not fight a deliberate anchor jump. The
  /// substring matched here is `scrollTo(` with its paren, which cannot match
  /// `scrollIntoView`; the sweep below additionally proves the injected script contains no
  /// `scrollIntoView` (or any other viewport-mutating API) of its own.
  ///
  /// `__wolfUpdate` (the in-place patch) is the fourth entry point that moves the
  /// viewport, and it is bound by exactly the same invariant: it must
  /// reach the viewport ONLY through `scrollAnchorTo` / `moveTo` / `__wolfFollow`, and
  /// must introduce neither a second `scrollTo(` nor any of the bypass APIs swept below.
  /// It is deliberately defined AFTER `moveTo` in the script, which is what keeps the
  /// "no `function` token between `moveTo=function` and the sole `scrollTo(`" analysis
  /// above valid. Do NOT "optimize" a direct `window.scrollTo` / `el.scrollIntoView` into
  /// the patch to save the re-anchor's layout flush: the patch's whole point is that the
  /// patch AND the re-anchor happen in ONE JavaScript task, and routing the
  /// re-anchor around `moveTo` would fire an unarmed `scroll` event that the listener
  /// classifies as the USER's, defeating the programmatic-scroll guard. If this test
  /// ever fails because of `__wolfUpdate`, the fix is to keep `__wolfUpdate`'s
  /// DEFINITION after `moveTo`; it is never to loosen an assertion here.
  func testStateScriptJSFunnelsEveryScrollThroughMoveTo() {
    let js = PreviewScrollSeam.stateScriptJS()
    // Whitespace-insensitive so reformatting the JS string cannot break this test, while
    // the failure messages still print the readable original.
    let squeezed = String(js.filter { !$0.isWhitespace })

    XCTAssertEqual(
      squeezed.components(separatedBy: "scrollTo(").count - 1, 1,
      "the injected script must contain EXACTLY ONE `scrollTo(` — every programmatic "
        + "scroll funnels through the single `moveTo` helper, which is the only place "
        + "that arms __wolfProgrammatic. A second, direct scrollTo would fire a scroll "
        + "event with the flag unarmed, the listener would mark it as a USER scroll, and "
        + "restoreJS's rAF / document.fonts.ready re-applies would then always be "
        + "skipped. Route the new scroll through moveTo instead: \(js)")

    guard let helper = squeezed.range(of: "moveTo=function") else {
      return XCTFail(
        "every programmatic scroll must funnel through a single `moveTo` helper, which "
          + "is what this test locates the sole scrollTo inside: \(js)")
    }
    let body = squeezed[helper.upperBound...]
    guard let scrolled = body.range(of: "scrollTo(") else {
      return XCTFail(
        "the script's sole `scrollTo(` sits BEFORE the `moveTo` helper, so it is not "
          + "moveTo's — a scroll outside the funnel is not preceded by the "
          + "__wolfProgrammatic arming and would be misread as a user scroll: "
          + "\(js)")
    }
    XCTAssertFalse(
      body[body.startIndex..<scrolled.lowerBound].contains("function"),
      "the sole `scrollTo(` must sit INSIDE `moveTo`'s body — a `function` token between "
        + "moveTo's start and the scroll means the scroll migrated into some LATER "
        + "helper, i.e. it bypasses the funnel and its arming/clamping guards: "
        + "\(js)")

    // No other viewport-mutating API may appear either: each is an equally valid way to
    // scroll around `moveTo`'s back, and would reproduce the same failure.
    for bypass in [".scroll(", "scrollBy(", "scrollIntoView", "scrollTop="] {
      XCTAssertFalse(
        squeezed.contains(bypass),
        "the injected script must not move the viewport with `\(bypass)` — every scroll "
          + "has to go through `moveTo` so __wolfProgrammatic is armed first, otherwise "
          + "the script's own scroll is classified as the USER's and restoreJS's late "
          + "re-applies are silently killed. Note this bans the API only in "
          + "stateScriptJS: PreviewLinkSeam.scrollIntoViewJS's e.scrollIntoView(true) is "
          + "a different seam and legitimately bypasses moveTo: \(js)")
    }
  }

  // MARK: - locale safety: interpolated Doubles always use a `.` decimal separator

  func testInterpolatedDoublesAreNotLocalized() {
    let request = PreviewScrollSeam.RestoreRequest(
      cursor: PreviewScrollSeam.CursorPos(line: 1, col: 0),
      targetY: 1234.5,
      fallbackScrollY: 0)
    let js = PreviewScrollSeam.restoreJS(request)
    XCTAssertTrue(
      js.contains("1234.50"),
      "String(format:) without a locale argument is non-localized, so the decimal "
        + "separator is always `.`: \(js)")
    XCTAssertFalse(
      js.contains("1234,50"),
      "a comma decimal separator would corrupt the JS argument list (it would read as "
        + "two arguments): \(js)")
  }

  // MARK: - in-place-update fixtures

  /// What is COMMITTED in a preview web view currently showing a page for `bufnr` in `theme` —
  /// the `previewLiveDocuments[win]` input to `updateStrategy`.
  private func live(bufnr: Int64, theme: String = "traditional") -> PreviewScrollSeam.LiveDocument {
    PreviewScrollSeam.LiveDocument(sourceBufnr: bufnr, theme: theme)
  }

  /// `updateStrategy` with the "ordinary same-buffer edit" defaults, so each test below
  /// varies exactly the ONE input it is about.
  private func strategy(
    body: String,
    bufnr: Int64,
    version: UInt64 = 6,
    liveDocument: PreviewScrollSeam.LiveDocument?,
    loadInFlight: Bool = false,
    hasPendingFragment: Bool = false
  ) -> PreviewScrollSeam.UpdateStrategy {
    PreviewScrollSeam.updateStrategy(
      body: body,
      currentLoad: load(bufnr: bufnr, version: version),
      liveDocument: liveDocument,
      loadInFlight: loadInFlight,
      hasPendingFragment: hasPendingFragment)
  }

  /// The body carried by an `.inPlace` strategy, or `nil` (with a failure) otherwise.
  private func inPlaceBody(
    _ strategy: PreviewScrollSeam.UpdateStrategy,
    file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    guard case .inPlace(let body) = strategy else {
      XCTFail("expected an .inPlace strategy, got \(strategy)", file: file, line: line)
      return nil
    }
    return body
  }

  // MARK: - updateStrategy rule 1: a pending fragment must navigate

  func testUpdateStrategyFullLoadWhenAFragmentIsPending() {
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        hasPendingFragment: true),
      .fullLoad,
      "a cross-file `other.md#anchor` link stashes the fragment in "
        + "pendingPreviewFragments and it is delivered from previewDidFinishLoad — "
        + "which an in-place update NEVER fires. Patching the body here would strand "
        + "the anchor forever")
  }

  // MARK: - updateStrategy rule 2: never mutate a document that is being replaced

  func testUpdateStrategyFullLoadWhenALoadIsInFlight() {
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: true),
      .fullLoad,
      "an otherwise PERFECT same-buffer edit must still take the full path while a "
        + "loadHTMLString is outstanding: the in-flight navigation will discard the "
        + "patch, and the patch would race that load's didFinish restore. This rule is "
        + "also what structurally guarantees pendingPreviewRestores[win] == nil on "
        + "every in-place path, since a pending restore exists ONLY between "
        + "loadHTMLString and didFinish")
  }

  // MARK: - updateStrategy rule 3: nothing is committed yet

  func testUpdateStrategyFullLoadOnFirstBind() {
    XCTAssertEqual(
      strategy(
        body: "<p>first</p>",
        bufnr: sourceBufnr,
        liveDocument: nil),
      .fullLoad,
      "with no live document there is no page to patch and `window.__wolfUpdate` "
        + "may not exist at all. This covers first bind AND recovery after a failed "
        + "in-place update, which clears previewLiveDocuments[win] precisely to force "
        + "this rule")
  }

  // MARK: - updateStrategy rule 4: a source switch is a NAVIGATION

  func testUpdateStrategyFullLoadWhenTheSourceBufferSwitched() {
    XCTAssertEqual(
      strategy(
        body: "<p>the other file</p>",
        bufnr: otherBufnr,
        liveDocument: live(bufnr: sourceBufnr)),
      .fullLoad,
      "the committed document belongs to another SOURCE BUFFER, so this is a "
        + "navigation and the new file must open at its TOP — the source-switch reset, mirrored "
        + "at the strategy layer")
  }

  // MARK: - updateStrategy: a THEME CHANGE replaces the head, so it takes the full load (S2)

  func testUpdateStrategyFullLoadWhenTheThemeChanged() {
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr, theme: "modern")),
      .fullLoad,
      "the committed page is in Modern and the load in Traditional: the head is the theme's, so"
        + " a body patched in place would render under Modern's head. `.inPlace` keeps the page"
        + " in the old theme")
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr, theme: "traditional")),
      .inPlace(body: "<p>edited</p>"),
      "the committed page and the load in one theme, of one source, with nothing in flight, must"
        + " take the in-place path")
  }

  // MARK: - updateStrategy: the typing path carries the pushed body verbatim

  func testInPlaceCarriesTheBodyVerbatim() {
    let body =
      "<h1 id=\"t\">T</h1><p><math display=\"block\"><mi>x</mi></math></p>"
      + "<pre><code class=\"language-go\"><span style=\"color:#ff7b72\">func</span></code></pre>"
    let decision = strategy(body: body, bufnr: sourceBufnr, liveDocument: live(bufnr: sourceBufnr))
    guard let carried = inPlaceBody(decision) else { return }
    XCTAssertEqual(
      carried, body,
      "same source buffer, nothing in flight, no fragment pending: the keystroke path, and "
        + "the whole reason this strategy exists. The carried payload must be the pushed body "
        + "exactly, MathML and highlight spans included; an empty or altered payload patches the "
        + "wrong content into the page")
  }

  // MARK: - updateStrategy: the VERSION is not an input to this decision

  func testUpdateStrategyInPlaceIgnoresTheVersion() {
    let body = "<p>edited</p>"
    for version: UInt64 in [1, 2, 99] {
      XCTAssertEqual(
        strategy(
          body: body,
          bufnr: sourceBufnr,
          version: version,
          liveDocument: live(bufnr: sourceBufnr)),
        .inPlace(body: body),
        "LiveDocument deliberately carries NO version: what is committed is a DOCUMENT, and "
          + "how many bodies it is behind is irrelevant to whether its body can be patched "
          + "(version=\(version))")
    }
  }

  // MARK: - updateStrategy: the rules are ORDERED (rule 1 over the typing path)

  func testUpdateStrategyRuleOrderFragmentBeatsAValidInPlace() {
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        hasPendingFragment: true),
      .fullLoad,
      "every other input here describes a textbook in-place candidate, and the pending "
        + "fragment alone must still force a navigation")
    XCTAssertEqual(
      strategy(
        body: "<p>edited</p>",
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        hasPendingFragment: false),
      .inPlace(body: "<p>edited</p>"),
      "and with the fragment cleared the SAME inputs go in place — so the fragment is "
        + "provably what decided it, not some incidental mismatch")
  }

  // MARK: - updateStrategy: the rules are ORDERED (rule 4 over the typing path)

  func testUpdateStrategyRuleOrderSourceSwitchBeatsAnInPlaceCandidate() {
    let body = "<p>the other file</p>"
    XCTAssertEqual(
      strategy(body: body, bufnr: otherBufnr, liveDocument: live(bufnr: sourceBufnr)),
      .fullLoad,
      "only rule 4 stands between a cross-file link and an in-place patch that would open the "
        + "new file at the old one's scroll offset — what the source-switch reset prevents")
    XCTAssertEqual(
      strategy(body: body, bufnr: sourceBufnr, liveDocument: live(bufnr: sourceBufnr)),
      .inPlace(body: body),
      "and the bufnr is provably what decided it: the identical body against a live "
        + "document for the SAME buffer goes in place")
  }

  // MARK: - updateStrategy: rules 1 and 2 are INDEPENDENT, not one masking the other

  /// Both flags are true at once in a real, reachable sequence: a cross-file
  /// `other.md#anchor` click stashes the fragment in `pendingPreviewFragments` AND
  /// issues the `loadHTMLString` that sets `previewNavigations`, and a pushed body
  /// arriving before that load's `didFinish` sees both. Each must force `.fullLoad` on
  /// its own, for its own reason — the fragment because it is delivered from
  /// `previewDidFinishLoad`, which an in-place update never fires; the in-flight load
  /// because the patch would be discarded by the navigation and would race its restore.
  /// If one silently masked the other, removing the masked rule would look harmless.
  func testUpdateStrategyFullLoadWhenALoadIsInFlightAndAFragmentIsPending() {
    let body = "<p>edited</p>"
    XCTAssertEqual(
      strategy(
        body: body,
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: true,
        hasPendingFragment: true),
      .fullLoad,
      "a body landing while a fragment-carrying load is still in flight must "
        + "navigate — the anchor would otherwise be stranded AND the patch would race "
        + "the outstanding load's didFinish restore")
    XCTAssertEqual(
      strategy(
        body: body,
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: true,
        hasPendingFragment: false),
      .fullLoad,
      "the in-flight load ALONE is enough (rule 2), with no fragment to help it")
    XCTAssertEqual(
      strategy(
        body: body,
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: false,
        hasPendingFragment: true),
      .fullLoad,
      "and the pending fragment ALONE is enough (rule 1), with nothing in flight to "
        + "help it — so neither rule is merely riding on the other")
    XCTAssertEqual(
      strategy(
        body: body,
        bufnr: sourceBufnr,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: false,
        hasPendingFragment: false),
      .inPlace(body: body),
      "the control: with BOTH flags cleared these otherwise identical inputs are a "
        + "textbook in-place update, so the three .fullLoad results above are provably "
        + "caused by the flags and not by some incidental mismatch")
  }

  // MARK: - composition: the two gates must AGREE on a real source switch

  /// `updateStrategy` rule 4 and `captureDecision` rule 1 are near-duplicates BY
  /// DESIGN, and both are required: one runs before the navigation exists, the other
  /// before the restore is consumed. They key on different state —
  /// `previewLiveDocuments[win]` (what is COMMITTED) versus `lastPreviewLoads[win]`
  /// (what was last DISPATCHED) — so nothing but a test stops them from drifting
  /// apart. If they ever disagreed, a cross-file link would either patch the new file's
  /// body into the old document, or restore the old file's offset into the new one.
  /// Both break the source-switch reset.
  func testASourceSwitchIsBothAFullLoadAndADrop() {
    let previous = load(bufnr: sourceBufnr, version: 5)
    let current = load(bufnr: otherBufnr, version: 6)
    XCTAssertEqual(
      PreviewScrollSeam.updateStrategy(
        body: "<p>the other file</p>",
        currentLoad: current,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: false,
        hasPendingFragment: false),
      .fullLoad,
      "the strategy gate must navigate on a source switch")
    XCTAssertEqual(
      PreviewScrollSeam.captureDecision(
        previousLoad: previous,
        currentLoad: current,
        cursor: knownCursor,
        cachedState: liveState,
        pendingRestore: nil),
      .drop,
      "and the capture gate — which the full path then consults — must drop the previous "
        + "file's offset. The source-switch reset is guaranteed DOUBLY, and that redundancy is "
        + "deliberate: neither gate may be removed on the strength of the other")
  }

  // MARK: - composition: captureDecision is a FULL-LOAD-ONLY concern

  /// `captureDecision` is called only immediately before `loadHTMLString`. The
  /// in-place path NEVER consults it, never reads or writes
  /// `pendingPreviewRestores`, and never emits `restoreJS`. That is not merely a
  /// convention: `updateStrategy` rule 2 (`loadInFlight`) makes an in-place update and
  /// a pending restore mutually exclusive per window BY CONSTRUCTION, because a
  /// pending restore exists only between `loadHTMLString` and its `didFinish`.
  ///
  /// The absence of a call cannot be asserted from a pure seam, so what is asserted
  /// structurally is the `.inPlace` result itself — reaching it is what proves the
  /// caller's `switch` took the branch that has no `captureDecision` in it. The second
  /// assertion records what the full path WOULD have captured, so a reader can see the
  /// two paths are answering different questions rather than duplicating one.
  func testAnOrdinaryEditIsInPlaceAndNeverConsultsCaptureDecision() {
    let previous = load(bufnr: sourceBufnr, version: 5)
    let current = load(bufnr: sourceBufnr, version: 6)
    let body = "<p>edited</p>"
    XCTAssertEqual(
      PreviewScrollSeam.updateStrategy(
        body: body,
        currentLoad: current,
        liveDocument: live(bufnr: sourceBufnr),
        loadInFlight: false,
        hasPendingFragment: false),
      .inPlace(body: body),
      "a pushed body for the same buffer takes the in-place branch, which issues "
        + "callAsyncJavaScript(__wolfUpdate) and touches NONE of the capture/restore "
        + "machinery")
    XCTAssertEqual(
      captured(
        PreviewScrollSeam.captureDecision(
          previousLoad: previous,
          currentLoad: current,
          cursor: knownCursor,
          cachedState: liveState,
          pendingRestore: nil)),
      PreviewScrollSeam.RestoreRequest(
        cursor: knownCursor, targetY: liveState.anchorTop, fallbackScrollY: liveState.scrollY),
      "captureDecision still answers this correctly and is still exercised on every "
        + "full load — first bind, source switch, pending fragment, in-flight load and "
        + "failure recovery")
  }

  // MARK: - inPlaceUpdateJS analysis helpers

  /// JS source with every string/template literal blanked out, so an identifier-shaped
  /// word inside a literal such as `'text/html'` cannot be mistaken for a variable.
  private func withoutStringLiterals(_ source: String) -> String {
    var out = ""
    var quote: Character?
    var escaped = false
    for c in source {
      guard let q = quote else {
        if c == "'" || c == "\"" || c == "`" {
          quote = c
        } else {
          out.append(c)
        }
        continue
      }
      if escaped {
        escaped = false
      } else if c == "\\" {
        escaped = true
      } else if c == q {
        quote = nil
      }
    }
    return out
  }

  /// Every identifier-shaped token in `source`, in order, paired with whether it is a
  /// MEMBER name — i.e. immediately preceded by a `.`, so it is a property lookup on
  /// some object rather than a name resolved against the enclosing scope.
  private func jsIdentifierTokens(_ source: String) -> [(name: String, isMember: Bool)] {
    func isStart(_ c: Character) -> Bool { c == "_" || c == "$" || c.isLetter }
    func isPart(_ c: Character) -> Bool { isStart(c) || c.isNumber }
    let chars = Array(source)
    var tokens: [(name: String, isMember: Bool)] = []
    var i = 0
    while i < chars.count {
      guard isStart(chars[i]) else {
        i += 1
        continue
      }
      var j = i
      while j < chars.count && isPart(chars[j]) { j += 1 }
      var k = i - 1
      while k >= 0 && chars[k].isWhitespace { k -= 1 }
      tokens.append((String(chars[i..<j]), k >= 0 && chars[k] == "."))
      i = j
    }
    return tokens
  }

  /// The names `js` resolves against its ENCLOSING scope: identifier tokens that are
  /// neither property lookups, nor reserved words, nor page globals, nor declared
  /// inside the snippet itself.
  ///
  /// For a `callAsyncJavaScript` body those must be exactly the keys of the caller's
  /// `arguments:` dictionary — an extra one is a `ReferenceError` at call time (and so
  /// a permanent silent fallback to full loads), and a missing one is an argument that
  /// is shipped and then ignored.
  private func freeIdentifiers(inJS js: String) -> Set<String> {
    let tokens = jsIdentifierTokens(withoutStringLiterals(js))
    let binders: Set<String> = ["var", "let", "const", "function", "catch"]
    var declared: Set<String> = []
    for (index, token) in tokens.enumerated() where index > 0 && !token.isMember {
      let previous = tokens[index - 1]
      if !previous.isMember && binders.contains(previous.name) {
        declared.insert(token.name)
      }
    }
    let reserved: Set<String> = [
      "async", "await", "break", "case", "catch", "class", "const", "continue",
      "default", "delete", "do", "else", "false", "finally", "for", "function", "if",
      "in", "instanceof", "let", "new", "null", "of", "return", "switch", "this",
      "throw", "true", "try", "typeof", "undefined", "var", "void", "while",
    ]
    let globals: Set<String> = [
      "Array", "Boolean", "JSON", "Number", "Object", "String", "document",
      "globalThis", "self", "window",
    ]
    return Set(
      tokens
        .filter { !$0.isMember }
        .map { $0.name }
        .filter { !reserved.contains($0) && !globals.contains($0) && !declared.contains($0) })
  }

  // MARK: - inPlaceUpdateJS: the entry point is guarded, with a falsy sentinel

  func testInPlaceUpdateJSGuardsOnTheEntryPointExisting() {
    let js = PreviewScrollSeam.inPlaceUpdateJS()
    let squeezed = String(js.filter { !$0.isWhitespace })
    XCTAssertTrue(
      js.contains("__wolfUpdate"),
      "the callAsyncJavaScript body must call the injected `__wolfUpdate` entry point: "
        + "\(js)")
    XCTAssertTrue(
      js.contains("!") || js.contains("&&"),
      "the body must short-circuit when `window.__wolfUpdate` is absent — a page that "
        + "is not ours, or a wrong content world — rather than throwing: \(js)")
    let sentinels = ["return0", ":0", "||0", "?0"]
    XCTAssertTrue(
      sentinels.contains { squeezed.contains($0) },
      "the absent-entry-point branch must return a FALSY `0` sentinel (one of "
        + "\(sentinels) ignoring whitespace), because that is what the Swift "
        + "completion handler bridges and routes to previewInPlaceUpdateFailed. "
        + "Returning undefined would be indistinguishable from a successful patch that "
        + "simply returned nothing: \(js)")
    XCTAssertTrue(
      js.contains("return"),
      "this string is a FUNCTION BODY, not an expression — it has to return its "
        + "result for the completion handler to see it: \(js)")
    XCTAssertFalse(
      js.contains("throw"),
      "a throw would surface as a .failure and trigger the fallback reload, but it "
        + "would also log a JS exception on every call in a wrong content world; the "
        + "sentinel is the designed signal: \(js)")
  }

  // MARK: - inPlaceUpdateJS: the anti-drift pin between body and `arguments:`

  func testInPlaceUpdateJSUsesExactlyTheDeclaredArgumentNames() {
    let names = PreviewScrollSeam.inPlaceUpdateArgumentNames
    let declared = Set([names.html, names.line, names.col])
    XCTAssertEqual(
      declared.count, 3,
      "the three argument names must be DISTINCT — a collision would silently drop one "
        + "of the three values from the arguments dictionary: \(declared)")
    XCTAssertFalse(
      declared.contains(""),
      "an empty argument name is not a valid JS identifier: \(declared)")

    let js = PreviewScrollSeam.inPlaceUpdateJS()
    XCTAssertEqual(
      freeIdentifiers(inJS: js), declared,
      "the body's free identifiers must be EXACTLY the exported argument names. The "
        + "caller builds its `arguments:` dictionary from the same constants, so this "
        + "is what makes the two provably unable to drift: an extra free name is a "
        + "ReferenceError on every keystroke (which degrades the feature to permanent "
        + "full loads, silently, with a green suite), and a missing one is a payload "
        + "shipped and ignored: \(js)")
  }

  // MARK: - inPlaceUpdateJS: the document travels as an ARGUMENT, never as source

  func testInPlaceUpdateJSInterpolatesNoDocument() {
    let js = PreviewScrollSeam.inPlaceUpdateJS()
    XCTAssertFalse(
      js.contains("<"),
      "the returned body must contain no `<` at all. `callAsyncJavaScript` takes real "
        + "arguments, so the ~200 KB body string is handed over as a VALUE — it is "
        + "never escaped into, or re-lexed as, JS source. A `<` here would mean some "
        + "markup got interpolated, which is both a quoting hazard and the exact cost "
        + "this path exists to avoid: \(js)")
    XCTAssertFalse(
      js.contains("wolf-markdown"),
      "nor may the body hard-code any part of render_html's wrapper: \(js)")
  }

  // MARK: - inPlaceUpdateJS: the string is a function BODY, not a whole function

  /// `callAsyncJavaScript(_:arguments:in:in:completionHandler:)` SYNTHESIZES the async
  /// function itself, from the `arguments:` keys plus this string as its BODY. A whole
  /// function expression here — `function (h, l, c) { … }`, `(h, l, c) => { … }`, or a
  /// parenthesized wrapper — is therefore rejected at CALL time, not at Swift compile
  /// time.
  ///
  /// This is the same silent-degradation class as a wrong content world,
  /// and the reason it needs its own test is that NOTHING else here would catch it:
  /// `testInPlaceUpdateJSUsesExactlyTheDeclaredArgumentNames` would happily pass a body
  /// wrapped in `function (h, l, c) { … }`, because the wrapper's own parameters are
  /// DECLARED names and so the free-identifier set is unchanged; the guard, sentinel
  /// and no-`<` tests would all still pass too. Every in-place update would fail,
  /// `previewInPlaceUpdateFailed` would clear `previewLiveDocuments[win]` and pin each
  /// window onto updateStrategy rule 3's full-load path, and the typing flicker would
  /// return in full — with a completely green test suite.
  func testInPlaceUpdateJSIsAFunctionBodyNotAWholeFunction() {
    let js = PreviewScrollSeam.inPlaceUpdateJS()
    let trimmed = js.drop { $0.isWhitespace }
    let consequence =
      "callAsyncJavaScript builds the async function AROUND this string and evaluates "
      + "it as that function's BODY, so a function expression is a syntax error at call "
      + "time. Every in-place update would then fail, previewInPlaceUpdateFailed would "
      + "clear previewLiveDocuments[win] and pin every window onto the full-load path, "
      + "and the typing flicker would come back WITH A COMPLETELY GREEN TEST SUITE"
    for wrapper in ["function", "async", "("] {
      XCTAssertFalse(
        trimmed.hasPrefix(wrapper),
        "the body must not START with `\(wrapper)` — every accidentally-wrapped form "
          + "(`function (h, l, c) { … }`, `async (h, l, c) => { … }`, "
          + "`(function (h, l, c) { … })(…)`) begins with one of those three tokens. "
          + consequence + ": \(js)")
    }
    XCTAssertFalse(
      js.contains("=>"),
      "nor may the body BE an arrow function, in any position. " + consequence
        + ": \(js)")
  }

  // MARK: - stateScriptJS region helper

  /// The whitespace-squeezed `stateScriptJS` text that is `__wolfUpdate`'s definition:
  /// from its `= function` up to the scroll listener that follows it.
  ///
  /// `__wolfUpdate` is defined AFTER `moveTo` and `__wolfRestore` and BEFORE the
  /// listener, so slicing this way keeps `__wolfRestore`'s statements — notably its
  /// `__wolfUserScrolled = false` — OUT of the region. That placement is also what
  /// keeps `testStateScriptJSFunnelsEveryScrollThroughMoveTo`'s "no `function` token
  /// between `moveTo=function` and the sole `scrollTo(`" analysis valid.
  private func inPlaceUpdateRegion(
    _ squeezed: String,
    file: StaticString = #filePath,
    line: UInt = #line
  ) -> Substring? {
    guard let start = squeezed.range(of: "__wolfUpdate=function") else {
      XCTFail(
        "stateScriptJS must define `window.__wolfUpdate = function (html, line, col)` "
          + "at DOCUMENT START, beside __wolfFollow and __wolfRestore — a per-load "
          + "user script would mean tearing down and re-adding every injected script "
          + "on each keystroke: \(squeezed)",
        file: file, line: line)
      return nil
    }
    let tail = squeezed[start.upperBound...]
    guard let listener = tail.range(of: "addEventListener('scroll'") else {
      XCTFail(
        "__wolfUpdate must be defined BEFORE the scroll listener, so this test can "
          + "bound its body: \(squeezed)",
        file: file, line: line)
      return nil
    }
    return tail[tail.startIndex..<listener.lowerBound]
  }

  // MARK: - stateScriptJS: the in-place update entry point exists at document start

  func testStateScriptJSDefinesTheInPlaceUpdateEntryPoint() {
    let js = PreviewScrollSeam.stateScriptJS()
    XCTAssertTrue(
      js.contains("__wolfUpdate"),
      "the injected script must install the in-place update entry point: \(js)")
    XCTAssertTrue(
      js.contains("DOMParser"),
      "the incoming body is parsed with DOMParser — the SAME HTML parser a document "
        + "load uses, including the foreign-content rules that make `<math>` markup "
        + "parse correctly: \(js)")
    XCTAssertTrue(
      js.contains("parseFromString"),
      "DOMParser is used via parseFromString: \(js)")
    XCTAssertTrue(
      js.contains("text/html"),
      "the parse MIME type must be `text/html`, not an XML mode — the rendered body "
        + "is HTML-parser input, and an XML parse would reject it: \(js)")
    XCTAssertTrue(
      js.contains("createDocumentFragment"),
      "the parsed children are collected into a document fragment first: \(js)")
    let squeezed = String(js.filter { !$0.isWhitespace })
    guard let region = inPlaceUpdateRegion(squeezed) else { return }
    XCTAssertTrue(
      region.contains("patch(document.body,parsed.body)"),
      "__wolfUpdate must PATCH the parsed body into the live one, so a top-level node the "
        + "edit left alone keeps its identity, its images and the selection, and the whole "
        + "update — patch and re-anchor — happens in a single JavaScript task: \(region)")
    XCTAssertFalse(
      squeezed.contains("replaceChildren"),
      "the script must not swap the whole body with replaceChildren, which rebuilds every "
        + "node of the page on every keystroke: \(js)")
    XCTAssertTrue(
      region.contains("__wolfInPlace.swap("),
      "__wolfUpdate given a version, as an edit-in-place page's scripts give it, must swap the "
        + "pushed body in through the page logic's `swap()`, the one parse wolf-gnome's swap and "
        + "the active-range check share (specs/preview.md#the-key): \(region)")
  }

  // MARK: - stateScriptJS: the patch must not spread thousands of nodes into apply()

  func testStateScriptJSInPlaceUpdateDoesNotUseApplyForThePatch() {
    let js = PreviewScrollSeam.stateScriptJS()
    let squeezed = String(js.filter { !$0.isWhitespace })
    for hazard in ["replaceChildren.apply", ".apply(", "Array.from("] {
      XCTAssertFalse(
        squeezed.contains(hazard),
        "the patch must not go through `\(hazard)`. A long README has thousands of "
          + "top-level children, and Function.prototype.apply with a very large "
          + "argument list can throw RangeError — which would fail the update on "
          + "exactly the documents that flicker worst: \(js)")
    }
    guard let body = stateScriptFunctionBody(squeezed, named: "patch") else { return }
    XCTAssertTrue(
      body.contains("while("),
      "the unchanged runs at each end are found with a LOOP instead: \(body)")
    XCTAssertTrue(
      body.contains("childNodes"),
      "the loops index the live and parsed bodies' childNodes, never a copied array: \(body)")
    XCTAssertTrue(
      body.contains("removeChild("),
      "the live nodes between the unchanged runs are removed one by one: \(body)")
    XCTAssertTrue(
      body.contains("appendChild("),
      "appendChild into the fragment ADOPTS each parsed node into the live document "
        + "automatically, so no explicit document.adoptNode is needed: \(body)")
    XCTAssertTrue(
      body.contains("insertBefore("),
      "the fragment goes in with one insertBefore, where the removed nodes were: \(body)")
  }

  // MARK: - stateScriptJS: the swap must not spread thousands of nodes into apply()

  /// The swap's own loop is the page logic's, which wolf-core's
  /// `the_page_logics_swap_parses_once_into_one_fragment` reads; this test keeps the seam's own
  /// script free of the same hazard.
  func testStateScriptJSInPlaceUpdateDoesNotUseApplyForTheSwap() {
    let js = PreviewScrollSeam.stateScriptJS()
    let squeezed = String(js.filter { !$0.isWhitespace })
    for hazard in ["replaceChildren.apply", ".apply(", "Array.from("] {
      XCTAssertFalse(
        squeezed.contains(hazard),
        "the swap must not go through `\(hazard)`. A long README has thousands of "
          + "top-level children, and Function.prototype.apply with a very large "
          + "argument list can throw RangeError — which would fail the update on "
          + "exactly the documents that flicker worst: \(js)")
    }
  }

  // MARK: - stateScriptJS: the anchor is read BEFORE the patch (the load-bearing order)

  /// The in-place path keeps the page still through this ordering. `beforeTop` must be
  /// measured on the OLD document with the INCOMING `(line, col)` — not the stale
  /// `__wolfLine`/`__wolfCol` — so the freshly moved cursor is what stays visually
  /// stationary; reading `getBoundingClientRect()` there also forces the pending layout, so
  /// the value is exact. After the patch the anchor is resolved AGAIN in the patched DOM and
  /// `scrollAnchorTo(afterEl, beforeTop)` pins it back to the same viewport offset —
  /// which is exactly the correction needed when content ABOVE the cursor changed
  /// height. Measure after the patch and the old offset is gone; re-anchor before it
  /// and you re-anchor to a node that may be about to be removed.
  func testStateScriptJSInPlaceUpdateReadsTheAnchorBeforeThePatch() {
    let squeezed = String(PreviewScrollSeam.stateScriptJS().filter { !$0.isWhitespace })
    guard let region = inPlaceUpdateRegion(squeezed) else { return }
    guard let firstResolve = region.range(of: "resolve("),
      let measured = region.range(of: "getBoundingClientRect"),
      let patched = region.range(of: "patch(document.body")
    else {
      return XCTFail(
        "__wolfUpdate must resolve the anchor, measure it with getBoundingClientRect "
          + "and then patch the body with patch(document.body, …): \(region)")
    }
    XCTAssertLessThan(
      firstResolve.lowerBound, measured.lowerBound,
      "the anchor must be RESOLVED before it is measured: \(region)")
    XCTAssertLessThan(
      measured.lowerBound, patched.lowerBound,
      "the measurement must happen BEFORE the patch — after it the old element may be "
        + "detached and its viewport offset is unrecoverable, so the update "
        + "would have nothing to re-anchor to and the preview would sit wherever the "
        + "new content put it: \(region)")

    let afterPatch = region[patched.upperBound...]
    guard let secondResolve = afterPatch.range(of: "resolve("),
      let follow = afterPatch.range(of: "__wolfFollow(")
    else {
      return XCTFail(
        "after the patch __wolfUpdate must resolve the anchor AGAIN in the patched DOM and "
          + "then compose __wolfFollow on top: \(region)")
    }
    XCTAssertLessThan(
      secondResolve.lowerBound, follow.lowerBound,
      "the re-anchor must precede the follow, exactly mirroring __wolfRestore's "
        + "restore-then-follow composition: the re-anchor satisfies `the edited region "
        + "stays stationary`, and the follow is then a no-op unless the cursor left "
        + "the comfort band (and it also post()s, refreshing the Swift cache): "
        + "\(region)")
    XCTAssertTrue(
      afterPatch.contains("scrollAnchorTo(") || afterPatch.contains("moveTo("),
      "the re-anchor must reach the viewport through scrollAnchorTo/moveTo — the "
        + "single funnel that arms and clamps __wolfProgrammatic: \(region)")
  }

  // MARK: - stateScriptJS: the anchor is read BEFORE the swap (the load-bearing order)

  /// The whole flicker fix is this ordering. `beforeTop` must be measured on the OLD
  /// document with the INCOMING `(line, col)` — not the stale `__wolfLine`/`__wolfCol`
  /// — so the freshly moved cursor is what stays visually stationary; reading
  /// `getBoundingClientRect()` there also forces the pending layout, so the value is
  /// exact. After the swap the anchor is resolved AGAIN in the new DOM and
  /// `scrollAnchorTo(afterEl, beforeTop)` pins it back to the same viewport offset —
  /// which is exactly the correction needed when content ABOVE the cursor changed
  /// height. Measure after the swap and the old offset is gone; re-anchor before it
  /// and you re-anchor to a node that is about to be discarded.
  func testStateScriptJSInPlaceUpdateReadsTheAnchorBeforeTheSwap() {
    let squeezed = String(PreviewScrollSeam.stateScriptJS().filter { !$0.isWhitespace })
    guard let region = inPlaceUpdateRegion(squeezed) else { return }
    guard let firstResolve = region.range(of: "resolve("),
      let measured = region.range(of: "getBoundingClientRect"),
      let swapped = region.range(of: ".swap(")
    else {
      return XCTFail(
        "__wolfUpdate must resolve the anchor, measure it with getBoundingClientRect "
          + "and then swap through the page logic's swap(): \(region)")
    }
    XCTAssertLessThan(
      firstResolve.lowerBound, measured.lowerBound,
      "the anchor must be RESOLVED before it is measured: \(region)")
    XCTAssertLessThan(
      measured.lowerBound, swapped.lowerBound,
      "the measurement must happen BEFORE the swap — after it the old "
        + "element is detached and its viewport offset is unrecoverable, so the update "
        + "would have nothing to re-anchor to and the preview would sit wherever the "
        + "new content put it: \(region)")

    let afterSwap = region[swapped.upperBound...]
    guard let secondResolve = afterSwap.range(of: "resolve("),
      let follow = afterSwap.range(of: "__wolfFollow(")
    else {
      return XCTFail(
        "after the swap __wolfUpdate must resolve the anchor AGAIN in the new DOM and "
          + "then compose __wolfFollow on top: \(region)")
    }
    XCTAssertLessThan(
      secondResolve.lowerBound, follow.lowerBound,
      "the re-anchor must precede the follow, exactly mirroring __wolfRestore's "
        + "restore-then-follow composition: the re-anchor satisfies `the edited region "
        + "stays stationary`, and the follow is then a no-op unless the cursor left "
        + "the comfort band (and it also post()s, refreshing the Swift cache): "
        + "\(region)")
    XCTAssertTrue(
      afterSwap.contains("scrollAnchorTo(") || afterSwap.contains("moveTo("),
      "the re-anchor must reach the viewport through scrollAnchorTo/moveTo — the "
        + "single funnel that arms and clamps __wolfProgrammatic: \(region)")
  }

  // MARK: - stateScriptJS: only the document-start init, restore and fraction clear the flag

  /// The squeezed body of `stateScriptJS`'s `<name> = function (…) { … }`, such as
  /// `__wolfRestore`'s or `patch`'s, from the `{` after its parameter list to the matching `}`,
  /// brace for brace. Searches by name, so no definition order is pinned; fails naming the
  /// function when it is absent or unbalanced.
  private func stateScriptFunctionBody(
    _ squeezed: String,
    named name: String,
    file: StaticString = #filePath,
    line: UInt = #line
  ) -> Substring? {
    guard let definition = squeezed.range(of: "\(name)=function("),
      let open = squeezed[definition.upperBound...].firstIndex(of: "{")
    else {
      XCTFail(
        "stateScriptJS must define `\(name) = function (…) { … }` at document start; it is"
          + " missing, so its body cannot be located: \(squeezed)",
        file: file, line: line)
      return nil
    }
    var depth = 0
    var index = open
    while index < squeezed.endIndex {
      switch squeezed[index] {
      case "{": depth += 1
      case "}":
        depth -= 1
        if depth == 0 { return squeezed[squeezed.index(after: open)..<index] }
      default: break
      }
      index = squeezed.index(after: index)
    }
    XCTFail(
      "\(name)'s body opened with `{` never closes with a matching `}`: \(squeezed)",
      file: file, line: line)
    return nil
  }

  /// `__wolfRestore` and `__wolfScrollFraction` each clear `__wolfUserScrolled` for one
  /// reason only: to re-open the gate on the `requestAnimationFrame` and
  /// `document.fonts.ready` re-applies of `restoreJS` and `scrollFractionJS` respectively,
  /// which skip themselves once the flag is set. There are NO late re-applies on the
  /// in-place path — the fonts were never unloaded, and `getBoundingClientRect()` forces
  /// layout synchronously — so clearing the flag inside `__wolfUpdate` would buy nothing and
  /// would silently discard a genuine user scroll that the NEXT full load's restore then has
  /// to respect.
  ///
  /// The script therefore holds exactly three clears: the document-start init, so the first
  /// real scroll is not swallowed, and one inside each of those two bodies. Each body is
  /// located by brace matching, so a clear moved from one function into another (say into
  /// `__wolfFollow`, which `__wolfUpdate` calls) keeps the count at three and still fails.
  func testStateScriptJSInPlaceUpdateDoesNotClearTheUserScrollFlag() {
    let squeezed = String(PreviewScrollSeam.stateScriptJS().filter { !$0.isWhitespace })
    let clear = "__wolfUserScrolled=false"
    guard let region = inPlaceUpdateRegion(squeezed) else { return }
    XCTAssertFalse(
      region.contains("__wolfUserScrolled"),
      "__wolfUpdate must not READ or WRITE the user-scroll flag at all: \(region)")

    // The document-start init, __wolfRestore's clear and __wolfScrollFraction's clear; each
    // of the two functions clears to re-open the gate on its own JS's late re-applies.
    let expectedAssignments = 3
    XCTAssertEqual(
      squeezed.components(separatedBy: clear).count - 1,
      expectedAssignments,
      "there must be exactly \(expectedAssignments) `__wolfUserScrolled = false` "
        + "assignments in the whole script — the document-start initialization, "
        + "__wolfRestore's clear and __wolfScrollFraction's clear. More means some other "
        + "entry point (almost certainly __wolfUpdate) started discarding user scrolls; "
        + "fewer means a restore whose rAF / fonts.ready re-applies stay gated shut by a "
        + "stale user scroll, or a first real scroll swallowed: \(squeezed)")

    for (name, script) in [
      ("__wolfRestore", "restoreJS"), ("__wolfScrollFraction", "scrollFractionJS"),
    ] {
      guard let body = stateScriptFunctionBody(squeezed, named: name) else { continue }
      XCTAssertEqual(
        body.components(separatedBy: clear).count - 1, 1,
        "\(name)'s own body must clear `__wolfUserScrolled` exactly once, so a user scroll "
          + "made before it ran does not gate shut \(script)'s rAF and document.fonts.ready "
          + "re-applies. None means the clear moved elsewhere (into __wolfFollow, say, "
          + "which __wolfUpdate also calls) or was dropped; two means a duplicate: \(body)")
    }
  }

  // MARK: - loadCommitOutcome fixtures

  /// The source buffer of the descriptor full load N stages in
  /// `pendingPreviewDocuments[win]` while it navigates.
  private let documentNBufnr: Int64 = 21
  /// The source buffer of the descriptor the NEXT coalescer tick's full load (N+1)
  /// overwrites that pending slot with, while N is STILL navigating.
  private let documentNPlus1Bufnr: Int64 = 22

  /// Load N's pending descriptor. The straddling descriptors carry deliberately
  /// DIFFERENT source buffers, purely as identity tags: a test that cannot tell D_N from
  /// D_N+1 cannot tell a correct commit from the straddling-load defect's commit of the
  /// wrong one.
  private var documentN: PreviewScrollSeam.LiveDocument {
    live(bufnr: documentNBufnr)
  }

  /// Load N+1's pending descriptor.
  private var documentNPlus1: PreviewScrollSeam.LiveDocument {
    live(bufnr: documentNPlus1Bufnr)
  }

  /// `loadCommitOutcome` with every argument labelled at the call site, mirroring the
  /// `strategy(...)` helper above.
  private func commitOutcome(
    superseded: Bool,
    pending: PreviewScrollSeam.LiveDocument?,
    succeeded: Bool
  ) -> PreviewScrollSeam.LoadCommitOutcome {
    PreviewScrollSeam.loadCommitOutcome(
      superseded: superseded, pending: pending, succeeded: succeeded)
  }

  // MARK: - a superseded navigation's callback is .stillOutstanding, whatever it reported

  /// A SUPERSEDED load's callback must neither commit nor discard anything.
  /// `.stillOutstanding` carries NO payload at all — no descriptor comes back out of
  /// the seam — which is precisely what makes a contract-following caller leave BOTH
  /// the live slot and the pending slot exactly as they were, so load N+1's descriptor
  /// survives load N's callback. WebKit can send a superseded navigation no callback at
  /// all, and when one does arrive, either flavor must answer identically, because a
  /// superseded navigation's callback simply is not the one that decides.
  func testLoadCommitOutcomeIsStillOutstandingWhenSuperseded() {
    let pendings: [PreviewScrollSeam.LiveDocument?] = [documentN, documentNPlus1, nil]
    for succeeded in [true, false] {
      for pending in pendings {
        XCTAssertEqual(
          commitOutcome(superseded: true, pending: pending, succeeded: succeeded),
          .stillOutstanding,
          "a superseded navigation's callback decides NOTHING (succeeded: \(succeeded),"
            + " pending: \(String(describing: pending))). The case is payload-free by design:"
            + " the caller is handed no descriptor to commit and is told nothing that would"
            + " let it clear the pending slot")
      }
    }
  }

  // MARK: - the LATEST navigation, succeeded => .commit(pending)

  /// The only outcome that may move a descriptor into `previewLiveDocuments[win]`, and
  /// it must carry the descriptor of the load that actually COMMITTED — not some older
  /// one. `.commit` is what makes `updateStrategy` rule 3 stop forcing full loads.
  func testLoadCommitOutcomeCommitsThePendingDescriptorOnTheLatestSuccess() {
    let outcome = commitOutcome(superseded: false, pending: documentNPlus1, succeeded: true)
    XCTAssertEqual(
      outcome, .commit(documentNPlus1),
      "the window's latest navigation succeeded, so the pending descriptor becomes live")
    guard case .commit(let committed) = outcome else {
      return XCTFail("expected a .commit outcome, got \(outcome)")
    }
    XCTAssertEqual(
      committed?.sourceBufnr, documentNPlus1Bufnr,
      "the committed descriptor must be the EXACT pending value, passed through whole")
    XCTAssertNotEqual(
      outcome, .commit(documentN),
      "committing the SUPERSEDED load's descriptor is the mirror image of the straddling-load "
        + "defect: the live slot would describe a document the web view is not showing")
  }

  // MARK: - the LATEST navigation, succeeded, nothing staged => .commit(nil)

  /// A load that staged NO pending descriptor commits nothing live: the commit must clear
  /// the live slot, so that no descriptor describes a document the web view is not showing.
  func testLoadCommitOutcomeCommitsNilWhenNothingWasStaged() {
    XCTAssertEqual(
      commitOutcome(superseded: false, pending: nil, succeeded: true), .commit(nil),
      "a successful load with no staged descriptor commits `nil`, which positively "
        + "CLEARS the live slot and sends the next update back down the full-load path")
  }

  // MARK: - the LATEST navigation, FAILED => .discard, which is NOT .commit(nil)

  /// The heart of the fix. A failed navigation never commits, so WebKit keeps
  /// displaying the PREVIOUS document and the previous live descriptor stays accurate —
  /// `.discard` therefore leaves the live slot UNTOUCHED and only clears the pending
  /// descriptor that will now never commit. Conflating it with `.commit(nil)` is
  /// exactly how the straddling-load defect's last step wipes a perfectly good live
  /// document and forces a pointless extra full load; the two cases are kept distinct
  /// so a caller's mechanical `switch` physically cannot make that mistake.
  func testLoadCommitOutcomeDiscardsOnTheLatestFailureAndNeverCommits() {
    let outcome = commitOutcome(superseded: false, pending: documentN, succeeded: false)
    XCTAssertEqual(
      outcome, .discard,
      "the window's latest navigation FAILED, so nothing is committed and the pending "
        + "descriptor is dropped")
    XCTAssertNotEqual(
      outcome, .commit(nil),
      "`.discard` is deliberately NOT `.commit(nil)`: the first leaves a good live "
        + "document in place (the web view still shows it), the second would erase it. "
        + "That erasure IS the straddling-load defect's last step")
    XCTAssertNotEqual(
      outcome, .commit(documentN),
      "and a failed navigation certainly may not promote the descriptor of a document "
        + "that never rendered")
    XCTAssertEqual(
      commitOutcome(superseded: false, pending: nil, succeeded: false), .discard,
      "a failure with nothing pending is still a discard — the caller must not be "
        + "handed a `.commit` it would apply to the live slot")
  }

  // MARK: - two loads straddling one page load

  /// THE regression guard for the straddling-load defect, walked step by step through
  /// `loadCommitOutcome` with the caller's latest navigation, the live slot and the pending
  /// slot modelled as locals and the caller's whole mechanical `switch` reproduced verbatim.
  ///
  /// The failure it guards: the reload coalescer serializes to one reload per ~33ms and
  /// does NOT wait for `didFinish`, so full load N+1 can be issued while N is still
  /// navigating and OVERWRITES the pending descriptor. WebKit can then send N no terminal
  /// callback at all, and when it does send one, either flavor may arrive. A count of the
  /// issued navigations waits for a callback that never comes: it never returns to zero,
  /// rule 2 stays on, and every later body takes a full load, reloading the page on every
  /// keystroke. A callback of N that settled the window would instead clear the in-flight
  /// gate while N+1 still navigates and consume N+1's descriptor into the live slot, so the
  /// next tick would patch a body into the document N+1 is about to replace.
  ///
  /// Run for each fate of N once N+1 is issued: no callback at all, `didFinish(N)` and
  /// `didFail(N)`. Which one WebKit delivers is not under our control and must not change
  /// the answer. The no-callback flavor is the defect a count of navigations had.
  func testStraddlingNavigationsNeverCommitEarlyAndNeverWipeTheLiveDocument() {
    // N's callback after N+1 is issued: none, didFinish (true) or didFail (false).
    let fates: [Bool?] = [nil, true, false]
    for supersededSucceeded in fates {
      let flavor = supersededSucceeded.map { $0 ? "didFinish(N)" : "didFail(N)" } ?? "no callback"
      let alreadyShowing = live(bufnr: sourceBufnr)
      let navigationN = 1
      let navigationNPlus1 = 2

      // Step 0: the preview already shows a committed document, nothing in flight.
      var latest: Int?
      var liveSlot: PreviewScrollSeam.LiveDocument? = alreadyShowing
      var pendingSlot: PreviewScrollSeam.LiveDocument?

      // The caller's ENTIRE bookkeeping: compare the navigation with the latest, stop awaiting
      // it when they are one, hand `superseded` to the seam, then apply its answer.
      func callback(navigation: Int, succeeded: Bool) {
        guard let awaited = latest else { return }
        let superseded = awaited != navigation
        if !superseded { latest = nil }
        switch PreviewScrollSeam.loadCommitOutcome(
          superseded: superseded, pending: pendingSlot, succeeded: succeeded)
        {
        case .stillOutstanding:
          break  // leave the live AND the pending descriptor ALONE
        case .commit(let document):
          liveSlot = document
          pendingSlot = nil
        case .discard:
          pendingSlot = nil
        }
      }

      // Step 1: full load N is issued for a long document.
      latest = navigationN
      pendingSlot = documentN
      XCTAssertEqual(
        liveSlot, alreadyShowing,
        "\(flavor): N has not committed, so the web view still shows the OLD document")
      XCTAssertEqual(pendingSlot, documentN, "\(flavor): N staged its descriptor")

      // Step 2: a coalescer tick issues full load N+1 before N finished; N+1 becomes the
      // latest navigation and its descriptor overwrites N's.
      latest = navigationNPlus1
      pendingSlot = documentNPlus1
      XCTAssertEqual(liveSlot, alreadyShowing, "\(flavor): still nothing committed")
      XCTAssertEqual(
        pendingSlot, documentNPlus1, "\(flavor): N+1's descriptor replaced N's")

      // Step 3: N's fate while N+1 is still navigating.
      if let succeeded = supersededSucceeded {
        callback(navigation: navigationN, succeeded: succeeded)
      }
      XCTAssertEqual(
        latest, navigationNPlus1,
        "\(flavor): N+1 is STILL awaited, so an in-place update remains forbidden; nil means"
          + " N's callback settled the window while N+1 navigates")
      XCTAssertEqual(
        liveSlot, alreadyShowing,
        "\(flavor): a superseded load's callback commits NOTHING — the live descriptor "
          + "must still describe what the web view is actually displaying")
      XCTAssertEqual(
        pendingSlot, documentNPlus1,
        "\(flavor): and it must NOT destructively consume N+1's pending descriptor, "
          + "which N+1's own callback still needs")

      // Steps 4-5, the next coalescer tick: every other full-load rule passes, so rule 2 (a load in
      // flight) alone stops the straddling-load defect's patch into a doomed document.
      XCTAssertEqual(
        strategy(
          body: "<p>a third keystroke</p>",
          bufnr: alreadyShowing.sourceBufnr,
          liveDocument: liveSlot,
          loadInFlight: latest != nil),
        .fullLoad,
        "\(flavor): with N+1 outstanding the tick must NOT choose .inPlace. Choosing it "
          + "here patches a body into the document N+1 is about to replace, and the "
          + "commit then reverts the patch — the visible flicker")

      // Step 6: N+1 commits.
      callback(navigation: navigationNPlus1, succeeded: true)
      XCTAssertNil(
        latest,
        "\(flavor): N+1's own callback must stop the window awaiting a navigation, whatever"
          + " became of N")
      XCTAssertEqual(
        liveSlot, documentNPlus1,
        "\(flavor): the live slot must hold D_N+1, NOT nil or D_N. nil means a callback of N"
          + " consumed the descriptor in step 3, which forces a pointless extra full load")
      XCTAssertNil(
        pendingSlot, "\(flavor): the descriptor moved to the live slot, so nothing pends")

      // Step 7: the very next edit is therefore the cheap in-place patch, instead of
      // another ~2 MiB navigation.
      let nextBody = "<p>after the straddle</p>"
      XCTAssertEqual(
        strategy(
          body: nextBody,
          bufnr: documentNPlus1Bufnr,
          liveDocument: liveSlot,
          loadInFlight: latest != nil),
        .inPlace(body: nextBody),
        "\(flavor): once N+1 settles, nothing in flight and a correct live descriptor let"
          + " rules 2, 3 and 4 pass; a window still awaiting N would take a full load here")
    }
  }

  // MARK: - the three outcomes are mutually distinguishable values

  /// A caller's `switch` is only as safe as the type's ability to tell its cases apart.
  /// `.discard` and `.commit(nil)` are the pair that matters — one preserves a live
  /// document, the other erases it — but all three are pinned, so no future
  /// `Equatable` hand-rolling (or a `commit` payload made non-optional and defaulted)
  /// can quietly collapse two of them into one.
  func testLoadCommitOutcomeCasesAreMutuallyDistinguishable() {
    let discard = PreviewScrollSeam.LoadCommitOutcome.discard
    let stillOutstanding = PreviewScrollSeam.LoadCommitOutcome.stillOutstanding
    let commitNothing = PreviewScrollSeam.LoadCommitOutcome.commit(nil)
    XCTAssertNotEqual(
      discard, stillOutstanding,
      "`.discard` ends the load and clears the pending descriptor; "
        + "`.stillOutstanding` must change nothing at all")
    XCTAssertNotEqual(
      discard, commitNothing,
      "the distinction the straddling-load defect missed: a FAILED last load leaves "
        + "the live document alone, a SUCCESSFUL one with nothing staged erases it")
    XCTAssertNotEqual(
      stillOutstanding, commitNothing,
      "a superseded load's callback must never be mistaken for the commit of a load "
        + "that staged nothing")
    XCTAssertNotEqual(
      commitNothing, .commit(documentN),
      "and the commit payload participates in equality, so committing a descriptor is "
        + "distinguishable from clearing the live slot")
  }

  // MARK: - the saved scroll fraction (S6 to S8)

  /// A JavaScriptCore context standing in for a preview page: `prelude` defines the `window` and
  /// `document` stubs a generated script reads, and every exception a script throws is kept in
  /// `errors`, since the state script swallows its own.
  private final class Page {
    let context: JSContext = JSContext()
    private(set) var errors: [String] = []

    init(_ prelude: String) {
      context.exceptionHandler = { [weak self] _, exception in
        self?.errors.append(exception?.toString() ?? "an exception with no value")
      }
      context.evaluateScript(prelude)
    }

    func run(_ script: String) {
      context.evaluateScript(script)
    }

    /// `expr`'s value as a number, or `nil` when it is not one, such as `undefined`.
    func number(_ expr: String) -> Double? {
      guard let value = context.evaluateScript(expr), value.isNumber else { return nil }
      return value.toDouble()
    }

    /// `expr`'s value as JavaScript prints it.
    func text(_ expr: String) -> String {
      context.evaluateScript(expr)?.toString() ?? "nil"
    }
  }

  /// The stubs `scrollFractionJS` runs against: `__wolfScrollFraction` records each fraction it
  /// is called with in `__calls`, and the animation frame and `document.fonts.ready` callbacks
  /// are queued in `__rafs` and `__fonts` for the test to run.
  private let fractionPrelude = """
    var window = this;
    var __calls = [];
    var __rafs = [];
    var __fonts = [];
    window.__wolfUserScrolled = false;
    window.__wolfScrollFraction = function (f) { __calls.push(Number(f)); };
    window.requestAnimationFrame = function (f) { __rafs.push(f); };
    var document = { fonts: { ready: { then: function (f) { __fonts.push(f); } } } };
    """

  /// The stubs `stateScriptJS` runs against: a 500-point viewport over a 2500-point document,
  /// so the scrollable height is 2000, with no source anchors. `scrollTo` moves `scrollY` at
  /// once and records the offset in `__scrolls`, and each posted message lands in `__posts`.
  private var statePrelude: String {
    """
    var window = this;
    var __posts = [];
    var __scrolls = [];
    window.innerHeight = 500;
    window.scrollY = 0;
    window.scrollTo = function (x, y) { __scrolls.push(y); window.scrollY = y; };
    window.addEventListener = function () {};
    window.requestAnimationFrame = function () {};
    window.webkit = { messageHandlers: { \(PreviewScrollSeam.stateHandlerName): {
      postMessage: function (m) { __posts.push(m); } } } };
    var document = {
      documentElement: { scrollHeight: 2500 },
      body: null,
      getElementById: function () { return null; },
      querySelectorAll: function () { return []; }
    };
    """
  }

  /// S6: the saved scroll is the share of the scrollable height above the viewport, from 0 to 1.
  func testScrollFractionIsTheShareOfTheScrollableHeightAboveTheViewport() {
    func fraction(_ scrollY: Double, _ max: Double) -> Double {
      PreviewScrollSeam.scrollFraction(
        PreviewScrollSeam.ScrollState(anchorTop: nil, scrollY: scrollY, maxScrollY: max))
    }
    XCTAssertEqual(
      fraction(250, 1000), 0.25, accuracy: 1e-12,
      "250 points down a scrollable height of 1000 is a quarter of the way; 0 means the max is"
        + " not read, and 250 that scrollY is saved unscaled")
    XCTAssertEqual(
      fraction(1500, 1000), 1,
      "a scrollY past the scrollable height, as an elastic overscroll reports, must clamp to 1")
    XCTAssertEqual(
      fraction(-40, 1000), 0, "a negative scrollY, an overscroll at the top, must clamp to 0")
    XCTAssertEqual(
      fraction(0, 0), 0,
      "a page shorter than its viewport has no scrollable height, so its fraction is 0; NaN"
        + " means 0 / 0 is not guarded")
    XCTAssertEqual(
      fraction(250, -10), 0, "a negative scrollable height must give 0, as no height does")
    let nonFinite: [(Double, Double)] = [
      (.nan, 1000), (250, .nan), (.infinity, 1000), (250, .infinity),
    ]
    for (scrollY, max) in nonFinite {
      XCTAssertEqual(
        fraction(scrollY, max), 0,
        "a non-finite scrollY \(scrollY) or height \(max) must give 0, never a value the"
          + " store writes as a non-number")
    }
  }

  /// S7: the restore scrolls to the fraction at once, then again on the next animation frame and
  /// when the fonts settle, each re-apply skipped once the user has scrolled.
  func testScrollFractionJSRestoresAndReappliesUnlessTheUserScrolled() {
    let js = PreviewScrollSeam.scrollFractionJS(0.25)

    let scrolled = Page(fractionPrelude)
    scrolled.run(js)
    XCTAssertEqual(scrolled.errors, [], "the generated JS must run without an exception: \(js)")
    XCTAssertEqual(
      scrolled.text("JSON.stringify(__calls)"), "[0.25]",
      "the JS must call __wolfScrollFraction(0.25) once, at once: \(js)")
    XCTAssertEqual(
      scrolled.number("__rafs.length"), 1,
      "the JS must queue one re-apply for the next animation frame, since the page may lay out"
        + " after didFinish: \(js)")
    XCTAssertEqual(
      scrolled.number("__fonts.length"), 1,
      "the JS must queue one re-apply on document.fonts.ready, since the inlined fonts settle"
        + " layout late: \(js)")
    scrolled.run("window.__wolfUserScrolled = true; __rafs.forEach(function (f) { f(); });")
    scrolled.run("__fonts.forEach(function (f) { f(); });")
    XCTAssertEqual(
      scrolled.text("JSON.stringify(__calls)"), "[0.25]",
      "after a user scroll, neither re-apply may scroll again; a second or third call means a"
        + " re-apply lost its !window.__wolfUserScrolled guard and yanks the user back: \(js)")

    let still = Page(fractionPrelude)
    still.run(js)
    still.run("__rafs.forEach(function (f) { f(); }); __fonts.forEach(function (f) { f(); });")
    XCTAssertEqual(
      still.text("JSON.stringify(__calls)"), "[0.25,0.25,0.25]",
      "with no user scroll, both re-applies must scroll to the fraction again; one call means"
        + " the re-applies never run, so the guard above proves nothing: \(js)")

    let clamps: [(Double, String)] = [(1.5, "1"), (-0.5, "0"), (.nan, "0"), (.infinity, "0")]
    for (given, sent) in clamps {
      let page = Page(fractionPrelude)
      let clamped = PreviewScrollSeam.scrollFractionJS(given)
      page.run(clamped)
      XCTAssertEqual(
        page.text("String(__calls[0])"), sent,
        "a saved fraction of \(given) must be sent as \(sent); undefined with an exception"
          + " \(page.errors) means a non-finite value reached the JS as a bare identifier:"
          + " \(clamped)")
    }
  }

  /// S8: the page posts its scrollable height with each state, and `__wolfScrollFraction` scrolls
  /// to that share of it through `moveTo`, clearing a user scroll first.
  func testTheStateScriptPostsTheScrollableHeightAndScrollsAFractionThroughMoveTo() {
    let page = Page(statePrelude)
    page.run(PreviewScrollSeam.stateScriptJS())
    XCTAssertEqual(page.errors, [], "the stub page must run the state script without an exception")
    XCTAssertEqual(
      page.number("__posts.length").map { $0 >= 1 }, true,
      "premise: the state script must post its state at load; no post means a stub is missing"
        + " and the script's own try/catch swallowed the error")
    XCTAssertEqual(
      page.number("__posts[__posts.length - 1].m"), 2000,
      "each post must carry m, the scrollable height: 2500 - 500 = 2000. nil means post omits"
        + " m, so the Swift side reads every fraction as 0")
    XCTAssertEqual(page.number("__posts[__posts.length - 1].s"), 0, "premise: the page is at 0")

    let posted = page.number("__posts.length") ?? 0
    page.run("window.__wolfUserScrolled = true; window.__wolfScrollFraction(0.25);")
    XCTAssertEqual(page.errors, [], "__wolfScrollFraction(0.25) must run without an exception")
    XCTAssertEqual(
      page.text("JSON.stringify(__scrolls)"), "[500]",
      "a quarter of the scrollable height 2000 is 500, so the page must scroll there once; []"
        + " means __wolfScrollFraction is missing or does not scroll")
    XCTAssertEqual(
      page.text("String(window.__wolfProgrammatic)"), "true",
      "the scroll must go through moveTo, which arms __wolfProgrammatic; false means it scrolls"
        + " around moveTo, and its scroll event is taken for the user's")
    XCTAssertEqual(
      page.text("String(window.__wolfUserScrolled)"), "false",
      "__wolfScrollFraction must clear __wolfUserScrolled, as __wolfRestore does, or the"
        + " re-applies of scrollFractionJS stay skipped after any earlier user scroll")
    XCTAssertEqual(
      page.number("__posts.length").map { $0 > posted }, true,
      "__wolfScrollFraction must post the new state, so the Swift cache sees the restored offset")
    XCTAssertEqual(
      page.number("__posts[__posts.length - 1].s"), 500,
      "the post after the scroll must carry the restored offset 500")
  }
}
