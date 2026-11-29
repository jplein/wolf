# wolf-macos

The macOS front-end: a native AppKit application (Swift) that renders the embedded Neovim character grid and forwards keyboard input over the generated [swift-bridge](../wolf-ffi/README.md) surface. It is a thin native shell — native window chrome and a CoreText/CoreGraphics paint backend — over the unchanged, platform-agnostic [`wolf-core`](../wolf-core/README.md).

**Read [wolf-macos-decisions.md](../../notes/wolf-macos-decisions.md) before changing anything in this crate.** It holds the constraints that a reasonable-looking refactor would otherwise undo.

## Layout

| Directory                                                   | Contents                                                                                                                                     |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| [`Sources/WolfKeyMap/`](Sources/WolfKeyMap/README.md)       | The pure seam: Foundation and the generated FFI glue, no AppKit. Every decision testable without a window.                                   |
| [`Sources/WolfMacOS/`](Sources/WolfMacOS/README.md)         | The AppKit application: windows, views, menus, and the coordinator.                                                                          |
| [`Sources/WolfMain/`](Sources/WolfMain/README.md)           | The process entry point, a module of its own so a test can link `WolfMacOS`.                                                                 |
| [`Tests/WolfKeyMapTests/`](Tests/WolfKeyMapTests/README.md) | XCTest coverage of the pure seam.                                                                                                            |
| [`Tests/WolfMacOSTests/`](Tests/WolfMacOSTests/README.md)   | XCTest coverage of what `WolfMacOS` views draw, rendered offscreen, of key equivalents over a preview, and of the toolbar's sidebar control. |

## Entry point

`Sources/WolfMain/main.swift` calls `WolfApplication.run()`, which builds the shared `NSApplication`, installs `AppDelegate`, and runs. `AppDelegate` is the coordinator over the crate's tabs, each running its own captive Neovim; see [wolf-macos-decisions.md](../../notes/wolf-macos-decisions.md#one-neovim-per-tab) for that model.

## Building

```sh
bazel build //crates/wolf-macos:WolfRelease        # the optimized (-c opt) .app — build this for real use
bazel build //crates/wolf-macos:Wolf               # the development .app bundle, -Onone
bazel run   //crates/wolf-macos:WolfRelease        # launch the optimized .app
bazel run   //crates/wolf-macos:xcodeproj          # generate the (uncommitted) Xcode project
bazel run   //crates/wolf-macos:InstallWolf        # install the optimized .app to ~/Applications
```

`:Wolf` is the fast-iteration development build (fastbuild, Swift `-Onone`, Rust unoptimized) and is what the test targets and the Xcode project build against; it is substantially slower at runtime. `:WolfRelease` is the one to build for real use, for installing, and for any performance measurement.

`:InstallWolf` builds `:WolfRelease` and installs it to `~/Applications/Wolf.app`, replacing any bundle already there. It depends on `:WolfRelease`, so it can only ever install the optimized build. How it installs is under [`install_wolf.sh`](#install_wolfsh).

Resolve the release `.app` path from `bazel cquery --output=files //crates/wolf-macos:WolfRelease`, never from `bazel-bin`. See [Building Wolf](../../build.md) for the measured penalty and the exact recipe.

## Testing

```sh
bazel test //crates/wolf-macos:WolfKeyMapTests     # the pure WolfKeyMap seams
bazel test //crates/wolf-macos:WolfMacOSTests      # what WolfMacOS views draw, offscreen
bazel test //crates/wolf-macos:bundle_layout_test  # asserts the .app layout, Info.plist types and version
bazel test //crates/wolf-macos:install_wolf_test   # runs the installer with a temporary HOME and a fake lsregister
./tools/wolf-macos-app-smoke.sh                    # on demand, in the GUI session
```

Both Swift test targets list their sources explicitly rather than globbing, so a new Swift file that is not added to `srcs` never compiles into the test binary and never runs. There is no `cargo`-style fallback here.

`WolfMacOSTests` checks pixels. It calls responder and menu dispatch directly for key equivalents over a preview, sends the toolbar's sidebar control its action, and calls the pane container's mouse handlers for a drawer-edge drag: key-window routing, event handling, menu validation, real clicks and real focus have no automated coverage. See the testing posture in [wolf-macos-decisions.md](../../notes/wolf-macos-decisions.md) for what covers them instead.

The drained Ex-command route into `CommandDispatcher`, and a zoom surviving quit and relaunch, are covered against the built bundle by the app-launch smoke ([build.md](../../build.md#the-app-launch-smoke)), which no gate runs.

## Formatting

The swift-format check in [`//tools/lint`](../../tools/lint/README.md), `:swift_format`, gates `bazel test //...` over this package's hand-written Swift, enumerated by the `:swift_format_srcs` filegroup here, and excludes the machine-generated bindings under [`crates/wolf-ffi/generated/`](../wolf-ffi/README.md). The fix target, `:swift_format.fix`, is `manual` and runs only when named.

```sh
bazel test //tools/lint:swift_format                     # check
bazel run  //tools/lint:swift_format.fix                 # format in place
bazel run  //tools/lint:swift_format.fix -- <file>.swift # format only these
```

## Bundle contents

The `.app` is self-contained, so a double-clicked bundle runs with no shell environment. Every third-party tree below is downloaded hermetically and sha256-pinned by a `//bazel` module extension, and `bundle_layout_test` asserts the layout.

| Bundled at `Contents/Resources/` | Source | Consumed by |
| --- | --- | --- |
| `nvim/`, `init.lua` | [`//bazel/nvim`](../../bazel/nvim/README.md), [`//runtime/nvim`](../../runtime/nvim/README.md) | `wolf-core`, which launches nvim with `-u init.lua` |
| `orlando/` | [`//bazel/orlando`](../../bazel/orlando/README.md) | `init.lua`, which self-locates and sources it |
| `lighthouse/` | [`//bazel/lighthouse`](../../bazel/lighthouse/README.md) | `init.lua`, which activates it as the colorscheme |
| `rg/` | [`//bazel/rg`](../../bazel/rg/README.md) | `wolf-core`'s content search, through the `WOLF_RG_BIN` that `TabCore.swift` defaults to it |
| `terminfo/` | [`//bazel/ghostty-vt`](../../bazel/ghostty-vt/README.md) | `wolf-core`'s terminal sessions, through the `WOLF_TERMINFO_DIR` that `TabCore.swift` defaults to it |
| `fonts/` | [`//bazel/jetbrains-mono`](../../bazel/jetbrains-mono/README.md), [`//bazel/ia-writer-mono`](../../bazel/ia-writer-mono/README.md), [`//bazel/nerd-fonts-symbols`](../../bazel/nerd-fonts-symbols/README.md) | Swift: `FontRegistration.swift` CoreText-registers every face at launch |
| `bin/wolf` | [`//crates/wolf-core:wolf`](../wolf-core/README.md), through `:wolf_cli_tree` | The user, once Install `wolf` Command links it ([below](#the-wolf-command-and-finder)) |
| `Wolf.icon/` | `Wolf.icon.json` plus the masters in [`resources/icons/`](../../resources/icons/README.md) | macOS |

The three font trees land in the one `fonts/` directory because each TreeArtifact uses an inner `fonts/` directory and their file sets are disjoint. iA Writer Mono S is the config-driven default; JetBrains Mono is registered but non-default; Menlo is the fallback when the configured family does not resolve. Symbols Nerd Font Mono is registered for Private Use Area icons and is never a configured family.

The `WOLF_NVIM_BIN`, `WOLF_RG_BIN`, `WOLF_TERMINFO_DIR` and `WOLF_INIT_LUA` development overrides are honored when exported.

## The `wolf` command and Finder

The app listens on the [`wolf` command](../../specs/cli-and-file-open.md)'s channel from launch. Wolf > Install `wolf` Command links `/usr/local/bin/wolf` to the bundled `bin/wolf`, asking for administrator rights when the directory is not writable or missing, and Uninstall `wolf` Command removes that link only. Both leave alone anything at that path that is not Wolf's link ([why](../../notes/wolf-macos-decisions.md#opening-files-from-outside-wolf)).

`Info.plist` declares Markdown and folders as document types at `Alternate` rank, so Finder's Open With lists Wolf without making it the default. The Markdown type is imported and names no icon, so Finder keeps its generic document icon. A change to any declaration Launch Services reads also raises the bundle version ([why](../../notes/wolf-macos-decisions.md#why-the-bundle-version-is-raised-by-hand)).

## Files

#### `bundle_layout_test.sh`

Purpose: the `:bundle_layout_test` body. It asserts the `:Wolf` bundle's resources, as [Bundle contents](#bundle-contents) lists them, its `bin/wolf` command, and the document types and bundle version `Info.plist` declares; the app may come as a directory or a zip.

#### `install_wolf.sh`

Purpose: the `:InstallWolf` runner, which installs the `:WolfRelease` zip to `~/Applications/Wolf.app` and then registers the installed bundle with Launch Services through `lsregister -f` ([why](../../notes/crates/wolf-macos/install_wolf.sh.md#launch-services-registration)). A missing or failing `lsregister` prints a warning and the install still succeeds. `WOLF_LSREGISTER` overrides the tool's path. How it stages the archive is in [its notes](../../notes/crates/wolf-macos/install_wolf.sh.md#archive-and-staging).

#### `install_wolf_test.sh`

Purpose: the `:install_wolf_test` body. It runs `install_wolf.sh` on a synthetic `Wolf.zip` with a temporary `HOME` and a fake `lsregister` through `WOLF_LSREGISTER`, which keeps it off the real Launch Services database.

#### `release.bzl`

Purpose: the `opt_bundle` rule behind `:WolfRelease`, an outgoing-edge transition to `-c opt` on its `bundle` dep, so the whole graph builds optimized without `-c opt` on the command line. Why it is a transition, and what it forwards, are in its docstring and [wolf-macos-decisions.md](../../notes/wolf-macos-decisions.md).
