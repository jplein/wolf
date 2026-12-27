# wolf-macos/Tests decisions

Last verified at commit `804ada5fe0004cde5f56e68a35687d0eec563cfc`.

The rationale behind the decisions of [`crates/wolf-macos/Tests/README.md`](../crates/wolf-macos/Tests/README.md).

## Testing posture

The testing posture follows from [the pure seam](crates-wolf-macos-decisions.md#the-pure-seam), [`WolfKeyMap`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), which unit tests reach with no window server. A [`WolfMacOS`](../crates/wolf-macos/Sources/WolfMacOS/README.md) view in a never-shown window still renders, so [`Tests/WolfMacOSTests/`](../crates/wolf-macos/Tests/WolfMacOSTests/README.md) checks what it draws and calls some responder, menu and mouse paths directly ([what renders](../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-renders-under-bazel-test)).

**Key-window routing, the delivery of an event AppKit routes, menu validation and dispatch and real clicks are compile-verified and manual-smoke only**, and XCUITest is unavailable. A key event a test hands to a never-shown window's `sendEvent(_:)` does reach its first responder, which the clicked preview's tests type through, while that window drops a mouse event.

A preview's page does load in a never-shown window, which the stylesheet's DOM tests measure and the typing path's tests edit. A wheel handed to its web view's `scrollWheel(with:)` scrolls the page in the first web view the suite's process makes, though not always at the first wheel, and in no later one, while every web view of a scratch program scrolls. So the wheel's scroll is a person's check, and the clicked preview's tests read the hit test under the pointer, where AppKit sends a wheel.

## Cases kept in step with wolf-gnome

The cases a Swift file shares with a wolf-gnome test are copied, never read from one file both suites load. wolf-gnome's tests build only under Cargo on Linux, some of them in a `#[cfg(test)]` block, and the Swift suites only under Bazel on macOS, where no target's `data` names a wolf-gnome file. One file would need a parser in each suite and a root-package export of a wolf-gnome path, to guard tables that change only when their rule does.
