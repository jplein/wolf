// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class WakeCoalescerTests: XCTestCase {

  /// The blocks a coalescer scheduled, run by hand, and the tokens its passes ran for.
  private final class Recorder {
    var scheduled: [() -> Void] = []
    var passes: [UInt64] = []

    /// Runs the oldest scheduled block not yet run.
    func runNext() {
      guard !scheduled.isEmpty else { return }
      scheduled.removeFirst()()
    }
  }

  /// A coalescer whose `schedule` records each block in `recorder`, and whose pass records
  /// its token, then runs `during` once with it.
  private func makeCoalescer(
    _ recorder: Recorder, during: ((WakeCoalescer, UInt64) -> Void)? = nil
  ) -> WakeCoalescer {
    var pending = during
    var built: WakeCoalescer?
    let coalescer = WakeCoalescer(
      schedule: { recorder.scheduled.append($0) },
      pass: { token in
        recorder.passes.append(token)
        if let run = pending, let built {
          pending = nil
          run(built, token)
        }
      })
    built = coalescer
    return coalescer
  }

  func testABurstBeforeThePassRunsItOnce() {
    let recorder = Recorder()
    let coalescer = makeCoalescer(recorder)
    for _ in 0..<3 { coalescer.wake(1) }
    XCTAssertEqual(
      recorder.scheduled.count, 1,
      "three wakes of core 1 before its pass ran must schedule one pass: more replays the same"
        + " pass against the same snapshot, none drops the frame")
    XCTAssertEqual(recorder.passes, [], "no pass may run before its scheduled block does")
    recorder.runNext()
    XCTAssertEqual(
      recorder.passes, [1], "the one block must run core 1's pass once, for its token")
  }

  func testAWakeAfterThePassStartedRunsItAgain() {
    let recorder = Recorder()
    let coalescer = makeCoalescer(recorder) { coalescer, token in coalescer.wake(token) }
    coalescer.wake(7)
    recorder.runNext()
    XCTAssertEqual(
      recorder.scheduled.count, 1,
      "a wake during core 7's pass must schedule another: the pass may have read the snapshot"
        + " before the wake's change, so joining it would drop that change until the next wake;"
        + " \(recorder.scheduled.count) block(s) are pending")
    recorder.runNext()
    XCTAssertEqual(
      recorder.passes, [7, 7], "the wake during the first pass must run the pass a second time")
    coalescer.wake(7)
    XCTAssertEqual(
      recorder.scheduled.count, 1,
      "a wake after the second pass ran must schedule again: a pending bit left set after a"
        + " pass swallows every later wake of that core")
  }

  func testEachCoreHasItsOwnPendingBit() {
    let recorder = Recorder()
    let coalescer = makeCoalescer(recorder)
    coalescer.wake(1)
    coalescer.wake(2)
    XCTAssertEqual(
      recorder.scheduled.count, 2,
      "a wake of core 2 while core 1's pass is pending must schedule its own pass: one bit for"
        + " every core drops core 2's frame")
    recorder.runNext()
    recorder.runNext()
    XCTAssertEqual(
      Set(recorder.passes), [1, 2], "the two blocks must run core 1's pass and core 2's")
    XCTAssertEqual(recorder.passes.count, 2, "each core's pass must run once")
  }
}
