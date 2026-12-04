// Pure, thread-safe collapse of each core's burst of render wakes into one pass.

import Foundation

/// Collapses each core's burst of wakes into one pass, with a pending bit per core's token.
/// A wake while that core's pass is scheduled and not yet started joins it. A wake after the
/// pass started schedules another, because the pass may have read the snapshot before it.
///
/// `wake(_:)` may be called on any thread. No time passes before a pass, unlike the picker's
/// throttle, because this wake is the frame.
public final class WakeCoalescer {
  /// Runs a pass where the caller wants it: in production, `DispatchQueue.main.async`.
  private let schedule: (@escaping () -> Void) -> Void
  /// The pass for one core's token.
  private let pass: (UInt64) -> Void
  /// Guards `pending`, which a wake on any thread reads and writes.
  private let lock = NSLock()
  /// The tokens whose pass is scheduled and not yet started.
  private var pending: Set<UInt64> = []

  /// Builds the coalescer with its two injected collaborators.
  public init(
    schedule: @escaping (@escaping () -> Void) -> Void, pass: @escaping (UInt64) -> Void
  ) {
    self.schedule = schedule
    self.pass = pass
  }

  /// Schedules `token`'s pass unless one is scheduled and not yet started. The pass clears
  /// the token's bit before it runs, so a wake during it schedules the next.
  public func wake(_ token: UInt64) {
    lock.lock()
    let first = pending.insert(token).inserted
    lock.unlock()
    guard first else { return }
    schedule { [self] in
      lock.lock()
      pending.remove(token)
      lock.unlock()
      pass(token)
    }
  }
}
