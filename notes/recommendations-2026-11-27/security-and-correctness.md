# Code review recommendations, 2026-11-27: security and correctness

Last verified at commit `b00f5da940051b119d4fae91be2760529115ade1`.

A part of the [code review of 2026-11-27](../recommendations-2026-11-27.md), whose opening says what each status means and how a file or line is cited.

## Security

Wolf's job is to open other people's Markdown, so a cloned repository is the threat model. The findings below say that model is not yet honoured, and the first two are the most urgent items in this report. The stated goal in [`config-decisions-report.md`](../config-decisions-report.md) is that "opening an arbitrary Markdown repository" is safe.

### S1. A file name can become an Ex command or a shell command

Done: review-1 task 1.

**High. Tested. Both platforms.**

`fnameescape` in `crates/wolf-core/src/input.rs:729` is a hand copy of Vim's function that omits newline, backtick, `$`, `!` and a leading `+`. Four input events splice its result into an Ex string for `nvim_command`: `edit` (`:617`, `:791`), `saveas` (`:622`) and `tcd` (`:625`).

Each omission is exploitable by a name in a cloned repository, and three were run against the pinned Neovim 0.12.6:

- **Newline.** It ends an Ex command, so the rest of the name runs as the next one. Given `edit <dir>/a.md`, a newline and `!touch MARKER`, escaped as core escapes it, `nvim_command` started a shell.
- **Backticks.** The `init.lua` reviewer opened a path with one backtick ending its directory name and another inside its file name, and `./x.sh` between them. Neovim ran `./x.sh` from the tab's working directory and opened the file named by what was left.
- **`$`.** `cost$5.md` opened `cost.md`, and `saveas` wrote a different name than the save dialog had confirmed.

Clicking such a file in the tree, the picker or a search result is enough, and Open Folder reaches `tcd` the same way. The Lua side is safe except for newline: `init.lua` uses the real `vim.fn.fnameescape`, but `vim.cmd("edit " .. …)` still splits on a raw newline at five sites (`runtime/nvim/init.lua:1215`, `:1271`, `:2041`, `:2199`, `:2237`).

**Change.** Stop building Ex strings on both sides. `nvim_cmd` with `args = { path }` and `magic = { file = false, bar = false }` opened, saved and changed directory correctly for every hostile name the reviewer tried. One Lua helper can do it and also echo a failure (C2). Delete Rust's `fnameescape`, and add a real-Neovim test over names with a space, `%`, `#`, `|`, backticks, `$`, a newline and a leading `+`.

### S2. A previewed document runs its own HTML and script, and can take over its pane

Done: review-1 task 4.

**High. Verified for the code paths; the script-driven variants are suspected. Both platforms.**

Three facts combine:

- `render_html` hands pulldown-cmark's events straight to `push_html` (`crates/wolf-core/src/markdown.rs:581`), so raw HTML, `<script>`, event-handler attributes and `<meta http-equiv=refresh>` pass through. The document head carries no content security policy (`:592`). A reviewer reports that math is a second raw channel, through `\text{…}` in pulldown-latex.
- Both web views are built with default settings, so page script runs: `WKWebViewConfiguration()` at `PaneContainerView.swift:2019`, and `webkit6::WebView::builder()` at `crates/wolf-gnome/src/pane_view.rs:2576`.
- Both navigation handlers intercept only a clicked link and allow everything else (`PreviewNavigationDelegate.swift:31`, `pane_view.rs:2600`). A script's `location = …`, a meta refresh or a form submit is not a click.

So previewing a hostile file gives its author script in the pane, unrestricted network access, and the ability to replace the pane with any remote page. The front-ends' bookkeeping still believes the original document is loaded, so the next edit takes the in-place path and writes the freshly rendered Markdown into the foreign page. On macOS the page also gets the three script message handlers, which let it set what Edit > Copy copies and steal pane focus.

Two documents overstate the current guarantee: `crates/wolf-macos/Sources/WolfMacOS/Preview/README.md` says the pane only ever shows core-rendered HTML, and [`following-a-link-in-the-preview.md`](../wolf-gnome/following-a-link-in-the-preview.md) says the web view never navigates itself. Both hold for clicked links only.

**Change.** In order of value for cost:

1. Add a constant content-security-policy `<meta>` to the head in `render_html`: no script, no frames, no form action, inline style and `data:` fonts only. It covers both front-ends, the browser preview and the math channel, and keeps the head byte-identical. Check that the app's own injected scripts still run under it.
2. Turn page script off and keep the app's: `allowsContentJavaScript = false` on macOS, `enable_javascript_markup(false)` on GNOME. Move the macOS handlers into a private content world.
3. In both policy handlers, cancel every main-frame navigation the app did not issue itself.

### S3. A click in the preview can launch local files and any URL scheme

Done: review-1 task 5.

**High on macOS, medium on GNOME. Verified for the code path; not run.**

On macOS, when core declines to preview a clicked `file:` link, the app opens the file with its default application: `NSWorkspace.shared.open(URL(fileURLWithPath: path))` at `PaneContainerView.swift:2230`. A relative link in a cloned README to a `.command` file, an app bundle or an executable is therefore one click from running it. Files that arrive by `git clone` carry no quarantine attribute, so Gatekeeper does not ask. `PreviewLinkSeam.classify` also has no check on the link's host, so `file://other-host/…` is read as a local path.

GNOME refuses that case outright, and its note gives the reason that GNOME has no Gatekeeper or quarantine to lean on. For cloned content macOS has none either.

Both platforms hand every scheme other than `file` to the system launcher (`PreviewLinkSeam.swift:43`, `crates/wolf-gnome/src/preview_link.rs:246`). Neither checks that a click came from the user, so with S2 a script's `a.click()` may launch a handler with no click at all. That last step is suspected, not exercised.

**Change.** Remove the `NSWorkspace.open` fallback: open text in an editor pane, and otherwise reveal the file in Finder or do nothing. Allowlist `http`, `https` and `mailto` for the launcher on both platforms. Require a user gesture on GNOME. Best, move the link classifier into core so one table serves both front-ends (D1).

### S4. The browser preview serves the project to anything that can reach the port

Done: review-1 task 6.

**Medium to high. Verified.**

`Open in Browser` starts a loopback server per tab. It parses only the request line (`crates/wolf-core/src/browser_preview.rs:307`), so it checks no `Host` header. The URL carries no secret (`crates/wolf-core/src/api.rs:770`). It serves any existing file under the root, dotfiles and `.git/` included, and the root is the pinned file's parent when that file is outside the working directory, so previewing `~/notes.md` makes the root the home directory.

The random port is the only barrier. Any local process can read the user's files under the root. A page that rebinds its name to `127.0.0.1` becomes same-origin and can read them too. Worst, the served document is the same unsanitised HTML as S2, at the same origin as every file under the root, so a script in a previewed file can fetch `/.env` or `/.git/config` and post it out.

The server also never stops: `BrowserPreview::abort` has no caller, although its comment says `shutdown` uses it.

**Change.** Reject a request whose `Host` is not the server's own loopback address and port. Put an unguessable path prefix in the URL. Serve only Markdown and the known asset types, and refuse any dot-component. Send the policy from S2 as a response header. Stop the server after an idle period.

### S5. The path-traversal guard passes everything when the root is empty

Done: review-1 task 6.

**Medium. Verified by reading.**

`wolf-core/preview.md` calls the guard a hard requirement. `build_target` can produce an empty root: an unnamed Markdown buffer gives an empty pinned path, and when the working-directory query fails or that directory no longer exists, the fallback chain ends in `pinned_abs.clone()` (`crates/wolf-core/src/browser_preview.rs:429`). `resolve_path` then joins the request onto the empty root, canonicalizes it against the process's working directory, and tests `canonical.starts_with(root)`, which is true for an empty root (`:515`).

The app's working directory is `/` when launched from Finder, so `GET /etc/passwd` is served. `build_target` has no test.

**Change.** Represent "no root" as `None` and serve only the pinned buffer in that state. Make `resolve_path` refuse a root that is not absolute. Add the test.

### S6. A document, or its project, can set the editor's options

Done: review-1 task 8.

**Medium. Tested by the `init.lua` reviewer. Both platforms.**

`init.lua` sets neither `modeline` nor `vim.g.editorconfig`, so Neovim's defaults apply: modelines are read, and the built-in EditorConfig plugin is active. Neither is mentioned in any document.

- Ordinary prose in the first or last five lines is parsed as a modeline. `Some notes, ex: buy milk` raises `E518`, and that error is thrown inside `wolf_rebuild_layout`, `wolf_preview_file` and `wolf_open_split_left`, so such a file can break a launch restore or a preview.
- A modeline can turn off the document's own swap file, which is the crash-recovery design, or make the buffer `nofile`, which hides it from the open-file mirror.
- A project's `.editorconfig` applied `trim_trailing_whitespace`, which strips a Markdown two-space hard break on save.
- Both can set `spelllang`, which by `runtime/nvim/README.md` raises a blocking download prompt when the spell file is missing.

**Change.** Set `modeline = false`. Decide EditorConfig explicitly: turn it off, or keep it, document it, mask `spelling_language` and reconsider whitespace trimming for Markdown.

### S7. Smaller security items

Partly done: the `Done` column gives each row.

| Item | Where | Status | Done |
| --- | --- | --- | --- |
| On the packaged Linux build, shells in terminal panes inherit the wrapper's `FONTCONFIG_FILE`, `GIO_EXTRA_MODULES`, the pixbuf module path and the `WOLF_*` binary paths, so programs started there load Wolf's modules. Only `WOLF_TAB_ID` is scrubbed. | `crates/wolf-core/src/terminal/pty.rs:81`, `flake.nix:661` | Verified | review-2 task 12 |
| Terminal replies to program queries go to an unbounded queue. Output made of queries, with a foreground program that is not reading, grows it without limit. | `crates/wolf-core/src/terminal/session.rs:157` | Verified (queue), Reported (growth) | review-2 task 12 |
| Kitty graphics stay enabled although nothing paints them, so a probing program is told images work and each screen may hold the library's default image budget. | `crates/wolf-vt/src/lib.rs:581` | Reported | review-2 task 12 |
| An `OSC 7` working-directory report ignores its host, so a remote shell's path is treated as local, and the path is `stat`ed on the UI thread. | `crates/wolf-core/src/terminal/pty.rs:184`, `session.rs:430` | Reported | review-2 task 12 |
| The open-channel socket has the umask's mode between `bind` and `chmod`, and the state directory is created with the default mode, so `wolf.sqlite` is readable by anyone who can traverse the home directory on Linux. | `crates/wolf-core/src/open_channel.rs:383` | Reported | review-2 task 12 |
| `Wolf.app` is ad-hoc signed with no hardened runtime and no entitlements. That is fine for a locally built app and blocks distribution as it stands. | `build.md` | Reported | Out of scope while Wolf is built locally; revisit before distributing it. |

Three things were checked and are sound: the privileged install of the `wolf` command quotes every path correctly, a paste cannot inject the bracketed-paste end sequence, and every string the apps build into their own scripts is escaped or passed as an argument.

## Data loss and correctness

### C1. Close and Quit can discard unsaved work when Neovim is busy or waiting on the user

Partly done: changes 1 to 3 by review-1 task 2. Change 4, a modified-buffer mirror for Quit: Superseded: session plan, Quit detaches.

**High. Verified; found independently by four reviewers. Both platforms.**

Three behaviours chain together.

**A waiting Neovim looks hung.** Neovim does not answer an ordinary request while it waits on a keystroke: after `<C-w>`, a count, an operator, or at a prompt such as the overwrite question from `:w`. [`wolf-core/threading.md`](../wolf-core/threading.md#threading-and-locking) records this, and the input pump handles it by probing `nvim_get_mode`.

`block_on_rpc` does not: it waits the full `RPC_TIMEOUT_DEFAULT` of 5 s on the UI thread, then marks the tab `NotResponding` (`crates/wolf-core/src/api.rs:2236`). So typing `<C-w>` and then clicking another tab freezes the app for 5 s and raises "Neovim stopped responding" over a healthy Neovim, because the tab switch captures the cursor with a blocking call (`AppDelegate.swift:418`).

**No answer means close.** Both close seams treat a timeout, and any liveness other than `Alive`, as "close unchecked" (`CloseTabSeam.swift`, `crates/wolf-gnome/src/tabs_ui.rs:111`), and Close Window and Quit count such a tab as clean. A tab falsely marked stalled is not asked at all.

**The close then sends `qa!`.** `NvimProcess::shutdown` asks Neovim to quit with `qa!` and waits up to 7 s before killing it (`crates/wolf-core/src/nvim.rs:1672`). The documented reason an unchecked close is safe is that swap files keep the edits recoverable. That holds only when Neovim never answers. A Neovim that was merely busy, or waiting at a prompt, obeys `qa!` as soon as it is free: the buffers are discarded and their swap files deleted, which a reviewer confirmed by experiment.

The W12 prompt, for a file changed both on disk and in the buffer, implies unsaved work, and the two-tabs-on-one-file case the spec supports is exactly where a user clicks the other tab while it shows.

**Change.**

1. In `block_on_rpc`, send the fast `nvim_get_mode` first. When it reports `blocking`, return a distinct "waiting on the user" result at once, without sending the call and without marking the stall.
2. Map that result to "refuse, and raise the tab" for Close Tab, Close Window and Quit. For a cursor capture, keep the last capture.
3. On any unchecked close, skip `qa!` and kill, as `kill_in_place` does, so the swap files survive.
4. Better for Quit: mirror "has a modified buffer" into the snapshot from an autocmd, as the open-file set is mirrored, so the unsaved check needs no round trip at all.

### C2. Failures do not reach the user

Done: review-1 task 7, and `writebackup` by review-1 task 8.

**Medium to high. Verified; the Neovim side tested by a reviewer.**

`nvim_command` returns an Ex error to its caller and does not show it. Core's `command()` drops that reply: `let _ = nvim.request("nvim_command", …).await?;` handles only a transport failure (`crates/wolf-core/src/input.rs:771`). The comment on `SaveAs` says the error becomes a `tracing::warn!`. It is not logged at all.

So on GNOME, Save on a read-only file, an unwritable path or a full disk does nothing visible, and the user learns of it at close time. The same holds for a failed open or directory change on both platforms. Inside `init.lua`, `:wq`, `:x` and `:wqa` have the same hole: `do_quit` runs the write under `pcall` and returns silently when it fails (`runtime/nvim/init.lua:907`).

Around this sit two wider patterns. Every blocking query flattens failure to a neutral value by contract, so a wedged Neovim and an empty answer look alike. And the GNOME front-end reports each refused action with `eprintln!`, at about 70 sites, which a desktop-launched user never sees.

`init.lua` also sets `writebackup = false` with no recorded reason, so a save overwrites in place and a write that fails midway truncates the file.

**Change.** Echo an Ex error through `nvim_echo` so it reaches the message toast, as `do_bdelete` already does; one helper shared with S1 covers Save, Open and `tcd`. Give each front-end one "refused, and why" surface in place of `eprintln!`. Record the reason for `writebackup`, or point `backupdir` at a private directory.

### C3. Launch restore follows different rules on each platform, and GNOME's loses tabs

Superseded: session plan, one pane model restores on both platforms. GNOME's caps and the tabs it dropped on a failed start: session-c task 5, which has no caps and carries every saved tab a launch could not open ([`application-state.md`](../../specs/application-state.md#5-restoring-at-launch) §5).

**Medium to high. Verified.**

GNOME caps a restore at `MAX_RESTORE_TABS = 8` per window and `MAX_RESTORE_NEOVIMS = 16` overall (`crates/wolf-gnome/src/state_seam.rs:44`, `:54`). The comment says the numbers sit "far above any session a user assembles by hand", but New Tab has no cap, so nine tabs in a window is an ordinary session. The tabs past the cap are not restored, and a reviewer reports that the first commit after launch then writes the truncated session back, so the loss is permanent. The same write-back drops any tab whose Neovim failed to start.

macOS has no cap at all (`RestoreSeam.swift:130`): every saved tab starts a Neovim on the main thread before the first frame. It carries tabs that failed to start into later commits, which GNOME does not. It does no validation of a saved tree, so zero weights lay out zero-size panes. And the two disagree on whether the home directory restores as a project.

[`application-state.md`](../../specs/application-state.md) §5 says launch "recreates every window" and mentions none of this.

**Change.** Put one `restore_plan` in `wolf_core::app_state` beside `restored_tab`: the caps, the tree validation and the directory rule, decided once and written into §5. Carry un-restored tabs through as seeds on both platforms so a cap or a failed start never erases them. Start background tabs lazily and the cap can go.

### C4. Crash recovery: a lost working directory on GNOME, and a restart loop on both

Partly done: the restart limit by review-2 task 4. GNOME's lost working directory: session-b task 6.

**Medium. Verified.**

Core respawns Neovim in its launch directory. macOS puts the tab's directory back with a `chdir` step (`LivenessSeam.swift:137`). GNOME has no such step: nothing in `crates/wolf-gnome/src` sends `Chdir`. A tab moved by a typed `:cd` reverts after any crash, and a reviewer traced the worst case, a tab that left the empty state by `:cd`, to a tab that restores empty at the next launch. `notes/feat-list.md` claims parity.

Both platforms allow one automatic restart, and both reset that budget as soon as a respawn succeeds (`crates/wolf-gnome/src/shell.rs:1669`, `TabCore.swift:165`). If Neovim dies because of what it has open, the cycle of crash, respawn, reopen and crash never ends, and a background tab loops with no overlay.

**Change.** Have `WolfCore::restart_nvim` re-apply the captured working directory and reopen the captured files itself, since it owns both mirrors; that deletes `restoreSteps` and `reopen_order` from the front-ends. Count restarts per tab over a time window and stop after a few.

### C5. A content search can crash the app

Done: review-2 task 2.

**Medium. Verified by reading.**

`match_from_event` strips the line ending from a matched line but copies ripgrep's match ranges unclamped (`crates/wolf-core/src/search.rs:464`). A reviewer checked ripgrep 15.2.0 on a file with Windows line endings: for the pattern `world.*` the range ends one byte past the stripped line. `context_window` then computes `char_count - match_end_char`, which underflows, and indexes past its boundary table (`crates/wolf-core/src/search_tree.rs:181`).

So a regex search that runs to the end of a line, in a file with such line endings, on a line longer than the sidebar's budget, panics. On macOS that panic is inside a bridged call, which aborts the process (A6).

**Change.** Clamp each range to the stripped line's length and drop empties. Add the case to `crates/wolf-core/tests/search_projection.rs`.

### C6. Text input gaps

Done: review-2 task 14. Input-method composition in an editor pane is recorded in [`wolf-macos-decisions.md`](../crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input).

**Medium. Verified for the code; the delivery path is standard AppKit and GTK behaviour, not run.**

- **macOS.** `PaneContainerView` conforms to `NSTextInputClient`, and `insertText` discards its text unless a terminal pane is active (`PaneContainerView.swift:3465`). Editor panes translate keys from the keyboard layout only. So the emoji picker and dictation insert nothing into the editor, and an input method cannot compose there, which rules out Chinese, Japanese and Korean. The decisions note records "only a terminal pane" with no reason, and it is not a listed limitation.
- **macOS.** Keypad Enter does nothing in any pane: only `0x24` is mapped in `KeyMap.swift`.
- **GNOME.** `gdk_key` drops Insert, the keypad navigation keys and F13 upward (`crates/wolf-gnome/src/input.rs:78`), and core's `Key` has no `Insert`.

**Change.** Send `insertText` to Neovim when no terminal is active. Map keypad Enter and the keypad navigation keys onto the existing named keys, and add `Key::Insert` in core. Either route insert-mode keys through the input method on macOS, or list the gap under "Present limitations" with its reason.

### C7. The captive Neovim's command interception is leaky

Done for the interception and its first two holes: review-2 task 10. A leaf's `:edit` in `wolf_rebuild_layout` runs under `wolf_path_cmd`'s `pcall`, from review-1 task 1. The rest of the third hole, per-leaf error isolation in `wolf_rebuild_layout`: session-b task 3, which also answers `0` for each leaf behind a split Neovim refuses; `wolf_open_split_left` makes no window when its load raises, so it needs none.

**Medium. Tested by the `init.lua` reviewer.**

`init.lua` intercepts `:q`, `:split` and their relatives with about 34 exact-word command-line abbreviations (`runtime/nvim/init.lua:685`). An abbreviation matches one spelling.

- `:qu`, `:qui`, `:exi`, `:wqal`, `:conf q`, `:w|q` and `<C-w><C-q>` reach Neovim's own quit. On the last pane that exits Neovim, which the supervisor reports as a crash, and every `wolf --wait` ends with `1`.
- `:vsp file` and `:spl` split natively with no layout intent, leaving a window no pane shows.
- `:vs file`, the commonest form with an argument, fails with a Lua error.

Three related holes sit beside it:

- `:q!`, `:wq!` and `ZQ` on a tab's last pane skip the unsaved check entirely (`runtime/nvim/init.lua:917`), so they act as `:qa!` and discard every hidden modified buffer. Opening files from the sidebar hides the previous buffer, so hidden modified buffers are the normal state.
- `wolf_terminal_exited` counts raw windows where every other close path asks `closable()` (`runtime/nvim/init.lua:1470`). Typing `exit` in a lone terminal pane with the drawer open closes the tab's last pane.
- `wolf_rebuild_layout` and `wolf_open_split_left` isolate no error per leaf, so one file that fails to load loses every window handle of a restore and leaves windows no pane shows.

**Change.** Replace the abbreviations with one command-line `<CR>` mapping that parses the line with `nvim_parse_cmd` and rewrites by command, bang and arguments; the reviewer checked that it resolves every form above. When forced, still refuse on a modified buffer shown in no window, as native `:quit!` does. Use `closable()` in `wolf_terminal_exited`. Wrap each leaf's load in `pcall` and always return the handles built so far.

### C8. A terminal resize can be dropped for good

Done: review-2 task 13.

**Medium. Suspected: the code is verified, the diagnosis is not.**

`Session::resize` returns early when the requested size equals Wolf's own record of it (`crates/wolf-core/src/terminal/session.rs:397`), not the size the kernel holds. `notes/retrospectives/close-followups-5.md` records a test in which `stty size` printed `24 80` after a resize to 100 by 30, one run in five. If a shell's own start-up resets the window size after Wolf set it, every later resend is deduplicated away and the pane's programs draw at 80 by 24 until the pane changes size again.

A front-end resizes a session straight after opening it, which is the timing of the failing test. This has been filed as a flaky test four times; it reads like a product defect.

**Change.** Compare against `TIOCGWINSZ` on the master, or open the pty at the pane's real size so no resize races shell start-up.

### C9. Start and restart have no time bound

Done: review-2 task 11.

**Medium. Verified by reading.**

`WolfCore::start` runs the spawn, the attach and thirteen setup steps under `runtime.block_on` with no timeout (`crates/wolf-core/src/api.rs:446`), on the UI thread. `init.lua` loads the user's `init_user.lua` last. Its errors are caught; a hang is not an error. An infinite loop or a start-up prompt there blocks `start` for ever, and with session restore the app can then never launch. `restart_nvim`, the recovery path, hangs the same way.

A related leak: when a setup step fails during a restart, the half-built Neovim is dropped but not killed, because nothing sets `kill_on_drop`. It stays attached to the shared snapshot, and when it eventually exits its supervisor marks the healthy replacement `Dead` (reported).

**Change.** Wrap the chain in a timeout, kill the child on elapse and return an error. Set `kill_on_drop(true)`, and kill the half-built process on the error path.

### C10. Saved state can go stale or unreadable without notice

Done: the swap directory name by review-2 task 5, and the rest by review-2 task 11.

**Medium to low. Verified for the writer; the rest reported.**

- The app-state writer ignores whether its write succeeded and records the tree as written (`crates/wolf-core/src/app_state_store.rs:235`). `submit` skips a tree equal to the last one. So after one failed write, every identical submit, the one at quit included, is skipped, and `flush` reports success with stale state on disk.
- A non-finite weight or share serializes as `null`, which does not parse back as a number, so one bad value makes the whole saved session unreadable at the next launch.
- A healed database is unlinked under the other live connections, which go on writing to the deleted file until quit.
- `swap_dir_for` names the durable swap directory with `DefaultHasher` (`crates/wolf-core/src/state.rs:53`), whose algorithm the standard library leaves unspecified. A toolchain bump could orphan every project's swap files, which are the crash-recovery data.

**Change.** Clear the baseline when a write fails. Sanitize non-finite values in `submit`. Share one connection per database (P1). Hash the path with a fixed function and pin a test vector.

### C11. Smaller correctness findings

Partly done: the `Done` column gives each row.

| Finding | Where | Status | Done |
| --- | --- | --- | --- |
| **GNOME overlays act on a stale list.** The picker, palette and buffer picker re-rank on `search-changed`, which GTK delays by 150 ms, and activate on Enter. Enter inside that window activates the previous list's top row; in the palette that is the most recently used command, which can be Close Tab. | `crates/wolf-gnome/src/palette.rs:636`, `picker.rs:415`, `buffer_picker.rs:469` | Verified | review-2 task 15 |
| **A close confirmation sticks.** macOS sets `closeConfirmed` before `performClose` and never clears it, so a declined close leaves every later close of that tab unchecked. GNOME confirms the tab that queued `close_tab` and then closes the selected one. | `WolfWindowController.swift:460`, `crates/wolf-gnome/src/shell.rs:1875` | Verified | review-2 task 15, split-frames task 4 |
| **File opens can be stranded.** On macOS a restored drawer that fails to start leaves `pendingDrawerRestore` set for good, so every later `wolf FILE` for that tab queues and `wolf --wait` never returns. | `PaneContainerView.swift:2704`, `:2532` | Verified | review-2 task 15 |
| **Closing a pane resets every divider on GNOME.** `normalize` re-equalizes each split in the tree; macOS keeps proportions and its note says that is what lets a resized layout survive a close. The Swift doc comment still says "re-equalize". | `crates/wolf-gnome/src/layout.rs:656`, `PaneTree.swift:436` | Verified | Core's half: session-b task 3. macOS's, through core's tree: session-b task 4. GNOME's half: session-b task 5. Review-2 task 16 fixes the Swift doc comment |
| **Smallest pane.** A divider drag stops at 10 columns by 3 rows on macOS and at one cell on GNOME, and that weight persists. | `PaneContainerView.swift:82`, `crates/wolf-gnome/src/editor_inset.rs:247` | Verified | Core's half: session-b task 3. macOS's half: session-b task 4. GNOME's half: session-b task 5. |
| **Save As is not pinned to its buffer on GNOME.** The dialog's completion writes whatever buffer is current then, always with `saveas!`. Paste already pins its target at the press. | `crates/wolf-gnome/src/shell.rs:1433` | Reported | review-2 task 15 |
| **A dead pane can never be removed.** Both front-ends detect a closed pane only through a bound grid, so a pane whose window closed before its grid resolved stays, and the last leaf can become a zombie. | `PaneContainerView.swift:2877`, `crates/wolf-gnome/src/pane_view.rs:1965` | Suspected | Core's half: session-b task 3. macOS's half: session-b task 4. GNOME's half: session-b task 5. |
| **A tab dragged to another window on GNOME.** No `page-attached` handler exists, while the tab registry is per window; comments in `tab_bar_slot.rs` acknowledge the drag. The reviewer traced keys swallowed and a leaked core. | `crates/wolf-gnome/src/tab_view.rs` | Suspected | regina-land-gnome-tabs-preview |
| **"Prefer tabs: Always" on macOS** may merge every restored window into one tab group, which is then saved. | `WolfWindowController.swift:300` | Suspected | session-c task 4 |
| **The preview covers the command line.** A web view is added above the command-line, toast and banner overlays; terminal views are placed below them. | `PaneContainerView.swift:2058` | Suspected | session-b task 7 |
| **A failed preview render blanks the pane** and is recorded as loaded, so it stays blank until the next edit. Both platforms. | `PaneContainerView.swift:1911`, `crates/wolf-gnome/src/pane_view.rs:2445` | Reported | session-b task 7 |
| **A preview keeps its first source path.** After Save As on a new file, the preview pane still names the old path and restores empty. | `runtime/nvim/init.lua:1971` | Tested by a reviewer | session-b task 7 |
| **The buffer picker jumps to line 1** when Enter is pressed on the current buffer, which it lists first. | `runtime/nvim/init.lua:1714` | Tested by a reviewer | pre-session task 2 |
| **Search and the picker disagree on what a project contains.** The walk ignores `.gitignore` outside a repository and ripgrep does not; six Markdown extensions preview, two are searched. | `crates/wolf-core/src/files.rs:328`, `search.rs:230` | Reported | pre-session task 8 |
| **The GNOME command line drifts.** It is drawn as one Pango run with a cell-positioned caret, and a long command is clipped with the caret off screen. | `crates/wolf-gnome/src/pane_view.rs:3909` | Reported | pre-session task 16 |
| **`eprintln!` can abort GNOME.** `SIGPIPE` is ignored, so a write to a closed stderr panics inside a GTK callback. `frame_metrics.rs` states the rule that about 70 other sites ignore. | `crates/wolf-gnome/src/frame_metrics.rs:44` | Verified (count) | pre-session task 16 |
| **GNOME handles no termination signal,** so logout or `kill` skips the unsaved check. | `crates/wolf-gnome/src/app.rs` | Verified | Superseded: session plan, Quit detaches. |
| **A timed-out call still runs later.** The request is already in Neovim's queue, so a timed-out terminal bind, history move or layout rebuild takes effect after the caller has taken its fallback. | `crates/wolf-core/src/api.rs:1842` | Reported | The history move: session-b task 8, which queues it on the input channel and never times it out. The terminal bind and the layout rebuild: Open; post-session cleanup. |
