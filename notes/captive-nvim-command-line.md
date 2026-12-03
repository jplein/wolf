# The captive Neovim's command-line routing

Last verified at commit `54f33bf594347dfa92307855fa0b94fc6d6ea8ef`.

Why `runtime/nvim/init.lua` routes typed quit, close and split commands through a `CmdlineLeave` rewrite to `:WolfEx`, with the measurements behind it. The decisions themselves are in [the runtime README](../runtime/nvim/README.md#decisions).

## Measurements

Measured on the pinned Neovim 0.12.6, headless and `--clean`, these decide the router over its alternatives:

- `QuitPre` cannot refuse a quit. With a `QuitPre` autocmd that raises a Lua error or `throw`s, a following `:q` or `:q!` still exits Neovim: `before_quit_autocmds` bails out only when the autocmd closed the window.
- A cmdline `<CR>` map stops every abbreviation from expanding on Enter, a callback map feeding `<CR>` included: the abbreviated word reaches Neovim as typed and fails with `E492`. Such a map would break `:bd`, `:terminal` and the tab lockout.
- `CmdlineLeave` sees the line after abbreviation, and `setcmdline()` there rewrites what runs. `v:event.cmdtype` is `:` for a typed line and `=` for a `<C-r>=` line, and `v:event.abort` is `true` after `<Esc>`. `histget(':', -1)` reads the rewritten line.
- It fires for `:` lines from a non-`<Cmd>` map, from `:normal` and from core's `nvim_input`.
- `nvim_parse_cmd` leaves a `|` after `:wincmd`'s argument inside the argument: `wincmd c | e other.md` parses with `args = { "c | e other.md" }` and an empty `nextcmd`, while Neovim's own `:wincmd` runs what follows the `|`. That is why `init.lua`'s `parse_segment` splits it.
- Neovim's own `<C-w><C-q>`, and Visual `v<C-w>q`, on the only window exit Neovim, and `<C-w>n`, `<C-w><C-n>` and `v<C-w>v` split natively. An `x`-mode Lua-callback map that splits leaves its new window in Visual mode, which is why Visual `<C-w>` is a remap to `<Esc><C-w>`.

Neovim's own quit of the only window beside a hidden modified buffer echoes `E162` naming that buffer, makes it current and unloads the old current one, and keeps running. `:q!` does the same with both modified, discarding the current buffer's changes. So Vim's own `:q!` refuses on another modified buffer, which is the rule Wolf's forced `:q` follows, except that Wolf's refusal switches no buffer and discards nothing.
