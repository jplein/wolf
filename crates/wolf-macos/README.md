# wolf-macos

The macOS front-end: a native AppKit application (Swift) that renders the embedded Neovim character grid and forwards keyboard input over the generated [swift-bridge](../wolf-ffi/README.md) surface. It is a thin native shell — native window chrome and a CoreText/CoreGraphics paint backend — over the unchanged, platform-agnostic [`wolf-core`](../wolf-core/README.md). `AppDelegate` is the coordinator over its tabs, each with its own captive Neovim, which runs in a session server for a folder tab, as [application-state §8](../../specs/application-state.md#8-one-neovim-per-tab) has it.

The rationale for this directory's decisions is in [wolf-macos's decisions](../../notes/crates-wolf-macos-decisions.md). `Sources/WolfKeyMap/`, `Sources/WolfMacOS/` and `Tests/` have READMEs and decisions files of their own.

## Decisions

- The foundations are locked: macOS 27 and newer, AppKit and never SwiftUI, Swift with Xcode 27 and newer, and Bazel as the authoritative build, with the generated Xcode project for debugging alone ([details](../../notes/crates-wolf-macos-decisions.md#platform-and-build)).
- The minimum cannot drop below macOS 27.0 while wolf-core's [`terminal/pty.rs`](../wolf-core/src/terminal/pty.rs) declares and links `pipe2`, which macOS has from 27.0: a lower minimum still builds, and the app then needs a `pipe2` that an older macOS lacks ([why](../../notes/crates-wolf-macos-decisions.md#platform-and-build)).
- `Sources/WolfKeyMap/` is Foundation and the generated FFI glue, never AppKit, and holds every decision that can be expressed as a function of values; `Sources/WolfMacOS/` holds only what needs a window ([why](../../notes/crates-wolf-macos-decisions.md#the-pure-seam)).
- `Sources/WolfMain/main.swift` is alone in its module, `:wolf_macos_main`, so `WolfMacOS` has no `main` and a `swift_test` can link it ([why](../../notes/crates-wolf-macos-decisions.md#the-entry-module)).
- `:WolfRelease` is `release.bzl`'s `opt_bundle`, a transition to `-c opt` and never an alias; it and the targets built on it are `manual` ([why](../../notes/crates-wolf-macos-decisions.md#why-wolfrelease-is-a-custom-rule)).
- `:InstallWolf` takes the archive through the `:wolf_release_archive` filegroup, never `$(rootpath :WolfRelease)` ([why](../../notes/crates-wolf-macos-decisions.md#why-installwolf-takes-the-archive-through-a-filegroup)).
- A change to a declaration Launch Services reads raises `CFBundleShortVersionString` and `CFBundleVersion` in `Info.plist` by hand, and `bundle_layout_test`'s pins with them ([why](../../notes/crates-wolf-macos-decisions.md#why-the-bundle-version-is-raised-by-hand)).
- The `wolf` command ships at `Contents/Resources/bin/wolf`, never `Contents/MacOS/wolf` ([why](../../notes/crates-wolf-macos-decisions.md#the-wolf-command-ships-under-resources)).

## Layout

| Directory                                             | Contents                                                                                                   |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| [`Sources/WolfKeyMap/`](Sources/WolfKeyMap/README.md) | The pure seam: Foundation and the generated FFI glue, no AppKit. Every decision testable without a window. |
| [`Sources/WolfMacOS/`](Sources/WolfMacOS/README.md)   | The AppKit application: windows, views, menus, and the coordinator.                                        |
| `Sources/WolfMain/`                                   | The process entry point, alone in its module.                                                              |
| `Sources/WebViewProbe/`                               | The program [`tools/webview-probe.sh`](../../tools/README.md#the-web-view-probe) runs on macOS.            |
| [`Tests/`](Tests/README.md)                           | The XCTest suites.                                                                                         |

## Bazel targets

| Target                                | What it is                                                                                                                                                      |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `:Wolf`                               | The development `.app` (fastbuild, Swift `-Onone`).                                                                                                             |
| `:WolfRelease`                        | The same bundle with the whole graph at `-c opt`, for real use and any measurement. `manual`.                                                                   |
| `:InstallWolf`                        | Installs `:WolfRelease` to `~/Applications/Wolf.app` and registers it with Launch Services ([how](../../notes/crates/wolf-macos/install_wolf.sh.md)). `manual`. |
| `:xcodeproj`                          | An uncommitted Xcode project, for debugging.                                                                                                                    |
| `:WolfKeyMapTests`, `:WolfMacOSTests` | The suites under [`Tests/`](Tests/README.md).                                                                                                                   |
| `:bundle_layout_test`                 | Asserts the `:Wolf` bundle's layout as [Bundle contents](#bundle-contents) lists it, its `bin/wolf`, and the document types and version `Info.plist` declares.  |
| `:install_wolf_test`                  | Runs `install_wolf.sh` on a synthetic archive with a temporary `HOME` and a fake `lsregister`.                                                                  |
| `:webview_probe`                      | The program of [the web-view probe](../../tools/README.md#the-web-view-probe), from `Sources/WebViewProbe/`.                                                    |

[Building the macOS app](../../build.md#building-the-macos-app) and [Running the tests](../../build.md#running-the-tests) have the commands.

## Bundle contents

Every third-party tree below is downloaded hermetically and sha256-pinned by a `//bazel` module extension, and `bundle_layout_test` asserts the layout.

| Bundled at `Contents/Resources/` | Source | Consumed by |
| --- | --- | --- |
| `nvim/`, `init.lua` | [`//bazel/nvim`](../../bazel/nvim/README.md), [`//runtime/nvim`](../../runtime/nvim/README.md) | `wolf-core`, which launches nvim with `-u init.lua` |
| `orlando/` | [`//bazel/orlando`](../../bazel/orlando/README.md) | `init.lua`, which self-locates and sources it |
| `lighthouse/` | [`//bazel/lighthouse`](../../bazel/lighthouse/README.md) | `init.lua`, which activates it as the colorscheme |
| `rg/` | [`//bazel/rg`](../../bazel/rg/README.md) | `wolf-core`'s content search, through the `WOLF_RG_BIN` that `TabCore.swift` defaults to it |
| `terminfo/` | [`//bazel/ghostty-vt`](../../bazel/ghostty-vt/README.md) | `wolf-core`'s terminal sessions, through the `WOLF_TERMINFO_DIR` that `TabCore.swift` defaults to it |
| `fonts/` | [`//bazel/jetbrains-mono`](../../bazel/jetbrains-mono/README.md), [`//bazel/ia-writer-mono`](../../bazel/ia-writer-mono/README.md), [`//bazel/nerd-fonts-symbols`](../../bazel/nerd-fonts-symbols/README.md) | Swift: `FontRegistration.swift` CoreText-registers every face at launch |
| `bin/wolf` | [`//crates/wolf-core:wolf`](../wolf-core/README.md), through `:wolf_cli_tree` | The user, once Install `wolf` Command links it ([below](#the-wolf-command-and-finder)), and the session servers `TabCore.swift` starts ([below](#sessions)) |
| `Wolf.icon/` | `Wolf.icon.json` plus the masters in [`resources/icons/`](../../resources/icons/README.md) | macOS |
| `toolbar/` | [`resources/icons/toolbar/`](../../resources/icons/README.md#the-toolbars-icons), through `//resources/icons:toolbar_icons_tree` | Swift: `PaneModeIcons.swift`, for the toolbar's pane mode control |

The font trees land in one `fonts/` directory because each TreeArtifact uses an inner `fonts/` directory and their file sets are disjoint.

## The `wolf` command and Finder

The app listens on the [`wolf` command](../../specs/cli-and-file-open.md)'s channel from launch. Wolf > Install `wolf` Command links `/usr/local/bin/wolf` to the bundled `bin/wolf`, asking for administrator rights when the directory is not writable or missing, and Uninstall `wolf` Command removes that link only. Both leave alone anything at that path that is not Wolf's link ([why](../../notes/crates-wolf-macos-decisions.md#install-and-uninstall-touch-only-wolfs-link)).

`Info.plist` declares the document types, their `Alternate` rank and the Markdown type's icon as [§7](../../specs/cli-and-file-open.md#7-finder-and-gnome-files) gives them.

## Sessions

The app attaches each folder tab to a [session](../../specs/sessions.md) server, which it starts from the bundled `bin/wolf` as `wolf internal-server`, and runs an empty tab's core in a session server inside the app, as it runs every tab's when the bundle has no executable `bin/wolf` ([application-state §8](../../specs/application-state.md#8-one-neovim-per-tab), [why](../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#modes)).

Quitting leaves the folder tabs' servers running for the next launch, and End Session or `wolf delete-session` ends one. `Sources/WolfMacOS/` has [the rules](Sources/WolfMacOS/README.md#sessions).
