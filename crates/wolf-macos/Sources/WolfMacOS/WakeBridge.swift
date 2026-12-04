// Marshals the render wake onto the main thread for the tab whose core fired it.

import AppKit
import WolfFFI
import WolfKeyMap

/// Bridges wolf-core's redraw wake to AppKit. Core invokes the registered
/// `extern "C"` wake (see `wolf_ffi_set_wake`) with its `token`, which names one
/// tab's core, on whichever thread made the change: a tokio worker for a flush, a
/// terminal session's `wolf-term-<id>` reader thread for its frames, or the main
/// thread inside a bridged call, such as a blocking query that times out.
/// So the thunk below hands the token to the coalescer, which defers the core's pass
/// with `DispatchQueue.main.async` once per burst and never runs `onWake()` inline.
/// On the main queue the pass looks the token up in `WindowRegistry` and hands it to
/// that tab's `TabCore.onWake()` (liveness overlay, render, state commit, command drain).
enum WakeBridge {
  /// Runs each core's burst of wakes as one pass on the main queue.
  private static let coalescer = WakeCoalescer(
    schedule: { DispatchQueue.main.async(execute: $0) },
    pass: { WindowRegistry.shared.tabCore(for: $0)?.onWake() })

  /// Registers the C wake callback with the Rust core once at launch. The closure captures
  /// no state (it only touches the global coalescer), so it converts to a `@convention(c)`
  /// function pointer taking the token.
  static func install() {
    wolf_ffi_set_wake({ token in
      WakeBridge.coalescer.wake(token)
    })
  }
}
