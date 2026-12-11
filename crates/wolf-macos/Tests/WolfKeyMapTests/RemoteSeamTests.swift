// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// `RemoteSeam`: the machine and path Open Remote Folder takes from its fields, and the path a
/// tab on another machine's Open File takes.
final class RemoteSeamTests: XCTestCase {

  /// RT6: a typed or pasted machine and path lose their spaces and line breaks, a pasted path's
  /// trailing newline included, and a blank machine or path opens nothing.
  func testOpenRemoteFolderTrimsItsFieldsAndRefusesABlankOne() {
    let folder = RemoteSeam.folder(machine: " devbox\n", path: "~/p\n")
    XCTAssertEqual(
      folder.map { [$0.machine, $0.path] }, ["devbox", "~/p"],
      "a machine and a path typed with spaces and a pasted newline must open devbox's ~/p, as"
        + " [machine, path]; nil means the fields were refused")
    let blanks: [(machine: String, path: String)] = [
      ("", "~/p"), (" \n", "~/p"), ("devbox", ""), ("devbox", " \n"),
    ]
    for row in blanks {
      let got = RemoteSeam.folder(machine: row.machine, path: row.path)
      XCTAssertNil(
        got,
        "machine \(String(reflecting: row.machine)) and path \(String(reflecting: row.path))"
          + " must open nothing, since one is blank; it answered \(String(describing: got))")
    }
  }

  /// RT7: Open File in a tab on another machine takes a typed path, absolute or relative to the
  /// session's folder, trimmed, and refuses a blank one and one from `~`, which Neovim would open
  /// as a file named `~` under the folder.
  func testATypedPathIsTrimmedAndRefusedFromTheHome() {
    let kept: [(typed: String, want: String)] = [
      ("/abs/f.md", "/abs/f.md"),
      (" rel/f.md\n", "rel/f.md"),
    ]
    for row in kept {
      XCTAssertEqual(
        RemoteSeam.typedPath(row.typed), row.want,
        "the typed path \(String(reflecting: row.typed)) must open \(row.want); nil means it"
          + " was refused")
    }
    for typed in ["", "  \n", "~/f.md", "~"] {
      let got = RemoteSeam.typedPath(typed)
      XCTAssertNil(
        got,
        "the typed path \(String(reflecting: typed)) must be refused; it answered"
          + " \(String(describing: got))")
    }
  }
}
