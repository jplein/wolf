# Feature list: macOS vs Linux

Last verified at commit `5f184d91a066448627a0e7e84558c34000824820`.

A per-feature parity ledger for the two front-ends, `wolf-macos` (AppKit/Swift, over the `wolf-ffi` swift-bridge surface) and `wolf-gnome` (GTK 4 / libadwaita, consuming `wolf-core` directly). Its purpose is to be a task list for bringing the Linux application up to the macOS application.

## How to read this

- **Feature** — one user-visible capability, or one shared-core capability that both front-ends depend on.
- **Branch or commit** — where the work was done. Feature branches are given by name (all are merged into `main`); a commit hash is given where the work does not correspond to a single branch.
- **macOS** / **Linux** — whether the feature is realized in that front-end today.

A checked **Linux** box on a shared-core feature means the capability is present and reachable on Linux, not merely that the Rust code compiles into `wolf-gnome`. Several capabilities live entirely in `wolf-core` or the captive `runtime/nvim/init.lua` and are therefore already available on Linux for free; those are the cheapest wins to verify, and they are called out in the notes.

Sources of truth for the assessments below: [`architecture.md`](../specs/architecture.md), [`crates/wolf-gnome/README.md`](../crates/wolf-gnome/README.md), [`crates/wolf-macos/README.md`](../crates/wolf-macos/README.md), and the source of `crates/wolf-gnome/src`.

## Foundations

| Feature                                         | Branch or commit                                          | macOS | Linux |
| ----------------------------------------------- | --------------------------------------------------------- | ----- | ----- |
| Embedded Neovim, msgpack-RPC, redraw/grid model | `feat/wolf-core-initial-implementation`                   | [x]   | [x]   |
| Multigrid render state + highlight table        | `feat/wolf-core-initial-implementation`                   | [x]   | [x]   |
| Native paint backend (cells, fg/bg, cursor)     | `feat/wolf-core-initial-implementation` / `feat/macos-ui` | [x]   | [x]   |
| Key translation seam + Shift contract           | `feat/wolf-core-initial-implementation` / `feat/macos-ui` | [x]   | [x]   |
| Hermetic, pinned captive Neovim                 | `feat/macos-ui` (`f9fe4b3`)                               | [x]   | [x]   |
| Neovim bundled into the shipped application     | `feat/macos-ui` (`f9fe4b3`) / `linux-feat/nixos-package`  | [x]   | [x]   |
| Word wrap / editor defaults in `init.lua`       | `f4e104d`                                                 | [x]   | [x]   |

Linux reaches the pinned Neovim two ways. Inside the devShell it comes from `WOLF_NVIM_BIN`; the Nix package's wrapper sets the same variable as a default. Each route reads one Neovim from the flake's single `nixpkgs` input, so `nix flake update` moves the tested and the shipped Neovim together.

A packaged smoke launches the store binary under `cage` with every devShell export scrubbed but the three the compositor itself needs, and reads the typed word back by OCR, which is what says the artifact finds its own Neovim and its own `init.lua`. A second smoke reads `v:progpath` from a packaged launch and a checkout launch in one compositor and requires them equal, so the package ships the Neovim the Linux evidence was taken against. Bazel stages the macOS Neovim from its own pin, which [tracks the flake lock](../bazel/nvim/README.md#bumping-the-pinned-neovim-version) by hand.

## Editor surface

| Feature                                                                                               | Branch or commit                                                              | macOS | Linux |
| ----------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ----- | ----- |
| Split panes (`PaneTree`: split / close / focus)                                                       | `feat/split-panes` / `feat/mac-panes`                                         | [x]   | [x]   |
| Split Horizontal / Split Vertical palette commands                                                    | `regina/task/pane-ui/3` (`ac34e5f`)                                           | [x]   | [x]   |
| Zoom Pane palette command                                                                             | `regina/task/pane-ui/4` / `regina/task/pane-ui/5`                             | [x]   | [x]   |
| Divider drag-to-resize (persisted weights)                                                            | `feat/macos-pane-dividers` (`5f8becb`, `03a4647`) / `linux-feat/divider-drag` | [x]   | [x]   |
| Mouse input (click to position, drag to select)                                                       | `feat/mac-panes` (`9051f0f`) / `linux-feat/mouse-scroll`                      | [x]   | [x]   |
| Scroll / trackpad input                                                                               | `feat/mac-panes` (`9051f0f`, `4b7fdc5`) / `linux-feat/mouse-scroll`           | [x]   | [x]   |
| Synthetic per-pane scrollbars                                                                         | `feat/mac-panes` (`9051f0f`) / `linux-feat/grid-geometry`                     | [x]   | [x]   |
| Scrollbar in screen rows, with a thumb drag, a track click and the bar shown on hover                 | `regina/task/drag-and-scroll/5` / `regina/task/drag-and-scroll/6`             | [x]   | [x]   |
| Max column width (`PaneContainerView.maxGridCols` / `editor_inset::MAX_GRID_COLS` cap, centered grid) | `feat/mac-panes` (`b6f545c`) / `linux-feat/grid-geometry`                     | [x]   | [x]   |
| "Use full width for content" toggle                                                                   | `feat/use-whole-width` / `linux-feat/grid-geometry`                           | [x]   | [x]   |
| Text attributes: bold / italic / underline                                                            | `feat/paint-special-attributes` (`0cdaedd`)                                   | [x]   | [x]   |
| Text attributes: undercurl / strikethrough / special color                                            | `feat/paint-special-attributes` (`0cdaedd`)                                   | [x]   | [x]   |
| Cursor color from the `WolfCursor` highlight group                                                    | `feat/cursor-color`                                                           | [x]   | [x]   |
| Editor background inherits the theme background                                                       | `feat/cursor-color` (`ca8b3c3`)                                               | [x]   | [x]   |
| Per-pane status bar (filename + display path)                                                         | `feat/status-bar` (`ffc3c49`)                                                 | [x]   | [x]   |
| Active/inactive pane treatment (no dimming)                                                           | `fix/dark-mode` (`745a8f5`)                                                   | [x]   | [x]   |
| Editor padding / insets                                                                               | `feat/ui-tweaks-2` (`eadf266`, not the branch tip)                            | [x]   | [x]   |
| macOS Option key composes accents (option-as-option)                                                  | `feat/macos-alt-key-handling` / `linux-feat/input-method`                     | [x]   | [x]   |

Divider drag on GTK is the stock `gtk::Paned` handle drag, sent to core's pane model as a resize of the adjacent pair, as a macOS drag is, which is what makes it survive a re-layout and reach the saved window state. GTK renders an n-ary split as a right-leaning paned chain, so a drag converts its paned's position into core's pair fraction ([Pane weights and dividers](wolf-gnome/pane-weights-and-dividers.md)).

The per-pane status bar diverges from macOS in one visible way: a path too long for its pane is clipped rather than ellipsized, since ellipsizing needs a second Pango layout builder in the widget layer, which is what the one-glyph-path rule exists to prevent.

Mouse and vertical scroll input work on both front-ends, as thin GTK glue over pure seams (`geometry::cell_at` and the `mouse` module).

Both front-ends draw `undercurl` as a wave, take the underline's colour from `special`, and strike through in the foreground. They differ only under a block cursor, where Linux keeps the cell's decorations and macOS draws the glyph plain.

Horizontal scroll, non-primary buttons over an editor pane and kinetic scrolling are handled on neither platform, so they are gaps against other editors rather than against macOS. A terminal pane forwards the middle and secondary buttons to its session on both.

The content cap, its centred grid, the full-width toggle and the synthetic scrollbar land together on Linux, with two deliberate divergences from macOS. Only the scrollbar's thumb is drawn, never its track, and the bar fades as GTK's overlay scrollbars do ([The scrollbar](wolf-gnome/the-scrollbar.md#the-fade)). And the centring offset is floored to whole device pixels, because a half-pixel `cr.translate` resamples every glyph and this front-end has no HiDPI story.

Pointer input is verified at two levels — the seams through a live Neovim, and cage smokes injecting real pointer events into the running application via [`wolf-pointer-inject`](../tools/wolf-pointer-inject/README.md). What that leaves unproven is listed in [What is still unproven](crates/wolf-gnome/tests/what-is-still-unproven-pointer-and-drawing.md).

Composition is where the two front-ends' mechanisms differ most, so the ticked row means different things on each side. In an editor pane macOS composes through a Carbon `UCKeyTranslate` wrapper that threads dead-key state across keystrokes, and only in option-as-option mode: its subject is one key. Text inserted there with no keystroke, from the emoji picker or dictation, reaches Neovim as one modifier-free character event each, as Linux's commits do.

Linux puts a `gtk::IMMulticontext` on each window's key controller and offers every press to it before translating, which is wider — dead keys, compose sequences, `AltGr` levels and any input method that commits all reach Neovim, as one modifier-free character event each. Neither front-end draws anything over an editor pane while a sequence is pending.

Two Linux limitations are live. A composed sequence is invisible until it commits, because GTK's own compose path reports an empty preedit string at every step, so there is no preedit display and no `set_cursor_location` to place one with. And while a sequence is pending, a plain `Ctrl+<letter>` press is claimed by the input method and does not reach Neovim; a bound chord is unaffected, because the capture-phase chord controller matches it first.

[Present limitations](wolf-gnome/present-limitations.md) holds both, with what is measured, what follows from the code, and the measurement the repair owes.

## Command line, messages, completion

| Feature                                                           | Branch or commit                                               | macOS | Linux |
| ----------------------------------------------------------------- | -------------------------------------------------------------- | ----- | ----- |
| `ext_cmdline` / `ext_messages` / `ext_popupmenu` folded core-side | `feat/command-line-ui`                                         | [x]   | [x]   |
| Native command-line rendering                                     | `feat/command-line-ui` (`acbe13e`)                             | [x]   | [x]   |
| Completion popup (`ext_popupmenu`)                                | `feat/command-line-ui` (`acbe13e`) / `linux-feat/cmdline-ui`   | [x]   | [x]   |
| Multi-line scrollable message toast                               | `feat/command-line-ui` (`acbe13e`) / `linux-feat/cmdline-ui`   | [x]   | [x]   |
| Neovim `confirm` prompts handled                                  | `fix/sporadic-crash` (`6807c0e`) / `linux-feat/cmdline-ui`     | [x]   | [x]   |
| Prompt toasts dismissed once answered                             | `fix/persistent-prompts` (`abf6e2a`) / `linux-feat/cmdline-ui` | [x]   | [x]   |

GTK paints a one-row bottom strip carrying the command line — its dialog `prompt`, its `firstc`, its text and its caret — plus two painted overlay surfaces above it: the message toast and the completion popup. Painted rather than widgets, because each one's background is the editor's own per-frame background out of the snapshot, which a theme-owned widget background cannot be; overlay children rather than a taller strip, because the strip's height is subtracted from the pane area and one that grew with its content would resize the Neovim grid on every message.

A toast shows as many lines as fit half the space above the strip, and a scroll gesture over it pages back through the older ones without reaching Neovim. Key-driven paging is not a rejected alternative but an impossible one: any key is dismissing input for a non-prompt toast, so a paging key would destroy what it paged. A `confirm` dialog is answerable because its question and its options line are on screen at the same time — the question is a `confirm`-kind message and the options line is the command line's `prompt` — and core, not either front-end, decides when that toast goes.

Two divergences from macOS are deliberate. The popup accepts no input at all, since an indicator that never claimed any beats a control that visibly refuses it. And the selected completion row is drawn in reverse video out of the snapshot's own colours rather than a theme accent, since every colour on these surfaces comes from the snapshot and a theme accent colour is not something this front-end can obtain — resolving a light/dark preference gives it no palette.

## Navigation and file access

| Feature                                     | Branch or commit                                                             | macOS | Linux |
| ------------------------------------------- | ---------------------------------------------------------------------------- | ----- | ----- |
| File picker (fuzzy, MRU-first, streaming)   | `feat/wolf-core-initial-implementation` (`43cc0d2`) / `feat/mac-file-picker` | [x]   | [x]   |
| Per-directory MRU cache                     | `feat/mac-file-picker` (`31251f4`)                                           | [x]   | [x]   |
| MRU cache relocated to the state directory  | `feat/nav-buttons` (`cceca62`)                                               | [x]   | [x]   |
| File-tree sidebar                           | `feat/wolf-core-initial-implementation` (`c9ee895`) / `feat/mac-file-tree`   | [x]   | [x]   |
| Sidebar synthetic cwd root node             | `feat/mac-file-tree` / `linux-feat/sidebar`                                  | [x]   | [x]   |
| Sidebar re-roots on Neovim's live cwd       | `feat/macos-ui` (`075c91f`) / `linux-feat/sidebar`                           | [x]   | [x]   |
| Sidebar in the leading position             | `feat/sidebar-ui` (`ebc7300`)                                                | [x]   | [x]   |
| Pickers hosted in a separate floating panel | `feat/markdown-preview` (`d763b3b`)                                          | [x]   | [x]   |
| Buffer picker (⌘E)                          | `feat/buffer-list` / `linux-feat/buffer-picker`                              | [x]   | [x]   |
| Command palette (⌘P)                        | `feat/commands` (`4b3b53e`)                                                  | [x]   | [x]   |
| Open Recent (global recent-directories MRU) | `feat/commands` / `linux-feat/open-recent`                                   | [x]   | [x]   |
| Per-pane back/forward navigation history    | `feat/nav-buttons` (`597175b`) / `linux-feat/nav-history`                    | [x]   | [x]   |
| Project search UI (ripgrep-backed)          | `feat/search-ui` / `linux-feat/project-search`                               | [x]   | [x]   |
| Native file dialogs (open / save / save-as) | `linux-feat/save-dialogs`                                                    | [x]   | [x]   |

On both platforms project search is a sidebar panel switched with the file tree, and its chord reveals a hidden sidebar. Where the GTK panel differs from the macOS one, [`search_panel.rs`](../crates/wolf-gnome/src/sidebar/search_panel.rs)'s module doc says how.

Both front-ends surface the per-pane navigation history as two toolbar buttons and as menu items — `⌘[` / `⌘]` on macOS, `Alt+Left` / `Alt+Right` on Linux. The one difference left is the jump list: the macOS History menu also lists the active pane's recently visited files, where the GTK menu carries Back and Forward alone, for the reason recorded in [Present limitations](wolf-gnome/present-limitations.md).

The GTK command palette lists the registry commands `wolf-gnome` performs, one Open Recent row per usable recent folder of any machine, another machine's named `<machine>:<path>`, and one Switch to Window row per other open window.

An Open Recent row is Open Folder, as the dialog is, or Open Remote Folder for another machine's folder, and can focus a background tab of another window; a Switch to Window row raises the other window as it stands, so a single directory can honestly appear as both. Raising is best-effort on Wayland: a client cannot raise itself, and the headless compositor the smokes run under declines it.

On Linux all three dialogs are native. Save and Save As are front-end-only action rows carrying no registry command, so they reach the user from the primary menu and — Save alone — `Ctrl+Shift+S`, and not from the command palette, whose rows come from the registry.

On macOS the native dialogs are Open File and Open Folder: there is no save panel, no Save or Save As menu item, and ⌘S reaches Neovim as an unmapped `<D-s>`, so saving is `:w` typed inside Neovim. Adding `Command::Save` and `Command::SaveAs` is a cross-platform change: the Swift `CommandKind` port and `CommandDispatcher`'s `default`-free switch would both need arms, and macOS has no save UI to point them at.

The GTK sidebar re-roots from one settle point, on the working directory Neovim reports, so a `:cd` typed into Neovim, a tab switch and a tab Open Folder fills move it alike, and none can move it twice.

## Windows, tabs, commands

| Feature                                         | Branch or commit                                          | macOS | Linux |
| ----------------------------------------------- | --------------------------------------------------------- | ----- | ----- |
| Multiple windows                                | `feat/mac-ui-changes` (`2fd6256`)                         | [x]   | [x]   |
| Command registry (`:Wolf*` + Lua faces)         | `feat/commands` (`fb0147c`)                               | [x]   | [x]   |
| Commands drained and dispatched to the UI       | `feat/commands` (`fb0147c`)                               | [x]   | [x]   |
| Native application menu bar                     | `feat/commands`                                           | [x]   | [x]   |
| Empty state (Open Folder…, Open Remote Folder…) | `feat/commands` (`2a1eb94`)                               | [x]   | [x]   |
| Working directory in the window title           | `feat/status-bar` (`6fd2427`)                             | [x]   | [x]   |
| Unified toolbar (sidebar toggle, nav, title)    | `feat/nav-buttons` (`96d2c97`) / `linux-feat/nav-history` | [x]   | [x]   |
| Toolbar Edit / Edit in Place / Preview group    | `pane-modes`                                              | [x]   | [ ]   |
| Toolbar preview theme control                   | `pane-modes`                                              | [x]   | [x]   |
| Native tabs, one Neovim per tab                 | `feat/window-tabs`                                        | [x]   | [x]   |
| Application state persistence                   | `feat/remember-working-directory`                         | [x]   | [x]   |
| Pane-layout persistence across relaunch         | `feat/macos-pane-dividers` (`5f8becb`)                    | [x]   | [x]   |
| Single-pane state-persistence fix               | `fix/state-persistence-single-pane-bug`                   | [x]   | [x]   |
| Copy / paste through the system clipboard       | `feat/copy-paste`                                         | [x]   | [x]   |
| `:q` / `:qa` mapped to close pane / tab         | `feat/colon-q-remapping`                                  | [x]   | [x]   |
| Close Tab, refusing unsaved changes             | `close-commands-2`                                        | [x]   | [x]   |
| Close Window and Quit, refusing unsaved changes | `close-commands-2`                                        | [x]   | [x]   |
| ⌘N opens a new untitled Markdown buffer         | `feat/colon-q-remapping` (`0266b96`)                      | [x]   | [x]   |

`wolf-gnome` calls `WolfCore::drain_commands()` on every render wake, behind a total `Command` to `UiAction` mapping in `command_action.rs` with no catch-all arm, so a new core command fails to compile until it is classified. Every command dispatches except `HideApplication`, which has no GNOME equivalent since the shell owns window visibility, and the font-size commands (`ResetFontSize`, `IncreaseFontSize`, `DecreaseFontSize`), which are deferred with a distinct printed reason.

The Linux multiple-windows box means N windows in one process: a coordinator owns the single state store, the one config read and the one cell measurement, while each window carries its own tabs, each with its own captive Neovim and its own wake, and its own entry in the saved window state. New Window opens a fresh empty window at the active window's normal size and inherits nothing else — not the working directory, not the layout — which is macOS's behaviour for the same row.

A GTK window carries an `adw::TabBar` over N live `adw::TabPage`s, each running its own captive Neovim: `Ctrl+Shift+T`, the New Tab menu item and `:WolfNewTab` open in that window the empty tab New Window opens, with a Neovim of its own, and closing a tab shuts its Neovim down. Closing the last tab closes the window, because a window with no tab holds no editor.

A window persists every tab, in tab order, and a launch restores each saved window's tabs with their layouts. A background tab's leaves are resolved from its own Neovim's window-keyed snapshot maps by each pane's window handle, at no RPC cost, which is what lets a tab nobody has selected save what it actually holds. [Application state](wolf-gnome/application-state.md) owns the two refusal rules.

The GNOME counterpart to the macOS menu bar is a header-bar primary menu driven by the same `gio` action namespace as the accelerators, so menu, chords and drained commands cannot drift apart. The accelerator scheme is documented in [The accelerator namespace](wolf-gnome/the-accelerator-namespace.md).

That header bar is also the unified toolbar: Back and Forward and the sidebar's Files and Search toggles at the start, the preview theme control, the pane mode group and the primary menu at the end, and the window title between them. Under `gtk-titlebar-style: tabs`, the default, a window of two tabs or more draws its tab bar there in place of the title; `native` keeps the bar in a row of its own, and macOS ignores the key.

The application-state store is read and written.

`wolf-gnome` submits on every wake without a timer or debounce, which is affordable because `AppStateStore::submit` ignores an unchanged tree and the writer thread coalesces; the window state carries every open window and every tab of it in stacking order, and a launch restores each saved window's size, active tab and minimized flag, and each tab's directory, sidebar preference, page, query and toggles, pane layout, zoom, focus, drawer and share, and each pane's cursor, top line or preview scroll, mapping the windows backmost first, each after the one behind it.

The single-pane fix is structural: the layout is suppressed by a content predicate, never by leaf arity, which is what made the original bug swallow the commonest shape of all — one window, one tab, one pane, one file.

One thing is deliberately not persisted on Linux: the window position, which Wayland gives a client no way to learn or to validate, so only the size is restored. The working directory, every tab's pane layout and the sidebar preference all come back at launch.

## Markdown preview

| Feature                                            | Branch or commit                       | macOS | Linux |
| -------------------------------------------------- | -------------------------------------- | ----- | ----- |
| Markdown → HTML rendering (`wolf_core::markdown`)  | `feat/markdown-preview`                | [x]   | [x]   |
| In-app live preview pane                           | `feat/markdown-preview` (`b159793`)    | [x]   | [x]   |
| Per-pane preview/edit mode, in-place Preview       | `feat/markdown-preview` (`937bb7f`)    | [x]   | [x]   |
| Follow links inside the preview                    | `feat/markdown-preview` (`61204b7`)    | [x]   | [x]   |
| Full path in a preview pane's status bar           | `feat/markdown-preview` (`2116415`)    | [x]   | [x]   |
| Math symbols / bundled fonts in the preview        | `feat/markdown-preview` (`6f6abd1`)    | [x]   | [x]   |
| "Edit" (preview's inverse)                         | `feat/markdown-preview` (`8a72e50`)    | [x]   | [x]   |
| "Preview in Another Pane" / "Edit in Another Pane" | —                                      | [x]   | [x]   |
| Preview theme follows light/dark                   | `fix/dark-mode` (`3edf74e`, `66ce35e`) | [x]   | [x]   |
| Per-pane preview themes, Preview Theme commands    | —                                      | [x]   | [x]   |
| Manuscript on the editor's font size and cells     | —                                      | [x]   | [x]   |
| A page drawn at its tab's font scale               | —                                      | [x]   | [ ]   |
| Typography tuning for the preview                  | `feat/typography` (`6838614`)          | [x]   | [x]   |
| Syntax-highlighted code blocks                     | `feat/code-block-syntax-highlighting`  | [x]   | [x]   |
| Preview of anonymous / unsaved buffers             | `feat/preview-anonymous-files`         | [x]   | [x]   |
| Preview colours follow the colorscheme             | —                                      | [x]   | [x]   |

The rendering pipeline is entirely in `wolf-core` and stays GUI-free by design. `wolf-gnome` hosts the second kind of pane content in a `webkit6::WebView`, the GTK analogue of `WKWebView`: every pane leaf is an overlay whose main child is the editor's drawing area, so a preview replaces a pane's grid without replacing its widget, and a live edit reaches the DOM as a JSON-encoded body swap that preserves the reader's scroll offset where a full reload would not.

The Linux boxes for the rendered document do not rest on the same evidence, and which is which matters. Light/dark is proved by a smoke that samples a code block's raw pixels out of its own `grim` captures at the two configured appearances, where a seeded `OrlandoCodeBlock` link gives the block Neovim's `CursorLine` for each.

One of the typography commit's four observable changes, the removed body padding, is measured in the loaded page by the stylesheet's DOM tests. The other three are absences, which no pixel can prove without vacuity, and stay pinned by `markdown_render.rs`'s CSS-text assertions.

The colours row rests on the stylesheet's DOM tests on both platforms, whose colour rule reads each coloured element with and without Neovim's colours, and on `preview_colours.rs`, which reads each chain's resolved colours from a real Neovim. For `Normal`'s background it also rests on `preview_document_follows_the_configured_appearance_under_cage`, which reads the editor's `Normal` across the preview at both configured appearances and again after a typed `:hi Normal`. On macOS, `PreviewBackgroundTests` also follows a `Normal` change into a loaded page without a reload.

The bundled text faces rest on the stylesheet's DOM tests on both platforms. Their `faces` fixture asks that an element with text use every bundled face, and each face a page uses must read `loaded` in its `FontFaceSet` entry with `document.fonts.check()` agreeing. That a glyph is drawn from that face is inferred from the font stack, not measured ([Face loading](crates-wolf-core-src-markdown-decisions.md#face-loading)).

Math rests on a recorded measurement instead, because the only decisive discriminator is deleting a face's `@font-face` rule from inside the running web view and re-measuring, and a smoke drives the app from outside. The smoke prints its own readings on its `readings:` lines, which `--nocapture` shows ([Diagnosing a smoke](../crates/wolf-gnome/tests/smoke_headless/README.md#diagnosing-a-smoke)); the font measurement lives in [What is still unproven](crates/wolf-gnome/tests/what-is-still-unproven-preview.md).

Link following and the anonymous-buffer preview are ticked on different evidence again. Link following is proved by a pointer smoke that clicks a rendered link and reads `tabpagebuflist()` back out of the captive Neovim, with the click point re-derived from the smoke's own capture so a stale constant cannot pass; its fixtures sit in a subdirectory precisely so a missing base URI cannot be answered by the working directory instead.

The anonymous-buffer row is proved by a never-written `Untitled 2.md` reaching a bound preview, which one readback string establishes for the naming autocmd, the Markdown filetype gate and the preview binding at once.

Syntax-highlighted code blocks turns on parser coverage rather than on a code path: `wolf_highlight_code_blocks` is defined at module level in the captive `init.lua`, outside the vendored-tree gate, so it runs on every platform and answers false for a fence whose language has no parser and `highlights` query on the runtimepath.

The pinned Neovim supplies seven of those — `c`, `lua`, `markdown`, `markdown_inline`, `query`, `vim`, `vimdoc` — and a curated sixteen more are vendored, each platform building the same list its own way: Mach-O objects host-compiled by `bazel/treesitter-parsers`, and the same sixteen grammars from nixpkgs exported by `flake.nix`. One gate in the captive `init.lua` picks up whichever is present, so this row and the Appearance table's vendoring row are siblings rather than one depending on the other.

The Linux tick rests on raw pixels out of the running GTK application. A smoke renders one `go` fence and one unknown-language fence carrying byte-identical text and counts chromatic pixels in each: an unhighlighted block is neutral grey on grey, so the control counts zero, and the shared text holds every rendering variable except the highlighter's answer constant. `crates/wolf-ffi/tests/code_block_highlight.rs`, which asserts on the emitted HTML, corroborates it.

The floating-panel row above is ticked on what draws over a preview. A smoke captures one window twice with nothing between the frames but the chord that opens the file picker, then reads the rectangle where the box meets the web view: the document's background plus its heading ink with no overlay, and none of either — 100 % of the box's own fill — with the picker open.

The file picker is the subject because it is the only one of the three overlays that row covers whose box has a fixed height; the palette's grows with its command list. macOS reaches the same result with a child window the window server composites in front of its parent's content; a Wayland client cannot place a child surface that way, and this front-end needs none.

## Appearance, typography, theming

| Feature                                          | Branch or commit                                              | macOS | Linux |
| ------------------------------------------------ | ------------------------------------------------------------- | ----- | ----- |
| User config file (`wolf-config.yaml`)            | `feat/neovim-plugin-vendoring` (`129aa8f`, `be2e86c`)         | [x]   | [x]   |
| Config-driven font family / size / line height   | `feat/neovim-plugin-vendoring` (`129aa8f`, `be2e86c`)         | [x]   | [x]   |
| Bundled fonts (iA Writer Mono S, JetBrains Mono) | `feat/neovim-plugin-vendoring` (`129aa8f`, `be2e86c`)         | [x]   | [x]   |
| Baseline-grid typography                         | `feat/typography` (`2735a6d`)                                 | [x]   | [x]   |
| Status bar aligned to the content edge           | `feat/typography` (`460692d`)                                 | [x]   | [x]   |
| Follows the OS dark/light appearance             | `fix/dark-mode` (`c81f7a2`)                                   | [x]   | [x]   |
| Application icon                                 | `feat/mac-application-icon` / `linux-feat/nixos-package`      | [x]   | [x]   |
| Vendored `orlando` rendering plugin              | `jplein/lua-changes` (`6ee5c16`) / `linux-feat/nixos-package` | [x]   | [x]   |
| Vendored `lighthouse` colorscheme                | `jplein/lua-changes` (`0603937`) / `linux-feat/nixos-package` | [x]   | [x]   |
| Vendored treesitter plugins and parsers          | `feat/neovim-plugin-vendoring`                                | [x]   | [x]   |

`wolf-gnome` reads the shared `wolf-config.yaml` through `wolf_core::config` and drives its cell geometry from the configured font family, size and line height; `WOLF_FONT_PT` overrides the configured size, as it does on macOS. Both editor families are vendored into the Nix devShell and exposed through the repo-controlled fontconfig, so a configured `iA Writer Mono S` resolves on Linux.

The package carries both families under `share/fonts/` beside a fontconfig fragment of its own, and that fragment is additive where the devShell's is exclusionary: it includes the host configuration and appends its own directory, so a user's fonts, aliases and rendering settings still apply to the GTK chrome. That a packaged launch resolves a bundled face through the fragment's own directory is unproven, and [What is still unproven](crates/wolf-gnome/tests/what-is-still-unproven-desktop-and-packaging.md) says why.

The `appearance` key resolves on both front-ends, and on Linux it reaches two places: the captive Neovim, as `:set background=dark|light`, and the GTK chrome, as an `adw::ColorScheme` — `auto` following libadwaita's own live reading and a forced value overriding it. Neither front-end reads an OS colour into Neovim's highlight groups ([Theming](../specs/architecture.md#theming)).

Baseline-grid typography is the 24px CSS grid inside the rendered preview document, so it belongs with the Markdown-preview rows above: it is a property of the document `wolf-core` renders, not of the GTK pane that displays it.

What the grid guarantees is every value the stylesheet declares, plus the laid-out boxes the stylesheet's DOM tests measure on Linux WebKitGTK and in the macOS app's preview web view, every block's edges on the 24px unit but a table's bottom. What buys that is one declaration, zero leading on the inline `code` element. See [`specs/markdown-stylesheet.md`](../specs/markdown-stylesheet.md).

Both front-ends align a status bar's text with the grid text below it, out of one inset; the macOS `StatusbarTextSpan` seam has no Linux counterpart, because `editor_inset::grid_rect` carries the centring offset in its own `x` and the painter, the pointer translation and the strip's text all read that one origin by construction.

All three vendored plugin assets reach both platforms, each built its own way. Bazel bundles `orlando` and `lighthouse` into `Wolf.app`; the Nix package installs them as siblings of the captive `init.lua` under `share/wolf/nvim/`, which is the whole activation mechanism — that file self-locates each tree from its own directory and gates it on an `fs_stat`, so the derivation supplies two paths and no Lua. `crates/wolf-gnome/tests/vendored_pins.rs` keeps the Nix and Bazel commits and hashes equal, because each side fetches against its own sha256 and a one-sided bump reddens nothing anywhere.

The Linux evidence is an A/B inside one compositor: the store binary against the checkout binary, which has no sibling trees. `vim.g.colors_name`, `vim.g.loaded_orlando` and `pcall(require, "orlando")` all answer in the packaged launch and none of them in the control, and two pixel bands agree — lighthouse's `#1b1b1b` over the prose band, and orlando's code-block fill over the fence's right margin, both absent from the control.

`crates/wolf-ffi/tests/orlando_load.rs` and `lighthouse_load.rs` corroborate it against a reconstructed layout, and assert on Linux inside the devShell rather than skipping.

The application-icon row is ticked on what a store output can be read for, which does not include a desktop. The package installs the light hicolor set at 48, 64, 128 and 256 px plus a scalable SVG under `org.wolf.Wolf`; `desktop-file-validate` runs in the derivation, and a layout test decodes each PNG and requires the pixel size its directory names, then pins `Exec` to the packaged `wolf` command with `%f`, and `MimeType` to Markdown files and folders.

Two limits belong with that tick. Nothing observes a shell associating the icon or the entry with a running window — the smokes run under `cage`, which has no shell, no launcher and no session bus — and `StartupWMClass` matches `app.rs`'s `APP_ID` by inspection rather than by a test, so a rename would break the association silently. The dark export is deliberately not installed, so the Linux icon does not follow the desktop's light/dark preference where macOS gets that from `Assets.car`; [the icons' decisions file](resources-icons-decisions.md#the-dark-gnome-export) owns the reason.

The treesitter trees arrive by a third route: the same gate falls back to two paths the devShell exports and the package's wrapper supplies as defaults, so neither platform installs a sibling for them. Its Linux evidence is `crates/wolf-ffi/tests/treesitter_highlight.rs`, where a fenced `go` block yields an injected `go` langtree, and `treesitter_parser_abi.rs`, where a nix-built grammar loads and parses under the pinned Neovim.

## Terminal

| Feature                                 | Branch or commit                       | macOS | Linux |
| --------------------------------------- | -------------------------------------- | ----- | ----- |
| Terminal drawer (⌃\`)                   | `feat/terminal-drawer`                 | [x]   | [x]   |
| Terminal defaults to full width         | `feat/use-whole-width` (`0506e92`)     | [x]   | [x]   |
| Terminal panes on core sessions         | `eb604cf` (macOS), `9627d9d` (Linux)   | [x]   | [x]   |
| `:terminal` opens a pane                | `0a9181d`                              | [x]   | [x]   |
| Terminal panes restore after relaunch   | `0a9181d`                              | [x]   | [x]   |
| Terminals survive a Neovim restart      | `0a9181d`                              | [x]   | [x]   |
| Terminals outlive their pane            | `ed235197`                             | [x]   | [x]   |
| A terminal shows in one pane at a time  | `ed235197`                             | [x]   | [x]   |
| Show Terminal and Kill Terminal pickers | `46d62ab9` (macOS), `3c1cfdbf` (Linux) | [x]   | [x]   |
| New Terminal opens in the active pane   | `46d62ab9` (macOS), `3c1cfdbf` (Linux) | [x]   | [x]   |
| Terminal names and Rename Terminal…     | `fc54a147`                             | [ ]   | [ ]   |

Every terminal is a `wolf-core` session over libghostty-vt, shown in a Neovim placeholder window that the front-end paints from the session's frame; [Terminal panes](../specs/terminal-panes.md) owns the contract. A typed `:terminal`, or any shorter form down to `:te`, opens one in the current window. A terminal pane persists as a terminal leaf and starts a new shell in its directory at the next launch, and after a Neovim restart the terminals the panes showed come back as new splits, while a hidden one stays hidden.

Closing a pane hides its terminal, which keeps running until its shell exits, it is killed or its core shuts down, and `:buffer` with its placeholder's number shows it again. A terminal shows in one pane at a time: showing it in a window moves it there, and the window it left falls back to its alternate buffer.

Show Terminal and Kill Terminal each open a picker of the tab's terminals, which lists each by name, directory and whether a program runs in it. Show Terminal's choice and New Terminal's new terminal go into the active pane, the drawer included.

A terminal's name, numbered within its session as [Terminal names](../specs/terminal-panes.md#terminal-names) gives, shows in those pickers and its pane's status bar, and Rename Terminal… changes it. Its boxes stay open until a person types a name on each platform, through the field from a terminal pane and from the Rename picker.

The drawer is a slot in each core that shows whichever terminal was put in it. `WolfCore::toggle_terminal` picks the terminal before `init.lua`'s `wolf_toggle_terminal` shows its placeholder in a bottom split: the one the drawer last showed while it is alive and no pane shows it, else a new one. Hiding the drawer keeps its terminal.

On GTK the drawer is a full-width strip below the editor tree, held outside the pane tree exactly as macOS holds it outside its own, bound to `<Control>grave` and reachable from the primary menu. The price is the backtick spelling of `<C-@>`, and `Ctrl+Shift+2` is the spelling that survives it; `notes/wolf-gnome/the-accelerator-namespace.md` owns that bargain and the ctrl-folding rule that makes claiming a control byte a declared act.

Full width costs neither front-end any code: `init.lua` seeds `b:wolf_full_width` on every terminal placeholder, and it rides the ordinary `full_width_for_win` path both front-ends already consume, so neither special-cases a terminal. Measured under `cage`, the drawer shell's `stty size` reports more columns than the editor window's capped width.

## Reliability and performance

| Feature                                              | Branch or commit                                                               | macOS | Linux |
| ---------------------------------------------------- | ------------------------------------------------------------------------------ | ----- | ----- |
| Crash/stall detection (three-state liveness)         | `feat/neovim-crash-handling`                                                   | [x]   | [x]   |
| Crash/stall overlay + "Restart Neovim" button        | `feat/neovim-crash-handling`                                                   | [x]   | [x]   |
| In-place Neovim restart with open-file restore       | `feat/neovim-crash-handling`                                                   | [x]   | [x]   |
| Swap-file recovery of unsaved edits                  | `feat/neovim-crash-handling`                                                   | [x]   | [x]   |
| Auto-reload of externally changed files              | `feat/auto-refresh`                                                            | [x]   | [x]   |
| Sporadic hang / beach-ball fixes                     | `fix/sporadic-crash`                                                           | [x]   | [x]   |
| Large-repo traversal performance (core `TreeIndex`)  | `feat/commands` (`e31f521`, `e0d3933`)                                         | [x]   | [x]   |
| Large-repo sidebar performance (memo + refresh gate) | `feat/commands` (`e0d3933`) / `linux-feat/sidebar`                             | [x]   | [x]   |
| Streaming-refresh coalescing (~30 fps)               | `feat/commands` / `linux-feat/sidebar`                                         | [x]   | [x]   |
| Sidebar full-tree load fix                           | `c649491` / `linux-feat/sidebar`                                               | [x]   | [x]   |
| Typing-latency instrumentation + draw fixes          | `feat/slow-typing-latency` / `linux-feat/typing-latency`                       | [x]   | [x]   |
| Optimized release build target                       | `feat/slow-typing-latency` (`8ba033c`, `296954c`) / `linux-feat/release-build` | [x]   | [x]   |

Liveness, swap recovery, auto-reload and the hang fixes live in `wolf-core` or `init.lua`, so they reach Linux without front-end work. The GTK side reads each tab's `liveness()` at the top of every one of its wakes and drives that tab's `restart_nvim()`: a dead captive Neovim raises a full-bleed opaque overlay with a "Restart Neovim" button while its tab is selected, that tab alone is restarted in place automatically, within core's restart limit, and on success its pane view resets, core reopens the Tier-1 files with the active one last, and a transient banner reports the restart.

The sidebar full-tree load row records a guarantee rather than a repair: the macOS defect was per-view wake routing, which a front-end giving each core a wake closure of its own structurally cannot have, so what the Linux box states is that the sidebar's trailing refresh cannot drop a traversal's final batch.

Two limits are worth stating. The pane topology does not survive a restart — only the Tier-1 file set and the working directory do, which core puts back on both platforms — so a crash while the window was split returns one pane, on either platform.

`NotResponding` is reachable from `wolf-gnome`. `wolf-core` marks a stall from a blocking query's timeout, and the GTK side issues such queries: the layout rebuild a restored tab issues, plus those a running window issues, which [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) enumerates and keeps current.

The preview render is the one a burst of typed text reaches, and it is coalesced rather than issued per keystroke. The overlay's presentation has end-to-end coverage — a cage smoke `SIGSTOP`s the captive Neovim and presses the chord. Paste adds none, because the clipboard read is asynchronous and the insert is fire-and-forget.

The second limit is that a stall does not clear itself on the GTK side. Every blocking call a running window issues refuses to run unless the core it calls into reads `Alive`, so a wedged Neovim is never re-probed, and core's own auto-clear rides the success of a later synchronous call while a timed-out one is detached. The route back is the overlay's Restart button, which force-kills.

The Linux typing-latency row is an instrument plus the two repairs it drove. `WOLF_FRAME_STATS` times fifteen regions of the keystroke-to-pixel path in two top-level families: the `wake.*` buckets inside the drain-loop body, and the `draw.*` buckets beside them rather than inside them, because `queue_draw` only marks a widget dirty and GTK runs the draw funcs from the frame clock after the wake handler has returned. The buckets are derived from the GTK path rather than transliterated from the macOS list, so the two tables share a format and not a shape.

What it does not measure is worth as much. The report rides the render wake rather than a timer, since nothing in this front-end polls, so the last interval before the application goes idle waits for the next wake. The launch path's own first pass through the pane layer is deliberately uninstrumented, and `wakes/key` is a ratio of two counters — an upper bound on the wakes attributable to typing rather than an attribution, since scroll, resize and out-of-band core notifications all inflate it.

The measurement indicted two buckets and both are repaired. `draw.grid` came down about 17 % in both measured scenarios, on a `render::paint` that builds one Pango layout per paint rather than one per cell.

`prev.render` came down further, on a coalescer that collapses a burst of edits into a leading edge, a staleness cap and one trailing render. With both binaries alternated in one session, typing beside a live Markdown preview falls from 11.9 % of wall clock to 0.4 %, and `wake`'s p95 median from about 8.5 ms to about 0.2 ms.

The worst interval does not move, because it lives in the cold preview open rather than in typing, and the freed main thread is largely spent painting a smoother editor rather than going idle. [Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md) holds the conditions and both baselines.

Both front-ends' optimized builds hand over a self-contained artifact: `WolfRelease` produces the `.app`, and `nix build .#wolf-gnome` produces a store output carrying its own Neovim, captive `init.lua`, vendored Lua trees, fonts, icons and desktop entry. A `cargo build --release` binary is a third thing and resolves its `init.lua` from the checkout it was compiled in, which is what keeps a development run and every compositor smoke working. The resolution rule is [Platform and build](crates-wolf-gnome-decisions.md#platform-and-build)'s; the commands are [`build.md`](../build.md)'s.
