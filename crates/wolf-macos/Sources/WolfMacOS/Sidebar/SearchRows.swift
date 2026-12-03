// Decodes core's capped search projection into the search panel's rows.

import WolfFFI
import WolfKeyMap

/// The columns of one version of core's search projection, as `FfiSearchProjection`
/// carries them across the bridge: every string packed into one, each split by its end
/// offset, and one array per per-row field.
///
/// The names differ from the generated snake_case accessors so the conformance below
/// can forward to them, and so a test can count reads through a decorator.
protocol SearchProjectionColumns {
  /// Every string the rows draw, in row order: each file's label, then its absolute
  /// path, then the display text of each of its line rows.
  func packedText() -> String
  /// Each string's end byte offset in `packedText()`.
  func textEnds() -> [UInt32]
  /// The line rows under each file row.
  func fileLineCounts() -> [UInt32]
  /// Per line row, the 1-based line number.
  func lineNumbers() -> [UInt64]
  /// Per line row, the 0-based byte column of the first match, for `open_at`.
  func lineColumns() -> [UInt32]
  /// Per line row, whether context was hidden left of the window.
  func truncatedLeft() -> [Bool]
  /// Per line row, whether context was hidden right of the window.
  func truncatedRight() -> [Bool]
  /// Per line row, how many of the flattened ranges are its own.
  func rangeCounts() -> [UInt32]
  /// The bold ranges' start byte offsets, flattened in row order.
  func rangeStarts() -> [UInt32]
  /// The bold ranges' end byte offsets, parallel to `rangeStarts()`.
  func rangeEnds() -> [UInt32]
  /// Core's notice for a panel that does not show every match, empty when it does.
  func noticeText() -> String
}

/// Each column is one bridge call and one copy through the vector's buffer.
///
/// Iterating a `RustVec` makes one bridge call per element, so each copy goes through
/// `as_ptr()` instead, inside `withExtendedLifetime`, because Swift may release the
/// vector after its last use, before `Array` has copied the buffer.
extension FfiSearchProjectionRef: SearchProjectionColumns {
  func packedText() -> String { text().toString() }
  func textEnds() -> [UInt32] { Self.copy(text_ends()) }
  func fileLineCounts() -> [UInt32] { Self.copy(file_line_counts()) }
  func lineNumbers() -> [UInt64] { Self.copy(line_numbers()) }
  func lineColumns() -> [UInt32] { Self.copy(line_columns()) }
  func truncatedLeft() -> [Bool] { Self.copy(truncated_left()) }
  func truncatedRight() -> [Bool] { Self.copy(truncated_right()) }
  func rangeCounts() -> [UInt32] { Self.copy(range_counts()) }
  func rangeStarts() -> [UInt32] { Self.copy(range_starts()) }
  func rangeEnds() -> [UInt32] { Self.copy(range_ends()) }
  func noticeText() -> String { notice().toString() }

  private static func copy<T>(_ vec: RustVec<T>) -> [T.SelfRef] {
    withExtendedLifetime(vec) {
      Array(UnsafeBufferPointer(start: vec.as_ptr(), count: vec.len()))
    }
  }
}

/// The search panel's rows for one version of core's projection, and its notice.
struct SearchRows {
  /// The file rows in display order, each with its line rows.
  let files: [SearchFileItem]
  /// Core's notice, empty when every match is shown.
  let notice: String

  /// Decodes `columns`, reading each exactly once. Columns whose lengths disagree
  /// yield no rows and the notice, because decoding them would trap on an index and
  /// abort the app.
  static func build(from columns: SearchProjectionColumns) -> SearchRows {
    let text = Array(columns.packedText().utf8)
    let ends = columns.textEnds()
    let lineCounts = columns.fileLineCounts()
    let numbers = columns.lineNumbers()
    let lineColumns = columns.lineColumns()
    let left = columns.truncatedLeft()
    let right = columns.truncatedRight()
    let rangeCounts = columns.rangeCounts()
    let starts = columns.rangeStarts()
    let rangeEnds = columns.rangeEnds()
    let notice = columns.noticeText()

    let lineTotal = lineCounts.reduce(0) { $0 + Int($1) }
    let rangeTotal = rangeCounts.reduce(0) { $0 + Int($1) }
    let perLine = [lineColumns.count, left.count, right.count, rangeCounts.count]
    let agree =
      ends.count == 2 * lineCounts.count + numbers.count
      && numbers.count == lineTotal
      && perLine.allSatisfy { $0 == numbers.count }
      && starts.count == rangeTotal && rangeEnds.count == rangeTotal
      && zip([0] + ends, ends).allSatisfy { $0 <= $1 }
      && (ends.last.map { Int($0) <= text.count } ?? true)
    guard agree else { return SearchRows(files: [], notice: notice) }

    var item = 0
    var line = 0
    var range = 0
    func next() -> String {
      let start = item == 0 ? 0 : Int(ends[item - 1])
      let end = Int(ends[item])
      item += 1
      return String(decoding: text[start..<end], as: UTF8.self)
    }
    var files: [SearchFileItem] = []
    for count in lineCounts {
      let label = next()
      let absPath = next()
      var lines: [SearchLineItem] = []
      for _ in 0..<Int(count) {
        let ranges = (range..<range + Int(rangeCounts[line])).map {
          (Int(starts[$0]), Int(rangeEnds[$0]))
        }
        range += ranges.count
        lines.append(
          SearchLineItem(
            absPath: absPath, lineNumber: numbers[line], column: UInt64(lineColumns[line]),
            displayText: next(), truncatedLeft: left[line], truncatedRight: right[line],
            boldByteRanges: ranges))
        line += 1
      }
      files.append(SearchFileItem(absPath: absPath, label: label, lines: lines))
    }
    return SearchRows(files: files, notice: notice)
  }
}
