// Pure decisions of a tab attached to a session: what a wake does, and when to reattach.

import Foundation

/// What a tab attached to a session server does on a wake, how long it waits between attempts
/// to reattach after its connection was lost, and when it stops. A namespace (`enum` with only
/// static members).
public enum AttachSeam {
  /// What a wake of an attached tab does.
  public enum WakeAction: Equatable {
    /// The session runs and the connection stands: the tab goes on.
    case live
    /// The session ended, here or in another client: the tab closes unasked.
    case closeTab
    /// The connection was lost while the session had not ended: the tab reconnects.
    case reconnect
  }

  /// The wake's action from whether the server said the session `ended` and whether the
  /// connection was `lost`. An ended session's connection then closes, so `ended` wins.
  public static func wakeAction(ended: Bool, lost: Bool) -> WakeAction {
    if ended { return .closeTab }
    if lost { return .reconnect }
    return .live
  }

  /// The delay before the first attempt to reattach.
  public static let firstRetry: TimeInterval = 0.5

  /// The longest delay between attempts.
  public static let maxRetry: TimeInterval = 8

  /// The delay before attempt `attempt`, from 0: `firstRetry`, doubled at each attempt, up to
  /// `maxRetry`.
  public static func retryDelay(attempt: Int) -> TimeInterval {
    min(maxRetry, firstRetry * pow(2, Double(max(0, attempt))))
  }

  /// How many attempts to reattach a tab makes before it stops and offers Start Again
  /// (`specs/sessions.md#the-client`).
  public static let attemptLimit = 20

  /// Whether the reconnect stops before attempt `attempt`, from 0: once `attemptLimit` attempts
  /// failed.
  public static func givesUp(attempt: Int) -> Bool {
    attempt >= attemptLimit
  }
}
