# Terminal panes

Wolf's terminals are emulated in `wolf-core` by libghostty-vt, and `wolf-core`, not Neovim, owns each terminal's pty and shell process. Neovim keeps owning layout: a terminal pane is a Neovim window whose content the front-end paints from the terminal session rather than from its grid.

This spec is authoritative for the deliveries g01 to g04 listed under [Delivery](#delivery). Every terminal pane, the drawer included, is a core session. A Neovim terminal a script makes is not, as [What goes away](#what-goes-away) says.

## libghostty-vt

libghostty-vt is a C library, with a Zig module, that turns program output into a screen of styled cells and scrollback. It has no pty and no renderer. Its C API is `<ghostty/vt.h>`, which includes one header per area under `ghostty/vt/`. Wolf uses these areas:

- the terminal: `ghostty_terminal_new`, `_free`, `_vt_write`, `_resize`, `_get` and `_set`, the scrollback viewport and the modes;
- effect callbacks: `WRITE_PTY` for the replies to `DA` and `DSR` queries, the title, the pwd an `OSC 7` reports, the clipboard, the bell, and `RENDER_HOLD` for synchronized output (mode 2026);
- the render state, `ghostty_render_state_*`: a copy of one frame with dirty tracking (false, partial or full, plus a dirty flag per row), row and cell iterators, resolved colours, the cursor and the palette;
- the key, mouse, paste (`ghostty_paste_encode`, `ghostty_paste_is_safe`) and focus encoders, the selection, and the formatter.

Sources: the [terminal API](https://lib.ghostty.org/vt/group__terminal.html), [`render.h`](https://lib.ghostty.org/vt/render_8h.html), [`vt.h`](https://lib.ghostty.org/vt/vt_8h.html), and the headers in the release tarball.

Wolf pins release 1.0.0, released 2026-11-06 with the tag `vt-1.0.0`. It is the library's first stable release: it follows semantic versioning, its symbols carry `GHOSTTY_VT_1.0` versions, and its CI compares every change against recorded ABI goldens. The shared library's `SONAME` carries the major version only.

`ghostty_version()` reports the linked version at run time and `GHOSTTY_VT_VERSION` the headers' at compile time. Before 1.0 the API broke several times. Sources: [the 1.0 announcement](https://mitchellh.com/writing/libghostty-1-0), `PACKAGING-LIBGHOSTTY.md` in the tarball, and the [Ghostty 1.4.0 release notes](https://ghostty.org/docs/install/release-notes/1-4-0).

libghostty-vt is under the `MIT` licence ("Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors", `LICENSE` at the tarball root). Its `deps/libghostty-vt-third-party.json` lists the third-party code it compiles in:

- Highway 1.2.0, Apache-2.0 or `BSD`-3-Clause;
- simdutf 9.0.0, Apache-2.0 or `MIT`, vendored under `pkg/simdutf/vendor`;
- translate_c 2.0.0, `MIT`;
- uucode 0.2.0, `MIT` and Unicode-3.0;
- Wuffs 0.4.0-alpha.10, Apache-2.0 or `MIT`.

aro (`MIT` and Unicode-3.0) runs only during the build and ships nothing. Every linked library's notice is in `wolf_core::LIBRARY_LICENSES`, which both About surfaces show.

Two alternatives are rejected:

- The crates.io `libghostty-vt` 0.2.2 ([docs.rs](https://docs.rs/libghostty-vt), [repository](https://github.com/uzaaft/libghostty-rs)). Its `-sys` build script fetches the Ghostty source and runs Zig from `build.rs`, which fits neither `crate_universe` nor one checksummed pin per platform, and the crate calls its own API unstable.
- The prebuilt `ghostty-vt-1.0.0.xcframework.zip`. macOS would ship a prebuilt binary while Linux compiles, so the two platforms would not build the same pinned source.

## Building libghostty-vt

Both platforms build the same release from its source tarball and its companion tarball of Zig packages, each pinned by sha256: `wolfGhosttyVtPin` in `flake.nix` on Linux and `bazel/ghostty-vt/extensions.bzl` on macOS. A bump changes both, and the Zig pins too when `build.zig.zon`'s `minimum_zig_version` moves to another minor. The release tarball is required, not a tag archive: only the tarball carries the `LIB_VERSION` file that makes `zig build` build the library rather than the Ghostty app.

The build needs Zig at the minor `build.zig.zon` names, which for 1.0.0 is 0.17. On Linux, Zig is nixpkgs' `zig_0_17`, a build input of the library's derivation only and in neither dev shell. On macOS, it is the official 0.17.0 release tarball for the host architecture, pinned in `//bazel/zig`.

Both builds run `zig build` with `--system <deps>`, `-Doptimize=ReleaseFast` and `-Dcpu=baseline`, with no network and an empty Zig global cache. The cache must be new, because Zig 0.17 can crash with "reached unreachable code" on one that already holds a package's archive.

Both platforms link the static archive, `libghostty-vt.a`, so no dylib ships and no rpath exists. The archive bundles Zig's compiler runtime and its C++ is built without the C++ standard library, so it needs no further link flags.

- Cargo links it through `crates/wolf-vt/build.rs`, which reads `WOLF_GHOSTTY_VT_DIR`, the install prefix the Linux dev shell exports. The package build gets the same variable in g01.
- Bazel builds it in a `ghostty_vt_archive` action and exposes it through `cc_import` as `//bazel/ghostty-vt:ghostty_vt`. Bazel never runs `build.rs`. The action takes the C toolchain's environment, which carries the selected Xcode to the build's `xcrun` calls.

`wolf-vt` is the one crate that declares the C API, by hand and only the subset it uses, and it holds every `unsafe` line and all the link wiring. Neither `wolf-vt` nor libghostty-vt matches a pattern in `tools/lint/wolf_core_forbidden_deps.txt`, and libghostty-vt draws nothing. So the rule that keeps `wolf-core` free of GUI toolkits does not require a separate crate, and `wolf-core` may depend on `wolf-vt`, which g01 does. It is a crate of its own for containment.

`wolf_vt::version()` reports the linked release, and the binding test pins `1.0.0`, so a bump made on one platform only fails the test on the other.

## Terminal sessions

A terminal session is a pty master, the child shell, a `wolf_vt::Terminal`, a reader thread named `wolf-term-<id>`, a writer, and a published frame. Each is named by a `TerminalId`, a `u64` from 1, allocated per `WolfCore`, never reused, and stable across Neovim restarts.

Core opens the pty pair through `libc` with each end close-on-exec from the call that opens it: `posix_openpt` with `O_CLOEXEC`, then `grantpt` and `unlockpt`, and the other end through `TIOCGPTPEER` with `O_CLOEXEC` on Linux, or on macOS by opening the name `TIOCPTYGNAME` gives with `O_CLOEXEC`. It spawns the shell with `std::process::Command`, whose `pre_exec` calls `setsid` and sets the controlling terminal with `TIOCSCTTY`. There is no pty crate, following the wolf-core decisions' preference for a small hand-rolled module over a dependency.

- The program is `$SHELL`, else the shell in the user's passwd entry, else `/bin/sh`. The API takes an explicit command as well, so tests run `/bin/sh`.
- macOS starts a login shell (`-l`), as its terminals do; Linux starts an interactive non-login shell, as GNOME's do.
- The environment is the one the app was launched with, plus `COLORTERM=truecolor`, `TERM_PROGRAM=Wolf`, a terminal type, and `WOLF_SESSION_ID` naming the session the terminal runs in ([cli-and-file-open.md §3](cli-and-file-open.md#wolf_session_id)). `WOLF_SESSION_ID` is removed when the terminal's core has no session ID, so a value the app inherited never reaches a shell.

  What Wolf's launcher adds to the app's environment never reaches a shell. The launcher names each variable it sets or changes in `WOLF_LAUNCH_ENV`, separated by `:`, and keeps the value each held before, when it was set, in `WOLF_LAUNCH_PRIOR_<name>`. A session gives each named variable that value, or removes it when there is none, and removes the record.

  The launcher is the Linux package's wrapper, which records before it sets anything, on macOS the app, which records each bundle default it sets, and on both a session server, which records each default it takes from beside its binary ([Finding the runtime](sessions.md#finding-the-runtime)).

  When the terminfo directory the front-end configures holds the `xterm-ghostty` entry, the type is `xterm-ghostty` and `TERMINFO` names that directory, replacing any inherited one; the front-ends and a session server read it from `WOLF_TERMINFO_DIR`, which the bundle and the package wrapper default, and a session server defaults from beside its binary. Otherwise the type is `xterm-256color` and Wolf sets no `TERMINFO`, because test binaries and runs outside a bundle or package have no entry, and every host database knows `xterm-256color`.

  The entry is compiled at build time from the pinned libghostty-vt release's terminfo source and ships at `Wolf.app/Contents/Resources/terminfo` and the package's `share/wolf/terminfo`, so no host database is relied on.

- The working directory is the requesting view's tabpage cwd.

The reader thread feeds the pty's bytes into the terminal under a `parking_lot::Mutex`. Every write to the pty goes through the writer: none comes from a front-end thread, and none happens while the terminal lock is held. libghostty-vt's `WRITE_PTY` replies are queued to the same writer, so a full pty buffer cannot deadlock the reader.

A terminal lives until its shell exits, it is killed through `close_terminal`, or its core shuts down. Closing the pane that shows it, or showing another buffer in that pane, hides it: it keeps running and keeps its screen and scrollback, and it can be shown again. A kill and a shutdown send `SIGHUP` to the shell's process group, close the master, and send `SIGKILL` after a named grace constant.

When a shell exits, core closes every window showing its session except the tab's last pane, the drawer not counting, whose buffer is replaced by an empty one instead. The drawer closes, and its next toggle starts a new shell.

## Terminal panes in the pane tree

A terminal pane is an ordinary Neovim window showing a placeholder buffer bound to one session. The front-end paints it from the session and never from its grid. Because Neovim keeps owning layout, splits through `Split` intents, close through `win_close`, `wolf_rebuild_layout`, per-window full width, tabpage views, and the 1:1 pane-tree parity of both front-ends all apply to terminal panes unchanged. A pane kind Wolf owns is rejected: it needs a second layout authority, in core and in both front-ends.

The placeholder buffer is created by an `init.lua` helper and is:

- `buftype=nofile`, `noswapfile`, `nomodifiable`, unlisted and unnamed;
- tagged `b:wolf_terminal_id = <id>` and `b:wolf_full_width = true`;
- `bufhidden=hide`, so closing its window hides the terminal and keeps the buffer for the next time it is shown.

Being unnamed and `nofile` keeps the path-based trackers (`current_file`, `buffers`, `open_files`) blind to it. `wolf_windows` reports the id per window as `Snapshot.win_buffers[win].terminal: Option<TerminalId>`. A pane is a terminal pane exactly when its window has one; like preview mode, this is derived and never stored.

Splitting a terminal pane, with `<C-w>s` or `<C-w>v` in the pane, or with a split command while it is the active pane, splits the placeholder window and gives the new window a new session, one pty per pane. Its cwd is the origin shell's directory: its `OSC 7` report, else the operating system's view of the shell process's cwd, else the tabpage cwd. The split reaches the front-end as an ordinary `Split` intent.

An `OSC 7` report counts only when its host is empty, `localhost` or the machine's host name, so a directory a shell on another host reports, such as over `ssh`, is never taken for a local one, and any other report leaves the last one standing. Core checks that the reported directory exists on the session's reader thread, never on the thread that asks for the cwd.

A terminal pane is focused like any other, with a `FocusWin` for its placeholder, which keeps Neovim's current window, `active_win` and every current-window command consistent.

`<C-w>c` or `<C-w>q` in the pane, or `:close` from elsewhere, closes the placeholder window, and the tab's last pane is refused as `wolf_do_close` refuses it. Close Pane closes the window the same way, except on the tab's last pane, where it closes the tab as `:q` does there ([command-lifecycle.md](command-lifecycle.md#5-invocation--drain)), and the end of the tab's session hangs up its terminals, the hidden ones included. Core observes the close through `win_close`, and the terminal the window showed keeps running, hidden.

Terminal panes default to full width, and the existing full-width command toggles it. The front-end sizes the terminal from the framed content area of the one pane that shows it.

A terminal shows in one pane at a time, because its pty has one size. Showing it in a window while another window shows it moves it there: `wolf_terminal_bind` and `wolf_toggle_terminal`, the helpers core shows a terminal through, first make the other window fall back to its alternate buffer, or to a new empty buffer when that is missing, gone or a placeholder, and close it instead when it is the drawer.

A `BufWinEnter` guard applies the same rule, on the next turn of Neovim's event loop, to a placeholder a route shows without those helpers, such as `:buffer` with its number, so the terminal stays in the window it entered last.

A bare `:split` or `:vsplit` run in a placeholder window fires no `BufWinEnter` and leaves its terminal in both windows. No route of Wolf's leaves it there: a terminal pane's keys go to its shell, and the split commands and chords show a new terminal in the new window.

## The drawer

The drawer is a slot, one per core and so one per tab on both front-ends: its window shows whichever terminal was put in it. Toggle Terminal, `WolfCore::toggle_terminal()`, picks the terminal before it queues `ToggleTerminal { id }`: the one the drawer shows or last showed, while that one is alive and no pane shows it, and otherwise a new one in the current tabpage's cwd. Starting one is a pty and a fork, never an RPC, and the event carries the id because the input pump has no registry. `drawer_terminal()` names the terminal the drawer shows or last showed, while it runs.

`wolf_toggle_terminal(id)` then decides by the drawer window in the current tabpage and by Neovim's current window, which is the active pane on both front-ends. With no drawer window, it opens one and focuses it: a `botright` split a third of the height, tagged `w:wolf_drawer`, showing the terminal's placeholder, and emitting the `drawer_open` intent.

With the drawer window open and current, it closes it. With the drawer window open and not current, it makes it the current window, as a `FocusWin` would, and leaves it open at its size, and it then becomes the active pane, keyboard focus included. Closing the drawer window hides its terminal and never ends it.

Showing a terminal while the drawer is the active pane puts it in the drawer, and hides the terminal the drawer showed. Moving the drawer's terminal to a pane, through `show_terminal` or `:buffer` on its placeholder, closes the drawer, and the next toggle starts a new terminal while that one stays in its pane.

The drawer is outside the pane tree in core's pane model. Core ignores a split of the terminal the drawer shows, whether a chord or a split command asks for it, and `<C-w>c` or `<C-w>q` in the drawer closes it.

A file the file picker, the sidebar or the Open dialog opens while the drawer is the active pane goes to the pane [§5.2](cli-and-file-open.md#52-choosing-the-pane) chooses, as a file from `wolf FILE` does, never into the drawer.

The drawer opens at a third of the pane area. Dragging its top edge resizes it, and neither the drawer nor the editor tree goes below one pane's minimum height while the pane area holds two. The dragged share is remembered per tab: closing and reopening the drawer, a tab switch, a window resize and a Neovim restart keep it, a new tab starts at a third, and a relaunch restores the tab's saved share ([application-state.md](application-state.md#tab)).

## Terminal names

Every terminal has a name, which Show Terminal…, Kill Terminal… and Rename Terminal… list it by and a terminal pane's status bar shows, the drawer's included. `terminal_list` reports it, and the session state carries every running terminal's, so every client of a session shows the same names ([sessions.md](sessions.md#session-state)).

A session's core numbers the terminals it starts 1, 2, 3 and on, the drawer's like any other, from a count of the terminals it has started. The count belongs to the session, so another session's first terminal is 1 again, and it only rises: the number of a terminal that exits or is killed is never handed out again.

A terminal's default name is its program's basename, such as `zsh` for a shell, when its number is 1, and that basename with its number in parentheses otherwise, such as `zsh (2)`, or `fish (4)` for a fourth terminal that runs `fish`.

Rename Terminal… (`:WolfRenameTerminal`) renames the focused pane's terminal, the drawer's included. When the focused pane is no terminal, it first shows the list of the session's terminals Show Terminal… shows, and renames the one picked. The name is typed into a field holding the current one, in the dialog each front-end uses for its other text entry, where Enter applies it and Escape cancels. The front-end sends it through `rename_terminal`, a request to the session's server.

Core stores a name as typed, trimmed of leading and trailing whitespace. A name that trims to nothing returns the terminal to its default name, which keeps its number. Two terminals may have the same name, and nothing warns about it.

## The render contract

Each session publishes a lock-guarded `TerminalFrame` under [the snapshot-and-wake session pattern](../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern). `WolfCore::terminal_frame(id)` returns an owned read. The frame carries:

- `version`, monotonic per session;
- `cols` and `rows`;
- the viewport cells, row-major: the grapheme text, the resolved foreground and background or the default, bold, faint, italic, the underline style, strikethrough, inverse, invisible and blink, and the wide-lead and spacer flags;
- `row_versions`, the frame version at which each row last changed, which a resize or a full redraw sets for every row;
- the cursor's column, row, visibility, style (block, bar, underline or hollow) and blinking, absent while it is scrolled out of view;
- the default foreground, background and cursor colours, and the selection per row;
- the scrollbar's `total`, `offset` and `len`;
- `mouse_tracking`, `title`, `pwd`, the shell name, and `exited: Option<i32>`.

Damage comes from libghostty-vt's render-state dirty tracking, which feeds `row_versions`. A front-end repaints the rows newer than the version it last painted, so independent readers share no dirty bits.

A publish fires the core's existing wake, routed by its core's token on macOS, and advances neither `Snapshot.seq`, which only a redraw flush advances, nor `Snapshot.generation`, since it changes nothing the snapshot holds. Publishing is coalesced to at most one per named interval per session, about 8 ms. Synchronized output (mode 2026, through `RENDER_HOLD`) defers it until released or until a named maximum passes.

On a wake that leaves `generation` where a tab's last full pass read it and changes no layout, which each front-end reads from `sync_panes`, a front-end skips the editor pass unless work of its own waits on it. The tab its window shows then repaints only the terminal panes whose frame `version` or name moved, and a background tab runs nothing.

A session is shown while a pane on screen displays it: a pane of the tab its window shows, which no zoom hides. So a closed drawer's session is not shown, nor is a zoomed-away pane's or a background tab's. Each front-end sets the flag through `set_terminal_shown` for every live session on each full pass, on a zoom and on a tab switch, and a session starts shown.

A session that is not shown feeds its emulator, answers the program's queries and keeps its title, `pwd` and exit handling, but builds no frame and fires no wake, apart from the frame its exit publishes as its reader ends. Showing it again marks every row changed and publishes a frame at once, as the interval and a hold allow.

The default foreground and background come from the editor's highlight defaults. The 16 `ANSI` colours come from the colorscheme's `g:terminal_color_0` to `g:terminal_color_15`, which an extended `wolf_theme` carries. The cursor colour comes from `WolfCursor` when set. Core re-applies them on `ColorScheme`; palette entries 16 to 255 keep libghostty-vt's defaults.

The frame carries the cursor style the program set, and the front-end decides how each pane paints it. Only the focused terminal pane paints the frame's style: the active pane of the key window on macOS, or of the selected tab of the active window on GNOME, which is the pane whose session `terminal_focus` reports focused. Every other terminal pane, the drawer included, paints a hollow block at the cursor whatever style the program set, and a cursor the program hid stays hidden.

Focus needs the window as well as the pane, as in Ghostty, which hollows the cursor when its window loses focus: the cursor shows where typed keys go, and keys reach no pane of a window that is not key or active. It also keeps the cursor in step with the focus reports a mode-1004 program receives.

On the bridge, from g02, a frame is an opaque handle with flat per-row accessors mirroring the grid read path, and no callback crosses it mid-stream. Kitty graphics are turned off, so libghostty-vt stores no image, and a program that asks whether they work gets no answer, which the protocol reads as unsupported.

## Input

The front-end decides where input goes, because it knows its focused pane synchronously. A terminal pane's input goes to the session API and never to Neovim's input pump. It still dismisses a showing message toast, by the rule in [Input: events](architecture.md#input-events-front-end--core). Routing by `active_win` in core would race the asynchronous `wolf_active_win` that follows a focus move.

A prefix router in core, shared by both front-ends, replaces the terminal-mode `tnoremap` chords. `<C-w>` is held, and the next key decides:

- `s` or `v` splits;
- `c` or `q` closes;
- `h`, `j`, `k`, `l` or an arrow emits a `FocusDir` intent whose `from` is the placeholder window;
- any other key sends `^W` and then that key, in order.

A named timeout of 1 s, Neovim's `timeoutlen`, flushes a held `^W`. Word-erase therefore keeps working except before those eight keys and the arrows.

Keys go through libghostty-vt's key encoder, configured from the terminal's modes: cursor-key and keypad application modes, kitty keyboard flags, and modifyOtherKeys. Core maps `KeyEvent` to the encoder, with alt as the encoder's alt. `meta` chords are front-end accelerators and never reach a terminal. If the encoder needs a field `KeyEvent` lacks, such as the physical key, g01 adds it and g02 and g03 fill it.

Text from an input method or a dead key arrives as UTF-8 through `terminal_text`, which sends exactly one printable ASCII character through the `<C-w>` prefix router as a key, as a typed one would be.

Paste goes through libghostty-vt's paste encoder, bracketed when mode 2004 is set, with no unsafe-paste confirmation. The Paste command in a terminal pane goes there, not to `nvim_paste`. Copy copies the session's selection, which libghostty-vt holds and a drag makes, not a Neovim yank.

With mouse tracking on, mouse events go through libghostty-vt's mouse encoder, and Shift bypasses tracking so that a drag still selects. With tracking off, a click focuses and a drag selects.

The scroll wheel is encoded when tracking is on. Otherwise, on the alternate screen with mode 1007, it becomes arrow keys. Otherwise it scrolls the viewport through scrollback, and any key or paste snaps the viewport back to the bottom.

`terminal_focus(id, gained)` reports pane focus changes and window activation. Core writes focus reports to the pty when mode 1004 is set.

## Sizing a session

`resize_terminal(id, cols, rows, cell_w_px, cell_h_px)` comes from the pane's framed content rectangle. Core resizes the libghostty-vt state first, then the pty with `TIOCSWINSZ`, which sends the shell `SIGWINCH`. `ResizeGrid` still resizes the placeholder's grid, which keeps Neovim's layout consistent but does not size the session.

A front-end sends it again whenever the size differs from the one it last sent and, for a session that has not exited, whenever the frame's `cols` and `rows` differ from it. A program's `DECCOLM`, once it has set mode 40, resizes libghostty-vt's grid to 80 or 132 columns without resizing the pty, and that resend undoes it at the pane's next sync.

Core therefore skips a request only when it matches the grid, the pty size and the cell size it last set, so a request equal to the size last sent still resizes a grid a program changed. A zero size is ignored, and a zero cell size keeps the previous one.

Core keeps the pty at the size it last set. Each time a session's reader wakes, before it publishes a frame, it compares the size the kernel holds (`TIOCGWINSZ`) with that size and sets it again when they differ. bash's readline reads the size and writes it back as it starts reading each line, so a resize landing between the two would otherwise be lost for good: the frame shows the requested size, so no front-end resends it, while the shell's programs draw at the size it replaced. A program's own `stty rows` or `stty cols` is undone the same way.

## When Neovim dies

Terminals live in the core beside the Neovim process state, never in the snapshot. `kill_in_place` and `restart_nvim` leave them running, and the snapshot reset drops the placeholder bindings along with the windows. The crash overlay covers terminal panes while their terminals keep running and publishing.

After a respawn, each terminal a tab's panes showed goes back through `queue_bind_terminal(id, target)`, which queues the bind on the input pump and returns `false` for an id that is not live: core's pane model puts them back, as [After a Neovim restart](pane-model.md#after-a-neovim-restart) says. Each goes into a new vertical split, in id order, and then the drawer reopens through `toggle_terminal()` if it was open. A terminal hidden before the crash stays hidden. Pane topology does not survive a restart, a limitation every pane shares.

The bind is queued rather than blocking because a blocking bind reaches Neovim ahead of the reopened files queued before it, so the next `:edit` lands in the new split in place of the terminal, which it hides again. The steps run only once a tab's first pane is bound, because the first pane binds to the active window, and a split or drawer opened before then would become the first pane in place of the editor window. The terminals of a tab's tree leaves, and whether its drawer is open, are noted at the restart, and each tab restores its own.

## The pane status bar

For a terminal pane, `pane_status` reports `filename` as the terminal's name ([Terminal names](#terminal-names)), and `display_path` and `abs_path` as `""`. It reads the name from core's terminals, or through a client from the session state, never from a buffer name.

## The file-tree rescan

Core replaces the `TermLeave` trigger. When a terminal pane loses focus, through `terminal_focus(id, false)`, core forces a path-less rescan through `SearchRegistry::notify_fs_changed`, with the existing debounce and equality skip. Every exit from a terminal pane passes a focus loss, as every exit from the drawer passes `TermLeave`. The `ShellCmdPost` and `FocusGained` triggers stay.

## Session restore

Shells never survive their session, so a cold start restores the visible terminal panes and an open drawer with fresh shells. A hidden terminal is in no pane of the tree, so it is neither saved nor restored. A tab's drawer persists as its `drawer` ([application-state.md](application-state.md#tab)), so an open one restores with a fresh shell in the tab's directory.

A terminal pane persists as a pane of kind `terminal` ([application-state.md](application-state.md#pane)), whose `path` holds the directory to start in, chosen by the cwd rule under [Terminal panes in the pane tree](#terminal-panes-in-the-pane-tree). Its `abs_path` is `""`, so no file path is persisted for it. A zoomed terminal pane keeps its zoom at restore whether or not its directory exists, since the leaf restores either way, and a zoomed drawer restores zoomed when it restores open.

The rebuild-layout document gains `{ leaf = true, terminal = true }`, with the pane's saved `number` and `name` when it holds them, for which `init.lua` opens nothing in the window. Once `rebuild_layout` returns the window handles, core starts a terminal per terminal leaf, numbered and named as the leaf says, and binds it into that window. The terminal starts in `path` when it is an existing directory, else in the window's tabpage cwd. A front-end reads the cwd it persists through `terminal_cwd(id)`.

A restored terminal pane, and an open drawer's terminal, keep the number and name they were saved with, and a restore raises the session's count to the count its saved tab holds ([application-state.md](application-state.md#tab)), so no number a saved terminal took is handed out again. A terminal saved with no number, by a build that saved none, takes the session's next.

## What goes away

g04 removes the Neovim terminal path. From `init.lua`:

- `wolf_toggle_terminal`'s `:terminal` creation and the shared `b:wolf_terminal` Neovim terminal buffer; the function becomes the drawer's placeholder helper and takes the id;
- the `tnoremap` `<C-w>` chords and the `WolfTerminalInsert` autocmd;
- `TermOpen` in the buffer tracking and `TermLeave` in the fs events;
- the `w:wolf_terminal` and `b:wolf_terminal` tags, replaced by `w:wolf_drawer` and `b:wolf_terminal_id`, which `wolf_preview_in_other`'s drawer check reads.

`init.lua` abbreviates `:terminal` and every shorter form Neovim accepts for it, `:te` through `:termina`, to open a session in the current window. Each sends the `wolf_terminal_open` notification with the window, and core starts the session in its tabpage cwd and binds it there.

From core:

- `WinBuffer.is_terminal`, replaced by `terminal`; `is_drawer` stays;
- `redraw::TERMINAL_BUFFER_PREFIX`, `is_terminal_buffer_name` and the `open_files` `term://` filter; the `init.lua` open-files emitter filters on `buftype ~= ""` instead, for the files and for the tabpage's active path;
- `pane_status`'s `term://` rule and `terminal_command_name`;
- `NavTarget::Terminal`. Every terminal pane is excluded from navigation history, as the drawer is, because a terminal is not a document and its session may have exited. A window that becomes a terminal pane loses its stack, so Back never replaces a terminal's placeholder.

Scripted paths can still make a Neovim terminal (`termopen`, `jobstart({term=true})`, `:edit term://…`, and a scripted `:terminal` such as `vim.cmd("terminal")`, which no abbreviation reaches). It paints as an ordinary grid and gets no special treatment, a best-effort lockout like the tabpage one.

## Present limitations

Wolf's terminals have no unsafe-paste prompt, no `OSC 52` clipboard, no bell, no title display, no kitty graphics, no `OSC 8` link clicks, no scrollback search, and no use of `OSC 133` prompt marks.

The `xterm-ghostty` type does not travel. `ssh` to a host without the entry hands the remote programs a terminal type that host cannot look up, and `sudo` clears `TERMINFO` by default, so a program under it does not find Wolf's entry. Wolf works around neither.

## Delivery

Each delivery is self-contained and leaves the gates green on both platforms.

### g01: core sessions and the snapshot contract

- `wolf-vt` grows to the API the sessions use, with a test for each addition: styles, wide cells, per-row dirty state, cursor style and blink, colours set and read, the selection and its text, the key, mouse, paste and focus encoders, viewport scroll and the scrollbar, and the `WRITE_PTY`, pwd, title and render-hold effects.
- `wolf-core` gains a `terminal` module: the pty spawn, the registry, the reader and writer, the coalesced frame publish and wake, the prefix router, the colour sync, and survival across a Neovim restart.
- The `WolfCore` API: `open_terminal(target, command)`, `terminal_frame`, `terminal_key`, `terminal_text`, `terminal_paste`, `terminal_mouse`, `terminal_scroll`, `terminal_focus`, `resize_terminal`, `close_terminal`, `live_terminals` and `bind_terminal`.
- The `init.lua` placeholder helpers and the wipe notification; `wolf_buffers` carries the id, and `WinBuffer.terminal` exists.
- `pane_status` for terminal panes, and the rescan on focus loss.
- `wolf-core` depends on `wolf-vt`, with a repin and a row in the decisions table. `wolfGnomePackage` gets `WOLF_GHOSTTY_VT_DIR` and a run of `./tools/wolf-package-smoke.sh`. This delivery also links the crate README from `specs/architecture.md`.
- Tests with a real Neovim and a real `/bin/sh` in a pty: an echo round trip, `stty size` after a resize, the shell's exit closing its pane, each router chord, bracketed paste, row versions, survival across `restart_nvim`, the rescan on focus loss, and the `win_buffers` binding.
- The Neovim terminal path stays untouched.

### g02: macOS rendering and input

- The `wolf-ffi` bridge for the session API and the frame handle, with regenerated bindings.
- Terminal-pane painting with CoreText: cells, cursor and selection, with damage by row version.
- Input routing for keys, input methods, paste, copy, mouse, scroll and focus; session sizing; the status bar.
- Tests: `wolf-ffi` tests, a `WolfMacOSTests` offscreen render, and `WolfKeyMap` seam tests.

### g03: Linux rendering and input

- The same for `wolf-gnome`, painting with Cairo and Pango, including `im_commit`.
- Tests: the pure seams, and a cage smoke that types into a terminal pane and reads its output back by `OCR`.

### g04: the switch and the removal

- `ToggleTerminal` and the `:terminal` abbreviations open sessions.
- Everything under [What goes away](#what-goes-away) is removed.
- Terminal leaves restore on both front-ends, and the `crates/wolf-ffi/tests/terminal.rs` family follows the switch.
- The docs: the architecture contract, the Terminal chain in `specs/command-lifecycle.md`, `runtime/nvim/README.md`, the crate READMEs, the Terminal section of `notes/feat-list.md`, and the decisions notes.
