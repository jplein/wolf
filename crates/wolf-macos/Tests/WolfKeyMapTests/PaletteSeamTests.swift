// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class PaletteSeamTests: XCTestCase {

  // MARK: - isPaletteTrigger

  /// One `isPaletteTrigger` table row: (description, charactersIgnoringModifiers,
  /// command, expected).
  private struct TriggerCase {
    let desc: String
    let chars: String
    let command: Bool
    let expected: Bool
  }

  func testIsPaletteTriggerTable() {
    let cases: [TriggerCase] = [
      // --- The trigger: Command held, letter p --------------------------
      TriggerCase(
        desc: "Command+'p' (lowercase) => true",
        chars: "p", command: true, expected: true),
      TriggerCase(
        // With Command+Shift held, charactersIgnoringModifiers carries
        // the uppercase `P`; the predicate must match case-insensitively.
        desc: "Command+'P' (uppercase, i.e. Command+Shift+P) => true",
        chars: "P", command: true, expected: true),
      // --- Missing the required modifier --------------------------------
      TriggerCase(
        desc: "plain 'p' (command not held) => false",
        chars: "p", command: false, expected: false),
      // --- Right modifier, wrong letter ---------------------------------
      TriggerCase(
        // Guards against confusing the palette chord with the picker's
        // Command+O: the palette seam matches "p", not "o".
        desc: "Command+'o' (wrong letter, the picker chord) => false",
        chars: "o", command: true, expected: false),
      // --- No first scalar ----------------------------------------------
      TriggerCase(
        desc: "empty string (no first scalar) => false",
        chars: "", command: true, expected: false),
    ]

    for c in cases {
      let got = PaletteSeam.isPaletteTrigger(
        charactersIgnoringModifiers: c.chars, command: c.command)
      XCTAssertEqual(got, c.expected, "case: \(c.desc)")
    }
  }

  // MARK: - recentOpen

  /// A recent folder of this machine is Open Folder on its path, and one of another machine,
  /// which the palette's Open Recent rows and File > Open Recent name alike, is Open Remote
  /// Folder on that machine, never Open Folder on its path here.
  func testRecentOpenTable() {
    let cases: [(machine: String, path: String, expected: PaletteSeam.RecentOpen)] = [
      ("", "/w/a", .folder(path: "/w/a")),
      ("devbox", "/w/a", .remoteFolder(machine: "devbox", path: "/w/a")),
    ]
    for c in cases {
      XCTAssertEqual(
        PaletteSeam.recentOpen(machine: c.machine, path: c.path), c.expected,
        "the recent folder \(c.path) on machine \"\(c.machine)\" must open as \(c.expected): "
          + "Open Folder for this machine's, \"\", and Open Remote Folder for another's")
    }
  }
}
