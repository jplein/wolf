// Decodes one live search version through SearchRows and counts its projection column reads.

import Foundation
import WolfKeyMap
import XCTest

@testable import WolfMacOS

@MainActor
final class SearchRowsTests: XCTestCase {
  /// How long the core gets to report its cwd, and the search to stream every match.
  private static let timeout: TimeInterval = 15
  /// Fixture files, each matched on every line.
  private static let fileCount = 5
  /// Matched lines per fixture file: 505 matches in all, above core's `SEARCH_MAX_ROWS` and
  /// below its `SEARCH_MAX_MATCHES`, so the projection is cut and rg is not.
  private static let linesPerFile = 101
  /// The character budget the projection is read at, wider than every fixture line.
  private static let budget: UInt32 = 200

  /// One version of a search with more matches than core's row cap decodes into rows that
  /// read each projection column exactly once.
  ///
  /// `CountingColumns` counts protocol reads, and each conformance method makes a fixed number
  /// of bridge calls whatever the row count, so one read per column is a fixed number of
  /// bridge calls per version.
  func testOneVersionReadsEachProjectionColumnOnce() {
    guard let live = LiveCore.start() else { return }
    defer { live.shutdown() }

    var cwd = ""
    let rooted = live.waitFor(timeout: Self.timeout) {
      cwd = live.handle.cwd().toString()
      return !cwd.isEmpty
    }
    guard rooted else {
      XCTFail("premise: the core reported no cwd within \(Self.timeout) s to write fixtures in")
      return
    }
    for file in 1...Self.fileCount {
      let body = (0..<Self.linesPerFile).map { "needle \($0)\n" }.joined()
      let path = (cwd as NSString).appendingPathComponent("f\(file).md")
      do {
        try body.write(toFile: path, atomically: true, encoding: .utf8)
      } catch {
        XCTFail("premise: could not write the fixture \(path): \(error)")
        return
      }
    }
    let total = Self.fileCount * Self.linesPerFile

    let search = live.handle.start_search("needle", false, true, false)
    var notice = ""
    let streamed = live.waitFor(timeout: Self.timeout) {
      notice = search.projection(Self.budget).noticeText()
      return notice.contains("\(total)")
    }
    guard streamed else {
      XCTFail(
        "the projection's notice never named all \(total) matches within \(Self.timeout) s;"
          + " last notice \(notice.debugDescription). Empty means core shows every match it"
          + " holds, so it never cut the rows at its cap, or the search found nothing")
      return
    }

    let columns = CountingColumns(search.projection(Self.budget))
    let rows = SearchRows.build(from: columns)

    for name in CountingColumns.names {
      XCTAssertEqual(
        columns.reads[name, default: 0], 1,
        "SearchRows.build read the \(name) column \(columns.reads[name, default: 0]) times;"
          + " more than once means a read sits inside a per-row loop, so a version's bridge"
          + " calls grow with its rows, and never means a column the rows need was not decoded")
    }

    let lineRows = rows.files.reduce(0) { $0 + $1.lines.count }
    XCTAssertGreaterThan(
      rows.files.count, 1,
      "\(total) matches cut at core's row cap still span more than one of the \(Self.fileCount)"
        + " files; \(rows.files.count) file rows means the columns were not decoded into rows,"
        + " which is what build returns when they disagree")
    XCTAssertGreaterThan(lineRows, 0, "the decoded rows must carry line rows")
    XCTAssertLessThan(
      lineRows, total,
      "core caps the line rows a version carries, so fewer than all \(total) matches are rows;"
        + " \(lineRows) means the projection crossed the bridge uncapped")
    XCTAssertTrue(
      rows.notice.contains("\(total)"),
      "the rows carry core's notice naming all \(total) matches, got \(rows.notice.debugDescription)"
    )

    for file in rows.files {
      XCTAssertTrue(
        file.absPath.hasSuffix("/" + file.label),
        "a root file's row must hold its absolute path, ending in its label \(file.label), got"
          + " \(file.absPath.debugDescription); another string means the packed text was split"
          + " at the wrong item")
      for line in file.lines {
        XCTAssertEqual(
          line.absPath, file.absPath,
          "a line row opens the file its file row names")
        XCTAssertEqual(
          line.displayText, "needle \(Int(line.lineNumber) - 1)",
          "line \(line.lineNumber) of \(file.label) holds `needle \(Int(line.lineNumber) - 1)`;"
            + " other text means the display texts and the line numbers were decoded out of"
            + " step")
        let bold = line.boldByteRanges.first
        XCTAssertTrue(
          bold.map { $0 == (0, 6) } ?? false,
          "line \(line.lineNumber) of \(file.label) bolds `needle` at bytes 0..<6, got"
            + " \(String(describing: bold)); another range means the flattened ranges were"
            + " assigned to the wrong rows")
      }
    }
  }
}

/// Forwards each column read to a real projection and counts the reads per column.
private final class CountingColumns: SearchProjectionColumns {
  /// Every column of `SearchProjectionColumns`, by the name `reads` counts it under.
  static let names = [
    "packedText", "textEnds", "fileLineCounts", "lineNumbers", "lineColumns", "truncatedLeft",
    "truncatedRight", "rangeCounts", "rangeStarts", "rangeEnds", "noticeText",
  ]

  /// The projection every read is forwarded to, kept alive for the test.
  private let base: SearchProjectionColumns
  /// Reads so far, per column name.
  private(set) var reads: [String: Int] = [:]

  init(_ base: SearchProjectionColumns) {
    self.base = base
  }

  private func count(_ name: String) {
    reads[name, default: 0] += 1
  }

  func packedText() -> String {
    count("packedText")
    return base.packedText()
  }

  func textEnds() -> [UInt32] {
    count("textEnds")
    return base.textEnds()
  }

  func fileLineCounts() -> [UInt32] {
    count("fileLineCounts")
    return base.fileLineCounts()
  }

  func lineNumbers() -> [UInt64] {
    count("lineNumbers")
    return base.lineNumbers()
  }

  func lineColumns() -> [UInt32] {
    count("lineColumns")
    return base.lineColumns()
  }

  func truncatedLeft() -> [Bool] {
    count("truncatedLeft")
    return base.truncatedLeft()
  }

  func truncatedRight() -> [Bool] {
    count("truncatedRight")
    return base.truncatedRight()
  }

  func rangeCounts() -> [UInt32] {
    count("rangeCounts")
    return base.rangeCounts()
  }

  func rangeStarts() -> [UInt32] {
    count("rangeStarts")
    return base.rangeStarts()
  }

  func rangeEnds() -> [UInt32] {
    count("rangeEnds")
    return base.rangeEnds()
  }

  func noticeText() -> String {
    count("noticeText")
    return base.noticeText()
  }
}
