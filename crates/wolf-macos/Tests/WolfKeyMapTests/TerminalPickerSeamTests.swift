// The terminal picker's row titles, how a typed query narrows its rows, its placeholders, and
// what Rename Terminal… renames.

import XCTest

@testable import WolfKeyMap

final class TerminalPickerSeamTests: XCTestCase {

  /// The home directory every case abbreviates against.
  private let home = "/Users/u"

  /// One terminal of each kind a row tells apart, in id order: under home at a prompt, under
  /// home with a program running, an unknown directory at a prompt and running, and outside
  /// home. Terminal 3's name, `build`, is one a person gave it.
  private let terminals = [
    TerminalPickerSeam.Terminal(id: 1, name: "sh", cwd: "/Users/u/proj", running: false),
    TerminalPickerSeam.Terminal(id: 2, name: "zsh (2)", cwd: "/Users/u/proj", running: true),
    TerminalPickerSeam.Terminal(id: 3, name: "build", cwd: "", running: false),
    TerminalPickerSeam.Terminal(id: 4, name: "sh (4)", cwd: "", running: true),
    TerminalPickerSeam.Terminal(id: 5, name: "sh (5)", cwd: "/tmp/x", running: false),
  ]

  /// A row names the terminal by its name, then its directory with home as `~`, then whether a
  /// program runs in it; an unknown directory is left out, and one outside home is verbatim.
  func testATitleNamesTheTerminalItsDirectoryAndARunningProgram() {
    let want = [
      "sh  ~/proj", "zsh (2)  ~/proj  (running)", "build", "sh (4)  (running)",
      "sh (5)  /tmp/x",
    ]
    let got = terminals.map { TerminalPickerSeam.title($0, home: home) }
    XCTAssertEqual(
      got, want,
      "the titles of terminals 1 to 5 under home \(home) are \(got), want \(want). A"
        + " zsh (2) row with no \"(running)\" means a running program is not shown;"
        + " \"/Users/u/proj\" where \"~/proj\" is wanted that home is not abbreviated; a"
        + " trailing separator on a bare \"build\" that an unknown directory is not left out;"
        + " and an empty start that a row does not start from the terminal's name")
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
        "a row must hold every word: [2, 4] means any one word keeps a row, as"
          + " sh (4)  (running) holds run alone"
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
      (.rename, "Rename terminal…"),
    ]
    for (mode, want) in cases {
      XCTAssertEqual(
        mode.placeholder, want,
        "the \(mode) picker's placeholder is \"\(mode.placeholder)\", want \"\(want)\":"
          + " another mode's text means two pickers read alike, so a user cannot tell the"
          + " picker that hangs a terminal up, or renames it, from the one that shows it")
    }
  }

  /// M1. Rename Terminal… renames the active pane's terminal, the drawer's included, and opens
  /// the picker when the active pane shows none.
  func testRenameTargetsTheActiveTerminalElseThePicker() {
    let cases: [(active: UInt64?, want: TerminalPickerSeam.RenameTarget, meaning: String)] = [
      (3, .terminal(3), "an active terminal pane must be renamed itself, with no picker"),
      (nil, .picker, "an active pane that shows no terminal must open the picker"),
    ]
    for (active, want, meaning) in cases {
      let got = TerminalPickerSeam.renameTarget(activeTerminal: active)
      XCTAssertEqual(
        got, want,
        "renameTarget(activeTerminal: \(String(describing: active))) is \(got), want"
          + " \(want): \(meaning)")
    }
  }
}
