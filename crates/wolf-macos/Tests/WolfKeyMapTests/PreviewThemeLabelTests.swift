// The theme label's place on a preview's title strip, and what a press on the strip lands on.

import XCTest

@testable import WolfKeyMap

/// `PreviewThemeLabel`: the theme label and its chevron at the right end of a preview strip's
/// text span, the file name giving way to them first, and what a press there lands on.
///
/// Every case lays a label 68 pt wide in a 14 pt font over a span from x 20, on a line from y 3
/// 18 pt tall. Each expected value comes from the seam's own `nameGap`, `chevronGap` and
/// `chevronWidth(fontSize:)`, so a change of those constants moves the expectation with it.
final class PreviewThemeLabelTests: XCTestCase {
  private let spanLeft = 20.0
  private let lineTop = 3.0
  private let lineHeight = 18.0
  private let labelWidth = 68.0
  private let fontSize = 14.0
  /// A span wide enough for the file name, the label and the chevron.
  private let wide = 440.0

  /// The least span that shows the label: the label, its gap and the chevron.
  private var need: Double {
    labelWidth + PreviewThemeLabel.chevronGap + PreviewThemeLabel.chevronWidth(fontSize: fontSize)
  }

  /// The label laid out over a span `spanWidth` wide, every other input the cases' own unless
  /// given.
  private func layout(
    spanWidth: Double, spanLeft: Double? = nil, lineTop: Double? = nil,
    labelWidth: Double? = nil, fontSize: Double? = nil
  ) -> PreviewThemeLabel {
    PreviewThemeLabel(
      spanLeft: spanLeft ?? self.spanLeft, spanWidth: spanWidth, lineTop: lineTop ?? self.lineTop,
      lineHeight: lineHeight, labelWidth: labelWidth ?? self.labelWidth,
      fontSize: fontSize ?? self.fontSize)
  }

  // MARK: - N1: the label ends at the span's right edge

  /// N1.
  func testTheLabelEndsAtTheSpansRightEdgeWithItsChevronAfterIt() {
    let theme = layout(spanWidth: wide)
    guard let label = theme.label, let chevron = theme.chevron else {
      XCTFail(
        "a span of \(wide) pt, past the \(need) pt the label needs, must show the label and the"
          + " chevron: label \(String(describing: theme.label)), chevron"
          + " \(String(describing: theme.chevron))")
      return
    }
    XCTAssertEqual(
      chevron.x + chevron.w, spanLeft + wide,
      "the chevron's right edge must be the span's, \(spanLeft + wide); \(chevron) ends"
        + " elsewhere")
    XCTAssertEqual(
      chevron.w, PreviewThemeLabel.chevronWidth(fontSize: fontSize),
      "the chevron must be chevronWidth(fontSize:) wide at \(fontSize) pt; it is \(chevron.w)")
    XCTAssertEqual(
      label.x + label.w + PreviewThemeLabel.chevronGap, chevron.x,
      "the label must end chevronGap before the chevron: label \(label), chevron \(chevron)")
    XCTAssertEqual(
      label.w, labelWidth, "the label must be its text's \(labelWidth) pt; it is \(label.w)")
    for (name, box) in [("label", label), ("chevron", chevron)] {
      XCTAssertTrue(
        box.y == lineTop && box.h == lineHeight,
        "the \(name) must take the file name's line, top \(lineTop) and \(lineHeight) tall;"
          + " it is \(box)")
    }
  }

  // MARK: - N2: the file name gives way first

  /// N2.
  func testTheFileNameGivesWayFirstAtSeveralWidths() {
    for span in [wide, 200, 120, need + PreviewThemeLabel.nameGap, need + 5] {
      let theme = layout(spanWidth: span)
      XCTAssertEqual(
        theme.label?.w, labelWidth,
        "a span of \(span) pt, at least the \(need) pt the label needs, must show the whole"
          + " label; it shows \(String(describing: theme.label))")
      let expected = max(0, span - need - PreviewThemeLabel.nameGap)
      XCTAssertEqual(
        theme.nameWidth, expected,
        "at a span of \(span) pt the file name must take what the label, the chevron and"
          + " nameGap leave, \(expected) pt, down to nothing; it takes \(theme.nameWidth)")
    }
  }

  // MARK: - N3: the label whole or not at all

  /// N3.
  func testTheLabelShowsWholeOrNotAtAll() {
    let exact = layout(spanWidth: need)
    XCTAssertNotNil(
      exact.label,
      "a span of exactly the \(need) pt the label, chevronGap and the chevron need must show"
        + " the label")
    XCTAssertEqual(
      exact.nameWidth, 0,
      "at the exact fit the file name must take nothing; it takes \(exact.nameWidth)")

    let short = layout(spanWidth: need - 0.5)
    XCTAssertTrue(
      short.label == nil && short.chevron == nil,
      "a span of \(need - 0.5) pt, half a point short of the label's \(need), must show neither"
        + " the label nor the chevron, never a label cut short: label"
        + " \(String(describing: short.label)), chevron \(String(describing: short.chevron))")
    XCTAssertEqual(
      short.nameWidth, need - 0.5,
      "with no label the file name must take the whole span, \(need - 0.5) pt; it takes"
        + " \(short.nameWidth)")
  }

  // MARK: - N4: an input the label cannot be laid out from

  /// N4.
  func testAnUnusableInputShowsNoLabel() {
    guard let label = layout(spanWidth: wide).label else {
      XCTFail("premise: a span of \(wide) pt with usable inputs shows the label")
      return
    }
    let centre = (x: label.x + label.w / 2, y: label.y + label.h / 2)
    let cases: [(name: String, theme: PreviewThemeLabel, nameWidth: Double?)] = [
      ("a NaN span left", layout(spanWidth: wide, spanLeft: .nan), wide),
      ("a NaN line top", layout(spanWidth: wide, lineTop: .nan), nil),
      ("a label width of 0", layout(spanWidth: wide, labelWidth: 0), wide),
      ("a font size of 0", layout(spanWidth: wide, fontSize: 0), nil),
      ("a NaN span width", layout(spanWidth: .nan), 0),
      ("an infinite span width", layout(spanWidth: .infinity), 0),
    ]
    for c in cases {
      XCTAssertTrue(
        c.theme.label == nil && c.theme.chevron == nil,
        "\(c.name) must show no label and no chevron: label"
          + " \(String(describing: c.theme.label)), chevron"
          + " \(String(describing: c.theme.chevron))")
      XCTAssertEqual(
        c.theme.hit(x: centre.x, y: centre.y), .strip,
        "with \(c.name) a press where the wide layout's label is, \(centre), must be the strip's")
      if let nameWidth = c.nameWidth {
        XCTAssertEqual(
          c.theme.nameWidth, nameWidth,
          "with \(c.name) the file name must take \(nameWidth) pt; it takes \(c.theme.nameWidth)")
      }
    }
  }

  // MARK: - N5: what a press lands on

  /// N5.
  func testAPressLandsOnTheLabelTheChevronOrNeither() {
    let theme = layout(spanWidth: wide)
    guard let label = theme.label, let chevron = theme.chevron else {
      XCTFail("premise: a span of \(wide) pt shows the label and the chevron")
      return
    }
    let middle = lineTop + lineHeight / 2
    let labelCentre = label.x + label.w / 2
    let presses: [(name: String, x: Double, y: Double, want: PreviewThemeLabel.Hit)] = [
      ("the label's centre", labelCentre, middle, .label),
      (
        "the middle of the gap", label.x + label.w + PreviewThemeLabel.chevronGap / 2, middle,
        .label
      ),
      ("the chevron's centre", chevron.x + chevron.w / 2, middle, .chevron),
      ("the chevron's right edge", chevron.x + chevron.w, middle, .strip),
      ("the file name's start", spanLeft + 1, middle, .strip),
      ("the line's bottom edge", labelCentre, lineTop + lineHeight, .strip),
      ("above the line", labelCentre, lineTop - 1, .strip),
    ]
    for press in presses {
      XCTAssertEqual(
        theme.hit(x: press.x, y: press.y), press.want,
        "a press at \(press.name), (\(press.x), \(press.y)), with the label at \(label) and the"
          + " chevron at \(chevron), must land on \(press.want)")
    }
  }
}
