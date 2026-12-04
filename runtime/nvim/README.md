# runtime/nvim

[`nvim.rs::spawn`](../../crates/wolf-core/src/nvim.rs) starts [`init.lua`](#initlua) as:

```
nvim --embed --clean -u <init.lua> -i NONE
```

with `NVIM_APPNAME=wolf`, the `XDG_*` dirs pinned under a private temp dir, `WOLF_SWAP_DIR`, `WOLF_SPELL_DIR` and `WOLF_BACKUP_DIR` always exported, and `WOLF_RUNTIME_USER_DIR` / `WOLF_PARSERS_USER_DIR` exported when the platform state dir resolves (see [`state.rs`](../../crates/wolf-core/src/README.md#staters) for the resolvers).

Which copy is loaded depends on the tree. The macOS app resolves a `WOLF_INIT_LUA` override first, then the bundled `Contents/Resources/init.lua`, then the in-repo `runtime/nvim/init.lua` (see [`TabCore.swift`](../../crates/wolf-macos/Sources/WolfMacOS/TabCore.swift)'s `initLuaPath`).

`init.lua` self-locates its own directory and conditionally loads sibling trees — `orlando/`, `lighthouse/`, `nvim-treesitter/`, `parsers/`, `nvim-treesitter-textobjects/` — which the `.app` bundle places alongside it under `Contents/Resources/`. The wolf-gnome package installs the `orlando/` and `lighthouse/` siblings beside it under `share/wolf/nvim/`. Those two blocks are strict no-ops wherever their sibling is absent, as in a checkout.

The two treesitter trees resolve sibling first and environment second. With no sibling, the nvim-treesitter tree comes from `WOLF_NVIM_TREESITTER_DIR` and the compiled grammars from `WOLF_PARSERS_DIR`, both exported by the Linux devShell — see [`build.md`](../../build.md), which owns the environment. Sibling first is what keeps a bundle self-contained: a developer with those variables exported who launches the `.app` must not have its Mach-O parsers silently replaced by the Linux-built tree, and a `dlopen` failure inside a `pcall` would be the only symptom. A resolved path that has since vanished falls through to nothing rather than being prepended.

Everything wolf-core reaches is a global on `_G`. Channel ids and arguments travel as Lua varargs to `nvim_exec_lua`, never interpolated into the code string.

## Files

#### `init.lua`

Purpose: the captive Neovim configuration wolf-core launches, loaded and resolved as above. The globals it defines are [the `_G.wolf_*` contract](../../specs/init-lua-contract.md).

## Decisions

**Swap files are on, and `-n` is deliberately absent from the launch line.** `-n` forces `updatecount = 0`, which disables swap writing and makes crash recovery of unsaved edits impossible ([architecture.md](../../specs/architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only) §8). Swaps live in `WOLF_SWAP_DIR`, a durable Wolf-owned per-project directory stable across respawns, so a fresh nvim can recover a crashed one's edits. The trailing `//` on `'directory'` makes nvim encode the full path into each swap name, so identical basenames in different directories do not collide, and it drops the default leading `.` entry that would put a `.swp` beside the user's file.

That encoding holds only while both the full path and its resolved path fit in `SWAP_NAME_MAX`: nvim cuts a longer name, and recovery searches for the uncut one and never finds it. Such a buffer gets `noswapfile` from the `WolfSwap` autocmds, and gets it back on a rename to a short path unless a swap already exists there ([mechanism](../../notes/runtime/nvim/init.lua.md#long-path-swaps)).

**`'shortmess'` carries `A`, so an existing swap raises no prompt and no notice**, as [§8](../../specs/application-state.md#8-one-neovim-per-tab) gives: a live owner's swap would otherwise stop a second Neovim at the E325 prompt, on the rename path too, or toast the `W325` notice of Neovim's default `SwapExists` handler. Under `A` Neovim takes the next swap name. `A` also skips `SwapExists`, so the `WolfSwap` `BufNew` autocmd drops it for one load whose `.swp` belongs to a dead owner ([mechanism](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).

**The `SwapExists` autocmd never lets the blocking E325 prompt show**: a dead owner's swap is recovered with `v:swapchoice = "r"` and then deleted, and any other is edited past with `"e"`. It fires only on the file-load path, where nvim arms the choice machinery, so the naming path is defended by name avoidance, below.

**A save copies the file into `WOLF_BACKUP_DIR` first, and keeps the copy only when the write fails.** With `'writebackup'` off, a write that stops partway leaves the file truncated. `'backup'` is off, so a write that succeeds deletes its copy. `'backupcopy'` is `yes`, so the file is overwritten in place, never renamed away, keeping its inode, hard links, extended attributes and the file watcher's view of it.

`'backupskip'` is empty, since its default skips `$TMPDIR` and exists for a renaming backup. `'backupdir'` never holds the default's `.`, which puts a `file~` beside the user's file, and its trailing `//` names each copy by its file's full path, so one global directory serves every project. Core creates it before launch, because one Neovim cannot create fails every save with `E303` ([measurements](../../notes/captive-nvim-options.md#write-backups)).

**Modelines are off, so a document sets no option.** With them on, prose such as `Some notes, ex: buy milk` in a file's first or last five lines reads as a modeline and raises `E518`, which refuses [`wolf_open_split_left`](../../specs/init-lua-contract.md#wolf_open_split_leftpath) and shows as a toast on an open or a restore. A real modeline could also turn the document's swap file off or make its buffer `nofile`.

**Neovim's built-in EditorConfig plugin stays on, and a project's `.editorconfig` applies each property as EditorConfig defines it, with two exceptions.** `trim_trailing_whitespace` spares Markdown, where two trailing spaces are a hard break: init.lua's handler reads the filetype at write time, since a new untitled buffer is named before its filetype is set. `spelling_language` wins over the `en` that `WolfSpell` sets ([mechanism](../../notes/captive-nvim-options.md#editorconfig-overrides)).

**`autoread` alone re-reads only on some triggers**, so the `WolfAutoRead` augroup drives `:checktime` on focus regain, buffer entry and idle. Focus regain is the `FocusGained` that `WolfCore::set_ui_focus(true)` fires, so a file one tab saves reloads in another when that tab gains focus.

**A colorscheme on `runtimepath` does nothing on its own**, unlike a plugin, so the lighthouse block both prepends its directory and runs `:colorscheme`.

**The vendored nvim-treesitter is a query provider and, when `WOLF_PARSERS_USER_DIR` resolves, an activated plugin.** The gate prepends its tree, so its queries rank ahead of Neovim's own, and the vendored grammars. With that durable directory, the block also sources `plugin/nvim-treesitter.lua`, which registers `:TSInstall`, passes the directory to `setup({ install_dir = … })`, and prepends it to `runtimepath` ahead of the bundled parsers, so a user-compiled parser shadows the bundled one for its language ([details](../../notes/runtime/nvim/init.lua.md#user-parser-activation)). `markdown` and `markdown_inline` ship with nvim and are not re-vendored.

**What the gate buys is injected fenced-language highlighting, not markdown highlighting.** Neovim starts treesitter on a markdown buffer with no gate at all, so `vim.treesitter.highlighter.active` cannot witness the gate, and only an injected child langtree for the fenced language can ([measurement](../../notes/runtime/nvim/init.lua.md#vendored-tree-resolution)).

**Spell checking is prose-only, from a `WolfSpell` FileType autocmd registered before `syntax on`.** Measured on the pinned nvim, one registered after `syntax on` never fires for a markdown startup file argument. Its pattern is `*`, setting `'spell'` off for every other filetype, because nvim's reset from the global value on a buffer switch turns spell on everywhere once anything sets `vim.o.spell`. `'spelllang'` defaults to `en`, the only `.spl` the pinned runtime ships.

The durable dictionary is the global `'spellfile'` at `WOLF_SPELL_DIR/en.utf-8.add` ([why global](../../notes/runtime/nvim/init.lua.md#spellfile-is-global)). Core creates that directory before launch, because nvim never creates an explicitly set spellfile's parent and `zg` would fail with E484 silently.

**A missing spell file is offered through Wolf's own `SpellFileMissing` handler, which replaces the spellfile plugin's.** Neovim raises the event inside the core call that enters a buffer whose language has no spell file, such as an open, a split or a restore, and can raise it again afterwards. The handler defers the download prompt until that call has returned, so a front-end blocked on a split or a restore can answer it, and asks once per language in each Neovim, because the plugin asks again after a decline. The prompt shows on the command line and takes an answer, on both platforms.

With no `curl` on `PATH` for the download, the handler toasts a warning instead of prompting, and the wolf-gnome package adds none of its own ([mechanism](../../notes/captive-nvim-options.md#spell-file-downloads)). After a download it puts back the `'spell'` the plugin's reload toggles off. The file lands in `WOLF_SPELL_DIR` through a `stdpath("data")/site/spell` link, since that data dir is private, and `stdpath("data")/site` on `'runtimepath'` is where Neovim finds it.

**`init_user.lua` loads last, and its errors warn instead of failing startup**, so a user setting overrides one that `init.lua` makes as it loads, and a broken user file costs a `:messages` warning rather than the editor. Two kinds of Wolf setting come later and win. The keys, abbreviations and commands the `wolf_setup_*` steps install once core has attached, such as the `<C-w>` window chords, replace a user mapping of the same key, and the options `init.lua`'s autocommands set per buffer, such as `'spell'`, override a user's global value.

A user file that never returns fails the tab's start once core's time limit elapses ([why](../../notes/wolf-core/threading.md#liveness-and-restart)). Core seeds it once into an empty directory and never rewrites it, as [`state.rs`](../../crates/wolf-core/src/README.md#staters) describes.

**A typed close reports no intent.** `<C-w>c`, `<C-w>q`, `<C-w><C-q>`, `:close`, `:hide` and `:wincmd q` or `c` run a guarded `nvim_win_close`, which refuses the tab's last pane, and report nothing: the shell observes `win_close`.

**Typed quit, close and split commands are routed by what Neovim parses them as, whatever their spelling.** A `CmdlineLeave` autocmd reads each finished `:` line after abbreviation, parses it one `|` segment at a time with `nvim_parse_cmd`, and from the first quit, close or split on rewrites it to `:WolfEx <rest>`. `:WolfEx` takes no `bar`, so the rest of the line reaches it whole. It skips the rest after an error, a failed or refused quit or close, an invalid count or a split that made no window.

Each alternative fails ([measurements](../../notes/captive-nvim-command-line.md#measurements)). An abbreviation matches one spelling, `QuitPre` cannot refuse a quit, and a `<CR>` map stops the remaining abbreviations from expanding. A `WinNew` reporter cannot refuse a quit either, and would fire for the windows Wolf already reports on its own paths. A split drops `:tab`, since Wolf owns tabpages, and a quit or close drops its modifiers, so `:confirm q` refuses as `:q` does rather than asking.

**The `:q` and `:qa` families close the tab as [§5](../../specs/command-lifecycle.md#5-invocation--drain) gives.** A failing write variant aborts the quit, as native `:wq` does, and echoes the write's error as an `ErrorMsg`, which shows as a toast: `:wqa` and `:xa` first run `:wall`, whose failure aborts. Normal-mode `ZZ` and `ZQ` map onto it too, because the native keys quit Neovim on a tab's last pane, a crash that ends every wait in the tab with `1` ([§6](../../specs/cli-and-file-open.md#6-waiting)).

Unforced, the tab closes only once [`wolf_refuse_unsaved`](../../specs/init-lua-contract.md#wolf_refuse_unsaved) finds nothing unsaved, hidden buffers included, because the tab's Neovim and all its buffers end when the tab closes. Forced, `:q!`, `:wq!` and `ZQ` pass over only their own window's buffer, as Vim's own `:q!` refuses on another modified buffer, and `:qa!` checks nothing.

**A typed split runs Neovim's own command, then reports the window it made**, so its file opens in the new pane, and `:new` and `:vnew` open an empty buffer. A split that made no window reports nothing.

**A quit that closes the tab ends the waits of every buffer of the tab before it notifies `close_tab`.** The front-end shuts the tab's core down on that command, which ends every wait still held with `1`, and the `0` must reach the command first ([mechanism](../../notes/runtime/nvim/init.lua.md#waits-end-before-the-tab-closes)).

**`:bd` and `:bw` are intercepted, because beside the drawer they would close the tab's last pane.** Neovim keeps a window showing the deleted buffer only when it is the tabpage's last non-floating window, which the drawer stops a pane from being. When the deletion would empty every window but the drawer, and the drawer is not current, `do_bdelete` first shows in the current window the buffer Neovim would pick there (`bdelete_replacement`, a port of Neovim 0.12's `do_buffer_ext`) or a new empty one. Then Neovim's own command runs, so other windows close as Neovim closes them and a `wolf --wait` on the buffer still ends with `0`.

A target counts as deleted only with `!` or when unmodified, so a refused `:bd` of a modified buffer switches nothing. An error from Neovim's command echoes as its `E…` message, as E37 and E162 do, since a Lua user command would print a traceback. A `:cq` in a waited window deletes through the same helper.

**Tabpage navigation and creation chords map to `<Nop>`, and the typed `:tab*` commands expand to an empty command line, because Wolf owns all tabpage lifecycle**: a typed `:tabnew` or `:tabclose` would create or close a tabpage under the front-end. `:tcd`, `:lcd` and `:cd` stay open on purpose: the whole-word abbreviations never catch them, and core's `Chdir` applies `:tcd`.

**`wolf_buffers` emits are coalesced through `vim.schedule`, and only `wolf_sync_buffers` emits synchronously.** Core's history fold pushes on every observed change, so an intermediate wrong emit persists even if a later emit is correct ([examples](../../notes/runtime/nvim/init.lua.md#buffer-tracking-emits)).

**A background `nvim_win_set_buf` does fire `BufEnter` and `BufWinEnter`**, with the target window temporarily current ([measurement](../../notes/runtime/nvim/init.lua.md#buffer-tracking-emits)), so the autocmd-driven current-file emit describes the background pane and `wolf_emit_current_file` is load-bearing after any background bind. `wolf_emit_previews` is hardening: its `nvim_list_wins()` sweep reads no current window, and the re-emit only makes the update independent of autocmd ordering.

**`wolf_current_file` skips a notification identical to the last it sent.** One `:edit` of an unloaded file fires three of its events with the same state, and of a loaded one two, each a notification core must decode and compare with what it holds. The skip stays exact because core applies notifications in order and a restart starts both sides over.

**The Markdown cursor and dirty notifications go only to a [previewed](../../specs/init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent) buffer, and once when a preview of it opens.** Nothing but a preview reads them, and each would cost core a write lock and a wake per keystroke. The browser preview's pin counts, because its `tick` route reads `markdown_ticks`. The opening sends so that a preview starts from the current tick and cursor, not ones that went stale while nothing was sent.

**The cursor emit needs both buffer-entry events and the `win_gettype()` guard, and neither is redundant.** Without `BufEnter` and `BufWinEnter`, a switch to a previewed buffer that keeps the window's cursor coordinates reports nothing, since it fires no `CursorMoved`. Without the guard, a `bufload()` of a previewed, unloaded source fires both inside nvim's synthetic autocmd window and reports a fabricated line 1, where a background-loaded source must keep the `line == 0` unknown sentinel.

**Naming a buffer treats an existing swap for the candidate name as a collision, at every naming call site.** Naming creates the swap at once, on a path where nvim has not armed `SwapExists`, so beside a stale swap the new one lands on a `.swo`, which no later session offers ([mechanism](../../notes/runtime/nvim/init.lua.md#swapfile-stays-on)). Yielding `Untitled 2.md` also keeps a fresh startup buffer from shadowing the Tier-1 reopen of the crashed `<cwd>/Untitled.md`, which would lose its unsaved edits. In session a live buffer's own swap already collides by name, so only a dead nvim's leftovers add anything.

## Limitations

- `:bunload`, the ranged or counted forms of `:bd` and `:bw` (`:3bd`, `:%bd`) and a scripted `bdelete` reach Neovim's own commands, which close the tab's last pane beside the drawer.
- A quit, close or split that another command runs, such as `vim.cmd`, `:execute`, `:global`, `:windo` or a `<Cmd>` map, reaches Neovim's own command: a split gets no pane, and a quit of the last window exits Neovim.
- The command history holds a routed line as `:WolfEx <line>`, which runs the same when recalled.
- `:q!` on a pane that is not the tab's last hides its buffer with the changes, where Neovim's own unloads it, so a later `:q!` on the last pane refuses on that buffer with E162.
- Other window-making commands, such as `:sball`, `<C-w>f` and `<C-w>^`, get no pane ([why](../../specs/architecture.md#split-panes--present-limitations)).
- The tabpage lockout is best-effort: obscure typed variants, user abbreviations of the `:tab*` commands and scripted `nvim_*` tabpage calls are not caught.
- The open-file mirror reports one global file set, attached to every tabpage triple, and only `active_path` is per-tabpage. A restart of a Neovim with several tabpages therefore reopens every file in every tabpage, each with the correct focused file.
- Crash recovery of unsaved edits is best-effort. A SIGKILL or OOM skips Neovim's `preserve_exit`, so only edits synced to the swap before the kill are recoverable.
- A file whose full or resolved path is longer than `SWAP_NAME_MAX` has no swap, so its unsaved edits are not crash-recoverable and a startup `Untitled.md` there is not claimed against a sibling Neovim. A stale swap under a shared cut name is kept, so a forcing Save As onto a sibling with that cut name fails with E768 until the swap is removed by hand.
- Nothing reaps a stale swap file, because a wrong staleness predicate would silently delete the only copy of someone's unsaved edits; the one delete is the `SwapExists` recover branch's, after the contents are in a buffer. Repeated crashes in one project therefore accumulate stale swaps, so a later launch may name its startup buffer `Untitled 3.md`, until the recovered buffers are opened and consume their swaps.
- Fenced-code injection depends on the two vendored trees resolving. A host with neither the bundle's siblings nor the devShell's exports still gets base markdown highlighting from the pinned Neovim, but no injections, and every fence outside the seven parsers Neovim ships renders plain in the preview.
- `nvim-treesitter-textobjects` ships bundled and inert: it is on `runtimepath` with no setup and no keymaps. It deliberately has no environment fallback: nothing off the bundle produces such a tree, and, the tree being inert, no test could tell a fallback from its absence.
- A spell language with no installed spell file, such as one a project's EditorConfig names, checks nothing until its file is downloaded. A declined language is not asked again until that tab's Neovim restarts.
- A Markdown LSP and a formatter are not wired.
- `:checktime` on focus regain depends on the front-end reporting focus through `WolfCore::set_ui_focus`. The macOS front-end reports each tab's; the GNOME one does not, so there the reload is driven by buffer entry and idle.
- `:saveas` of a buffer that has a swap, onto a name where a crashed session left a swap, shows that swap's `ATTENTION` text as a toast. It is never a prompt ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
- When two tabs hold unsaved edits to one file and both Neovims die, the relaunch never offers the second tab's `.swo`, since the dead-owner re-arm checks only the `.swp` name ([why](../../notes/runtime/nvim/init.lua.md#dead-owner-re-arm)).
