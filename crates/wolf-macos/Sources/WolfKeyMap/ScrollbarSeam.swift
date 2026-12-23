// A scrollbar's thumb drag, paced to a request a frame, and when an overlay scrollbar shows.

import Foundation

/// A thumb drag on a pane's scrollbar: where the pointer holds the thumb, and the rows it asks
/// for, at most one a frame, the latest winning.
///
/// The view moves it at each drag event and calls `frame()` on a timer at the screen's frame
/// interval, and once more at the release, so a row the pointer rests on is still asked for.
public struct ScrollbarDrag: Equatable {
  /// The frame interval with no screen to read one from, in seconds.
  public static let fallbackFrameInterval: TimeInterval = 1.0 / 60.0

  /// How far below the thumb's top the pointer holds it, in points.
  public let grab: Double
  /// The row last asked for, `nil` before any.
  public private(set) var sent: UInt64?
  /// The row the pointer moved to since then, waiting for the next frame.
  public private(set) var pending: UInt64?

  /// The interval between frames on a screen whose `minimumRefreshInterval` is `screen`, or the
  /// fallback for no screen and for an interval that is not a positive, finite time.
  public static func frameInterval(screen: TimeInterval?) -> TimeInterval {
    guard let screen, screen.isFinite, screen > 0 else { return fallbackFrameInterval }
    return screen
  }

  /// A drag holding the thumb `grab` points below its top, after asking for `sent`, as a jump
  /// does, or for nothing.
  public init(grab: Double, sent: UInt64? = nil) {
    self.grab = grab
    self.sent = sent
  }

  /// The pointer moved to where the thumb's top asks for `row`. It waits for the next frame in
  /// place of any row an earlier move left waiting, and nothing waits when it is `sent`.
  public mutating func move(to row: UInt64) {
    pending = row == sent ? nil : row
  }

  /// A frame: the row to ask for now, which becomes `sent`; `nil` when none waits.
  public mutating func frame() -> UInt64? {
    guard let row = pending else { return nil }
    pending = nil
    sent = row
    return row
  }
}

/// How opaque the panes' scrollbars are, by the system's "Show scroll bars" setting.
///
/// A legacy scroller's bar always shows. An overlay one shows while the pointer is over a bar's
/// strip or drags its thumb, and for `delay` after the last scroll or the pointer's leaving,
/// then fades out over `duration`.
public enum ScrollbarFade {
  /// How long an overlay bar stays fully shown after the last scroll or the pointer's leaving,
  /// in seconds.
  public static let delay: TimeInterval = 0.9
  /// How long it then takes to fade out, in seconds.
  public static let duration: TimeInterval = 0.4

  /// The bars' opacity, from `0` to `1`: `overlay` for the overlay scroller style, `held` while
  /// the pointer is over a bar's strip or drags a thumb, and `elapsed` the seconds since the
  /// last scroll or the pointer's leaving a strip.
  public static func alpha(overlay: Bool, held: Bool, elapsed: TimeInterval) -> Double {
    guard overlay, !held, elapsed >= delay else { return 1 }
    return max(0, 1 - (elapsed - delay) / duration)
  }
}
