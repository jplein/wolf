// What a failed page wait reports: the app's journal of a page's loads and its record of the load.

import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// What `pageLoadReport(of:in:now:)`, which `waitForLoadedPage`'s failure message holds, reads of
/// a loaded preview's page: the journal the app keeps of the window's loads and their callbacks,
/// and the app's record of the window's load.
@MainActor
final class PageLoadReportTests: XCTestCase {
  /// LR1. A loaded preview's journal opens with its web view's making and holds its last load's
  /// issue, admission, start, commit and finish, each callback the latest navigation's, and the
  /// report quotes the journal and the load the container last gave the page.
  func testALoadedPagesJournalHoldsEachStepOfItsLastLoad() {
    guard let fixture = settledFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    let events = container.previewLoadJournals[win]?.entries.map(\.event) ?? []
    guard events.first == .created, let last = events.lastIndex(where: Self.isIssue),
      case .issued(let base) = events[last]
    else {
      XCTFail(
        "a loaded page's journal must open with its web view's making and hold an issued load:"
          + " \(events)")
      return
    }
    // The callbacks of a navigation the last load superseded are another's, and not asserted.
    XCTAssertEqual(
      events[last...].filter { $0 == events[last] || Self.navigation(of: $0) == .latest },
      [.issued(base), .started(.latest), .committed(.latest), .finished(.latest)],
      "after the last load's issue the journal must hold that load's start, commit and finish, and"
        + " no other callback of the latest navigation: \(events)")
    XCTAssertTrue(
      events[last...].contains(.policy(admitted: true, url: base, isOther: true)),
      "after the last load's issue the journal must hold its navigation's admission: \(events)")
    let now = ProcessInfo.processInfo.systemUptime
    let report = pageLoadReport(of: win, in: container, now: now)
    let quoted = container.previewLoadJournals[win]?.report(now: now) ?? "(no journal)"
    XCTAssertTrue(
      report.contains(quoted), "the report must quote the window's journal, \(quoted): \(report)")
    XCTAssertTrue(
      report.contains(String(describing: container.lastPreviewLoads[win])),
      "the report must quote the load the container last gave the page: \(report)")
  }

  /// LR2. A failure, a provisional failure and the end of the content process, given to a loaded
  /// page's navigation delegate, end its journal, each failure with its error as `describe(_:)`
  /// gives it and as a callback the window did not await, and the report quotes them. The test
  /// makes the calls itself: on this worker a navigation the policy cancels brought no failure,
  /// and WebKit's `_killWebContentProcess` no end.
  func testFailuresAndTheContentProcessEndReachTheJournal() {
    guard let fixture = settledFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    guard let delegate = container.previewNavDelegates[win] else {
      XCTFail("premise: a loaded page's window has a navigation delegate")
      return
    }
    let error = NSError(
      domain: "WolfMacOSTests", code: 7, userInfo: [NSLocalizedDescriptionKey: "a probe failed"])
    delegate.webView(fixture.web, didFail: nil, withError: error)
    delegate.webView(fixture.web, didFailProvisionalNavigation: nil, withError: error)
    delegate.webViewWebContentProcessDidTerminate(fixture.web)
    let events = container.previewLoadJournals[win]?.entries.map(\.event) ?? []
    let described = PreviewSeam.LoadJournal.describe(error)
    XCTAssertEqual(
      Array(events.suffix(3)),
      [
        .failed(.unawaited, described), .failedProvisionally(.unawaited, described),
        .contentProcessEnded,
      ],
      "the journal must end with the failure and the provisional failure, each a callback the"
        + " window did not await, and the content process's end: \(events)")
    let now = ProcessInfo.processInfo.systemUptime
    let report = pageLoadReport(of: win, in: container, now: now)
    let quoted = container.previewLoadJournals[win]?.report(now: now) ?? "(no journal)"
    XCTAssertTrue(
      report.contains(quoted), "the report must quote the window's journal, \(quoted): \(report)")
  }

  /// A preview whose page has finished loading and whose window awaits no load; `nil`, with the
  /// test failed, when either does not happen.
  private func settledFixture(file: StaticString = #filePath, line: UInt = #line)
    -> PreviewViewFixture?
  {
    guard let fixture = PreviewViewFixture(file: file, line: line) else { return nil }
    let container = fixture.container
    let win = fixture.previewWin
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    let settled = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return container.previewNavigations[win] == nil
    }
    guard settled else {
      let report = pageLoadReport(of: win, in: container, now: ProcessInfo.processInfo.systemUptime)
      XCTFail(
        "premise: the window of a loaded page must come to await no load: \(report)", file: file,
        line: line)
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  private static func isIssue(_ event: PreviewSeam.LoadJournal.Event) -> Bool {
    if case .issued = event { return true }
    return false
  }

  /// The navigation `event` is a callback of, or `nil` for an event of none.
  private static func navigation(of event: PreviewSeam.LoadJournal.Event)
    -> PreviewSeam.LoadJournal.Navigation?
  {
    switch event {
    case .started(let navigation), .committed(let navigation), .finished(let navigation),
      .failed(let navigation, _), .failedProvisionally(let navigation, _):
      return navigation
    case .created, .issued, .policy, .contentProcessEnded:
      return nil
    }
  }
}
