# runtime/nvim

`init.lua` is the captive Neovim's configuration, and the globals it defines are [the `_G.wolf_*` contract](../../specs/init-lua-contract.md). [`spawn`](../../crates/wolf-core/src/nvim.rs) in `nvim.rs` launches it, and its doc comment gives the environment it exports. The rationale for the decisions below is in [its decisions file](../../notes/runtime-nvim-decisions.md).

`init.lua` self-locates its own directory and loads the sibling trees the `.app` bundle places beside it, `orlando/`, `lighthouse/`, `nvim-treesitter/`, `parsers/` and `nvim-treesitter-textobjects/`, of which the wolf-gnome and `wolf` packages install the first two. Those two blocks are strict no-ops wherever their sibling is absent, as in a checkout.

The two treesitter trees resolve sibling first and environment second ([why](../../notes/runtime-nvim-decisions.md#sibling-first)). With no sibling, the nvim-treesitter tree comes from `WOLF_NVIM_TREESITTER_DIR` and the compiled grammars from `WOLF_PARSERS_DIR`, which the Linux devShell exports ([`build.md`](../../build.md)). A path that does not exist is never prepended.

A send to core names its notification or request as a string literal after the channel, which [`lua_contract.rs`](../../crates/wolf-core/tests/lua_contract.rs) reads from this file.

## Decisions

**Swap files are on**, as [architecture.md §8](../../specs/architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only) gives, so core launches Neovim without `-n`. Swaps live in `WOLF_SWAP_DIR`, a durable per-project directory, and `'directory'` is that directory alone with a trailing `//` ([why](../../notes/runtime-nvim-decisions.md#swap-files)).

A buffer whose full or resolved path is too long for `SWAP_NAME_MAX` gets `noswapfile` from the `WolfSwap` autocmds, and gets swap back on a rename to a short path unless a swap already exists there ([mechanism](../../notes/runtime/nvim/init.lua.md#long-path-swaps)).

**`'shortmess'` carries `A`, so an existing swap raises no prompt and no notice**, as [§8](../../specs/application-state.md#8-one-neovim-per-tab) gives, and Neovim takes the next swap name. The `WolfSwap` autocmds drop it for one load of a dead owner's `.swp`, since `A` also skips `SwapExists` ([mechanism](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).

**The `SwapExists` autocmd never lets the blocking E325 prompt show**: a dead owner's swap is recovered with `v:swapchoice = "r"` and then deleted, and any other is edited past with `"e"`. It fires only on the file-load path, so the naming path is defended by name avoidance, below.

**A save copies the file into `WOLF_BACKUP_DIR` first, overwrites the file in place, and keeps the copy only when the write fails.** `'backupdir'` is that directory alone with a trailing `//`, so one global directory serves every project ([why](../../notes/runtime-nvim-decisions.md#write-backups)).

**Modelines are off, so a document sets no option** ([why](../../notes/runtime-nvim-decisions.md#modelines)).

**Neovim's built-in EditorConfig plugin stays on, and a project's `.editorconfig` applies each property as EditorConfig defines it, with two exceptions.** `trim_trailing_whitespace` spares Markdown, where two trailing spaces are a hard break, and `spelling_language` wins over the `en` that `WolfSpell` sets ([mechanism](../../notes/captive-nvim-options.md#editorconfig-overrides)).

**`wildoptions` carries `pum`, so command-line completion arrives as a vertical popup** in `ext_popupmenu`, never the horizontal wildmenu.

**`autoread` alone re-reads only on some triggers**, so the `WolfAutoRead` augroup drives `:checktime` on focus regain, buffer entry and idle.

**A colorscheme on `runtimepath` does nothing on its own**, unlike a plugin, so the lighthouse block both prepends its directory and runs `:colorscheme`.

**The vendored nvim-treesitter is a query provider and, when `WOLF_PARSERS_USER_DIR` resolves, an activated plugin.** Its queries rank ahead of Neovim's own, and a parser the user compiles with `:TSInstall` shadows the bundled one for its language ([details](../../notes/runtime/nvim/init.lua.md#user-parser-activation)).

**What the gate buys is injected fenced-language highlighting, not markdown highlighting**, which Neovim starts with no gate at all ([measurement](../../notes/runtime/nvim/init.lua.md#vendored-tree-resolution)).

**Spell checking is prose-only, from a `WolfSpell` FileType autocmd registered before `syntax on`, whose pattern `*` sets `'spell'` off for every other filetype** ([why](../../notes/runtime-nvim-decisions.md#spell-checking)). `'spelllang'` defaults to `en`, the only `.spl` the pinned runtime ships. The durable dictionary is the global `'spellfile'` at `WOLF_SPELL_DIR/en.utf-8.add` ([why global](../../notes/runtime/nvim/init.lua.md#spellfile-is-global)).

**A missing spell file is offered through Wolf's own `SpellFileMissing` handler, which replaces the spellfile plugin's.** It defers the download prompt until the core call that raised the event has returned, and asks once per language in each Neovim ([why](../../notes/runtime-nvim-decisions.md#spell-file-downloads)).

With no `curl` on `PATH`, the handler toasts a warning instead of prompting ([mechanism](../../notes/captive-nvim-options.md#spell-file-downloads)). After a download it puts back the `'spell'` the plugin's reload toggles off. The file lands in `WOLF_SPELL_DIR` through a `stdpath("data")/site/spell` link.

**`init_user.lua` loads last, and its errors warn instead of failing startup**, so a user setting overrides one that `init.lua` makes as it loads. It cannot override what the `wolf_setup_*` steps install once core has attached, such as the `<C-w>` chords, or the options `init.lua`'s autocommands set per buffer, such as `'spell'`.

A user file that never returns fails the tab's start once core's time limit elapses ([why](../../notes/wolf-core/threading.md#liveness-and-restart)).

**A typed close reports no intent**: a close chord or command runs a guarded `nvim_win_close`, which refuses the tab's last pane, and the shell observes `win_close`.

**Typed quit, close and split commands are routed by what Neovim parses them as, whatever their spelling.** A `CmdlineLeave` autocmd parses each finished `:` line with `nvim_parse_cmd`, after abbreviation, and hands it to `:WolfEx` from its first quit, close or split on ([why](../../notes/runtime-nvim-decisions.md#command-line-routing)).

A routed split drops `:tab`, since a tab's Neovim holds one tabpage, and a routed quit or close drops its modifiers, so `:confirm q` refuses as `:q` does rather than asking.

**The `:q` and `:qa` families close the tab as [§5](../../specs/command-lifecycle.md#5-invocation--drain) gives.** A failing write variant aborts the quit and echoes the write's error, as native `:wq` does. Normal-mode `ZZ` and `ZQ` map onto it too ([why](../../notes/runtime-nvim-decisions.md#quit)). In a session server's Neovim `:q` on the last pane skips the unsaved check, and the `:qa` family notifies `wolf_end_session` in place of `close_tab` ([the contract](../../specs/init-lua-contract.md#wolf_setup_layoutchan)).

**A typed split runs Neovim's own command, then reports the window it made, if any**, so its file opens in the new pane.

**A quit that closes the tab ends the waits of every buffer of the tab before it notifies `close_tab` or `wolf_end_session`** ([mechanism](../../notes/runtime/nvim/init.lua.md#waits-end-before-the-tab-closes)).

**`:bd` and `:bw` are intercepted, because beside the drawer they would close the tab's last pane** ([why](../../notes/runtime-nvim-decisions.md#bd-and-bw)). Neovim's own command then runs, so other windows close as Neovim closes them.

A target counts as deleted only with `!` or when unmodified, so a refused `:bd` of a modified buffer switches nothing. An error from Neovim's command echoes as its `E…` message, as E37 and E162 do.

**Tabpage navigation and creation chords map to `<Nop>`, and the typed `:tab*` commands expand to an empty command line, because a tab's Neovim holds one tabpage ([Input: events](../../specs/architecture.md#input-events-front-end--core)).** `:tcd`, `:lcd` and `:cd` stay open on purpose: the whole-word abbreviations never catch them, and core's `Chdir` applies `:tcd`.

**`wolf_windows` emits are coalesced through `vim.schedule`, and only `wolf_sync_windows` emits synchronously** ([why](../../notes/runtime-nvim-decisions.md#buffer-emits)). A `BufDelete`'s `wolf_open_files` is scheduled past the delete too ([why](../../specs/init-lua-contract.md#wolf_setup_open_fileschan)).

**A background `nvim_win_set_buf` does fire `BufEnter` and `BufWinEnter`**, with the target window temporarily current ([measurement](../../notes/runtime/nvim/init.lua.md#buffer-tracking-emits)), so the autocmd-driven current-file emit describes the background pane and `wolf_emit_current_file` is load-bearing after any background bind. `wolf_emit_windows` is hardening ([why](../../notes/runtime-nvim-decisions.md#background-binds)).

**`wolf_current_file` skips a notification identical to the last it sent** ([why](../../notes/runtime-nvim-decisions.md#current-file-notifications)).

**The Markdown cursor and dirty notifications go only to a buffer [a page shows](../../specs/init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent), a preview's or an edit-in-place window's, and once when a page of it opens** ([why](../../notes/runtime-nvim-decisions.md#markdown-notifications)).

**Core gives `init.lua` the windows of the panes that edit in place through [`wolf_set_in_place`](../../specs/edit-in-place.md#which-windows-edit-in-place), and `init.lua` keeps them as one list that each call replaces.** The list holds windows and never buffers, since two panes on one buffer can differ in mode ([why](../../notes/runtime-nvim-decisions.md#in-place-windows)).

**A [unit table](../../specs/edit-in-place.md#the-unit-marks) at another `changedtick` than the buffer's is dropped, never adjusted, and the buffer keeps the marks it has** ([why](../../notes/runtime-nvim-decisions.md#unit-tables)).

**A buffer's unit marks go at the window scan that finds no in-place window showing it, never at a window event** ([why](../../notes/runtime-nvim-decisions.md#unit-tables)).

**The [refit](../../specs/edit-in-place.md#the-refit) pins each listed window to its active range and holds its `scrolloff` at `0` while listed, and one that no redraw follows makes Neovim flush through `nvim__redraw`, since core publishes a frame only at a flush** ([why](../../notes/runtime-nvim-decisions.md#the-refit)).

**A refit counts the user's acts in a window as [The refit](../../specs/edit-in-place.md#the-refit) says, and every refit records the window's buffer, cursor and `changedtick`, one that cannot count an act too**, so a cursor move a refit has already seen counts nothing ([why](../../notes/runtime-nvim-decisions.md#acts)).

**[`wolf_show_slice`](../../specs/edit-in-place.md#the-slice) moves the cursor before it sets the view, and in a selection moves none** ([why](../../notes/runtime-nvim-decisions.md#the-slice)).

**The [remapped scroll commands](../../specs/edit-in-place.md#vims-scroll-commands) are global mappings, defined as `init.lua` loads, that decide by the current window** ([why](../../notes/runtime-nvim-decisions.md#the-scroll-commands)).

**The cursor emit needs both buffer-entry events and the `win_gettype()` guard, and neither is redundant** ([why](../../notes/runtime-nvim-decisions.md#cursor-emit)).

**Naming a buffer treats an existing swap for the candidate name as a collision, at every naming call site**, since naming creates the swap at once, on a path where nvim has not armed `SwapExists` ([mechanism](../../notes/runtime/nvim/init.lua.md#swapfile-stays-on), [why](../../notes/runtime-nvim-decisions.md#untitled-naming)).

## Limitations

- `:bunload`, the ranged or counted forms of `:bd` and `:bw` (`:3bd`, `:%bd`) and a scripted `bdelete` reach Neovim's own commands, which close the tab's last pane beside the drawer.
- A quit, close or split that another command runs, such as `vim.cmd`, `:execute`, `:global`, `:windo` or a `<Cmd>` map, reaches Neovim's own command: a split gets no pane, and a quit of the last window exits Neovim.
- The command history holds a routed line as `:WolfEx <line>`, which runs the same when recalled.
- The remapped `H`, `M` and `L` add no jump, so `<C-o>` does not return from one.
- A `:qa` that a session server refuses for a running program has already ended the tab's waits with `0`, since the server refuses after `do_quit` has notified it.
- `:q!` on a pane that is not the tab's last hides its buffer with the changes, where Neovim's own unloads it, so a later `:q!` on the last pane refuses on that buffer with E162.
- The tabpage lockout is best-effort: obscure typed variants, user abbreviations of the `:tab*` commands and scripted `nvim_*` tabpage calls are not caught.
- Crash recovery of unsaved edits is best-effort. A SIGKILL or OOM skips Neovim's `preserve_exit`, so only edits synced to the swap before the kill are recoverable.
- A file whose full or resolved path is longer than `SWAP_NAME_MAX` has no swap, so its unsaved edits are not crash-recoverable and a startup `Untitled.md` there is not claimed against a sibling Neovim. A stale swap under a shared cut name is kept, so a forcing Save As onto a sibling with that cut name fails with E768 until the swap is removed by hand.
- Nothing reaps a stale swap file ([why](../../notes/runtime-nvim-decisions.md#stale-swaps)). Repeated crashes in one project therefore accumulate stale swaps, so a later launch may name its startup buffer `Untitled 3.md`, until the recovered buffers are opened and consume their swaps.
- Fenced-code injection depends on the two vendored trees resolving. A host with neither the bundle's siblings nor the devShell's exports still gets base markdown highlighting from the pinned Neovim, but no injections, and every fence outside the parsers Neovim ships renders plain in the preview.
- `nvim-treesitter-textobjects` ships bundled and inert: it is on `runtimepath` with no setup and no keymaps. It deliberately has no environment fallback ([why](../../notes/runtime-nvim-decisions.md#textobjects)).
- A spell language with no installed spell file, such as one a project's EditorConfig names, checks nothing until its file is downloaded. A declined language is not asked again until that tab's Neovim restarts.
- `:saveas` of a buffer that has a swap, onto a name where a crashed session left a swap, shows that swap's `ATTENTION` text as a toast. It is never a prompt ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
- When two tabs hold unsaved edits to one file and both Neovims die, the relaunch never offers the second tab's `.swo`, since the dead-owner re-arm checks only the `.swp` name ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
