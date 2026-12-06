# wolf-macos/Tests/WolfKeyMapTests decisions

Last verified at commit `010f3d66ed610d1a8a779bb9946b825a0ffa2557`.

The rationale behind the decisions of [`crates/wolf-macos/Tests/WolfKeyMapTests/README.md`](../crates/wolf-macos/Tests/WolfKeyMapTests/README.md).

## Cases kept in step with wolf-gnome

The cases a file shares with a wolf-gnome test are copied, never read from one file both suites load. wolf-gnome's tests build only under Cargo on Linux, some of them in a `#[cfg(test)]` block, and this target only under Bazel on macOS, with no `data`. One file would need a parser in each suite and a root-package export of a wolf-gnome path, to guard tables that change only when their rule does.
