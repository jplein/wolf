# wolf-macos/Tests decisions

Last verified at commit `804ada5fe0004cde5f56e68a35687d0eec563cfc`.

The rationale behind the decisions of [`crates/wolf-macos/Tests/README.md`](../crates/wolf-macos/Tests/README.md).

## Testing posture

The testing posture follows from [the pure seam](crates-wolf-macos-decisions.md#the-pure-seam), [`WolfKeyMap`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), which unit tests reach with no window server. A [`WolfMacOS`](../crates/wolf-macos/Sources/WolfMacOS/README.md) view in a never-shown window still renders, so [`Tests/WolfMacOSTests/`](../crates/wolf-macos/Tests/WolfMacOSTests/README.md) checks what it draws and calls some responder, menu and mouse paths directly ([what renders](../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-renders-under-bazel-test)).

**Key-window routing, event delivery such as `keyDown:`, menu validation and dispatch, a page's answer to a key event and real clicks are compile-verified and manual-smoke only**, and XCUITest is unavailable.

A preview's page does load in a never-shown window, which the stylesheet's DOM tests measure and the typing path's tests edit.

## Cases kept in step with wolf-gnome

The cases a Swift file shares with a wolf-gnome test are copied, never read from one file both suites load. wolf-gnome's tests build only under Cargo on Linux, some of them in a `#[cfg(test)]` block, and the Swift suites only under Bazel on macOS, where no target's `data` names a wolf-gnome file. One file would need a parser in each suite and a root-package export of a wolf-gnome path, to guard tables that change only when their rule does.
