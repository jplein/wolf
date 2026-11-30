# The captive Neovim's options

Last verified at commit `0bd77c7a3a7ee654db59c3396a0a276b67701a86`.

Why `runtime/nvim/init.lua` sets EditorConfig, spell-file and backup options as it does, with the measurements behind each. The decisions themselves are in [the runtime README](../runtime/nvim/README.md#decisions).

## EditorConfig overrides

Neovim's EditorConfig plugin applies its properties from `BufNewFile`, `BufRead` and `BufFilePost`. On `:edit` its `BufRead` runs after filetype detection, so a project's `spelling_language` is set after the `WolfSpell` FileType callback. A new untitled buffer is named first, as `wolf_name_untitled` does, and its filetype set afterwards, so there the FileType callback runs last: it keeps `'spelllang'` when `b:editorconfig` holds `spelling_language`, or it would reset the project's language to `en`.

The same order is why the trim handler checks `'filetype'` inside its `BufWritePre` callback: at `BufFilePost` an untitled buffer's filetype is still empty. The handler lives in its own `WolfTrimWhitespace` augroup and clears only that group for the buffer. Upstream's `false` branch clears every `BufWritePre` of the `nvim.editorconfig` group for the buffer, `insert_final_newline`'s included, so a handler registered there would let one property's `false` cancel another property.

## Spell file downloads

Measured on Neovim 0.12.6 with core's UI options attached, and without a UI too, the first edit of a buffer whose EditorConfig names a language with no spell file fires `SpellFileMissing` inside the `nvim_exec_lua` request that ran `wolf_path_cmd`. The plugin's handler prompts right there, and the request gives no answer until the prompt closes.

The plugin asks again for every later buffer after a decline, because `lua/nvim/spellfile.lua` marks a language done only once a download is attempted. With Wolf's scheduled handler the request returns first, and the event fires again for the same buffer outside any request, which the once-per-language guard absorbs.

A `vim.schedule` callback does not run while a Lua `vim.rpcrequest` waits, so the deferred prompt never shows inside `wolf_rebuild_layout`'s barrier. Adding a `vim.wait` to init.lua would change that. `vim.g.loaded_spellfile_plugin` takes effect only from init.lua, because `-c` commands run after the plugin phase.

A language that is missing while Neovim is still starting is fetched at `VimEnter` by the plugin's own `get`, past every `SpellFileMissing` handler: the pinned binary holds `autocmd VimEnter * call v:lua.require'nvim.spellfile'.get('%s')|set spell`. Wolf's Neovim never takes that route, since core passes no `-c` and init.lua sets only `en` while it starts.

The plugin saves into `stdpath("data")/site/spell` and creates it when missing. Under `--clean` the runtimepath holds no `stdpath("data")/site`, so init.lua appends it and links its `spell` to `WOLF_SPELL_DIR`. A downloaded file there is found by `nvim_get_runtime_file`, checks words, and leaves `zg` on the global `'spellfile'` unchanged. After a download the plugin runs `setlocal spell!`, which leaves the window's `'spell'` off.

The download runs `curl` through `vim.net.request`. macOS has `/usr/bin/curl`, which Bazel's strict test `PATH` keeps, and the Linux dev shell carries `pkgs.curl`. A NixOS session has one from `environment.corePackages`, and the wolf-gnome package's wrapper sets no `PATH`, so a host without `curl` gets the toast.

## Write backups

Measured on Neovim 0.12.6 under `ulimit -f 64` with `SIGXFSZ` ignored, a 240 KB write over a small file fails with `E514`. With `'writebackup'` on and `'backupcopy'` `yes` the file keeps its text and inode, and the copy stays in `'backupdir'`. With `'writebackup'` off Neovim adds `WARNING: Original file may be lost or damaged`, and the file is truncated at the limit. With the buffer's swap on, the limit trips first in the swap file, `E297`, and the write never starts.

`'backupcopy'` `auto` gave a plain file a new inode. The default `'backupskip'` holds `$TMPDIR/*`, and a file there got no copy and was truncated. The pinned help says that default exists so that `crontab -e` works when a backup would be made by renaming the original file, which `yes` never does.

A successful write deletes its copy before `:write` returns, and `'backup'` on keeps it. Neovim creates a missing `'backupdir'` on the first write, and one it cannot create, such as a path under a file, fails the write with `E303`.
