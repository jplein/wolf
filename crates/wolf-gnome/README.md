# wolf-gnome

The GTK 4 and libadwaita front-end: a runnable multi-window Linux application that consumes [`wolf-core`](../wolf-core/README.md) as an ordinary Rust crate dependency and paints the Neovim grid with Cairo and Pango. Each tab carries a captive Neovim of its own. A Markdown preview pane is the one surface it does not paint — those pixels come from a `webkit6::WebView`, which is why the devShell supplies WebKitGTK.

**Read [wolf-gnome-decisions.md](../../notes/wolf-gnome-decisions.md), and the topic files under `notes/wolf-gnome/` it links, before changing anything in this crate.** In particular, this crate deliberately has no Bazel target, and that absence is load-bearing.

## Layout

| Directory                                                 | Contents                                            |
| --------------------------------------------------------- | --------------------------------------------------- |
| [`src/`](src/README.md)                                   | The application and its pure seams, one entry each. |
| [`src/overlays/`](src/overlays/README.md)                 | The file picker, command palette and buffer picker. |
| [`src/pane_view/`](src/pane_view/README.md)               | The pane view's child modules.                      |
| [`src/preview/`](src/preview/README.md)                   | The Markdown preview's widget-free rulebooks.       |
| [`src/sidebar/`](src/sidebar/README.md)                   | The sidebar, its file tree and its search panel.    |
| [`src/terminal/`](src/terminal/README.md)                 | The terminal pane's seams and its painter.          |
| [`tests/`](tests/README.md)                               | Integration tests.                                  |
| [`tests/smoke_headless/`](tests/smoke_headless/README.md) | The `cage` smokes and their harness.                |
| `testdata/`                                               | `fonts.conf`; see [Files](#files).                  |

## Entry point

`src/main.rs` forwards the exit code from `app::run`, which builds the `adw::Application` and, on activate, builds the process-scoped coordinator, has it listen on the open channel of [`specs/cli-and-file-open.md`](../../specs/cli-and-file-open.md#2-the-channel), and asks it to restore the saved session — one window per saved window, or one empty-state window when there is nothing to restore. The crate is also a library: every decision expressible as a function of values lives in a seam that needs no display server, and the binary is the widget glue over those seams.

The binary takes no command-line arguments: the `wolf` command, and GNOME Files through the desktop entry, send a path over the open channel instead. The app places such a file by core's pane choice, through `InputEvent::Open`, or `WolfCore::open_split_left` for a whole-tab split, and hands a `wolf --wait` to its tab's core through `WolfCore::wait_on`.

The picker, the sidebar, the primary menu's native `gtk::FileDialog`s and Neovim itself all open files the same way, through `InputEvent::Open`, which core performs as `:e`. A result in the sidebar's search panel opens a location rather than a file, through `InputEvent::OpenAt`, which core performs as `:edit` followed by `nvim_win_set_cursor` in one input-pump step; over a preview pane it repoints the preview through `preview_file` instead, falling back to `OpenAt` when core declines.

Save, from the primary menu and `Ctrl+Shift+S`, goes through `InputEvent::Save`, and `:w` and `:saveas` typed inside Neovim save there. Save As, from the primary menu, goes through `InputEvent::SaveBufferAs`, and so does a Save on a nameless buffer. Both open a native dialog, which writes the buffer that was focused when it opened, or nothing when Neovim restarted while it was open.

While the selected tab's terminal drawer is its active pane, the picker, the sidebar and the Open dialog place the file by core's pane choice, as a file from `wolf` is placed, since `:e` would edit in the drawer ([The drawer](../../specs/terminal-panes.md#the-drawer)).

## Running

Everything goes through the Nix devShell, which supplies the GTK toolchain and exports `WOLF_NVIM_BIN` and `WOLF_RG_BIN`:

```sh
nix develop --command cargo run -p wolf-gnome
nix develop --command cargo test -p wolf-gnome
```

After editing `flake.nix`, use `nix develop --command` explicitly: an already-loaded direnv environment is stale and has no GTK.

Running needs a Wayland or X11 session, or the headless compositor the smoke tests launch. These environment variables matter. `WOLF_FONT_PT` overrides the configured `font-size` and wins over it ([typography](../../notes/wolf-gnome-decisions.md#typography)); `WOLF_CONFIG_DIR` overrides where `wolf-config.yaml` is read and created, and belongs to [`config.rs`](../wolf-core/src/README.md#configrs); `WOLF_STATE_DIR` overrides where the `wolf.sqlite` database and the per-project swap directories are kept; `WOLF_INIT_LUA` names the captive `runtime/nvim/init.lua` outright, ahead of both paths the binary would otherwise resolve, and is deliberately not checked for existence, so a typo fails loudly instead of falling through to another file.

`WOLF_TERMINFO_DIR` names the compiled terminfo directory terminal panes take `xterm-ghostty` from; the package wrapper defaults it, and without it a pane's shell gets `xterm-256color` ([Terminal sessions](../../specs/terminal-panes.md#terminal-sessions)).

`WOLF_READY_FILE`, `WOLF_SMOKE_TERMINAL` and `WOLF_SMOKE_TAB_MOVE` belong to the smoke harness. The binary writes its pid to the first once its launch windows accept input ([wolf-gnome-decisions.md](../../notes/wolf-gnome-decisions.md#the-readiness-file)), opens a terminal session running the program the second names in each window's first pane ([Terminal panes](../../notes/wolf-gnome/terminal-panes.md)), and, with the third set, installs the `app.` action the tab-move smoke moves tabs through ([`coordinator.rs`](src/README.md#coordinatorrs)).

`WOLF_GEOMETRY_LOG=1` is a diagnostic that makes each window print its header bar's, tab bar's and overlay's bounds to stderr as they change ([`window.rs`](src/README.md#windowrs)).

## Packaging

`nix build .#wolf-gnome` produces the installed Linux application: the release binary, wrapped so it supplies its own Neovim, ripgrep, treesitter trees and font configuration, beside a captive `init.lua` with the vendored `orlando` and `lighthouse` trees as siblings, Wolf's compiled `xterm-ghostty` terminfo entry, a desktop entry, the hicolor icon set, both editor font families, the Symbols Nerd Font Mono icon face, and the `wolf` command beside the app, which the desktop entry runs as `wolf %f` for Markdown files and folders. The commands, the output's layout, how a NixOS configuration consumes the flake, and the gate steps and script that produce evidence about the artifact are all [`build.md`](../../build.md)'s.

## Testing

`cargo test -p wolf-gnome` runs the whole suite, including the end-to-end smokes that drive the real window under a headless compositor — which is why it is slow. The authoritative full check is `./gates.sh`, described under [the verification gate](../../build.md#the-verification-gate).

What each target covers and what is deliberately not smoked are in [`tests/README.md`](tests/README.md), what the smokes prove is in [`tests/smoke_headless/README.md`](tests/smoke_headless/README.md), and what no test proves is in [What is still unproven](../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md).

## Files

#### `testdata/fonts.conf`

Template fontconfig that exposes only the pinned font directories — DejaVu, JetBrains Mono, iA Writer Mono S and Symbols Nerd Font Mono — and deliberately omits every host font dir, so Pango measurement and Cairo rasterization are reproducible across machines. The two editor families are exposed because the shared `wolf-config.yaml` can name either, and the icon face so a painter can resolve Private Use Area icons, which no editor family carries.

Every generic family the application can ask for is aliased to a pinned face, which is what keeps a generic request deterministic with every pinned family visible: `monospace` to DejaVu Sans Mono for a grid request, and `sans-serif` and `sans` to DejaVu Sans for the pane statusbar strip, which asks for the desktop UI family.

The aliases reach generic requests only, and `gtk-font-name` usually names a concrete family the pinned trees lack. A last-resort rule appends `DejaVu Sans` to every pattern at lowest priority: a resolvable request is untouched, an unresolvable one lands on that pinned face, so the strip's face is the same on every host rather than a function of the developer's desktop setting.

The flake's `shellHook` substitutes its placeholders with Nix store paths and points `FONTCONFIG_FILE` at the generated copy, so this file is never consumed directly. Edit it here; the copy is rebuilt on each `nix develop`.
