// The terminal picker's row titles, how a typed query narrows its rows, and its placeholders.

import XCTest

@testable import WolfKeyMap

final class TerminalPickerSeamTests: XCTestCase {

  /// The home directory every case abbreviates against.
  private let home = "/Users/u"

  /// One terminal of each kind a row tells apart, in id order: under home at a prompt, under
  /// home with a program running, an unknown directory at a prompt and running, and outside
  /// home.
  private let terminals = [
    TerminalPickerSeam.Terminal(id: 1, program: "sh", cwd: "/Users/u/proj", running: false),
    TerminalPickerSeam.Terminal(id: 2, program: "zsh", cwd: "/Users/u/proj", running: true),
    TerminalPickerSeam.Terminal(id: 3, program: "sh", cwd: "", running: false),
    TerminalPickerSeam.Terminal(id: 4, program: "sh", cwd: "", running: true),
    TerminalPickerSeam.Terminal(id: 5, program: "sh", cwd: "/tmp/x", running: false),
  ]

  /// A row names the terminal's program, then its directory with home as `~`, then whether a
  /// program runs in it; an unknown directory is left out, and one outside home is verbatim.
  func testATitleNamesTheProgramItsDirectoryAndARunningProgram() {
    let want = [
      "sh  ~/proj", "zsh  ~/proj  (running)", "sh", "sh  (running)", "sh  /tmp/x",
    ]
    let got = terminals.map { TerminalPickerSeam.title($0, home: home) }
    XCTAssertEqual(
      got, want,
      "the titles of terminals 1 to 5 under home \(home) are \(got), want \(want). A"
        + " zsh row with no \"(running)\" means a running program is not shown;"
        + " \"/Users/u/proj\" where \"~/proj\" is wanted that home is not abbreviated; a"
        + " trailing separator on a bare \"sh\" that an unknown directory is not left out")
  }

  /// A query keeps the rows whose title holds every whitespace-separated word of it, ignoring
  /// case, in the terminals' order; an empty or blank query keeps every row.
  func testAQueryKeepsTheRowsHoldingEveryWordIgnoringCase() {
    let cases: [(query: String, ids: [UInt64], meaning: String)] = [
      ("", [1, 2, 3, 4, 5], "an empty query must keep every row in id order"),
      ("  ", [1, 2, 3, 4, 5], "a blank query must keep every row, as an empty one does"),
      (
        "PROJ", [1, 2],
        "an upper-case word must match the lower-case ~/proj: [] means case is not ignored"
      ),
      (
        "zsh run", [2],
        "a row must hold every word: [2, 4] means any one word keeps a row, as sh  (running)"
          + " holds run alone"
      ),
      ("nomatch", [], "a word no title holds must keep no row"),
    ]
    for (query, ids, meaning) in cases {
      let rows = TerminalPickerSeam.rows(terminals, query: query, home: home)
      XCTAssertEqual(
        rows.map(\.id), ids,
        "query \"\(query)\" kept ids \(rows.map(\.id)), want \(ids): \(meaning)"
      )
      for row in rows {
        let terminal = terminals.first { $0.id == row.id }
        XCTAssertEqual(
          row.title, terminal.map { TerminalPickerSeam.title($0, home: home) },
          "row \(row.id) under query \"\(query)\" reads \"\(row.title)\": a row must show its"
            + " terminal's title, the text the query was matched against")
      }
    }
  }

  /// Each mode's empty search field names what choosing a row does, so the destructive picker
  /// never reads as Show Terminal's.
  func testEachModeHasItsOwnPlaceholder() {
    let cases: [(mode: TerminalPickerSeam.Mode, want: String)] = [
      (.show, "Show terminal…"),
      (.kill, "Kill terminal…"),
    ]
    for (mode, want) in cases {
      XCTAssertEqual(
        mode.placeholder, want,
        "the \(mode) picker's placeholder is \"\(mode.placeholder)\", want \"\(want)\": the"
          + " other mode's text means the two pickers read alike, so a user cannot tell the"
          + " picker that hangs a terminal up from the one that shows it")
    }
  }
}
