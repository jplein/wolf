// What a page script that does not settle within its bound reports, as `runInPage` gives it.

import WebKit
import XCTest

@testable import WolfMacOS

/// What `runInPage(_:in:)`, which `evaluateInPage` runs too, reports of a script in a loaded
/// preview's page that gave no answer within its bound: whether it settled in a further wait as
/// long and how long after its call, and what the web view and WebKit's processes held at the
/// bound and at the end of that wait. Each test gives its script a bound of a few seconds, so
/// neither waits `PreviewViewFixture.pageTimeout`.
///
/// | ID | Test |
/// | --- | --- |
/// | SR1 | `testAScriptThatNeverSettlesIsReportedAsStalled` |
/// | SR2 | `testAScriptThatSettlesLateIsReportedAsSlowWithItsTime` |
@MainActor
final class PageScriptReportTests: XCTestCase {
  /// SR1's bound.
  private static let stalledBound: TimeInterval = 1
  /// How long after SR1 schedules the page's garbage the page makes it: time for SR1's call to
  /// reach the page first.
  private static let garbageDelay: TimeInterval = 0.1
  /// SR2's bound: longer than the call's latency measured on a loaded worker, so that a script
  /// that runs a little past it settles within the further wait.
  private static let slowBound: TimeInterval = 5
  /// How long SR2's script runs before it answers: past `slowBound`, so it never settles within
  /// it.
  private static let slowRun: TimeInterval = 5.5

  /// SR1. A script that awaits a promise nothing resolves is reported as stalled: it did not
  /// settle within its bound nor in the further wait, and the report reads the web view's
  /// content process at the bound and at the end of that wait.
  ///
  /// The script holds its promise in a global of its content world: one that nothing holds is
  /// collected, and WebKit then ends the call with an exception, which `runInPage` reads as the
  /// script having settled. The page makes garbage while the call waits, so that a script whose
  /// promise nothing holds is ended within the further wait and fails the test.
  func testAScriptThatNeverSettlesIsReportedAsStalled() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let bound = Self.stalledBound
    let garbage = """
      setTimeout(() => {
        for (let i = 0; i < 400; i++) { new Array(250000).fill({ i }); }
      }, delay);
      return 'scheduled';
      """
    guard fixture.evaluateInPage(garbage, arguments: ["delay": Self.garbageDelay * 1000]) != nil
    else { return }
    let report = Self.failure(
      of: runInPage(
        "window.__never = new Promise(() => {});\nawait window.__never;\nreturn 'settled';",
        in: fixture.web, timeout: bound))
    let head =
      "the script did not settle within \(bound) s. It did not settle in a further \(bound) s"
      + " either. At the bound, "
    XCTAssertTrue(
      report.hasPrefix(head), "a script that never settles must be reported as stalled: \(report)")
    let moments = report.dropFirst(head.count).components(
      separatedBy: ". At the end of the further wait, ")
    XCTAssertEqual(
      moments.count, 2, "the report must read the page at the bound and at the end: \(report)")
    for (moment, reading) in zip(["the bound", "the end of the further wait"], moments) {
      XCTAssertNotNil(
        reading.range(of: #"its content process \d+, started"#, options: .regularExpression),
        "the report must read the web view's content process at \(moment): \(report)")
    }
  }

  /// SR2. A script that runs past its bound and answers within the further wait is reported as
  /// slow, with the time from its call to its answer, which is no less than the time it ran.
  func testAScriptThatSettlesLateIsReportedAsSlowWithItsTime() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let bound = Self.slowBound
    let script = """
      const end = performance.now() + \(Self.slowRun * 1000);
      while (performance.now() < end) {}
      return 'late';
      """
    let report = Self.failure(of: runInPage(script, in: fixture.web, timeout: bound))
    let head = "the script did not settle within \(bound) s. It settled "
    guard report.hasPrefix(head) else {
      XCTFail("a script that settles in the further wait must be reported as slow: \(report)")
      return
    }
    let time = Double(report.dropFirst(head.count).prefix { $0 != " " })
    XCTAssertGreaterThanOrEqual(
      time ?? 0, Self.slowRun,
      "the report must give the time from the call to the answer, no less than the \(Self.slowRun)"
        + " s the script ran: \(report)")
  }

  /// A preview whose page has finished loading; `nil`, with the test failed, when either does
  /// not happen.
  private func loadedFixture(file: StaticString = #filePath, line: UInt = #line)
    -> PreviewViewFixture?
  {
    guard let fixture = PreviewViewFixture(file: file, line: line) else { return nil }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// The reason `result` gives for no answer, or a line saying it answered.
  private static func failure(of result: Result<String, PageScriptError>) -> String {
    switch result {
    case .success(let value):
      return "(the script answered \(value))"
    case .failure(let error):
      return error.description
    }
  }
}
