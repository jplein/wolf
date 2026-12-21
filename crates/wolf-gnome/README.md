# wolf-gnome

The GTK 4 and libadwaita front-end: a runnable multi-window Linux application that consumes [`wolf-core`](../wolf-core/README.md) as an ordinary Rust crate dependency and paints the Neovim grid with Cairo and Pango. Each tab carries a captive Neovim of its own. A rendered Markdown page, a preview pane's or that of an edit pane that edits in place, is the one surface it does not paint — those pixels come from a `webkit6::WebView`, which is why the devShell supplies WebKitGTK.

The rationale for this directory's decisions is in [wolf-gnome's decisions](../../notes/crates-wolf-gnome-decisions.md). What this front-end does not do, and why each gap stays, is in [Present limitations](../../notes/wolf-gnome/present-limitations.md).

## Decisions

- Linux only, built with Cargo inside the Nix devShell. The crate has no `BUILD.bazel` and no Rust target in Bazel, which keeps the GTK stack out of `wolf-core`'s Bazel dependency graph ([why](../../notes/crates-wolf-gnome-decisions.md#platform-and-build)).
- `wolf-core`'s rule against a GUI toolkit constrains core alone, so GTK is allowed here: the dependency runs from this crate to core, never back ([why](../../notes/crates-wolf-gnome-decisions.md#the-gui-denylist-does-not-apply-here)).
- The gtk-rs crates, `webkit6` among them, are one coherent release set, and the `v4_12` feature on `gtk4` and the `v1_7` feature on `libadwaita` set the minimum system GTK and libadwaita ([why](../../notes/crates-wolf-gnome-decisions.md#gtk-rs-versions)).
- The crate is a library and a binary. The library holds every decision that can be expressed as a function of values, in a seam that needs no display server, and the binary is the widget glue over those seams, so a new rule goes in a seam and is tested there ([why](../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)).
- Some seams are deliberate ports of a macOS counterpart in [`WolfKeyMap`](../wolf-macos/Sources/WolfKeyMap/README.md), and a divergence from one is pinned by a test. Only such a divergence names the macOS front-end in `src/`, its comment linking the counterpart, which [the wording check](../../tools/lint/README.md#what-wolf_gnome_wording-checks) enforces.
- The package's install layout and the installed `init.lua` path that [`src/init_lua.rs`](src/init_lua.rs) resolves beside the executable are one contract, and so are `bin/wolf` beside `bin/wolf-gnome` and the `wolf` command's launcher, which starts the app it finds beside its own executable ([why](../../notes/crates-wolf-gnome-decisions.md#platform-and-build)).

## Layout

| Directory                                                 | Contents                                                                                                         |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| [`src/`](src/README.md)                                   | The application and its pure seams.                                                                              |
| [`src/overlays/`](src/overlays/README.md)                 | The file picker, command palette, buffer picker, terminal pickers and session picker.                            |
| [`src/pane_view/`](src/pane_view/README.md)               | The pane view's child modules.                                                                                   |
| [`src/preview/`](src/preview/README.md)                   | The widget-free rulebooks of a rendered Markdown page.                                                           |
| [`src/sidebar/`](src/sidebar/README.md)                   | The sidebar, its file tree and its search panel.                                                                 |
| [`src/terminal/`](src/terminal/README.md)                 | The terminal pane's seams and its painter.                                                                       |
| `examples/`                                               | `webview_probe`, the program [`tools/webview-probe.sh`](../../tools/README.md#the-web-view-probe) runs on Linux. |
| [`tests/`](tests/README.md)                               | Integration tests.                                                                                               |
| [`tests/smoke_headless/`](tests/smoke_headless/README.md) | The `cage` smokes and their harness.                                                                             |
| `testdata/`                                               | `fonts.conf`; see [Pinned fonts](#pinned-fonts).                                                                 |

## Entry point

The binary, `src/main.rs`, forwards the exit code of `app::run`. On its first activate the app listens on the open channel of [`specs/cli-and-file-open.md`](../../specs/cli-and-file-open.md#2-the-channel) and restores the saved session — one window per saved window, or one empty-state window when there is nothing to restore; [`src/app.rs`](src/app.rs)'s module doc says what each activate builds.

The binary takes no command-line arguments: the `wolf` command, and GNOME Files through the desktop entry, send a path over the open channel instead. The app hands such a file, and any `wolf --wait` on it, to its tab's core through `WolfCore::place_file`, which places it by core's pane choice.

The picker, the sidebar, the primary menu's native `gtk::FileDialog`s and Neovim itself all open files the same way, through `InputEvent::Open`, which core performs as `:e`. A result in the sidebar's search panel opens a location rather than a file, through `InputEvent::OpenAt`, which core performs as `:edit` followed by `nvim_win_set_cursor` in one input-pump step; over a preview pane it repoints the preview through `preview_file` instead, falling back to `OpenAt` when core declines.

Save, from the primary menu and `Ctrl+Shift+S`, goes through `InputEvent::Save`, and `:w` and `:saveas` typed inside Neovim save there. Save As, from the primary menu, goes through `InputEvent::SaveBufferAs`, and so does a Save on a nameless buffer. Both open a native dialog, which writes the buffer that was focused when it opened, or nothing when Neovim restarted while it was open.

While the selected tab's terminal drawer is its active pane, the picker, the sidebar and the Open dialog place the file by core's pane choice, as a file from `wolf` is placed, since `:e` would edit in the drawer ([The drawer](../../specs/terminal-panes.md#the-drawer)).

## Sessions

The app attaches each folder tab to a [session](../../specs/sessions.md) server, which it starts from the `wolf` beside its executable as `wolf internal-server`, when that `wolf` is executable and a server would find a captive `init.lua`: `WOLF_INIT_LUA`, or the package's installed one.

Every other tab's core, an empty tab's and every tab's of a build that cannot start a server, runs in a session server inside the app ([application-state §8](../../specs/application-state.md#8-one-neovim-per-tab), [why](../../notes/crates-wolf-gnome-src-decisions-sessions.md#modes)). `src/` has [the rules](src/README.md#sessions).

Each tab's core has a wake closure of its own, so its wakes need no routing to their tab.

A folder of another machine, from Open Remote Folder… in the primary menu, attaches to its session there through `ssh` and that machine's `wolf`, whatever the app's mode ([Remote](../../specs/sessions.md#remote)).

The dev shell exports no `WOLF_INIT_LUA`, so a development run serves its folder tabs inside the app, and they end with it. One that exports it attaches once `nix develop --command cargo build -p wolf-core --bin wolf` has put `wolf` beside the app. Quitting that run leaves the folder tabs' servers running for the next launch, and End Session or `wolf delete-session` ends one.

## Running

Everything goes through the Nix devShell, which supplies the GTK toolchain and exports `WOLF_NVIM_BIN` and `WOLF_RG_BIN`:

```sh
nix develop --command cargo run -p wolf-gnome
nix develop --command cargo test -p wolf-gnome
```

After editing `flake.nix`, use `nix develop --command` explicitly: an already-loaded direnv environment is stale and has no GTK.

Running needs a Wayland or X11 session, or the headless compositor the smoke tests launch. `WOLF_FONT_PT` overrides the configured `font-size` and wins over it ([typography](../../notes/crates-wolf-gnome-src-decisions.md#typography)). `WOLF_CONFIG_DIR` overrides where `wolf-config.yaml` is read and created, and belongs to [`config.rs`](../wolf-core/src/config.rs).

`WOLF_STATE_DIR` overrides where the `wolf.sqlite` database and the per-project swap directories are kept. `WOLF_INIT_LUA` names the captive `runtime/nvim/init.lua` outright, ahead of both paths the binary would otherwise resolve, and is deliberately not checked for existence, so a typo fails loudly instead of falling through to another file.

`WOLF_TERMINFO_DIR` names the compiled terminfo directory terminal panes take `xterm-ghostty` from; the package wrapper defaults it, and without it a pane's shell gets `xterm-256color` ([Terminal sessions](../../specs/terminal-panes.md#terminal-sessions)).

`WOLF_READY_FILE`, `WOLF_SMOKE_TERMINAL`, `WOLF_SMOKE_TAB_MOVE` and `WOLF_SMOKE_PAGE_SCRIPT` belong to the smoke harness. The binary writes its pid to the first once its launch windows accept input ([why](../../notes/crates-wolf-gnome-src-decisions.md#the-readiness-file)), opens a terminal session running the program the second names in each window's first pane ([Terminal panes](../../notes/wolf-gnome/terminal-panes.md)), and with the third or the fourth installs the `app.` action a smoke moves tabs or runs a page script through ([`coordinator.rs`](src/coordinator.rs)).

`WOLF_GEOMETRY_LOG=1` is a diagnostic that makes each window print its header bar's, tab bar's and overlay's bounds to stderr as they change ([`window.rs`](src/window.rs)).

## Packaging

`nix build .#wolf-gnome` produces the installed Linux application: the release binary, wrapped so it supplies its own Neovim, ripgrep, treesitter trees and font configuration, beside a captive `init.lua` with the vendored `orlando` and `lighthouse` trees as siblings, Wolf's compiled `xterm-ghostty` terminfo entry, a desktop entry, the hicolor icon set, both editor font families, the Symbols Nerd Font Mono icon face, and the `wolf` command beside the app, which the desktop entry runs as `wolf %f` for Markdown files and folders.

The commands, the output's layout, how a NixOS configuration consumes the flake, and the gate steps and script that produce evidence about the artifact are all [`build.md`](../../build.md)'s.

## Testing

`cargo test -p wolf-gnome` runs the whole suite, including the end-to-end smokes that drive the real window under a headless compositor — which is why it is slow. The authoritative full check is `./gates.sh`, described under [the verification gate](../../build.md#the-verification-gate).

What each target covers and what is deliberately not smoked are in [`tests/README.md`](tests/README.md), how the smokes run and the conventions they follow are in [`tests/smoke_headless/README.md`](tests/smoke_headless/README.md), and what no test proves is in [What is still unproven](../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md).

## Pinned fonts

`testdata/fonts.conf` is the template of the fontconfig file the devShell points `FONTCONFIG_FILE` at, so it is edited here and never consumed directly: the `shellHook` substitutes its placeholders with store paths on each `nix develop` ([how](../../build.md#activating-the-dev-environment)). It exposes only the pinned font directories and no host font directory, so Pango measurement and Cairo rasterization are reproducible across machines, and its comments give the reasons for its families, its aliases and its last-resort rule.
