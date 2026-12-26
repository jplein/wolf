// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class PreviewSeamTests: XCTestCase {

  // MARK: - winsNeedingReload: first bind always reloads

  func testFirstBindNeedsReload() {
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: [:])),
      Set<Int64>([10]),
      "a preview win with no prior loaded entry must reload on first bind")
  }

  // MARK: - winsNeedingReload: an EMPTY loaded map reloads EVERY current win

  func testEmptyLoadedReloadsEveryCurrentWin() {
    // An empty `loaded` map, as before any load, must reload every bound preview window.
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 6, theme: "traditional"),
      12: PreviewSeam.PreviewLoad(sourceBufnr: 3, bodyVersion: 7, theme: "traditional"),
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: [:])),
      Set<Int64>([10, 11, 12]),
      "with an empty loaded map every current preview window must reload")
  }

  // MARK: - winsNeedingReload: source buffer changed at an EQUAL version (THE regression)

  func testSourceBufnrChangedSameVersionNeedsReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>([10]),
      "a reused preview pane switching sources at an equal body version must still reload")
  }

  // MARK: - winsNeedingReload: body version advanced for the same source buffer

  func testVersionAdvancedSameBufnrNeedsReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 6, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>([10]),
      "a new body for the same source (advanced version) must reload the preview")
  }

  // MARK: - winsNeedingReload: identical (win, bufnr, version, theme) is a no-op

  func testIdenticalIsNoReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>(),
      "an unchanged (win, sourceBufnr, bodyVersion, theme) must NOT reload (no redundant render)")
  }

  // MARK: - winsNeedingReload: wins are judged independently

  func testMultipleWinsIndependent() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 6, theme: "traditional"),
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 7, theme: "traditional"),
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>([11]),
      "only the win whose load changed reloads; an unchanged win is left alone")
  }

  // MARK: - winsNeedingReload: two wins previewing the SAME source both reload

  func testTwoWinsSameSourceBothReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 6, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 6, theme: "traditional"),
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>([10, 11]),
      "two panes previewing the same source must EACH reload on a source edit (keyed by win)")
  }

  // MARK: - winsNeedingReload: a win present only in `loaded` is never returned

  func testDroppedWinNotReturned() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      99: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 3, theme: "traditional"),
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>(),
      "only `current` is iterated; a win dropped from `current` is never returned")
  }

  // MARK: - winsNeedingReload: an empty `current` reloads nothing

  func testEmptyCurrentIsNoReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional")
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: [:], loaded: loaded)),
      Set<Int64>(),
      "no current previews means nothing to reload regardless of prior loads")
  }

  // MARK: - winsNeedingReload: a pane's theme changed at an equal source and version (S1)

  func testAThemeChangeAloneNeedsReload() {
    let loaded: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "traditional"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 6, theme: "modern"),
    ]
    let current: [Int64: PreviewSeam.PreviewLoad] = [
      10: PreviewSeam.PreviewLoad(sourceBufnr: 1, bodyVersion: 5, theme: "manuscript"),
      11: PreviewSeam.PreviewLoad(sourceBufnr: 2, bodyVersion: 6, theme: "modern"),
    ]
    XCTAssertEqual(
      Set(PreviewSeam.winsNeedingReload(current: current, loaded: loaded)),
      Set<Int64>([10]),
      "win 10's pane changed theme at the same source and version, and must reload in the new"
        + " one; win 11's three fields are its last load's and must not. An empty set leaves"
        + " win 10's page in the old theme")
  }

  // MARK: - clickFocus: the message-handler name is the pane-focus channel

  func testClickFocusHandlerName() {
    XCTAssertEqual(
      PreviewSeam.clickFocusHandlerName, "wolfPaneFocus",
      "the click-to-focus message handler must be named `wolfPaneFocus`")
  }

  // MARK: - clickFocus: the injected JS is a capture-phase mousedown that posts to the handler

  func testClickFocusJSCaptureMousedownPostsToHandler() {
    let js = PreviewSeam.clickFocusJS()
    XCTAssertTrue(
      js.contains("mousedown"),
      "the click-to-focus JS must listen for `mousedown`: \(js)")
    XCTAssertTrue(
      js.contains("true"),
      "the listener must register in the CAPTURE phase (the `true` argument): \(js)")
    XCTAssertTrue(
      js.contains("window.webkit.messageHandlers.wolfPaneFocus"),
      "the JS must post to the `wolfPaneFocus` script message handler: \(js)")
  }

  // MARK: - AppLoads: a preview admits only a navigation that answers a load it issued

  private let issuedBase = URL(fileURLWithPath: "/w/doc.md")
  private let foreignURL = URL(fileURLWithPath: "/w/elsewhere.html")

  func testAnIssuedLoadIsAdmittedOnce() {
    var loads = PreviewSeam.AppLoads()
    loads.issue(baseURL: issuedBase)
    XCTAssertTrue(
      loads.admit(url: issuedBase, isOther: true),
      "an `.other` navigation to the base of a load the container issued must be admitted;"
        + " refused, the preview never shows the document it was handed")
    XCTAssertFalse(
      loads.admit(url: issuedBase, isOther: true),
      "a second navigation to the same base must be refused: the one load was answered, so"
        + " a page that navigates to its own URL again would replace itself unchecked")
  }

  func testAForeignURLIsRefusedAndLeavesTheLoadPending() {
    var loads = PreviewSeam.AppLoads()
    loads.issue(baseURL: issuedBase)
    XCTAssertFalse(
      loads.admit(url: foreignURL, isOther: true),
      "an `.other` navigation to a URL no load was issued for, a meta refresh's target, must"
        + " be refused even while a load is pending")
    XCTAssertTrue(
      loads.admit(url: issuedBase, isOther: true),
      "refusing a foreign URL must leave the issued load pending; refused here, a page's"
        + " navigation would cancel the app's next document")
  }

  func testANonOtherNavigationToTheBaseIsRefused() {
    var loads = PreviewSeam.AppLoads()
    loads.issue(baseURL: issuedBase)
    XCTAssertFalse(
      loads.admit(url: issuedBase, isOther: false),
      "a non-`.other` navigation to the base, such as a reload or a form, must be refused:"
        + " a meta refresh to the document itself arrives as a reload")
  }

  func testALoadWithoutABaseIsAdmittedAsAboutBlank() {
    var loads = PreviewSeam.AppLoads()
    loads.issue(baseURL: nil)
    XCTAssertTrue(
      loads.admit(url: URL(string: "about:blank"), isOther: true),
      "a load issued with no base, an unsaved buffer's, must be admitted as `about:blank`,"
        + " the URL WebKit reports for it; refused, an unsaved buffer previews nothing")
  }

  func testNothingIsAdmittedBeforeALoad() {
    var loads = PreviewSeam.AppLoads()
    XCTAssertFalse(
      loads.admit(url: issuedBase, isOther: true),
      "with no load issued nothing may be admitted, or any `.other` navigation a page makes"
        + " replaces it")
  }

  // MARK: - LoadJournal: what a page web view's loads did, for a failure message

  func testAJournalKeepsItsNewestEntriesAndCountsTheDropped() {
    let capacity = PreviewSeam.LoadJournal.capacity
    let extra = 3
    var journal = PreviewSeam.LoadJournal()
    for at in 0..<(capacity + extra) {
      journal.record(.created, at: TimeInterval(at))
    }
    XCTAssertEqual(
      journal.entries.map(\.at), (extra..<(capacity + extra)).map { TimeInterval($0) },
      "a journal past its capacity must keep its newest entries, oldest first; one that kept"
        + " every entry would grow on each load of a window pinned on full loads")
    XCTAssertEqual(
      journal.dropped, extra, "a journal must count the entries it dropped to keep its capacity")
    XCTAssertTrue(
      journal.report(now: 100).hasPrefix("\(extra) earlier entries dropped; "),
      "a journal's report must open with the count of the entries it dropped:"
        + " \(journal.report(now: 100))")
  }

  func testAJournalReportsEachEntrysAgeAndAnErrorsDomainCodeAndDescription() {
    var journal = PreviewSeam.LoadJournal()
    journal.record(.issued("wolf-preview:/w/doc.md"), at: 10)
    journal.record(.finished(.latest), at: 12.5)
    XCTAssertEqual(
      journal.report(now: 15),
      "issued wolf-preview:/w/doc.md 5.000 s ago; finished (latest) 2.500 s ago",
      "a journal's report must give each entry, oldest first, with how long before `now` it was"
        + " recorded")
    let error = NSError(
      domain: "WolfKeyMapTests", code: 7, userInfo: [NSLocalizedDescriptionKey: "a probe failed"])
    XCTAssertEqual(
      PreviewSeam.LoadJournal.describe(error), "WolfKeyMapTests 7: a probe failed",
      "a failure's event must carry its error's domain, code and description")
  }
}
