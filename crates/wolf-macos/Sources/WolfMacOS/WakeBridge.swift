// Marshals the render wake onto the main thread for the tab whose core fired it.

import AppKit
import WolfFFI

/// Bridges wolf-core's redraw wake to AppKit. Core invokes the registered
/// `extern "C"` wake (see `wolf_ffi_set_wake`) with its `token`, which names one
/// tab's core, on whichever thread made the change: a tokio worker for a flush, a
/// terminal session's `wolf-term-<id>` reader thread for its frames, or the main
/// thread inside a bridged call, such as a blocking query that times out.
/// So the thunk below always defers with `DispatchQueue.main.async` and never runs
/// `onWake()` inline. On the main queue it looks the token up in `WindowRegistry`
/// and hands the wake to that tab's `TabCore.onWake()` (liveness overlay, render,
/// state commit, command drain).
enum WakeBridge {
  /// Registers the C wake callback with the Rust core once at launch. The
  /// closure captures no state (it only touches the global `WindowRegistry`),
  /// so it converts to a `@convention(c)` function pointer taking the token.
  static func install() {
    wolf_ffi_set_wake({ token in
      DispatchQueue.main.async {
        WindowRegistry.shared.tabCore(for: token)?.onWake()
      }
    })
  }
}
