# wolf-macos/Tests decisions

Last verified at commit `477967890dc1cca0b8a4dfafc4ecb53e3712badb`.

The rationale behind the decisions of [`crates/wolf-macos/Tests/README.md`](../crates/wolf-macos/Tests/README.md).

## Testing posture

The testing posture follows from [the pure seam](crates-wolf-macos-decisions.md#the-pure-seam), [`WolfKeyMap`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), which unit tests reach with no window server. A [`WolfMacOS`](../crates/wolf-macos/Sources/WolfMacOS/README.md) view in a never-shown window still renders, so [`Tests/WolfMacOSTests/`](../crates/wolf-macos/Tests/WolfMacOSTests/README.md) checks what it draws and calls some responder, menu and mouse paths directly ([what renders](../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-renders-under-bazel-test)). **Key-window routing, event delivery such as `keyDown:`, menu validation and dispatch, a page's answer to a key event and real clicks are compile-verified and manual-smoke only**, and XCUITest is unavailable.

A preview's page does load in a never-shown window, which the stylesheet's DOM tests measure.
