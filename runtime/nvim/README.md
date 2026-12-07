# runtime/nvim

`init.lua` is the captive Neovim's configuration, and the globals it defines are [the `_G.wolf_*` contract](../../specs/init-lua-contract.md). [`spawn`](../../crates/wolf-core/src/nvim.rs) in `nvim.rs` launches it as `nvim --embed --clean -u <init.lua> -i NONE`, and its doc comment gives the environment it exports, whose directories [`state.rs`](../../crates/wolf-core/src/state.rs) resolves. The rationale for the decisions below is in [its decisions file](../../notes/runtime-nvim-decisions.md).

The macOS app resolves a `WOLF_INIT_LUA` override first, then the bundled `Contents/Resources/init.lua`, then the in-repo `runtime/nvim/init.lua` (see [`TabCore.swift`](../../crates/wolf-macos/Sources/WolfMacOS/TabCore.swift)'s `initLuaPath`).

`init.lua` self-locates its own directory and conditionally loads sibling trees — `orlando/`, `lighthouse/`, `nvim-treesitter/`, `parsers/`, `nvim-treesitter-textobjects/` — which the `.app` bundle places alongside it under `Contents/Resources/`. The wolf-gnome package installs the `orlando/` and `lighthouse/` siblings beside it under `share/wolf/nvim/`. Those two blocks are strict no-ops wherever their sibling is absent, as in a checkout.

The two treesitter trees resolve sibling first and environment second, which keeps a bundle self-contained ([why](../../notes/runtime-nvim-decisions.md#sibling-first)). With no sibling, the nvim-treesitter tree comes from `WOLF_NVIM_TREESITTER_DIR` and the compiled grammars from `WOLF_PARSERS_DIR`, both exported by the Linux devShell — see [`build.md`](../../build.md), which owns the environment. A path that does not exist is never prepended.

Channel ids and arguments travel as Lua varargs to `nvim_exec_lua`, never interpolated into the code string.

A send to core names its notification or request as a string literal after the channel, which [`lua_contract.rs`](../../crates/wolf-core/tests/lua_contract.rs) reads from this file.

## Decisions

**Swap files are on**, as [architecture.md §8](../../specs/architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only) gives, so core launches Neovim without `-n`. Swaps live in `WOLF_SWAP_DIR`, a durable per-project directory, and `'directory'` is that directory alone with a trailing `//`, which names each swap by its file's full path ([why](../../notes/runtime-nvim-decisions.md#swap-files)).

A buffer whose full or resolved path is too long for `SWAP_NAME_MAX` gets `noswapfile` from the `WolfSwap` autocmds, and gets swap back on a rename to a short path unless a swap already exists there ([mechanism](../../notes/runtime/nvim/init.lua.md#long-path-swaps)).

**`'shortmess'` carries `A`, so an existing swap raises no prompt and no notice**, as [§8](../../specs/application-state.md#8-one-neovim-per-tab) gives, and Neovim takes the next swap name. `A` also skips `SwapExists`, so the `WolfSwap` `BufNew` autocmd drops it for one load whose `.swp` belongs to a dead owner ([mechanism](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).

**The `SwapExists` autocmd never lets the blocking E325 prompt show**: a dead owner's swap is recovered with `v:swapchoice = "r"` and then deleted, and any other is edited past with `"e"`. It fires only on the file-load path, so the naming path is defended by name avoidance, below.

**A save copies the file into `WOLF_BACKUP_DIR` first, overwrites the file in place, and keeps the copy only when the write fails.** `'backupdir'` is that directory alone with a trailing `//`, so one global directory serves every project, and core creates it before launch ([why](../../notes/runtime-nvim-decisions.md#write-backups)).

**Modelines are off, so a document sets no option** ([why](../../notes/runtime-nvim-decisions.md#modelines)).

**Neovim's built-in EditorConfig plugin stays on, and a project's `.editorconfig` applies each property as EditorConfig defines it, with two exceptions.** `trim_trailing_whitespace` spares Markdown, where two trailing spaces are a hard break, and `spelling_language` wins over the `en` that `WolfSpell` sets ([mechanism](../../notes/captive-nvim-options.md#editorconfig-overrides)).

**`autoread` alone re-reads only on some triggers**, so the `WolfAutoRead` augroup drives `:checktime` on focus regain, buffer entry and idle.

**A colorscheme on `runtimepath` does nothing on its own**, unlike a plugin, so the lighthouse block both prepends its directory and runs `:colorscheme`.

**The vendored nvim-treesitter is a query provider and, when `WOLF_PARSERS_USER_DIR` resolves, an activated plugin.** The gate prepends its tree, so its queries rank ahead of Neovim's own, and the vendored grammars. With that durable directory, the block also sources `plugin/nvim-treesitter.lua`, which registers `:TSInstall`, passes the directory to `setup({ install_dir = … })`, and prepends it to `runtimepath` ahead of the bundled parsers, so a user-compiled parser shadows the bundled one for its language ([details](../../notes/runtime/nvim/init.lua.md#user-parser-activation)).

**What the gate buys is injected fenced-language highlighting, not markdown highlighting**, which Neovim starts with no gate at all, so only an injected child langtree for the fenced language can witness the gate ([measurement](../../notes/runtime/nvim/init.lua.md#vendored-tree-resolution)).

**Spell checking is prose-only, from a `WolfSpell` FileType autocmd registered before `syntax on`, whose pattern `*` sets `'spell'` off for every other filetype** ([why](../../notes/runtime-nvim-decisions.md#spell-checking)). `'spelllang'` defaults to `en`, the only `.spl` the pinned runtime ships. The durable dictionary is the global `'spellfile'` at `WOLF_SPELL_DIR/en.utf-8.add` ([why global](../../notes/runtime/nvim/init.lua.md#spellfile-is-global)), whose directory core creates before launch.

**A missing spell file is offered through Wolf's own `SpellFileMissing` handler, which replaces the spellfile plugin's.** It defers the download prompt until the core call that raised the event has returned, such as an open, a split or a restore, and asks once per language in each Neovim ([why](../../notes/runtime-nvim-decisions.md#spell-file-downloads)). The prompt shows on the command line and takes an answer, on both platforms.

With no `curl` on `PATH`, the handler toasts a warning instead of prompting, and the wolf-gnome package adds none of its own ([mechanism](../../notes/captive-nvim-options.md#spell-file-downloads)). After a download it puts back the `'spell'` the plugin's reload toggles off. The file lands in `WOLF_SPELL_DIR` through a `stdpath("data")/site/spell` link.

**`init_user.lua` loads last, and its errors warn instead of failing startup**, so a user setting overrides one that `init.lua` makes as it loads. It does not override the keys, abbreviations and commands the `wolf_setup_*` steps install once core has attached, such as the `<C-w>` window chords, or the options `init.lua`'s autocommands set per buffer, such as `'spell'`.

A user file that never returns fails the tab's start once core's time limit elapses ([why](../../notes/wolf-core/threading.md#liveness-and-restart)). [`state.rs`](../../crates/wolf-core/src/state.rs) describes how core seeds it.

**A typed close reports no intent.** `<C-w>c`, `<C-w>q`, `<C-w><C-q>`, `:close`, `:hide` and `:wincmd q` or `c` run a guarded `nvim_win_close`, which refuses the tab's last pane, and report nothing: the shell observes `win_close`.

**Typed quit, close and split commands are routed by what Neovim parses them as, whatever their spelling.** A `CmdlineLeave` autocmd reads each finished `:` line after abbreviation, parses it one `|` segment at a time with `nvim_parse_cmd`, and from the first quit, close or split on rewrites it to `:WolfEx <rest>` ([why](../../notes/runtime-nvim-decisions.md#command-line-routing)). It skips the rest after an error, a failed or refused quit or close, an invalid count or a split that made no window.

A routed split drops `:tab`, since Wolf owns tabpages, and a routed quit or close drops its modifiers, so `:confirm q` refuses as `:q` does rather than asking.

**The `:q` and `:qa` families close the tab as [§5](../../specs/command-lifecycle.md#5-invocation--drain) gives.** A failing write variant aborts the quit, as native `:wq` does, and echoes the write's error as an `ErrorMsg`, which shows as a toast: `:wqa` and `:xa` first run `:wall`, whose failure aborts. Normal-mode `ZZ` and `ZQ` map onto it too ([why](../../notes/runtime-nvim-decisions.md#quit)).

**A typed split runs Neovim's own command, then reports the window it made, if any**, so its file opens in the new pane.

**A quit that closes the tab ends the waits of every buffer of the tab before it notifies `close_tab`** ([mechanism](../../notes/runtime/nvim/init.lua.md#waits-end-before-the-tab-closes)).

**`:bd` and `:bw` are intercepted, because beside the drawer they would close the tab's last pane** ([why](../../notes/runtime-nvim-decisions.md#bd-and-bw)). When the deletion would empty every window but the drawer, and the drawer is not current, the current window first shows the buffer Neovim would pick there, or a new empty one. Then Neovim's own command runs, so other windows close as Neovim closes them and a `wolf --wait` on the buffer still ends with `0`.

A target counts as deleted only with `!` or when unmodified, so a refused `:bd` of a modified buffer switches nothing. An error from Neovim's command echoes as its `E…` message, as E37 and E162 do.

**Tabpage navigation and creation chords map to `<Nop>`, and the typed `:tab*` commands expand to an empty command line, because Wolf owns all tabpage lifecycle.** `:tcd`, `:lcd` and `:cd` stay open on purpose: the whole-word abbreviations never catch them, and core's `Chdir` applies `:tcd`.

**`wolf_buffers` emits are coalesced through `vim.schedule`, and only `wolf_sync_buffers` emits synchronously** ([why](../../notes/runtime-nvim-decisions.md#buffer-emits)).

**A background `nvim_win_set_buf` does fire `BufEnter` and `BufWinEnter`**, with the target window temporarily current ([measurement](../../notes/runtime/nvim/init.lua.md#buffer-tracking-emits)), so the autocmd-driven current-file emit describes the background pane and `wolf_emit_current_file` is load-bearing after any background bind. `wolf_emit_previews` is hardening ([why](../../notes/runtime-nvim-decisions.md#background-binds)).

**`wolf_current_file` skips a notification identical to the last it sent** ([why](../../notes/runtime-nvim-decisions.md#current-file-notifications)).

**The Markdown cursor and dirty notifications go only to a [previewed](../../specs/init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent) buffer, and once when a preview of it opens** ([why](../../notes/runtime-nvim-decisions.md#markdown-notifications)).

**The cursor emit needs both buffer-entry events and the `win_gettype()` guard, and neither is redundant** ([why](../../notes/runtime-nvim-decisions.md#cursor-emit)).

**Naming a buffer treats an existing swap for the candidate name as a collision, at every naming call site**, since naming creates the swap at once, on a path where nvim has not armed `SwapExists` ([mechanism](../../notes/runtime/nvim/init.lua.md#swapfile-stays-on)). The check also keeps a fresh startup buffer from shadowing the Tier-1 reopen of a crashed `<cwd>/Untitled.md` ([why](../../notes/runtime-nvim-decisions.md#untitled-naming)).

## Limitations

- `:bunload`, the ranged or counted forms of `:bd` and `:bw` (`:3bd`, `:%bd`) and a scripted `bdelete` reach Neovim's own commands, which close the tab's last pane beside the drawer.
- A quit, close or split that another command runs, such as `vim.cmd`, `:execute`, `:global`, `:windo` or a `<Cmd>` map, reaches Neovim's own command: a split gets no pane, and a quit of the last window exits Neovim.
- The command history holds a routed line as `:WolfEx <line>`, which runs the same when recalled.
- `:q!` on a pane that is not the tab's last hides its buffer with the changes, where Neovim's own unloads it, so a later `:q!` on the last pane refuses on that buffer with E162.
- Other window-making commands, such as `:sball`, `<C-w>f` and `<C-w>^`, get no pane ([why](../../specs/architecture.md#split-panes--present-limitations)).
- The tabpage lockout is best-effort: obscure typed variants, user abbreviations of the `:tab*` commands and scripted `nvim_*` tabpage calls are not caught.
- A restart of a Neovim with several tabpages reopens every file in every tabpage, each with the correct focused file, since [the open-file mirror](../../specs/init-lua-contract.md#wolf_setup_open_fileschan) reports one global file set.
- Crash recovery of unsaved edits is best-effort. A SIGKILL or OOM skips Neovim's `preserve_exit`, so only edits synced to the swap before the kill are recoverable.
- A file whose full or resolved path is longer than `SWAP_NAME_MAX` has no swap, so its unsaved edits are not crash-recoverable and a startup `Untitled.md` there is not claimed against a sibling Neovim. A stale swap under a shared cut name is kept, so a forcing Save As onto a sibling with that cut name fails with E768 until the swap is removed by hand.
- Nothing reaps a stale swap file ([why](../../notes/runtime-nvim-decisions.md#stale-swaps)). Repeated crashes in one project therefore accumulate stale swaps, so a later launch may name its startup buffer `Untitled 3.md`, until the recovered buffers are opened and consume their swaps.
- Fenced-code injection depends on the two vendored trees resolving. A host with neither the bundle's siblings nor the devShell's exports still gets base markdown highlighting from the pinned Neovim, but no injections, and every fence outside the parsers Neovim ships renders plain in the preview.
- `nvim-treesitter-textobjects` ships bundled and inert: it is on `runtimepath` with no setup and no keymaps. It deliberately has no environment fallback ([why](../../notes/runtime-nvim-decisions.md#textobjects)).
- A spell language with no installed spell file, such as one a project's EditorConfig names, checks nothing until its file is downloaded. A declined language is not asked again until that tab's Neovim restarts.
- `:checktime` on focus regain depends on the front-end reporting focus through `WolfCore::set_ui_focus`. The macOS front-end reports each tab's; the GNOME one does not, so there the reload is driven by buffer entry and idle.
- `:saveas` of a buffer that has a swap, onto a name where a crashed session left a swap, shows that swap's `ATTENTION` text as a toast. It is never a prompt ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
- When two tabs hold unsaved edits to one file and both Neovims die, the relaunch never offers the second tab's `.swo`, since the dead-owner re-arm checks only the `.swp` name ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
