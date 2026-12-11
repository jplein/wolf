// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class CwdTitleSeamTests: XCTestCase {

  /// A representative home directory used across cases.
  private let home = "/Users/jane"

  // MARK: - cwd under home => abbreviated

  func testCwdUnderHomeIsAbbreviated() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/Users/jane/Git/wolf", home: home), "~/Git/wolf",
      "a cwd under home must abbreviate the home prefix to \"~/\"")
  }

  // MARK: - cwd exactly equals home => "~"

  func testCwdEqualsHomeIsTilde() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: home, home: home), "~",
      "a cwd equal to home must abbreviate to a bare \"~\"")
  }

  // MARK: - cwd NOT under home => verbatim

  func testCwdNotUnderHomeIsVerbatim() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/etc", home: home), "/etc",
      "a cwd outside home must be returned verbatim (full absolute path)")
  }

  // MARK: - prefix-collision guard (segment-boundary match only)

  func testPrefixCollisionIsNotAbbreviated() {
    // "/Users/janet/x" shares the text prefix "/Users/jane" but is not under it (next char is "t"),
    // so it is returned verbatim, not "~t/x".
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/Users/janet/x", home: home), "/Users/janet/x",
      "a path that only shares a textual prefix (not a segment boundary) must not abbreviate")
  }

  // MARK: - home WITH a trailing slash normalizes identically

  func testTrailingSlashHomeNormalizesIdentically() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/Users/jane/Git/wolf", home: "/Users/jane/"), "~/Git/wolf",
      "one trailing slash on home must be stripped, yielding the same abbreviation")
  }

  // MARK: - empty cwd => ""

  func testEmptyCwdIsEmptyString() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "", home: home), "",
      "an empty cwd must yield an empty string")
  }

  // MARK: - all-whitespace cwd => ""

  func testWhitespaceCwdIsEmptyString() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "   ", home: home), "",
      "an all-whitespace cwd must yield an empty string")
  }

  // MARK: - empty home disables abbreviation => verbatim

  func testEmptyHomeReturnsCwdVerbatim() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/Users/jane/Git/wolf", home: ""), "/Users/jane/Git/wolf",
      "an empty home must disable abbreviation and return the cwd unchanged")
  }

  // MARK: - deep nested path preserves all trailing segments

  func testDeepNestedPathPreservesAllSegments() {
    XCTAssertEqual(
      CwdTitleSeam.displayTitle(cwd: "/Users/jane/a/b/c/d", home: home), "~/a/b/c/d",
      "a deeply nested cwd must keep every trailing segment after the home prefix")
  }

  // MARK: - RT2: a window on another machine's session

  /// RT2: a window on another machine's session is titled `<machine>:<directory>` with the
  /// directory in full, since this Mac's home says nothing of that machine's paths, and `"Wolf"`
  /// with no directory; with no machine the home is still `~`.
  func testATitleOnAnotherMachineNamesItWithTheWholePath() {
    let rows: [(cwd: String, machine: String, want: String, why: String)] = [
      ("/Users/jane/p", "devbox", "devbox:/Users/jane/p", "a directory on devbox, in full"),
      ("", "devbox", "Wolf", "no directory, on devbox"),
      ("/Users/jane/p", "", "~/p", "a directory of this machine, under its home"),
    ]
    for row in rows {
      XCTAssertEqual(
        CwdTitleSeam.windowTitle(cwd: row.cwd, home: home, machine: row.machine), row.want,
        "the title of \(row.why) must be \"\(row.want)\"")
    }
    XCTAssertEqual(
      CwdTitleSeam.windowTitle(cwd: "/Users/jane/p", home: home), "~/p",
      "a title asked with no machine must be this machine's, with home as `~`")
  }

  // MARK: - the title cache answers a title only when the cwd changes

  /// M7: a render pass sets its window's title only when its directory changed: the first
  /// update and each change answer the title, `"Wolf"` for no directory, and a repeat nothing.
  func testTitleCacheAnswersOnlyAChange() {
    var cache = CwdTitleSeam.TitleCache()
    let steps: [(cwd: String, want: String?, meaning: String)] = [
      ("/Users/jane/Git/wolf", "~/Git/wolf", "the first update must answer its title"),
      ("/Users/jane/Git/wolf", nil, "a repeat of the same cwd must answer nothing"),
      ("", "Wolf", "a change to no directory must answer the app's name"),
      ("", nil, "a repeat of no directory must answer nothing"),
      ("/etc", "/etc", "a change to a cwd outside home must answer it verbatim"),
    ]
    for (index, step) in steps.enumerated() {
      let got = cache.update(cwd: step.cwd, home: home)
      XCTAssertEqual(
        got, step.want,
        "update \(index) to \"\(step.cwd)\" answered \(String(describing: got)): \(step.meaning);"
          + " a title for a repeat means every render pass sets the title again, and nil for"
          + " a change that a new directory is not shown")
    }
  }
}
