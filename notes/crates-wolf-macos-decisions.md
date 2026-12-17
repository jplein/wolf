# wolf-macos decisions

Last verified at commit `477967890dc1cca0b8a4dfafc4ecb53e3712badb`.

The rationale behind the decisions of [`crates/wolf-macos/README.md`](../crates/wolf-macos/README.md). The modules and the tests have decisions files of their own: [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), with [the coordinator's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md) as a part of it, [WolfKeyMap's decisions](crates-wolf-macos-Sources-WolfKeyMap-decisions.md) and [the tests' decisions](crates-wolf-macos-Tests-decisions.md).

## Platform and build

The platform, the UI toolkit, the language and the build are locked, because each is load-bearing rather than incidental.

Wolf is tested only on macOS 27 and built only with Xcode 27, so the minimum is the version that is tested rather than an older one nothing runs on. The UI is AppKit, never SwiftUI, because AppKit is the more stable interface and performs better.

The minimum macOS version is set as `LSMinimumSystemVersion` in `Info.plist` and as `minimum_os_version` on `:Wolf` in `BUILD.bazel`, and they change together.

The minimum also binds wolf-core. On macOS, [`crates/wolf-core/src/terminal/pty.rs`](../crates/wolf-core/src/terminal/pty.rs) declares `pipe2` itself, since the pinned `libc` declares it for no Apple target, and the SDK marks `pipe2` available from macOS 27.0. That declaration links as an ordinary import, not a weak one, so a lower `minimum_os_version` still builds and links, and the app then needs a `pipe2` that an older macOS lacks. Lowering the minimum below 27.0 means replacing that declaration first.

## The pure seam

Every decision that can be expressed as a function of values lives in [`Sources/WolfKeyMap/`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), which is Foundation plus the generated FFI glue, with no AppKit, so it can be unit-tested with no window server. [`Sources/WolfMacOS/`](../crates/wolf-macos/Sources/WolfMacOS/README.md) is the AppKit application, and holds only what genuinely needs a window, whose event paths no test drives ([the testing posture](crates-wolf-macos-Tests-decisions.md#testing-posture)).

## The entry module

`WolfMacOS` has no `main.swift`, so it compiles as a library with no `_main`, and a `swift_test`, which generates its own `main` and links its `alwayslink` deps whole, can link it. Folding `Sources/WolfMain/main.swift` back into `WolfMacOS` breaks `WolfMacOSTests` at link time with a duplicate `_main`.

## Why `:WolfRelease` is a custom rule

`release.bzl` defines the `opt_bundle` rule that `:WolfRelease` instantiates. Compilation mode is a Bazel configuration rather than an attribute, so no `alias` or `macos_application` wiring can set it; `opt_bundle` applies a Starlark outgoing-edge transition to its single `bundle` dep, setting `compilation_mode` to `opt` so the whole subgraph rebuilds optimized without `-c opt` on the command line.

What it forwards, and why its runfiles merge must stay, is in `release.bzl`'s docstring.

## Tests run in the default configuration

[build.md](../build.md#running-the-tests) runs the tests in the default configuration, not `-c opt`. `bazel test -c opt //crates/wolf-macos:WolfKeyMapTests` fails to build, because `@testable import` requires `-enable-testing`, which rules_swift passes only in non-opt compilation modes. `//crates/wolf-macos:bundle_layout_test` runs against `:Wolf` for a related reason: bundle layout is configuration-independent, so a release variant would add a full opt build to every sweep for no added coverage.

## The measured penalty

Why a measurement takes `:WolfRelease`: measured on the dev host with [the frame-time capture](build-recipes.md#macos), a steady-state window and typing only, fastbuild against `-c opt`:

| bucket        | default (`-Onone`) | `-c opt` (`-O`) | change |
| ------------- | ------------------ | --------------- | ------ |
| `ctrl.wake`   | 4.85 ms            | 0.51 ms         | -89%   |
| `prev.render` | 25.63 ms           | 6.17 ms         | -76%   |
| `draw`        | 21.87 ms           | 14.64 ms        | -33%   |
| `pane.glyphs` | 18.96 ms           | 14.00 ms        | -26%   |
| `pane.read`   | 0.67 ms            | 0.07 ms         | -90%   |
| `prev.html`   | 2.23 ms            | 2.31 ms         | ~0%    |

Main-thread busy falls from 73% to 34%; per keystroke, roughly 70 ms to roughly 36 ms. Two buckets act as controls and are what make this credible: `prev.html` is flat because it is a `loadHTMLString` call into WebKit, a system framework that is already optimized, and `pane.glyphs` gains least because its cost is dominated by CoreText. `prev.render` at -76% is the Rust side, so the transition is not a Swift-only story.

## Why `:InstallWolf` takes the archive through a filegroup

The installer is handed its input as `$(rootpath :wolf_release_archive)`, a filegroup wrapping `:WolfRelease`, and the indirection is not redundant. Location expansion on an executable target yields that target's executable, so `$(rootpath :WolfRelease)` resolves to the runner symlink rather than to `Wolf.zip`. A non-executable filegroup has no executable to prefer, so expansion falls back to `files`. Collapsing it is not a build error: the script receives the runner and fails at extraction time.

It carries `manual` for the same reason `:WolfRelease` does. It depends on the transitioned bundle, so without the tag every wildcard build would rebuild the whole Rust, Swift and treesitter graph a second time at `-c opt`.

## Why the bundle version is raised by hand

Raise `CFBundleShortVersionString` and `CFBundleVersion` in `Info.plist` whenever it gains or changes a declaration Launch Services reads: document types, imported or exported types, URL schemes. Launch Services prefers the highest version among the copies that share `org.wolf.WolfMacOS`, and stale copies stay registered: Bazel's temporary bundles, the app-launch smoke's copies and workers' build outputs. With the versions tied, Finder can take an old copy, without the new declarations, for Wolf.

The version is a literal kept by hand. Deriving it from git or stamping it at build time would change an input of the bundle on every commit and defeat Bazel's caching of it. `bundle_layout_test` pins the exact values, so a bump edits the test in the same change.

The version alone does not refresh the installed copy's record, which Launch Services can keep across a reinstall; `:InstallWolf` force-registers it ([why](crates/wolf-macos/install_wolf.sh.md#launch-services-registration)).

## The `wolf` command ships under `Resources/`

**The command ships at `Contents/Resources/bin/wolf`, never `Contents/MacOS/wolf`.** A Mac's file system is case-insensitive by default, so `MacOS/wolf` collides with the app's executable `MacOS/Wolf`. `Resources/` already carries executables, `nvim/bin/nvim` and `rg/rg`, under the ad-hoc signature.

## Install and Uninstall touch only Wolf's link

**Install and Uninstall touch only Wolf's link.** [`CommandInstallSeam`](../crates/wolf-macos/Sources/WolfKeyMap/CommandInstallSeam.swift) changes `/usr/local/bin/wolf` only when nothing is there or it is a link to some `Wolf.app`'s binary, because `/usr/local/bin` is Homebrew's on Intel Macs; anything else is refused with an alert and left alone.

A permission failure, or a missing `/usr/local/bin`, re-runs the step with administrator privileges, and Uninstall asks for the same rights, since `/usr/local/bin` is usually root-owned. Each step reads the link again afterwards, so an alert never reports a change that did not happen.
