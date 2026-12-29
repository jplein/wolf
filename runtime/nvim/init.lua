-- Wolf's captive Neovim config. Contract: specs/init-lua-contract.md.
-- Decisions: runtime/nvim/README.md.

local opt = vim.opt

-- 'directory', 'backupdir' and 'spellfile' are comma-separated lists: a raw comma splits the value.
-- Spaces need no escaping; the parentheses drop gsub's second return value.
local function escape_option_path(p)
	return (p:gsub(",", "\\,"))
end

-- Swaps: see runtime/nvim/README.md#decisions. Escape the path first, then append
-- "//": it is nvim's full-path marker, not part of the path, and must stay unescaped.
opt.swapfile = true
local swap_dir = vim.env.WOLF_SWAP_DIR
if swap_dir ~= nil and swap_dir ~= "" then
	opt.directory = escape_option_path(swap_dir) .. "//"
end

-- Two Neovims often hold one file: a live owner's swap must raise no E325 prompt or W325 notice.
opt.shortmess:append("A")

local swap_group = vim.api.nvim_create_augroup("WolfSwap", { clear = true })

-- Defined with the anonymous-buffer naming below.
local untitled_swap_file

-- Neovim's BASENAMELEN: a "//" swap name is cut to this many bytes, and recovery never finds it.
-- See notes/runtime/nvim/init.lua.md#long-path-swaps
local SWAP_NAME_MAX = 250

-- The encoded name is as long as the full path; resolve() too, since nvim names by the real path.
local function swap_name_truncates(name)
	if type(name) ~= "string" or name == "" or name:match("^%a[%w+.-]*://") then
		return false
	end
	local full = vim.fn.fnamemodify(name, ":p")
	local real = vim.fn.resolve(full)
	return math.max(#full, #real) > SWAP_NAME_MAX
end

-- The marker records that Wolf, not the user, turned swap off, so a rename may turn it back on.
local function disable_long_path_swap(buf)
	if vim.bo[buf].swapfile then
		vim.bo[buf].swapfile = false
		vim.b[buf].wolf_long_path_noswap = true
	end
end

-- Whether the process that wrote a swap is gone, so its edits may be recovered.
local function swap_owner_dead(swapname)
	local uv = vim.uv or vim.loop
	local info = vim.fn.swapinfo(swapname)
	if type(info) ~= "table" or info.error ~= nil then
		-- Unreadable / malformed swap: treat as a stale (dead) owner.
		return true
	elseif type(info.host) == "string" and info.host ~= "" and info.host ~= vim.fn.hostname() then
		-- Written on another machine: we cannot probe that pid -> uncertain -> edit.
		return false
	elseif type(info.pid) == "number" and info.pid > 0 then
		-- Existence probe: signal 0 succeeds iff the process is alive; ESRCH (or
		-- any failure) means the owner is gone (dead).
		local ok = uv.kill(info.pid, 0)
		return not (ok == 0 or ok == true)
	end
	-- No usable owner pid: treat as dead.
	return true
end

-- Set while the re-arm below has A out of 'shortmess', so only that drop is ever put back.
local swap_exists_armed = false

local function disarm_swap_exists()
	if swap_exists_armed then
		swap_exists_armed = false
		opt.shortmess:append("A")
	end
end

-- 'shortmess' A also skips SwapExists, so drop it for one load that meets a dead owner's swap.
-- See notes/runtime/nvim/init.lua.md#dead-owner-re-arm
local function rearm_swap_exists(name)
	if name == "" or name:match("^%a[%w+.-]*://") then
		return
	end
	local full = vim.fn.fnamemodify(name, ":p")
	for _, path in ipairs({ full, vim.fn.resolve(full) }) do
		local swapname = untitled_swap_file(path)
		if swapname ~= nil and vim.fn.filereadable(swapname) == 1 and swap_owner_dead(swapname) then
			opt.shortmess:remove("A")
			swap_exists_armed = true
			vim.schedule(disarm_swap_exists)
			return
		end
	end
end

-- BufNew is the only per-buffer event before nvim names the swap at load.
vim.api.nvim_create_autocmd("BufNew", {
	group = swap_group,
	pattern = "*",
	callback = function(args)
		local name = vim.api.nvim_buf_get_name(args.buf)
		if swap_name_truncates(name) then
			disable_long_path_swap(args.buf)
		else
			rearm_swap_exists(name)
		end
	end,
})

-- Backstop: :bdelete resets buffer options to the global ones, so a later :edit loads with swap on.
vim.api.nvim_create_autocmd({ "BufReadPost", "BufNewFile" }, {
	group = swap_group,
	pattern = "*",
	callback = function(args)
		if swap_name_truncates(vim.api.nvim_buf_get_name(args.buf)) then
			disable_long_path_swap(args.buf)
		end
	end,
})

-- After a rename. A rename onto a short path restores swap, unless a stale swap there would push
-- it onto a .swo. Idempotent, so a direct call may also run the BufFilePost one.
local function sync_long_path_swap(buf)
	-- A rename is no load: undo a BufNew re-arm for the new name, which :saveas fires first.
	disarm_swap_exists()
	local name = vim.api.nvim_buf_get_name(buf)
	if swap_name_truncates(name) then
		disable_long_path_swap(buf)
	elseif vim.b[buf].wolf_long_path_noswap then
		if not _G.wolf_untitled_swap_exists(vim.fn.fnamemodify(name, ":p")) then
			vim.bo[buf].swapfile = true
			vim.b[buf].wolf_long_path_noswap = nil
		end
	end
end

vim.api.nvim_create_autocmd("BufFilePost", {
	group = swap_group,
	pattern = "*",
	callback = function(args)
		sync_long_path_swap(args.buf)
	end,
})

-- Never let SwapExists raise E325: a dead owner gets "r" (recover, then delete the swap), else "e".
-- Fires only on the file-load path (neovim/neovim#23145), and only when the BufNew re-arm let it.
vim.api.nvim_create_autocmd("SwapExists", {
	group = swap_group,
	pattern = "*",
	callback = function(args)
		disarm_swap_exists()
		-- A cut-name swap can never be recovered; keep it on disk rather than schedule its delete.
		if swap_name_truncates(args.match) then
			vim.v.swapchoice = "e"
			return
		end
		local swapname = vim.v.swapname
		if swap_owner_dead(swapname) then
			vim.v.swapchoice = "r"
			-- Delete the consumed swap AFTER recovery completes (post-SwapExists).
			vim.schedule(function()
				pcall(vim.fn.delete, swapname)
			end)
		else
			vim.v.swapchoice = "e"
		end
	end,
})

-- Reload files changed outside the editor; :checktime never clobbers a modified buffer.
-- pcall + silent! so placeholder and preview buffers can neither raise nor pollute the grid.
opt.autoread = true
local autoread_group = vim.api.nvim_create_augroup("WolfAutoRead", { clear = true })
vim.api.nvim_create_autocmd({ "FocusGained", "BufEnter", "CursorHold", "CursorHoldI" }, {
	group = autoread_group,
	pattern = "*",
	callback = function()
		pcall(vim.cmd, "silent! checktime")
	end,
})

-- Each buffer's use stamp, greater than every one before it, orders the buffer picker.
-- See specs/init-lua-contract.md#the-use-stamp.
local last_use = 0
local function stamp_use(buf)
	last_use = last_use + 1
	vim.b[buf].wolf_last_use = last_use
end
local use_group = vim.api.nvim_create_augroup("WolfUseStamp", { clear = true })
-- Not in the autocmd window bufload() shows a buffer in, where Neovim stamps no lastused.
vim.api.nvim_create_autocmd("BufWinEnter", {
	group = use_group,
	callback = function(ev)
		if vim.fn.win_gettype() ~= "autocmd" then
			stamp_use(ev.buf)
		end
	end,
})
-- Neovim's Normal-mode redraw, which follows SafeState, stamps the current buffer's lastused.
vim.api.nvim_create_autocmd("SafeState", {
	group = use_group,
	callback = function()
		if vim.api.nvim_get_mode().mode:find("^[nvVsS\22\19]") then
			stamp_use(vim.api.nvim_get_current_buf())
		end
	end,
})

opt.shadafile = "NONE"
opt.undofile = false

-- A failed write restores the file from its copy in WOLF_BACKUP_DIR; see the backup entry in
-- runtime/nvim/README.md#decisions. The trailing "//" names each copy by the file's full path.
opt.writebackup = true
opt.backup = false
opt.backupcopy = "yes"
opt.backupskip = ""
local backup_dir = vim.env.WOLF_BACKUP_DIR
if backup_dir ~= nil and backup_dir ~= "" then
	opt.backupdir = escape_option_path(backup_dir) .. "//"
end

-- A document's modelines set no option; see runtime/nvim/README.md#decisions.
opt.modeline = false

-- Suppress the intro message so it does not pollute the initial grid.
opt.shortmess:append("I")

-- True-color so hl_attr_define / default_colors_set carry RGB values that the
-- front-ends paint directly.
opt.termguicolors = true

-- Deterministic, chrome-free grid: the front-end draws its own chrome.
opt.number = false
opt.signcolumn = "no"
opt.ruler = false
opt.showcmd = false
opt.laststatus = 0
-- The default 1 draws an unpainted tabline once a second tabpage exists, stealing a grid row
-- (80x24 -> 80x23) and staling WinInfo start_row. Both front-ends draw their own tab chrome.
opt.showtabline = 0

-- Forward mouse to Neovim; the front-end translates OS mouse events to input.
opt.mouse = "a"

-- Vertical popupmenu_show completion, so the ext_popupmenu popup anchors above the command line
-- (ext_messages implies ext_cmdline and cmdheight=0).
opt.wildoptions:append("pum")

-- Soft-wrap prose at word boundaries (breakat). Rendering tests keep asserted content within the
-- grid width, so wrapping does not move their columns.
opt.wrap = true
opt.linebreak = true

-- Scroll wrapped lines by screen line, so wheel / <C-e> / <C-d> never skip a wrapped fragment.
opt.smoothscroll = true

-- Treat opened files as markdown by default (Wolf is a Markdown editor).
vim.filetype.add({ extension = { md = "markdown" } })

-- Register before syntax on, or a markdown startup file never fires it; see the spell entry in
-- runtime/nvim/README.md#decisions. SPELL_LANG also names the spellfile below, which must match it.
local SPELL_LANG = "en"
local spell_prose = { markdown = true, text = true, gitcommit = true }
local spell_group = vim.api.nvim_create_augroup("WolfSpell", { clear = true })
vim.api.nvim_create_autocmd("FileType", {
	group = spell_group,
	pattern = "*",
	callback = function(args)
		local prose = spell_prose[args.match] == true
		vim.opt_local.spell = prose
		if prose then
			-- A project's EditorConfig spelling_language wins; naming a new buffer applies it before this.
			local editorconfig = vim.b[args.buf].editorconfig
			if type(editorconfig) ~= "table" or editorconfig.spelling_language == nil then
				vim.opt_local.spelllang = SPELL_LANG
			end
		end
	end,
})

-- Global and set once: a new FileType autocmd would miss markdown startup files (syntax on order).
-- See notes/runtime/nvim/init.lua.md#spellfile-is-global.
local spell_dir = vim.env.WOLF_SPELL_DIR
if spell_dir ~= nil and spell_dir ~= "" then
	opt.spellfile = escape_option_path(spell_dir) .. "/" .. SPELL_LANG .. ".utf-8.add"
	-- Neovim's spell-file download lands in stdpath("data")/site/spell, private here: link it to
	-- WOLF_SPELL_DIR, and put site on 'runtimepath', where Neovim finds spell files.
	local site = vim.fn.stdpath("data") .. "/site"
	if vim.uv.fs_lstat(site .. "/spell") == nil then
		vim.fn.mkdir(site, "p")
		vim.uv.fs_symlink(spell_dir, site .. "/spell")
	end
	opt.runtimepath:append(site)
end

-- Neovim's spellfile download, behind a check for the curl it runs, putting back the 'spell'
-- that the plugin's reload toggles off. See the spell entry in runtime/nvim/README.md#decisions.
local function ask_spell_download(lang)
	if vim.fn.executable("curl") == 0 then
		vim.notify(
			("No spell file for %s, and no curl on PATH to download one"):format(lang),
			vim.log.levels.WARN
		)
		return
	end
	local spell = vim.wo.spell
	require("nvim.spellfile").get(lang)
	vim.opt_local.spell = spell
end

-- Stands in for the plugin's handler, which prompts inside the core call that set the language,
-- where a front-end blocked on that call cannot answer. Scheduled, it prompts afterwards.
vim.g.loaded_spellfile_plugin = true
local spell_asked = {}
vim.api.nvim_create_autocmd("SpellFileMissing", {
	group = spell_group,
	pattern = "*",
	callback = function(args)
		local lang = args.match
		if spell_asked[lang] then
			return
		end
		spell_asked[lang] = true
		vim.schedule(function()
			ask_spell_download(lang)
		end)
	end,
})

-- EditorConfig's trim_trailing_whitespace, except on Markdown, where two trailing spaces are a
-- hard break. Read at write time: wolf_name_untitled sets markdown after EditorConfig applies.
local trim_group = vim.api.nvim_create_augroup("WolfTrimWhitespace", { clear = true })
require("editorconfig").properties.trim_trailing_whitespace = function(bufnr, val)
	assert(val == "true" or val == "false", 'trim_trailing_whitespace must be either "true" or "false"')
	vim.api.nvim_clear_autocmds({ group = trim_group, buffer = bufnr })
	if val == "true" then
		vim.api.nvim_create_autocmd("BufWritePre", {
			group = trim_group,
			buffer = bufnr,
			callback = function(args)
				if vim.bo[args.buf].filetype ~= "markdown" then
					local view = vim.fn.winsaveview()
					vim.cmd("silent! undojoin")
					vim.cmd("silent keepjumps keeppatterns %s/\\s\\+$//e")
					vim.fn.winrestview(view)
				end
			end,
		})
	end
end

-- The highlight source for buffers treesitter does not attach to. Not markdown's: nvim starts
-- treesitter on markdown itself, gate or no gate; see runtime/nvim/README.md#decisions.
vim.cmd("syntax on")

-- Vendored orlando: a sibling in the bundle and the package, absent from a checkout. Sourced so
-- it is defined during init; its vim.g.loaded_orlando guard makes the later plugin phase a no-op.
local this_file = debug.getinfo(1, "S").source:sub(2) -- strip the leading '@'
local this_dir = vim.fn.fnamemodify(this_file, ":p:h")
local orlando_dir = this_dir .. "/orlando"
local uv = vim.uv or vim.loop -- vim.uv since Neovim 0.10; vim.loop fallback
if uv and uv.fs_stat(orlando_dir) then
	vim.opt.runtimepath:prepend(orlando_dir)
	vim.cmd.runtime("plugin/orlando.lua")
end

-- Vendored lighthouse: a bundle and package sibling. Must follow syntax on (the last highlight
-- writer wins); background is set first and is only a fallback until the front-end pushes its own.
local lighthouse_dir = this_dir .. "/lighthouse"
if uv and uv.fs_stat(lighthouse_dir) then
	vim.opt.runtimepath:prepend(lighthouse_dir)
	vim.o.background = "dark"
	vim.cmd.colorscheme("lighthouse")
end

-- Vendored treesitter trees resolve sibling first, then environment. Do not reorder; see
-- runtime/nvim/README.md and notes/runtime/nvim/init.lua.md#vendored-tree-resolution.
local function resolve_vendored_dir(sibling, env_name)
	if uv and uv.fs_stat(sibling) then
		return sibling
	end
	local from_env = vim.env[env_name]
	if from_env ~= nil and from_env ~= "" and uv and uv.fs_stat(from_env) then
		return from_env
	end
	return nil
end

local nvim_treesitter_dir =
	resolve_vendored_dir(this_dir .. "/nvim-treesitter", "WOLF_NVIM_TREESITTER_DIR")
if nvim_treesitter_dir then
	vim.opt.runtimepath:prepend(nvim_treesitter_dir)
	local parsers_dir = resolve_vendored_dir(this_dir .. "/parsers", "WOLF_PARSERS_DIR")
	if parsers_dir then
		vim.opt.runtimepath:prepend(parsers_dir)
	end
	-- Bare sibling probe, no environment fallback: see runtime/nvim/README.md#limitations.
	local textobjects_dir = this_dir .. "/nvim-treesitter-textobjects"
	if uv.fs_stat(textobjects_dir) then
		vim.opt.runtimepath:prepend(textobjects_dir)
	end

	-- Inside the gate: require needs the vendored lua/ on rtp. setup() must precede the prepend.
	-- See notes/runtime/nvim/init.lua.md#user-parser-activation.
	local parsers_user_dir = vim.env.WOLF_PARSERS_USER_DIR
	if parsers_user_dir ~= nil and parsers_user_dir ~= "" and uv.fs_stat(parsers_user_dir) then
		vim.cmd.runtime("plugin/nvim-treesitter.lua")
		pcall(function()
			require("nvim-treesitter").setup({ install_dir = parsers_user_dir })
		end)
		vim.opt.runtimepath:prepend(parsers_user_dir)
	end

	-- Start treesitter on a buffer, tolerating a query-loader incompatibility: a
	-- pcall failure leaves `syntax on` as the highlight source instead of raising.
	local function wolf_treesitter_start(buf)
		pcall(vim.treesitter.start, buf)
	end

	-- FileType=markdown autocmd: lights every markdown buffer as it is opened
	-- (`:e doc.md`), routing fenced blocks via the injections query on rtp.
	local group = vim.api.nvim_create_augroup("WolfTreesitter", { clear = true })
	vim.api.nvim_create_autocmd("FileType", {
		group = group,
		pattern = "markdown",
		callback = function(args)
			wolf_treesitter_start(args.buf)
		end,
	})

	-- Emit-once for any markdown buffer already loaded before the autocmd existed.
	for _, buf in ipairs(vim.api.nvim_list_bufs()) do
		if vim.api.nvim_buf_is_loaded(buf) and vim.bo[buf].filetype == "markdown" then
			wolf_treesitter_start(buf)
		end
	end
end

-- See specs/init-lua-contract.md#wolf_setup_current_file_trackingchan.
function _G.wolf_setup_current_file_tracking(chan)
	local group = vim.api.nvim_create_augroup("WolfCurrentFile", { clear = true })
	-- One :edit fires several of the events below with the same state; only a change is sent.
	-- See runtime/nvim/README.md#decisions.
	local last = {}
	local function send(path, filetype, is_preview, full_width)
		if path == last[1] and filetype == last[2] and is_preview == last[3] and full_width == last[4] then
			return
		end
		last = { path, filetype, is_preview, full_width }
		vim.rpcnotify(chan, "wolf_current_file", path, filetype, is_preview, full_width)
	end
	local function emit()
		local buf = vim.api.nvim_get_current_buf()
		if vim.b[buf].wolf_preview_source ~= nil then
			-- A preview scratch reports the SOURCE buffer's full-width flag (4th arg)
			-- so the View-menu checkmark matches the document.
			local source_bufnr = vim.b[buf].wolf_preview_source_bufnr
			local full_width = false
			if source_bufnr ~= nil and vim.api.nvim_buf_is_valid(source_bufnr) then
				full_width = vim.b[source_bufnr].wolf_full_width == true
			end
			send("", "", true, full_width)
		else
			send(vim.fn.expand("%:p"), vim.bo.filetype, false, vim.b[buf].wolf_full_width == true)
		end
	end
	-- Exposed so a background bind, whose autocmd emit describes the wrong pane, can re-assert it.
	_G.wolf_emit_current_file = emit
	vim.api.nvim_create_autocmd({ "BufEnter", "BufWinEnter", "BufFilePost", "FileType" }, {
		group = group,
		callback = emit,
	})
	-- Initial emit so the startup buffer is reflected without a buffer switch.
	emit()
end

-- The windows of the panes that edit in place, as a set; core replaces it whole.
-- See specs/edit-in-place.md#which-windows-edit-in-place.
local in_place_wins = {}
-- The local 'scrolloff' each listed window had before the list held it at 0, -1 for none.
local own_scrolloff = {}
-- Each listed window's latest page view and its running counts of the remapped scroll commands.
-- See specs/edit-in-place.md#vims-scroll-commands
local page_views = {}
local page_scrolls = {}
-- Each listed window's count of clicks on its page's rendered text, with the last one's top.
-- See specs/edit-in-place.md#clicks
local page_clicks = {}
-- Each listed window's count of search lines that ended, with the last one's row.
-- See specs/page-search.md#a-search-command-line
local page_lands = {}
-- The search line that holds a window from a / or ? line's opening or a : line's turn, or nil.
-- See specs/page-search.md#a-search-command-line
local search_line = nil

function _G.wolf_set_in_place(wins)
	local set = {}
	for _, win in ipairs(wins or {}) do
		set[win] = true
	end
	for win in pairs(in_place_wins) do
		if not set[win] then
			page_views[win] = nil
			page_scrolls[win] = nil
			page_clicks[win] = nil
			page_lands[win] = nil
			if search_line ~= nil and search_line.win == win then
				search_line = nil
			end
		end
	end
	-- Each write fires the OptionSet handler, which records a window own_scrolloff holds: so a
	-- window is out of own_scrolloff while its value is written.
	for win, scrolloff in pairs(own_scrolloff) do
		if not set[win] then
			own_scrolloff[win] = nil
			if vim.api.nvim_win_is_valid(win) then
				vim.wo[win][0].scrolloff = scrolloff
			end
		end
	end
	-- A nonzero scrolloff moves the top line off the active range after a jump.
	for win in pairs(set) do
		if own_scrolloff[win] == nil and vim.api.nvim_win_is_valid(win) then
			local own = vim.wo[win][0].scrolloff
			vim.wo[win][0].scrolloff = 0
			own_scrolloff[win] = own
		end
	end
	in_place_wins = set
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
end

-- The buffers a page shows, those an in-place window shows and the scratches a window shows: a
-- named Markdown buffer in place is in the first two, a source a scratch previews in the first.
local function sweep()
	local sources = {}
	local in_place = {}
	local scratches = {}
	for _, win in ipairs(vim.api.nvim_list_wins()) do
		local buf = vim.api.nvim_win_get_buf(win)
		local src = vim.b[buf].wolf_preview_source
		local source_bufnr = vim.b[buf].wolf_preview_source_bufnr
		if src ~= nil and src ~= "" and source_bufnr ~= nil and vim.api.nvim_buf_is_valid(source_bufnr) then
			sources[source_bufnr] = true
			scratches[buf] = true
		elseif
			in_place_wins[win]
			and src == nil
			and vim.api.nvim_buf_get_name(buf) ~= ""
			and vim.bo[buf].filetype == "markdown"
		then
			sources[buf] = true
			in_place[buf] = true
		end
	end
	return sources, in_place, scratches
end

-- One extmark per unit of the table each buffer last took.
-- See specs/edit-in-place.md#the-unit-marks
local units_ns = vim.api.nvim_create_namespace("wolf_units")
-- Per buffer, the table its marks came from: its tick, and each mark's unit lines by mark id.
local unit_tables = {}
-- The buffers the last window scan found in place, the only ones that take a table.
local in_place_bufs = {}
-- The preview scratches the last window scan found a window showing, which take their matches.
local scratch_bufs = {}

local function clear_units(buf)
	if vim.api.nvim_buf_is_valid(buf) then
		vim.api.nvim_buf_clear_namespace(buf, units_ns, 0, -1)
	end
	unit_tables[buf] = nil
end

-- At most this many of a buffer's search matches are sent, those on the lines nearest the cursor.
-- See specs/page-search.md#search-matches
local MATCH_LIMIT = 5000
-- The lines each round of the scan reads on either side of the lines it has read.
local MATCH_ROUND = 256
-- Per buffer, what the last matches it sent were found from, as match_key gives it.
local matches_sent = {}
-- The / or ? line held at its cmdlevel, the pattern last read in it, and the buffers whose list
-- sent while it was held reached MATCH_LIMIT. See specs/page-search.md#a-typed-pattern
local typed_line = nil

-- What `buf`'s matches are found from: the pattern, the options that decide case and the
-- changedtick while Neovim highlights matches, and nothing while it highlights none.
local function match_key(buf)
	local pattern = nil
	if typed_line ~= nil and vim.o.incsearch and vim.o.hlsearch then
		pattern = typed_line.pattern
	end
	if pattern == nil then
		pattern = vim.fn.getreg("/")
		if not vim.o.hlsearch or vim.v.hlsearch ~= 1 then
			return {}
		end
	end
	if pattern == "" then
		return {}
	end
	return { pattern, vim.o.ignorecase, vim.o.smartcase, vim.api.nvim_buf_get_changedtick(buf) }
end

-- Whether `pattern` holds an upper-case letter as 'smartcase' reads it: a port of Neovim's
-- pat_has_uppercase(), its magicness the last of \v, \m, \M and \V the pattern holds.
local function has_upper(pattern)
	local very_magic = false
	for flag in pattern:gmatch("\\([vmMV])") do
		very_magic = flag == "v"
	end
	local i, last = 1, #pattern
	while i <= last do
		local c = pattern:sub(i, i)
		local width = vim.str_utf_end(pattern, i) + 1
		if width > 1 then
			local char = pattern:sub(i, i + width - 1)
			if vim.fn.tolower(char) ~= char then
				return true
			end
			i = i + width
		elseif c == "\\" and not very_magic then
			local after = pattern:sub(i + 1, i + 1)
			if (after == "_" or after == "%") and i + 2 <= last then
				i = i + 3
			elseif after ~= "" then
				i = i + 2
			else
				i = i + 1
			end
		elseif (c == "%" or c == "_") and very_magic then
			i = i + (i < last and 2 or 1)
		elseif c:match("%u") then
			return true
		else
			i = i + 1
		end
	end
	return false
end

-- The pattern matchbufline() takes for `pattern`, which applies 'ignorecase' but not 'smartcase'.
local function match_pattern(pattern)
	if vim.o.ignorecase and vim.o.smartcase and has_upper(pattern) then
		return "\\C" .. pattern
	end
	return pattern
end

-- The escapes Neovim's skip_anyof() steps over inside a collection, the second set unless
-- 'cpoptions' holds `l`, and the class names its get_char_class() reads as `[:name:]`.
local RANGE_ESCAPES, ABBR_ESCAPES = "]^-n\\", "nrtebdoxuU"
local CHAR_CLASSES = { "alnum", "alpha", "backspace", "blank", "cntrl", "digit", "escape", "fname",
	"graph", "ident", "keyword", "lower", "print", "punct", "return", "space", "tab", "upper",
	"xdigit" }

-- The byte after the `[:name:]`, `[=c=]` or `[.c.]` whose `[` is at byte `at` of `line`, or nil.
local function class_end(line, at)
	local kind = line:sub(at + 1, at + 1)
	if kind == ":" then
		for _, name in ipairs(CHAR_CLASSES) do
			local item = name .. ":]"
			if line:sub(at + 2, at + 1 + #item) == item then
				return at + 2 + #item
			end
		end
	elseif (kind == "=" or kind == ".") and at + 2 <= #line then
		local width = vim.str_utf_end(line, at + 2) + 1
		if line:sub(at + width + 2, at + width + 3) == kind .. "]" then
			return at + width + 4
		end
	end
	return nil
end

-- The byte of the `]` that closes the collection whose body starts at byte `at`, past the end of
-- `line` when none does: a port of Neovim's skip_anyof().
local function skip_collection(line, at)
	local abbr = not vim.o.cpoptions:find("l", 1, true)
	local last = #line
	if line:sub(at, at) == "^" then
		at = at + 1
	end
	if line:sub(at, at) == "]" or line:sub(at, at) == "-" then
		at = at + 1
	end
	while at <= last and line:sub(at, at) ~= "]" do
		local c, after = line:sub(at, at), line:sub(at + 1, at + 1)
		local width = vim.str_utf_end(line, at) + 1
		if width > 1 then
			at = at + width
		elseif c == "-" then
			at = at + 1
			if at <= last and line:sub(at, at) ~= "]" then
				at = at + vim.str_utf_end(line, at) + 1
			end
		elseif
			c == "\\"
			and after ~= ""
			and (RANGE_ESCAPES:find(after, 1, true) or (abbr and ABBR_ESCAPES:find(after, 1, true)))
		then
			at = at + 2
		elseif c == "[" then
			at = class_end(line, at) or at + 1
		else
			at = at + 1
		end
	end
	return at
end

-- One pattern of a search line, from byte `at` to the first `delim` outside a collection that no
-- backslash escapes, `\?` read as `?` when `delim` is `?`: a port of Neovim's skip_regexp_ex().
local function read_pattern(line, at, delim)
	local out, magic = {}, "on"
	local last = #line
	while at <= last do
		local c, after = line:sub(at, at), line:sub(at + 1, at + 1)
		if c == delim then
			break
		end
		-- Only \v and \V change the magicness skip_regexp_ex() reads a collection's start by.
		if (c == "[" and magic ~= "none") or (c == "\\" and after == "[" and magic == "none") then
			local close = skip_collection(line, at + 1)
			out[#out + 1] = line:sub(at, close)
			at = close + 1
		elseif c == "\\" and after ~= "" then
			out[#out + 1] = (delim == "?" and after == "?") and "?" or c .. after
			if after == "v" then
				magic = "all"
			elseif after == "V" then
				magic = "none"
			end
			at = at + 2
		else
			out[#out + 1] = c
			at = at + 1
		end
	end
	return table.concat(out), at, magic
end

-- The byte after the search offset at byte `at` of `line`, as Neovim's do_search() skips it.
local function skip_offset(line, at)
	local c = line:sub(at, at)
	if not c:match("^[-+%d]$") and c:match("^[esb]$") then
		at = at + 1
	end
	if line:sub(at, at):match("^[-+%d]$") then
		at = at + 1
		while line:sub(at, at):match("^%d$") do
			at = at + 1
		end
	end
	return at
end

-- Whether Neovim takes the search line `line` to match everything, and so highlights nothing, with
-- `magic` the magicness its first pattern ends in: a port of its empty_pattern_magic().
local function matches_everything(line, magic)
	local len = #line
	while len >= 2 and line:sub(len - 1, len - 1) == "\\" do
		if not ("mMvVcCZ"):find(line:sub(len, len), 1, true) then
			break
		end
		len = len - 2
	end
	if len == 0 then
		return true
	end
	if len == 1 or line:sub(len, len) ~= "|" then
		return false
	end
	local escaped = line:sub(len - 1, len - 1) == "\\"
	return (escaped and magic == "on") or (not escaped and magic == "all")
end

-- The pattern Neovim's incremental search highlights for the `kind` line `line`: nil for an empty
-- line, "" where it highlights none. See specs/page-search.md#a-typed-pattern
local function typed_pattern(line, kind)
	if line == "" then
		return nil
	end
	local pattern = vim.fn.getreg("/")
	local part, at, magic = read_pattern(line, 1, kind)
	local everything = matches_everything(line, magic)
	-- An empty pattern searches for the last one, and a `;` after an offset chains another search.
	while true do
		if part ~= "" then
			pattern = part
		end
		if line:sub(at, at) ~= kind then
			break
		end
		at = skip_offset(line, at + 1)
		local chained = line:sub(at + 1, at + 1)
		if line:sub(at, at) ~= ";" or (chained ~= "/" and chained ~= "?") then
			break
		end
		kind = chained
		part, at = read_pattern(line, at + 2, kind)
	end
	return not everything and pattern or ""
end

-- The line `buf`'s matches are found nearest: the cursor's of the current window when it shows
-- `buf`, else that of the first listed window that does, or for a scratch the first that shows it.
local function match_line(buf)
	local current = vim.api.nvim_get_current_win()
	if vim.api.nvim_win_get_buf(current) == buf then
		return vim.api.nvim_win_get_cursor(current)[1]
	end
	for _, win in ipairs(vim.fn.win_findbuf(buf)) do
		if in_place_wins[win] or scratch_bufs[buf] then
			return vim.api.nvim_win_get_cursor(win)[1]
		end
	end
	return 1
end

-- The matches of `pattern` in `buf` nearest line `line`, at most MATCH_LIMIT counted with those
-- of no text, as flat triples with those of no text left out, and whether their count reached it.
local function find_matches(buf, pattern, line)
	local last = vim.api.nvim_buf_line_count(buf)
	local found = {}
	local lo, hi = line, line - 1
	while #found < MATCH_LIMIT and (lo > 1 or hi < last) do
		local round = {}
		local below, above = math.min(last, hi + MATCH_ROUND), math.max(1, lo - MATCH_ROUND)
		if below > hi then
			vim.list_extend(round, vim.fn.matchbufline(buf, pattern, hi + 1, below))
		end
		if above < lo then
			vim.list_extend(round, vim.fn.matchbufline(buf, pattern, above, lo - 1))
		end
		lo, hi = above, below
		-- Each earlier round's matches lie nearer than this round's, so only this one is cut.
		local room = MATCH_LIMIT - #found
		if #round > room then
			table.sort(round, function(a, b)
				return math.abs(a.lnum - line) < math.abs(b.lnum - line)
			end)
			for i = #round, room + 1, -1 do
				round[i] = nil
			end
		end
		vim.list_extend(found, round)
	end
	local flat = {}
	for _, match in ipairs(found) do
		local len = #match.text
		if len > 0 then
			flat[#flat + 1] = match.lnum
			flat[#flat + 1] = match.byteidx
			flat[#flat + 1] = len
		end
	end
	return flat, #found >= MATCH_LIMIT
end

-- What `buf`'s matches are found from, as match_key gives it, the matches as flat triples, and
-- whether find_matches reached MATCH_LIMIT.
local function matches_of(buf)
	local key = match_key(buf)
	local flat, full = {}, false
	if key[1] ~= nil then
		-- A pattern that does not compile raises, and so finds no match.
		local ok, found, reached = pcall(find_matches, buf, match_pattern(key[1]), match_line(buf))
		flat, full = ok and found or {}, ok and reached
	end
	return key, flat, full
end

-- Sends `buf`'s matches when what they are found from changed since its last send.
local function send_buf_matches(chan, buf)
	local key = vim.api.nvim_buf_is_valid(buf) and match_key(buf)
	if key and not vim.deep_equal(matches_sent[buf], key) then
		local flat, full
		key, flat, full = matches_of(buf)
		matches_sent[buf] = key
		if typed_line ~= nil then
			typed_line.full[buf] = full or nil
		end
		vim.rpcnotify(chan, "wolf_search_matches", buf, vim.api.nvim_buf_get_changedtick(buf), flat)
	end
end

-- Sends the matches of each buffer an in-place window shows and of each scratch a window shows.
-- See specs/page-search.md#search-matches
local function send_matches(chan)
	for buf in pairs(in_place_bufs) do
		send_buf_matches(chan, buf)
	end
	for buf in pairs(scratch_bufs) do
		send_buf_matches(chan, buf)
	end
end

-- Holds a / or ? line as it opens, unless one is held already, as a line opened inside it finds.
local function hold_typed()
	local kind = vim.v.event.cmdtype
	if typed_line == nil and (kind == "/" or kind == "?") then
		typed_line = { level = vim.v.event.cmdlevel, kind = kind, pattern = nil, full = {} }
	end
end

-- Reads the pattern typed so far in the held line, at its own level, and sends each buffer's
-- matches that changed. See specs/page-search.md#when-the-matches-are-sent
local function read_typed(chan)
	if typed_line == nil or vim.v.event.cmdlevel ~= typed_line.level then
		return
	end
	typed_line.pattern = typed_pattern(vim.fn.getcmdline(), typed_line.kind)
	send_matches(chan)
end

-- Drops the held line as it closes at its own level, and what a list sent while it was held that
-- reached MATCH_LIMIT was found from. See specs/page-search.md#when-the-matches-are-sent
local function release_typed()
	if typed_line ~= nil and vim.v.event.cmdlevel == typed_line.level then
		for buf in pairs(typed_line.full) do
			matches_sent[buf] = nil
		end
		typed_line = nil
	end
end

-- The channel the refit notifies core on, which wolf_setup_preview sets.
-- See specs/edit-in-place.md#the-refit
local refit_chan = nil
-- What each window's last refit left of it, as refit_state reads it: a change of size refits
-- again, and an autocommand's refit is skipped while nothing changed.
local refit_left = {}
-- Each window's last refit, as its scalars and its buffer's line count then, and the rows of the
-- last frame sent of it, a preview's too. See specs/page-search.md#a-previews-rows
local refit_sent = {}
local drawn_rows = {}
-- The places among those scalars of the buffer, the range's lines as it stands and its rows.
local SENT_BUF, SENT_FIRST, SENT_LAST, SENT_ROWS = 2, 6, 7, 8
-- Each window's buffer, cursor and changedtick at its last refit, and the acts it counted.
-- See specs/edit-in-place.md#the-refit
local refit_seen = {}
local refit_acts = {}
-- Each window's held rows of its active range, and those above the line of it last asked about.
-- See notes/runtime/nvim/init.lua.md#held-range-rows
local range_rows = {}

-- The first character of each mode with a selection: Visual, Visual Line, Visual Block and Select.
local SELECTING = { v = true, V = true, ["\22"] = true, s = true, S = true, ["\19"] = true }

-- Whether `win` holds a selection, which only the current window can.
local function selecting(win)
	return win == vim.api.nvim_get_current_win() and SELECTING[vim.api.nvim_get_mode().mode:sub(1, 1)] == true
end

-- What a refit reads of `win` beyond its marks and options, its grid's size first, and last its
-- search line: 0 for none, 1 for a / or ? line that holds it, and 2 for one that shows it whole.
local function refit_state(win)
	local buf = vim.api.nvim_win_get_buf(win)
	local cursor = vim.api.nvim_win_get_cursor(win)
	local view = vim.api.nvim_win_call(win, vim.fn.winsaveview)
	return {
		vim.fn.winwidth(win),
		vim.fn.winheight(win),
		view.topline,
		view.skipcol,
		buf,
		cursor[1],
		cursor[2],
		vim.api.nvim_buf_get_changedtick(buf),
		selecting(win) and vim.fn.line("v") or 0,
		(search_line == nil or search_line.win ~= win) and 0 or (search_line.whole and 2 or 1),
	}
end

-- The active range of `win`, which shows `buf`, from the units of the cursor's line, or `line`'s,
-- in a selection its other end's, and each of `more`'s. See specs/edit-in-place.md#the-refit
local function active_range(win, buf, line, more)
	line = line or vim.api.nvim_win_get_cursor(win)[1]
	local ends = { line }
	if selecting(win) then
		ends[2] = vim.fn.line("v")
	end
	for _, at in ipairs(more or {}) do
		ends[#ends + 1] = at
	end
	local range = nil
	for _, at in ipairs(ends) do
		local units = _G.wolf_units_at(buf, at)
		if #units == 0 then
			return nil
		end
		range = range
			or {
				first = at,
				last = at,
				table_first = units[1].table_first,
				table_last = units[1].table_last,
				tick = units[1].tick,
			}
		range.first = math.min(range.first, at)
		range.last = math.max(range.last, at)
		for _, unit in ipairs(units) do
			range.first = math.min(range.first, unit.first)
			range.last = math.max(range.last, unit.last)
			range.table_first = math.min(range.table_first, unit.table_first)
			range.table_last = math.max(range.table_last, unit.table_last)
		end
	end
	return range
end

-- The rows lines `from` to `to` take in `win`, none when `to` is above `from`.
local function line_rows(win, from, to)
	if to < from then
		return 0
	end
	return vim.api.nvim_win_text_height(win, { start_row = from - 1, end_row = to - 1 }).all
end

-- `win`'s held rows of its active range `range`: measured only for the lines the range gained or
-- lost, or whole when its buffer, text or text width changed or those lines outnumber its own.
local function held_rows(win, range)
	local buf = vim.api.nvim_win_get_buf(win)
	local info = vim.fn.getwininfo(win)[1]
	local key = { buf, vim.api.nvim_buf_get_changedtick(buf), info.width - info.textoff }
	local held = range_rows[win]
	local moved = held and math.abs(range.first - held.first) + math.abs(range.last - held.last)
	if held == nil or not vim.deep_equal(held.key, key) or moved > range.last - range.first then
		held = { key = key, first = range.first, last = range.first - 1, rows = 0, top = range.first, above = 0 }
		range_rows[win] = held
	end
	-- `above` counts from the range's first line, so a first line that moves moves it too.
	local first = line_rows(win, range.first, held.first - 1) - line_rows(win, held.first, range.first - 1)
	local last = line_rows(win, held.last + 1, range.last) - line_rows(win, range.last + 1, held.last)
	held.rows, held.above = held.rows + first + last, held.above + first
	held.first, held.last = range.first, range.last
	return held
end

-- The rows of `held`'s range above its line `line`, below 0 for a line above the range, as a held /
-- or ? line's anchor reads, measuring only the lines from the line asked about before.
local function rows_above(win, held, line)
	if line > held.top then
		local span = { start_row = held.top - 1, end_row = line - 2 }
		held.above = held.above + vim.api.nvim_win_text_height(win, span).all
	elseif line < held.top then
		local span = { start_row = line - 1, end_row = held.top - 2 }
		held.above = held.above - vim.api.nvim_win_text_height(win, span).all
	end
	held.top = line
	return held.above
end

-- The row of `win`'s cursor in the window's view as it stands, 0 for its first.
local function cursor_row(win)
	return vim.api.nvim_win_call(win, function()
		local view = vim.fn.winsaveview()
		local line = vim.fn.line(".")
		if line < view.topline then
			return 0
		end
		local span = {
			start_row = view.topline - 1,
			start_vcol = view.skipcol,
			end_row = line - 1,
			end_vcol = vim.fn.virtcol(".", 1)[1],
		}
		return math.max(0, vim.api.nvim_win_text_height(win, span).all - 1)
	end)
end

-- The first line of the match a held / or ? line lands on, the nearest that starts before the
-- cursor, or the cursor's own. See specs/page-search.md#the-landing-range
local function landing_first(win, line)
	local cursor = vim.api.nvim_win_get_cursor(win)
	local pattern = typed_line and typed_line.pattern
	if vim.deep_equal(cursor, line.cursor) or pattern == nil or pattern == "" then
		return cursor[1]
	end
	local ok, found = pcall(vim.api.nvim_win_call, win, function()
		return vim.fn.searchpos(pattern, "bnW")
	end)
	if not ok or found[1] == 0 then
		return cursor[1]
	end
	return found[1]
end

-- Pins a listed window's view to its active range and notifies core of the range, returning
-- whether it notified. A window whose buffer took no table sends nothing.
local function refit(win, can_act)
	if refit_chan == nil or not in_place_wins[win] or not vim.api.nvim_win_is_valid(win) then
		return false
	end
	local line = search_line ~= nil and search_line.win == win and search_line or nil
	local whole = line ~= nil and line.whole
	-- A window shown whole sends the refit that shows it whole and the first after the line ran.
	-- See specs/page-search.md#the-window-shown-whole
	if whole and line.sent and not line.closed then
		return false
	end
	local buf = vim.api.nvim_win_get_buf(win)
	local open = line ~= nil and not line.closed
	local range
	if open and whole then
		-- The refit that shows it whole names the range the line opened from, though an incremental
		-- search can have moved the cursor, and keeps the view Neovim has.
		range = active_range(win, buf, line.cursor[1])
	elseif open then
		-- A held / or ? line frames the match it lands on, to the cursor and a selection's other end.
		-- See specs/page-search.md#the-landing-range
		range = active_range(win, buf, nil, { landing_first(win, line), vim.fn.line("v") })
	else
		range = active_range(win, buf)
	end
	if range == nil then
		return false
	end
	local cursor = vim.api.nvim_win_get_cursor(win)
	local seen = { buf, cursor[1], cursor[2], vim.api.nvim_buf_get_changedtick(buf) }
	local was = refit_seen[win]
	local changed
	if open and not whole then
		-- A held / or ? line acts when its range moves, not when only its cursor does.
		local sent = refit_sent[win] and refit_sent[win].frame
		changed = sent == nil
			or sent[SENT_BUF] ~= buf
			or sent[SENT_FIRST] ~= range.first
			or sent[SENT_LAST] ~= range.last
	else
		changed = was == nil or not vim.deep_equal(was, seen)
	end
	if can_act and changed then
		refit_acts[win] = (refit_acts[win] or 0) + 1
	end
	refit_seen[win] = seen
	if line ~= nil and line.closed then
		-- The row is read in Neovim's own view after the search, before the pin below.
		local seq = (page_lands[win] or { seq = 0 }).seq + 1
		local back = vim.deep_equal(cursor, line.cursor)
		page_lands[win] = { seq = seq, row = back and -1 or cursor_row(win) }
		search_line, line, whole = nil, nil, false
	end
	local held = held_rows(win, range)
	local rows = held.rows
	local view = vim.api.nvim_win_call(win, function()
		local view = vim.fn.winsaveview()
		-- A range taller than the window keeps Neovim's own view, which keeps the cursor in it.
		local fits = rows <= vim.fn.winheight(win)
		local pinned = view.topline == range.first and view.skipcol == 0
		if not open and (view.topline < range.first or (fits and not pinned)) then
			vim.fn.winrestview({ topline = range.first, skipcol = 0 })
			view = vim.fn.winsaveview()
		end
		return view
	end)
	local anchor = rows_above(win, held, view.topline)
	if view.skipcol > 0 then
		local span = { start_row = view.topline - 1, end_row = view.topline - 1, end_vcol = view.skipcol }
		anchor = anchor + vim.api.nvim_win_text_height(win, span).all
	end
	-- Whether the window's end cuts a line below the view's first, which Neovim ends with `@@@`.
	-- See specs/edit-in-place.md#the-refit
	local height = vim.fn.winheight(win)
	local limit = { start_row = view.topline - 1, start_vcol = view.skipcol, max_height = height }
	local shown = vim.api.nvim_win_text_height(win, limit)
	local cut = shown.all > height and shown.end_row >= view.topline
	if whole then
		rows, anchor, line.sent = height, 0, true
	end
	refit_left[win] = refit_state(win)
	local scroll = page_scrolls[win] or { seq = 0, cells = 0, align = 0, to = "" }
	local click = page_clicks[win] or { seq = 0, top = 0 }
	local land = page_lands[win] or { seq = 0, row = -1 }
	-- The cursor's row in Neovim's own view while a / or ? line holds the window, -1 while it
	-- stands where the line opened. See specs/page-search.md#the-landing-range
	local search_row = -1
	if open and not whole and not vim.deep_equal(cursor, line.cursor) then
		search_row = cursor_row(win)
	end
	local frame = {
		win,
		buf,
		range.tick,
		range.table_first,
		range.table_last,
		range.first,
		range.last,
		rows,
		view.topline,
		view.skipcol,
		anchor,
		refit_acts[win] or 0,
		scroll.seq,
		scroll.cells,
		scroll.align,
		scroll.to,
		click.seq,
		click.top,
		cut,
		whole,
		land.seq,
		land.row,
		open and not whole,
		search_row,
	}
	refit_sent[win] = { frame = frame, lines = vim.api.nvim_buf_line_count(buf) }
	drawn_rows[win] = rows
	vim.rpcnotify(refit_chan, "wolf_refit", unpack(frame))
	return true
end

-- Refits each of `wins`, then flushes, returning whether one notified: a notification sent with
-- nothing to redraw, as from an RPC call, is followed by no flush, and core publishes at one.
local function refit_and_flush(wins)
	local notified = nil
	for _, win in ipairs(wins) do
		if refit(win, false) then
			notified = win
		end
	end
	if notified ~= nil then
		vim.api.nvim__redraw({ win = notified, valid = true, flush = true })
	end
	return notified ~= nil
end

-- Refits `win` for an autocommand, unless it stands as its last refit left it: that refit's own
-- pin fires WinScrolled, and one key can fire several events, each refit repeating the first.
local function refit_changed(win, can_act)
	if vim.api.nvim_win_is_valid(win) and not vim.deep_equal(refit_left[win], refit_state(win)) then
		refit(win, can_act)
	end
end

-- Refits the window a / or ? line holds when it stands otherwise than its last refit left it.
-- See specs/page-search.md#the-landing-range
local function refit_landing()
	local line = search_line
	if line == nil or line.whole or line.closed or not vim.api.nvim_win_is_valid(line.win) then
		return false
	end
	if vim.deep_equal(refit_left[line.win], refit_state(line.win)) then
		return false
	end
	return refit(line.win, true)
end

-- Sends a listed window's last frame again, as its redraw starts, with the rows its range takes
-- in the text a : line's preview drew. See specs/page-search.md#a-previews-rows
local function follow_preview(win)
	local sent = refit_sent[win]
	local whole = search_line ~= nil and search_line.win == win and search_line.whole
	if sent == nil or not in_place_wins[win] or whole then
		return
	end
	local buf = vim.api.nvim_win_get_buf(win)
	local typing = vim.fn.getcmdtype() == ":"
	if sent.frame[SENT_BUF] ~= buf or not (typing or drawn_rows[win] ~= sent.frame[SENT_ROWS]) then
		return
	end
	-- A preview's edits move the unit marks, and the lines it adds or takes lie in the range.
	local last = sent.frame[SENT_LAST] + vim.api.nvim_buf_line_count(buf) - sent.lines
	local rows = line_rows(win, sent.frame[SENT_FIRST], last)
	if rows == drawn_rows[win] then
		return
	end
	local frame = { unpack(sent.frame) }
	frame[SENT_LAST], frame[SENT_ROWS] = last, rows
	drawn_rows[win] = rows
	vim.rpcnotify(refit_chan, "wolf_refit", unpack(frame))
end

-- Moves a listed window's view to a slice of its active range, the cursor first.
-- See specs/edit-in-place.md#the-slice
function _G.wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)
	if not in_place_wins[win] or not vim.api.nvim_win_is_valid(win) then
		return
	end
	if search_line and search_line.win == win then
		return
	end
	local range = active_range(win, vim.api.nvim_win_get_buf(win))
	local stale = range == nil
		or range.tick ~= tick
		or range.table_first ~= table_first
		or range.table_last ~= table_last
	if stale then
		return
	end
	-- In a selection the cursor is an end of the range, and moving it would change the selection.
	local selected = selecting(win)
	local sliced = vim.api.nvim_win_call(win, function()
		local held = held_rows(win, range)
		local line = vim.fn.line(".")
		local span = { start_row = line - 1, end_row = line - 1, end_vcol = vim.fn.virtcol(".", 1)[1] }
		local row = rows_above(win, held, line) + vim.api.nvim_win_text_height(win, span).all - 1
		local target = math.min(math.max(row, low), high)
		if selected and target ~= row then
			return false
		end
		-- The cursor moves before the view: a gj from outside the view scrolls it. In Command-line
		-- and Insert mode a :normal! fires ModeChanged, whose refit would count an act.
		if target > row then
			vim.cmd("noautocmd normal! " .. (target - row) .. "gj")
		elseif target < row then
			vim.cmd("noautocmd normal! " .. (row - target) .. "gk")
		end
		local topline = vim.fn.line(".")
		local above = rows_above(win, held, topline)
		while topline > range.first and above > anchor do
			topline = topline - 1
			above = above - line_rows(win, topline, topline)
		end
		while topline < range.last do
			local height = line_rows(win, topline, topline)
			if above + height > anchor then
				break
			end
			above = above + height
			topline = topline + 1
		end
		held.top, held.above = topline, above
		local info = vim.fn.getwininfo(win)[1]
		local skipcol = (anchor - above) * (info.width - info.textoff)
		vim.fn.winrestview({ topline = topline, skipcol = skipcol })
		return true
	end)
	if sliced then
		refit_and_flush({ win })
	end
end

-- Holds the page's view of a listed window, which names the window's frame at `tick`.
-- See specs/edit-in-place.md#vims-scroll-commands
function _G.wolf_set_page_view(win, tick, view)
	if not in_place_wins[win] or not vim.api.nvim_win_is_valid(win) then
		return
	end
	local ok, decoded = pcall(vim.json.decode, view)
	if not ok or type(decoded) ~= "table" or type(decoded.shows) ~= "table" or #decoded.shows == 0 then
		return
	end
	page_views[win] = { buf = vim.api.nvim_win_get_buf(win), tick = tick, view = decoded }
end

-- Whether `win` shows its page: the only windows whose scroll keys act on the page.
local function shows_page(win)
	return in_place_wins[win] == true and unit_tables[vim.api.nvim_win_get_buf(win)] ~= nil
end

-- The : line held from a window that shows its page, nil for none.
-- See specs/page-search.md#a-colon-line
local held_line = nil

-- Holds a : line entered from a window that shows its page, recording where its cursor stood.
local function hold_line()
	local win = vim.api.nvim_get_current_win()
	if not (held_line == nil and vim.v.event.cmdtype == ":" and shows_page(win)) then
		return
	end
	held_line = {
		level = vim.v.event.cmdlevel,
		win = win,
		cursor = vim.api.nvim_win_get_cursor(win),
	}
end

-- Gives a held line its cursor back before the line runs, since a slice can move it meanwhile.
-- See specs/page-search.md#a-colon-line
local function release_line()
	local held = held_line
	if held == nil or vim.v.event.cmdlevel ~= held.level then
		return
	end
	held_line = nil
	local valid = vim.api.nvim_win_is_valid(held.win)
	if valid and not vim.deep_equal(vim.api.nvim_win_get_cursor(held.win), held.cursor) then
		vim.api.nvim_win_set_cursor(held.win, held.cursor)
	end
end

-- Holds a window for a / or ? line entered from it while 'incsearch' is on, which its refits frame.
-- See specs/page-search.md#a-search-command-line
local function open_search()
	local kind = vim.v.event.cmdtype
	local win = vim.api.nvim_get_current_win()
	if not ((kind == "/" or kind == "?") and vim.o.incsearch and shows_page(win)) then
		return
	end
	-- A line that opens before the refit that ends an earlier one goes on with its state.
	if search_line ~= nil then
		if search_line.win == win and search_line.closed then
			search_line.level, search_line.closed, search_line.whole = vim.v.event.cmdlevel, false, false
		end
		return
	end
	search_line = {
		win = win,
		level = vim.v.event.cmdlevel,
		cursor = vim.api.nvim_win_get_cursor(win),
		closed = false,
		whole = false,
		sent = false,
	}
end

-- Marks the search line closed, at its own level, so the refit after its search ends it.
local function close_search()
	if search_line ~= nil and vim.v.event.cmdlevel == search_line.level then
		search_line.closed = true
	end
end

-- The : commands whose typing Neovim follows with the view while 'incsearch' is on, each true
-- when it covers the whole buffer with no range typed, and false when it takes the cursor's line.
local FOLLOWED = {
	substitute = false,
	smagic = false,
	snomagic = false,
	global = true,
	vglobal = true,
	sort = true,
	vimgrep = true,
	vimgrepadd = true,
	lvimgrep = true,
	lvimgrepadd = true,
}
-- Those Neovim previews while 'inccommand' is set, beside a user command defined with a preview.
local PREVIEWED = { substitute = true, smagic = true, snomagic = true }

-- Whether the : line `text`, typed from `win`, previews or moves the view on lines outside those
-- of the active range the window shows. See specs/page-search.md#a-colon-line
local function previews_beyond(win, text)
	local ok, cmd = pcall(vim.api.nvim_parse_cmd, text, {})
	if not ok then
		return false
	end
	local buf = vim.api.nvim_win_get_buf(win)
	local whole_buffer = FOLLOWED[cmd.cmd]
	if whole_buffer ~= nil then
		-- A name with nothing after it can still grow into another command, as :s does into :so.
		local moves = vim.o.incsearch or (PREVIEWED[cmd.cmd] and vim.o.inccommand ~= "")
		if not moves or #cmd.args == 0 then
			return false
		end
	elseif vim.o.inccommand == "" or not cmd.cmd:match("^%u") then
		return false
	else
		local user = vim.api.nvim_buf_get_commands(buf, {})[cmd.cmd]
			or vim.api.nvim_get_commands({})[cmd.cmd]
		if user == nil or not user.preview then
			return false
		end
		whole_buffer = user.range ~= "."
	end
	local first, last
	if cmd.range ~= nil and #cmd.range > 0 then
		first = math.min(cmd.range[1], cmd.range[#cmd.range])
		last = math.max(cmd.range[1], cmd.range[#cmd.range])
	elseif whole_buffer then
		first, last = 1, vim.api.nvim_buf_line_count(buf)
	else
		first = vim.api.nvim_win_get_cursor(win)[1]
		last = first
	end
	local range = active_range(win, buf)
	if range == nil then
		return false
	end
	-- A range taller than the window shows a slice, and Neovim moves the view to a line off it.
	local top = math.max(range.first, vim.fn.line("w0", win))
	local bottom = math.min(range.last, vim.fn.line("w$", win))
	return first < top or last > bottom
end

-- Shows the window of a held : line whole from the change that makes it preview beyond its
-- range, and keeps it so until the line closes. See specs/page-search.md#a-colon-line
local function turn_line()
	local held = held_line
	if held == nil or search_line ~= nil or vim.v.event.cmdlevel ~= held.level then
		return
	end
	local text = vim.fn.getcmdline()
	if not (vim.api.nvim_win_is_valid(held.win) and previews_beyond(held.win, text)) then
		return
	end
	search_line = {
		win = held.win,
		level = held.level,
		cursor = held.cursor,
		closed = false,
		whole = true,
		sent = false,
	}
	if not refit_and_flush({ held.win }) then
		search_line = nil
	end
end

-- The page view `win` holds for the buffer it shows, or nil.
local function held_view(win)
	local viewed = page_views[win]
	if viewed == nil or viewed.buf ~= vim.api.nvim_win_get_buf(win) then
		return nil
	end
	return viewed
end

-- The buffer's units as their lines stand, each by its lines in the table its marks came from,
-- when that table is the one at `tick`, or nil.
local function units_at_tick(buf, tick)
	local held = unit_tables[buf]
	if held ~= nil and held.tick == tick then
		local units = {}
		for _, mark in ipairs(vim.api.nvim_buf_get_extmarks(buf, units_ns, 0, -1, { details = true })) do
			local bottom = mark[4].end_col == 0 and mark[4].end_row or mark[4].end_row + 1
			if mark[2] + 1 <= bottom then
				local lines = held.lines[mark[1]]
				units[#units + 1] = { first = mark[2] + 1, last = bottom, table_first = lines[1], table_last = lines[2] }
			end
		end
		return units
	end
	return nil
end

-- Moves a listed window's cursor to where a click on its page's rendered text landed.
-- See specs/edit-in-place.md#clicks
function _G.wolf_page_click(win, tick, unit_first, line, col, top)
	if not in_place_wins[win] or not vim.api.nvim_win_is_valid(win) then
		return
	end
	local buf = vim.api.nvim_win_get_buf(win)
	local target = line
	for _, unit in ipairs(units_at_tick(buf, tick) or {}) do
		if unit.table_first == unit_first then
			target = math.min(unit.first + (line - unit_first), unit.last)
			break
		end
	end
	target = math.min(math.max(target, 1), vim.api.nvim_buf_line_count(buf))
	if vim.api.nvim_get_current_win() ~= win and not pcall(vim.api.nvim_set_current_win, win) then
		return
	end
	if selecting(win) then
		vim.cmd("normal! \27")
	end
	vim.api.nvim_win_set_cursor(win, { target, col })
	page_clicks[win] = { seq = (page_clicks[win] or { seq = 0 }).seq + 1, top = top }
	refit_and_flush({ win })
end

-- The buffer line the entry `index` of the held view `viewed` names in `win`.
-- See specs/edit-in-place.md#vims-scroll-commands
local function shown_line(win, viewed, index)
	local buf = vim.api.nvim_win_get_buf(win)
	local count = vim.api.nvim_buf_line_count(buf)
	local shows = viewed.view.shows
	local entry = shows[index]
	if entry == nil or entry == vim.NIL then
		local below = false
		for i = 1, index - 1 do
			below = below or shows[i] ~= vim.NIL
		end
		return below and vim.api.nvim_buf_line_count(buf) or 1
	end
	local units = units_at_tick(buf, viewed.tick)
	if entry.line ~= nil then
		for _, unit in ipairs(units or {}) do
			if unit.table_first == entry.line then
				return unit.first
			end
		end
		return math.min(math.max(entry.line, 1), count)
	end
	local frame = viewed.view.frame
	local first, last = frame.first, frame.last
	if units ~= nil then
		local within = {}
		for _, unit in ipairs(units) do
			if unit.table_first >= frame.first and unit.table_last <= frame.last then
				within[#within + 1] = unit
			end
		end
		if #within > 0 then
			first, last = within[1].first, within[#within].last
		end
	end
	first, last = math.min(math.max(first, 1), count), math.min(math.max(last, 1), count)
	local row = entry.row or 0
	local line, above = first, 0
	while line < last do
		local height = vim.api.nvim_win_text_height(win, { start_row = line - 1, end_row = line - 1 }).all
		if above + height > row then
			break
		end
		above = above + height
		line = line + 1
	end
	return line
end

-- The 1-based byte column of the first non-blank of the current buffer's line `line`.
local function first_nonblank(line)
	local text = vim.api.nvim_buf_get_lines(0, line - 1, line, false)[1] or ""
	return text:find("%S") or math.max(#text, 1)
end

-- The row H, M or L picks among `rows`, the viewport's rows that are not null.
local function pick_row(key, rows, count)
	if key == "H" then
		return rows[math.min(count, #rows)]
	elseif key == "M" then
		return rows[math.floor((#rows - 1) / 2) + 1]
	end
	return rows[math.max(#rows - count + 1, 1)]
end

-- The keys H, M or L types in the current window: a jump to the first non-blank of the line the
-- held view shows at the row the key picks, or the key itself where the page does not decide.
local function hml_keys(key)
	local win = vim.api.nvim_get_current_win()
	local viewed = shows_page(win) and held_view(win) or nil
	if viewed == nil then
		return key
	end
	local shows = viewed.view.shows
	local n = math.floor(#shows / 3)
	local rows = {}
	for k = 0, n - 1 do
		if shows[n + k + 1] ~= vim.NIL then
			rows[#rows + 1] = n + k + 1
		end
	end
	if #rows == 0 then
		return key
	end
	local line = shown_line(win, viewed, pick_row(key, rows, vim.v.count1))
	local col = first_nonblank(line)
	return "<Cmd>call cursor(" .. line .. ", " .. col .. ")<CR>"
end

-- The line <C-d>, <C-u>, <C-f> or <C-b> moves the cursor to in `win`, and its signed step.
-- See specs/edit-in-place.md#vims-scroll-commands
local function step_target(win, viewed, lhs)
	local buf = vim.api.nvim_win_get_buf(win)
	local shows = viewed.view.shows
	local n = math.floor(#shows / 3)
	local half = math.floor(n / 2)
	local page = math.max(n - 2, 1)
	local step = ({ ["<C-d>"] = half, ["<C-u>"] = -half, ["<C-f>"] = page, ["<C-b>"] = -page })[lhs]
	local line = vim.fn.line(".")
	local frame = viewed.view.frame
	local range = active_range(win, buf)
	local mine = range ~= nil
		and range.tick == viewed.tick
		and range.table_first == frame.first
		and range.table_last == frame.last
	local named = nil
	if mine then
		local row = vim.api.nvim_win_text_height(win, {
			start_row = range.first - 1,
			end_row = line - 1,
			end_vcol = vim.fn.virtcol(".", 1)[1],
		}).all - 1
		named = function(entry)
			return entry.row == row
		end
	else
		local units = _G.wolf_units_at(buf, line)
		local unit = units[1] and units[1].table_first
		named = function(entry)
			return entry.line ~= nil and entry.line == unit
		end
	end
	local at = nil
	local slot_end = nil
	for i, entry in ipairs(shows) do
		if entry ~= vim.NIL then
			if at == nil and named(entry) then
				at = i
			end
			if entry.row ~= nil then
				slot_end = i
			end
		end
	end
	if at == nil then
		at = line < shown_line(win, viewed, n + 1) and n + 1 or 2 * n
	end
	at = math.min(math.max(at, n + 1), 2 * n)
	local target = at + step
	-- The retarget renders the range left, so a unit below the slot moves up by what the slot grew.
	local grown = type(viewed.view.grown) == "number" and math.floor(viewed.view.grown + 0.5) or 0
	if slot_end ~= nil and target > slot_end then
		target = math.max(target + grown, slot_end + 1)
	end
	target = math.min(math.max(target, 1), #shows)
	return shown_line(win, viewed, target), step
end

-- H, M and L against the page's viewport, linewise after an operator.
for _, key in ipairs({ "H", "M", "L" }) do
	vim.keymap.set({ "n", "x" }, key, function()
		return hml_keys(key)
	end, { expr = true })
	vim.keymap.set("o", key, function()
		local keys = hml_keys(key)
		if keys == key then
			return key
		end
		return "V" .. keys
	end, { expr = true })
end

local ALIGNS = { zt = "top", ["z<CR>"] = "top", zz = "middle", ["z."] = "middle", zb = "bottom", ["z-"] = "bottom" }
local FIRST_NONBLANK = { ["z<CR>"] = true, ["z."] = true, ["z-"] = true }
local STEPS = { ["<C-d>"] = true, ["<C-u>"] = true, ["<C-f>"] = true, ["<C-b>"] = true }

-- The scroll keys raise the window's counts, which the refit reports, and flush though nothing
-- on screen changed. Elsewhere, or with no view a key needs, each is Neovim's own.
for _, lhs in ipairs({ "<C-e>", "<C-y>", "zt", "zz", "zb", "z<CR>", "z.", "z-", "<C-d>", "<C-u>", "<C-f>", "<C-b>" }) do
	vim.keymap.set({ "n", "x" }, lhs, function()
		local win = vim.api.nvim_get_current_win()
		local viewed = STEPS[lhs] and held_view(win) or nil
		if not shows_page(win) or (STEPS[lhs] and viewed == nil) then
			vim.cmd("normal! " .. (vim.v.count > 0 and vim.v.count or "") .. vim.keycode(lhs))
			return
		end
		local scroll = page_scrolls[win] or { seq = 0, cells = 0, align = 0, to = "" }
		page_scrolls[win] = scroll
		scroll.seq = scroll.seq + 1
		if lhs == "<C-e>" then
			scroll.cells = scroll.cells + vim.v.count1
		elseif lhs == "<C-y>" then
			scroll.cells = scroll.cells - vim.v.count1
		elseif ALIGNS[lhs] then
			if ALIGNS[lhs] and vim.v.count > 0 then
				vim.fn.cursor(math.min(vim.v.count, vim.api.nvim_buf_line_count(0)), vim.fn.col("."))
			end
			if FIRST_NONBLANK[lhs] then
				local line = vim.fn.line(".")
				vim.fn.cursor(line, first_nonblank(line))
			end
			scroll.cells = 0
			scroll.align = scroll.seq
			scroll.to = ALIGNS[lhs]
		else
			local line, step = step_target(win, viewed, lhs)
			local from = vim.fn.line(".")
			if line > from then
				vim.cmd("normal! " .. (line - from) .. "j")
			elseif line < from then
				vim.cmd("normal! " .. (from - line) .. "k")
			end
			scroll.cells = scroll.cells + step
		end
		refit(win, true)
		vim.api.nvim__redraw({ win = win, valid = true, flush = true })
	end)
end

-- The windows the list holds, for refit_and_flush.
local function listed_windows()
	local wins = {}
	for win in pairs(in_place_wins) do
		wins[#wins + 1] = win
	end
	return wins
end

function _G.wolf_set_unit_table(buf, tick, units)
	if not in_place_bufs[buf] or not vim.api.nvim_buf_is_valid(buf) then
		return false
	end
	-- A table computed from other text would mark the wrong lines, so it is dropped, never adjusted.
	-- See runtime/nvim/README.md#decisions
	if vim.api.nvim_buf_get_changedtick(buf) ~= tick then
		return false
	end
	clear_units(buf)
	local rows = vim.api.nvim_buf_line_count(buf)
	local lines = {}
	for i, unit in ipairs(units) do
		local next_unit = units[i + 1]
		local id = vim.api.nvim_buf_set_extmark(buf, units_ns, unit[1] - 1, 0, {
			end_row = next_unit and next_unit[1] - 1 or rows,
			end_col = 0,
			end_right_gravity = true,
		})
		lines[id] = { unit[1], unit[2] }
	end
	unit_tables[buf] = { tick = tick, lines = lines }
	refit_and_flush(vim.fn.win_findbuf(buf))
	return true
end

function _G.wolf_units_at(buf, line)
	local units = {}
	local held = unit_tables[buf]
	if not held or not vim.api.nvim_buf_is_valid(buf) then
		return units
	end
	local above, first
	for _, mark in ipairs(vim.api.nvim_buf_get_extmarks(buf, units_ns, 0, -1, { details = true })) do
		local top = mark[2] + 1
		-- An end at a line's start closes the unit on the line above, and one inside a line, as J
		-- leaves it, on that line, so a mark whose lines were all deleted ends above its start.
		local bottom = mark[4].end_col == 0 and mark[4].end_row or mark[4].end_row + 1
		local unit = {
			first = top,
			last = bottom,
			table_first = held.lines[mark[1]][1],
			table_last = held.lines[mark[1]][2],
			tick = held.tick,
		}
		if top <= line and line <= bottom then
			units[#units + 1] = unit
		end
		-- A line no mark covers falls back on a unit that has lines left.
		if top <= bottom then
			first = first or unit
			if bottom < line then
				above = unit
			end
		end
	end
	if #units == 0 then
		units[1] = above or first
	end
	return units
end

-- 0-based character column for the wl-{L}-{C} markers. Past end-of-line in insert mode this is
-- char_len, which the front-end tolerates.
local function window_cursor(win)
	local char_col = vim.fn.charcol(".", win) - 1
	if char_col < 0 then
		char_col = 0
	end
	return vim.fn.line(".", win), char_col
end

local function emit_dirty(chan, buf)
	if vim.api.nvim_buf_is_valid(buf) and vim.bo[buf].filetype == "markdown" then
		vim.rpcnotify(chan, "wolf_markdown_dirty", buf, vim.api.nvim_buf_get_changedtick(buf))
	end
end

-- Flat scalars (bufnr, line, char_col, win), never a table; core upserts them by source bufnr.
local function emit_cursor(chan, buf, win)
	win = win or vim.api.nvim_get_current_win()
	if not buf or not vim.api.nvim_buf_is_valid(buf) then
		return
	end
	-- line('.', win) / charcol('.', win) read that window, so only the buffer it shows may report.
	if vim.api.nvim_win_get_buf(win) ~= buf then
		return
	end
	-- Load-bearing: bufload() fires BufEnter in nvim's autocmd window with a fabricated (1, 0) cursor.
	-- Only a normal window has a real one; see runtime/nvim/README.md#decisions.
	if vim.fn.win_gettype(win) ~= "" then
		return
	end
	-- Explicit, unlike wolf_markdown_dirty's incidental exclusion: a :filetype detect on a scratch
	-- must never leak a cursor that describes the rendered text.
	if vim.bo[buf].filetype ~= "markdown" or vim.b[buf].wolf_preview_source ~= nil then
		return
	end
	local line, char_col = window_cursor(win)
	vim.rpcnotify(chan, "wolf_markdown_cursor", buf, line, char_col, win)
end

-- The scan can run with a preview scratch's window current, as after wolf_open_preview, so the
-- source's cursor is read from a normal window that shows it, if any does.
local function emit_cursor_shown(chan, buf)
	for _, w in ipairs(vim.fn.win_findbuf(buf)) do
		if vim.fn.win_gettype(w) == "" then
			emit_cursor(chan, buf, w)
			return
		end
	end
end

-- Set only through wolf_suppress_windows: a flag left true kills window tracking for the session.
-- See specs/init-lua-helpers.md#wolf_suppress_windowsfn.
_G.wolf_windows_suppressed = false

-- Nests: only the outermost call re-emits, and an error is re-raised after the flag is restored.
function _G.wolf_suppress_windows(fn)
	local prev = _G.wolf_windows_suppressed
	_G.wolf_windows_suppressed = true
	local ok, err = pcall(fn)
	_G.wolf_windows_suppressed = prev
	if not prev and _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if not ok then
		error(err, 0)
	end
end

-- See specs/init-lua-contract.md#wolf_setup_window_trackingchan.
function _G.wolf_setup_window_tracking(chan)
	local group = vim.api.nvim_create_augroup("WolfWindows", { clear = true })
	-- The buffers the last scan found on a page.
	local shown = {}
	-- Scans every tabpage's windows and notifies core, only at a settled point: from the scheduled
	-- delivery below, or from wolf_sync_windows once a helper's windows are made.
	local function emit_now()
		local list = {}
		for _, win in ipairs(vim.api.nvim_list_wins()) do
			local buf = vim.api.nvim_win_get_buf(win)
			local preview = false
			local src = vim.b[buf].wolf_preview_source
			if src ~= nil then
				local source_bufnr = vim.b[buf].wolf_preview_source_bufnr or -1
				-- 3rd element: the SOURCE buffer's full-width flag, so the front-end caps this preview's content
				-- (`PaneContainerView.maxGridCols`, `editor_inset::MAX_GRID_COLS`) or lets it fill the pane.
				local source_full_width = false
				if source_bufnr ~= -1 and vim.api.nvim_buf_is_valid(source_bufnr) then
					source_full_width = vim.b[source_bufnr].wolf_full_width == true
				end
				preview = { source_bufnr, src, source_full_width }
			end
			local in_place = false
			if in_place_wins[win] then
				local line, char_col = window_cursor(win)
				in_place = { line, char_col }
			end
			list[#list + 1] = {
				win,
				vim.api.nvim_buf_get_name(buf),
				buf,
				vim.w[win].wolf_drawer == true,
				vim.b[buf].wolf_terminal_id or 0,
				vim.b[buf].wolf_full_width == true,
				preview,
				vim.bo[buf].filetype,
				in_place,
			}
		end
		-- A buffer newly on a page sends its tick and cursor before wolf_windows, so the page
		-- starts current rather than from values that went stale while nothing was sent.
		local sources, in_place, scratches = sweep()
		for source in pairs(sources) do
			if not shown[source] then
				emit_dirty(chan, source)
				emit_cursor_shown(chan, source)
			end
		end
		shown = sources
		-- The marks go with the last in-place window, at the scan whose report tells core so.
		for gone in pairs(in_place_bufs) do
			if not in_place[gone] then
				clear_units(gone)
				matches_sent[gone] = nil
			end
		end
		in_place_bufs = in_place
		for gone in pairs(scratch_bufs) do
			if not scratches[gone] then
				matches_sent[gone] = nil
			end
		end
		scratch_bufs = scratches
		vim.rpcnotify(chan, "wolf_windows", list)
		-- After the report, so core holds each window's buffer before it reads that window's range.
		refit_and_flush(listed_windows())
	end

	-- Coalesced via vim.schedule, but for wolf_sync_windows; see runtime/nvim/README.md#decisions
	-- and notes/runtime/nvim/init.lua.md#buffer-tracking-emits.
	local pending = false
	local function deliver_windows()
		pending = false
		if _G.wolf_windows_suppressed then
			return
		end
		emit_now()
	end
	local function emit()
		-- Suppression is checked when armed and again at delivery: a suppressed region may open between.
		if _G.wolf_windows_suppressed or pending then
			return
		end
		pending = true
		vim.schedule(deliver_windows)
	end
	-- Exposed so wolf_suppress_windows can re-emit the final state once a multi-step window build
	-- finishes, and for re-emits after a flag write, which fires no autocmd.
	_G.wolf_emit_windows = emit
	-- Emits now, then waits on a request core answers only once that emit is applied.
	-- See specs/init-lua-helpers.md#wolf_rebuild_layoutspec_json.
	function _G.wolf_sync_windows()
		if not _G.wolf_windows_suppressed then
			emit_now()
		end
		pcall(vim.rpcrequest, chan, "wolf_barrier")
	end
	vim.api.nvim_create_autocmd(
		{
			"BufEnter",
			"BufWinEnter",
			"BufFilePost",
			"FileType",
			"WinEnter",
			"WinNew",
			"WinClosed",
			"BufWinLeave",
		},
		{
			group = group,
			callback = emit,
		}
	)
	-- Initial emit so the startup window layout is reflected without a change.
	emit()
end

-- See specs/init-lua-contract.md#wolf_setup_dir_trackingchan.
function _G.wolf_setup_dir_tracking(chan)
	local group = vim.api.nvim_create_augroup("WolfDir", { clear = true })
	vim.api.nvim_create_autocmd("DirChanged", {
		group = group,
		pattern = "*",
		callback = function()
			vim.rpcnotify(chan, "wolf_cwd", vim.fn.getcwd())
		end,
	})
	-- Initial emit so the startup cwd is reflected without a :cd. Flagged `true`
	-- so core tracks-but-does-not-persist/record it.
	vim.rpcnotify(chan, "wolf_cwd", vim.fn.getcwd(), true)
end

-- See specs/init-lua-contract.md#wolf_setup_theme_trackingchan.
function _G.wolf_setup_theme_tracking(chan)
	local function group(name)
		local ok, h = pcall(vim.api.nvim_get_hl, 0, { name = name, link = false })
		if not ok or type(h) ~= "table" then
			return {}
		end
		return h
	end

	-- g:terminal_color_N as a packed color, -1 when unset or not a color.
	local function terminal_color(n)
		local value = vim.g["terminal_color_" .. n]
		if type(value) ~= "string" or value == "" then
			return -1
		end
		local ok, color = pcall(vim.api.nvim_get_color_by_name, value)
		if not ok or type(color) ~= "number" or color < 0 then
			return -1
		end
		return color
	end

	-- The groups a preview's colours fall back through, in the order core decodes them.
	local preview_groups = {
		"@markup.heading.1.markdown",
		"@markup.heading.2.markdown",
		"@markup.heading.3.markdown",
		"@markup.heading.4.markdown",
		"@markup.heading.5.markdown",
		"@markup.heading.6.markdown",
		"@markup.link.label.markdown_inline",
		"@markup.raw.markdown_inline",
		"OrlandoCodeBlock",
		"@markup.raw.block.markdown",
		"@markup.quote.markdown",
		"WinSeparator",
		"StatusLine",
	}

	-- The link label's attributes, after its sp, in the order core decodes them.
	local label_attributes = {
		"bold",
		"italic",
		"underline",
		"undercurl",
		"underdouble",
		"underdotted",
		"underdashed",
		"strikethrough",
		"reverse",
	}

	local last_sent = nil
	local function emit(changed_only)
		local cursor = group("WolfCursor")
		local titlebar = group("WolfTitlebar")
		local float = group("NormalFloat")
		local payload = {
			cursor.fg or -1,
			cursor.bg or -1,
			titlebar.fg or -1,
			titlebar.bg or -1,
			float.fg or -1,
			float.bg or -1,
		}
		for n = 0, 15 do
			payload[#payload + 1] = terminal_color(n)
		end
		for _, name in ipairs(preview_groups) do
			local h = group(name)
			payload[#payload + 1] = h.fg or -1
			payload[#payload + 1] = h.bg or -1
		end
		local label = group("@markup.link.label.markdown_inline")
		payload[#payload + 1] = label.sp or -1
		for _, name in ipairs(label_attributes) do
			payload[#payload + 1] = label[name] == true
		end
		payload[#payload + 1] = vim.o.background
		local key = table.concat(vim.tbl_map(tostring, payload), ",")
		if changed_only and key == last_sent then
			return
		end
		last_sent = key
		vim.rpcnotify(chan, "wolf_theme", (table.unpack or unpack)(payload))
	end

	local group_id = vim.api.nvim_create_augroup("WolfTheme", { clear = true })
	vim.api.nvim_create_autocmd("ColorScheme", {
		group = group_id,
		pattern = "*",
		callback = function()
			emit(false)
		end,
	})
	-- A background flip under Neovim's built-in colorscheme fires no ColorScheme, only this.
	vim.api.nvim_create_autocmd("OptionSet", {
		group = group_id,
		pattern = "background",
		callback = function()
			emit(false)
		end,
	})
	-- Orlando links OrlandoCodeBlock only once it attaches to a markdown buffer. Only a change is
	-- sent, since core drops its code-block highlights at every wolf_theme.
	vim.api.nvim_create_autocmd("FileType", {
		group = group_id,
		pattern = "markdown",
		callback = function()
			vim.schedule(function()
				emit(true)
			end)
		end,
	})
	-- Initial emit so the startup colorscheme is reflected without a change.
	emit(false)
end

-- Never return an empty table for a block (msgpack reads it as a map): use false. Module level on
-- purpose; see specs/init-lua-helpers.md#wolf_highlight_code_blocksblocks.
function _G.wolf_highlight_code_blocks(blocks)
	-- Resolve a capture to its style via @name, trimming dotted suffixes like treesitter's fallback.
	-- nil when there is no fg and no emphasis, so no empty <span style=""> is emitted.
	local function resolve(name)
		local hl = nil
		local candidate = name
		while candidate ~= nil and candidate ~= "" do
			local ok, h = pcall(vim.api.nvim_get_hl, 0, { name = "@" .. candidate, link = false })
			if ok and type(h) == "table" and next(h) ~= nil then
				hl = h
				break
			end
			candidate = candidate:match("^(.*)%.[^.]*$")
		end
		if hl == nil then
			return nil
		end
		local fg = hl.fg or -1
		local bold = hl.bold == true
		local italic = hl.italic == true
		local underline = hl.underline == true
		if fg == -1 and not bold and not italic and not underline then
			return nil
		end
		return { fg = fg, bold = bold, italic = italic, underline = underline }
	end

	local function highlight_one(text, lang)
		if lang == nil or lang == "" then
			return false
		end
		local ok, parser = pcall(vim.treesitter.get_string_parser, text, lang)
		if not ok or parser == nil then
			return false
		end
		local query = vim.treesitter.query.get(lang, "highlights")
		if query == nil then
			return false
		end
		local ok2, trees = pcall(function()
			return parser:parse()
		end)
		if not ok2 or trees == nil or trees[1] == nil then
			return false
		end
		local root = trees[1]:root()
		local lines = vim.split(text, "\n", { plain = true })

		-- Cache resolved styles per capture name (false = a resolved-but-empty style,
		-- so we skip re-resolving). Returns the style table or nil to skip.
		local style_cache = {}
		local function resolve_cached(name)
			local cached = style_cache[name]
			if cached == nil then
				cached = resolve(name) or false
				style_cache[name] = cached
			end
			if cached == false then
				return nil
			end
			return cached
		end

		-- winners[r][col] = { style, prio, order }; order breaks priority ties so a later capture wins,
		-- as in nvim.
		local winners = {}
		local order = 0
		for id, node, metadata in query:iter_captures(root, text, 0, -1) do
			local name = query.captures[id]
			local style = resolve_cached(name)
			if style ~= nil then
				order = order + 1
				local prio = tonumber(metadata.priority) or 100
				local srow, scol, erow, ecol = node:range()
				for r = srow, erow do
					local line = lines[r + 1]
					if line ~= nil then
						local seg_start = (r == srow) and scol or 0
						local seg_end = (r == erow) and ecol or #line
						if seg_end > #line then
							seg_end = #line
						end
						local wr = winners[r]
						if wr == nil then
							wr = {}
							winners[r] = wr
						end
						for col = seg_start, seg_end - 1 do
							local incumbent = wr[col]
							if
								incumbent == nil
								or prio > incumbent.prio
								or (prio == incumbent.prio and order > incumbent.order)
							then
								wr[col] = { style = style, prio = prio, order = order }
							end
						end
					end
				end
			end
		end

		-- Coalesce each line's winning bytes into non-overlapping runs of one
		-- identical style; un-won bytes are plain gaps (no run emitted).
		local spans = {}
		for r, wr in pairs(winners) do
			local line = lines[r + 1]
			local len = (line ~= nil) and #line or 0
			local run_start = nil
			local run_style = nil
			local col = 0
			while col <= len do
				local w = (col < len) and wr[col] or nil
				local s = (w ~= nil) and w.style or nil
				if s ~= run_style then
					if run_style ~= nil then
						spans[#spans + 1] = {
							r,
							run_start,
							col,
							run_style.fg,
							run_style.bold,
							run_style.italic,
							run_style.underline,
						}
					end
					run_style = s
					run_start = col
				end
				col = col + 1
			end
		end

		if #spans == 0 then
			return false
		end
		return spans
	end

	local results = {}
	for i, b in ipairs(blocks) do
		local ok, res = pcall(highlight_one, b[1], b[2])
		if ok then
			results[i] = res
		else
			results[i] = false
		end
	end
	return results
end

-- Whole-word, ':'-only abbreviation of `word` to `replacement`; any other cmdline is left alone.
local function abbrev(word, replacement)
	vim.cmd(string.format(
		"cnoreabbrev <expr> %s (getcmdtype()==':' && getcmdline()==%q) ? %q : %q",
		word,
		word,
		replacement,
		word
	))
end

-- Echoes a pcall error's `E<n>:` text into the message history, which shows as a toast.
local function echo_error(err)
	local msg = tostring(err)
	vim.api.nvim_echo({ { msg:match("E%d+:.*") or msg, "ErrorMsg" } }, true, {})
end

-- Whether closing `win` leaves its tab a pane: the drawer is in no pane tree, so it never counts.
-- See specs/terminal-panes.md#the-drawer
local function closable(win)
	win = win == 0 and vim.api.nvim_get_current_win() or win
	local drawer = vim.w[win].wolf_drawer == true
	for _, w in ipairs(vim.api.nvim_tabpage_list_wins(vim.api.nvim_win_get_tabpage(win))) do
		if w ~= win and (drawer or vim.w[w].wolf_drawer ~= true) then
			return true
		end
	end
	return false
end

-- The name Vim's E162 gives buffer `b`: its buf_spname, else its file name.
local function refusal_name(b)
	local bt = vim.bo[b].buftype
	if bt == "quickfix" then
		if b == vim.fn.getqflist({ qfbufnr = 0 }).qfbufnr then
			return "[Quickfix List]"
		end
		return "[Location List]"
	end
	local name = vim.fn.bufname(b)
	if name ~= "" then
		return name
	end
	if bt == "prompt" then
		return "[Prompt]"
	end
	if bt == "acwrite" then
		return "[Scratch]"
	end
	return "[No Name]"
end

-- The first modified buffer of this Neovim but `skip`, the tab's: the current buffer, then the
-- tabpage's windows, then all, or nil. Neovim never marks a nofile or terminal buffer modified.
local function first_unsaved(skip)
	local order = { vim.api.nvim_get_current_buf() }
	for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
		order[#order + 1] = vim.api.nvim_win_get_buf(w)
	end
	vim.list_extend(order, vim.api.nvim_list_bufs())
	for _, b in ipairs(order) do
		if b ~= skip and vim.api.nvim_buf_is_valid(b) and vim.bo[b].modified then
			return b
		end
	end
	return nil
end

-- Echoes Vim's E37 or E162 for first_unsaved(skip) and returns true; false, silently, with none.
local function refuse_unsaved(skip)
	local b = first_unsaved(skip)
	if b == nil then
		return false
	end
	local msg = "E37: No write since last change (add ! to override)"
	if b ~= vim.api.nvim_get_current_buf() then
		msg = string.format('E162: No write since last change for buffer "%s"', refusal_name(b))
	end
	vim.api.nvim_echo({ { msg, "ErrorMsg" } }, true, {})
	return true
end

function _G.wolf_refuse_unsaved()
	return refuse_unsaved(nil)
end

-- Close Window's and Quit's silent ask: whether this tab holds an unsaved buffer, echoing nothing.
function _G.wolf_has_unsaved()
	return first_unsaved(nil) ~= nil
end

-- The buffer Neovim 0.12's do_buffer_ext shows in `win` when `:bd` deletes its buffer, or nil
-- for a new empty one. `targets` is a set of the buffers being deleted.
local function bdelete_replacement(win, targets)
	local x = vim.api.nvim_win_get_buf(win)
	local function candidate(b)
		return vim.api.nvim_buf_is_valid(b)
			and b ~= x
			and not targets[b]
			and vim.bo[b].buflisted
			and vim.bo[b].buftype ~= "quickfix"
	end
	local unloaded = nil
	local jumps, idx = unpack(vim.fn.getjumplist(win))
	local clean = ("," .. vim.o.jumpoptions .. ","):find(",clean,", 1, true) ~= nil
	local list = {}
	for i, j in ipairs(jumps) do
		-- As mark_jumplist_forget_file, which only 'jumpoptions' clean runs.
		if clean and targets[j.bufnr] then
			if idx > #list then
				idx = idx - 1
			end
		else
			table.insert(list, j.bufnr)
		end
	end
	local n = #list
	if n > 0 then
		local start, count
		if clean then
			start, count = math.min(idx, n - 1), n
		else
			start, count = (idx - 1) % n, idx < n and n - 1 or n
		end
		for k = 0, count - 1 do
			local b = list[(start - k) % n + 1]
			if candidate(b) then
				if vim.api.nvim_buf_is_loaded(b) then
					return b
				end
				unloaded = unloaded or b
			end
		end
	end
	local help = vim.bo[x].buftype == "help"
	local bufs = vim.api.nvim_list_bufs()
	local after, before = {}, {}
	for _, b in ipairs(bufs) do
		if b > x then
			table.insert(after, b)
		elseif b < x then
			table.insert(before, 1, b)
		end
	end
	for _, b in ipairs(vim.list_extend(after, before)) do
		if candidate(b) and (vim.bo[b].buftype == "help") == help then
			if vim.api.nvim_buf_is_loaded(b) then
				return b
			end
			unloaded = unloaded or b
		end
	end
	if unloaded ~= nil then
		return unloaded
	end
	for _, b in ipairs(bufs) do
		if candidate(b) then
			return b
		end
	end
	return nil
end

-- `wolf --wait` ids by waited buffer, and the channel their ends go to; set by wolf_setup_layout.
local waits = {}
local wait_chan = nil

-- Ends every wait on `buf` with `status`; core answers each command.
local function end_waits(buf, status)
	local ids = waits[buf]
	waits[buf] = nil
	if ids ~= nil then
		pcall(vim.rpcnotify, wait_chan, "wolf_wait_ended", ids, status)
	end
end

-- The listed buffer named `path` once both go through `norm`, or nil.
local function listed_buf_named(path, norm)
	local want = norm(path)
	for _, buf in ipairs(vim.api.nvim_list_bufs()) do
		local name = vim.api.nvim_buf_get_name(buf)
		if name ~= "" and vim.bo[buf].buflisted and norm(name) == want then
			return buf
		end
	end
	return nil
end

-- Matches by full path, then resolved, never by bufnr(path), which pattern-matches. A path with
-- no listed buffer ends its wait with 1.
function _G.wolf_wait_register(path, id)
	local function full(p)
		return vim.fn.fnamemodify(p, ":p")
	end
	local buf = listed_buf_named(path, full)
		or listed_buf_named(path, function(p)
			return vim.fn.resolve(full(p))
		end)
	if buf == nil then
		pcall(vim.rpcnotify, wait_chan, "wolf_wait_ended", { id }, 1)
		return
	end
	waits[buf] = waits[buf] or {}
	table.insert(waits[buf], id)
end

-- See specs/init-lua-contract.md#wolf_setup_layoutchan; split, close and focus are asymmetric.
function _G.wolf_setup_layout(chan)
	wait_chan = chan
	-- 'h' = :split (stacked), 'v' = :vsplit. With `cmd`, a parsed split, it runs that instead and
	-- reports only a window it made, both handles once nvim has split. Returns whether it split.
	local function do_split(orient, cmd)
		local from = vim.api.nvim_get_current_win()
		if cmd == nil then
			vim.cmd(orient == "h" and "split" or "vsplit")
		else
			local before = {}
			for _, w in ipairs(vim.api.nvim_list_wins()) do
				before[w] = true
			end
			-- A tab's Neovim holds one tabpage, so a :tab split splits in it.
			cmd.mods.tab = -1
			local ok, err = pcall(vim.api.nvim_cmd, cmd, {})
			if not ok then
				echo_error(err)
			end
			if before[vim.api.nvim_get_current_win()] then
				return false
			end
		end
		vim.rpcnotify(chan, "wolf_layout", {
			action = "split",
			orientation = orient,
			from = from,
			win = vim.api.nvim_get_current_win(),
		})
		return true
	end
	local function split_horizontal()
		return do_split("h")
	end
	local function split_vertical()
		return do_split("v")
	end
	-- :new's empty buffer, as Neovim's own <C-w>n gives.
	local function split_new()
		return do_split("h", vim.api.nvim_parse_cmd("new", {}))
	end

	-- CLOSE: guarded against closing the tab's last pane. No intent. Returns whether it closed.
	local function do_close(win)
		win = win or 0
		local closes = closable(win)
		if closes then
			vim.api.nvim_win_close(win, false)
		end
		return closes
	end

	-- specs/sessions.md#the-server-process: set in a session server's Neovim alone.
	local session_server = vim.env.WOLF_SESSION_SERVER == "1"

	-- A failed write or close is echoed and aborts the quit; `write` is a parsed write command, or
	-- true for :write. all=true closes the tab whatever the pane count.
	local function do_quit(opts)
		if opts.write then
			local write = opts.write
			if write == true then
				write = (opts.all and "wall" or "write") .. (opts.force and "!" or "")
			end
			local ok, err = pcall(vim.cmd, write)
			if not ok then
				echo_error(err)
				return false
			end
		end
		local win = opts.win or vim.api.nvim_get_current_win()
		if not opts.all and closable(win) then
			local closed, err = pcall(vim.api.nvim_win_close, win, opts.force or false)
			if not closed then
				echo_error(err)
			end
			return closed
		end
		-- The tab's close refuses on any unsaved buffer, but a forced :q skips its own window's and :qa!
		-- all; a session server's :q skips the check, since it detaches the tab and loses nothing.
		local checks = opts.all or not session_server
		local skip = opts.force and vim.api.nvim_win_get_buf(win) or nil
		if checks and not (opts.force and opts.all) and refuse_unsaved(skip) then
			return false
		end
		-- With 0 (specs/cli-and-file-open.md#6-waiting), before close_tab's shutdown ends them with 1.
		-- See notes/runtime/nvim/init.lua.md#waits-end-before-the-tab-closes
		for _, buf in ipairs(vim.api.nvim_list_bufs()) do
			end_waits(buf, 0)
		end
		-- The server ends the session or refuses: specs/sessions.md#ending-from-neovim
		if session_server and opts.all then
			vim.rpcnotify(chan, "wolf_end_session", opts.force == true)
		else
			vim.rpcnotify(chan, "wolf_command", "close_tab")
		end
		return true
	end

	-- FOCUS: PURE intent. Do NOT change nvim focus here; just report the request.
	local function do_focus(dir)
		vim.rpcnotify(chan, "wolf_layout", {
			action = "focus_dir",
			dir = dir,
			from = vim.api.nvim_get_current_win(),
		})
	end

	-- The split commands' entry. A terminal pane's split is core's, because core starts the new
	-- session; core's router also refuses the drawer's.
	local function split_pane(orient)
		local id = vim.b[vim.api.nvim_get_current_buf()].wolf_terminal_id
		if id ~= nil then
			vim.rpcnotify(chan, "wolf_terminal_split", id, orient)
		else
			do_split(orient)
		end
	end

	-- No from/orientation: the front-end holds the drawer outside its PaneTree as a root-bottom pane.
	local function emit_drawer(win)
		vim.rpcnotify(chan, "wolf_layout", {
			action = "drawer_open",
			win = win,
		})
	end

	-- Globals for the terminal, preview and other-pane helpers and for wolf_toggle_terminal.
	_G.wolf_do_split = do_split
	_G.wolf_split_pane = split_pane
	_G.wolf_do_close = do_close
	_G.wolf_do_quit = do_quit
	-- Close Tab closes no window, so it ends no wait: the tab's shutdown ends each with 1.
	-- See specs/cli-and-file-open.md#6-waiting
	_G.wolf_close_tab = function()
		if _G.wolf_refuse_unsaved() then
			return false
		end
		vim.rpcnotify(chan, "wolf_command", "close_tab")
		return true
	end
	-- Close Pane: a pane closable() lets go closes as <C-w>c closes it; the tab's last pane takes
	-- :q's path, so it refuses unsaved changes or ends the waits with 0 and notifies close_tab.
	_G.wolf_close_pane = function()
		if closable(0) then
			do_close()
		else
			do_quit({})
		end
	end
	_G.wolf_do_focus = do_focus
	_G.wolf_emit_drawer = emit_drawer

	-- Normal-mode window chords. `noremap` (the default) fully replaces the native
	-- behavior, so a focus chord is genuinely a no-op-on-nvim pure intent.
	local map = vim.keymap.set
	local silent = { silent = true }
	map("n", "<C-w>s", function() do_split("h") end, silent)
	map("n", "<C-w><C-s>", function() do_split("h") end, silent)
	map("n", "<C-w>v", function() do_split("v") end, silent)
	map("n", "<C-w><C-v>", function() do_split("v") end, silent)
	map("n", "<C-w>c", function() do_close() end, silent)
	map("n", "<C-w>q", function() do_close() end, silent)
	map("n", "<C-w>h", function() do_focus("left") end, silent)
	map("n", "<C-w><Left>", function() do_focus("left") end, silent)
	map("n", "<C-w>j", function() do_focus("down") end, silent)
	map("n", "<C-w><Down>", function() do_focus("down") end, silent)
	map("n", "<C-w>k", function() do_focus("up") end, silent)
	map("n", "<C-w><Up>", function() do_focus("up") end, silent)
	map("n", "<C-w>l", function() do_focus("right") end, silent)
	map("n", "<C-w><Right>", function() do_focus("right") end, silent)
	map("n", "<C-w>S", split_horizontal, silent)
	map("n", "<C-w>n", split_new, silent)
	map("n", "<C-w><C-n>", split_new, silent)
	map("n", "<C-w><C-q>", function() do_close() end, silent)
	-- Visual mode leaves first, so the normal-mode maps take every window chord: a Lua-callback x map
	-- would leave its new window in Visual mode.
	map("x", "<C-w>", "<Esc><C-w>", { remap = true, silent = true })

	-- Native ZZ/ZQ quit Neovim on a tab's last pane, a crash. ZZ is :x writing only a modified
	-- buffer; ZQ is :q!.
	map("n", "ZZ", function() do_quit({ write = vim.bo.modified }) end, silent)
	map("n", "ZQ", function() do_quit({ force = true }) end, silent)

	-- Neovim keeps only a tabpage's last window, which the drawer stops a pane being, so the tab's
	-- last pane is shown Neovim's pick first. See runtime/nvim/README.md#decisions
	local function do_bdelete(cmd, o)
		local cur = vim.api.nvim_get_current_win()
		local shown = vim.api.nvim_get_current_buf()
		local nums, targets, doomed = {}, {}, {}
		if #o.fargs == 0 then
			nums[1] = shown
		end
		-- As Neovim's do_bufdel, which stops at the first name that matches no buffer.
		for i, arg in ipairs(o.fargs) do
			local b = arg:match("^%d+$") and tonumber(arg) or vim.fn.bufnr(arg)
			if b < 0 then
				break
			end
			nums[i] = b
		end
		for _, b in ipairs(nums) do
			if b > 0 and vim.api.nvim_buf_is_valid(b) then
				targets[b] = true
				doomed[b] = o.bang or not vim.bo[b].modified
			end
		end
		local native = cmd .. (o.bang and "!" or "") .. " " .. o.args
		local drawer, every = false, true
		for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
			if vim.w[w].wolf_drawer == true then
				drawer = true
			elseif not doomed[vim.api.nvim_win_get_buf(w)] then
				every = false
			end
		end
		if drawer and every and vim.w[cur].wolf_drawer ~= true then
			local r = bdelete_replacement(cur, targets)
			local created = r == nil
			r = r or vim.api.nvim_create_buf(true, false)
			if not pcall(vim.cmd, (o.bang and "buffer! " or "buffer ") .. r) and created then
				pcall(vim.api.nvim_buf_delete, r, { force = true })
			end
			-- By number once switched, since `%`, `#` or no argument would by then name other buffers.
			-- A target the switch wiped (bufhidden=wipe) is left out.
			local words, left = {}, false
			for i = 1, math.max(#o.fargs, 1) do
				local b = nums[i]
				if b == nil then
					table.insert(words, o.fargs[i])
				elseif not targets[b] or vim.api.nvim_buf_is_valid(b) then
					left = left or targets[b] == true
					table.insert(words, tostring(b))
				end
			end
			if not left then
				return
			end
			native = cmd .. (o.bang and "!" or "") .. " " .. table.concat(words, " ")
		end
		local ok, err = pcall(vim.cmd, native)
		if not ok then
			echo_error(err)
		end
	end
	vim.api.nvim_create_user_command("WolfBdelete", function(o)
		do_bdelete("bdelete", o)
	end, { bang = true, nargs = "*", bar = true, complete = "buffer" })
	vim.api.nvim_create_user_command("WolfBwipeout", function(o)
		do_bdelete("bwipeout", o)
	end, { bang = true, nargs = "*", bar = true, complete = "buffer" })
	for _, word in ipairs({ "bd", "bde", "bdel", "bdele", "bdelet", "bdelete" }) do
		abbrev(word, "WolfBdelete")
	end
	for _, word in ipairs({ "bw", "bwi", "bwip", "bwipe", "bwipeo", "bwipeou", "bwipeout" }) do
		abbrev(word, "WolfBwipeout")
	end

	-- The count's window, else the current one; nil, with Vim's E16, for a count past the last.
	local function target_win(p)
		local range = p.range or {}
		if #range == 0 then
			return vim.api.nvim_get_current_win()
		end
		local win = vim.fn.win_getid(range[#range])
		if win == 0 then
			vim.api.nvim_echo({ { "E16: Invalid range", "ErrorMsg" } }, true, {})
			return nil
		end
		return win
	end
	-- Modifiers are dropped, so :confirm q refuses as :q does rather than asking.
	local function quit(p)
		local win = target_win(p)
		if win == nil then
			return false
		end
		return do_quit({ force = p.bang, win = win })
	end
	-- The bang, range, arguments and modifiers all go to the write.
	local function write_quit(p)
		p.cmd = "write"
		return do_quit({ write = p, force = p.bang })
	end
	local function quit_all(p)
		return do_quit({ force = p.bang, all = true })
	end
	local function write_quit_all(p)
		p.cmd = "wall"
		return do_quit({ write = p, force = p.bang, all = true })
	end
	local function close_target(p)
		local win = target_win(p)
		if win == nil then
			return false
		end
		return do_close(win)
	end
	-- In a waited window :cq abandons the wait and keeps Neovim, which quitting would crash.
	-- See specs/cli-and-file-open.md#6-waiting
	local function cquit(p)
		local buf = vim.api.nvim_get_current_buf()
		if waits[buf] ~= nil then
			end_waits(buf, 1)
			do_bdelete("bdelete", { bang = true, args = tostring(buf), fargs = { tostring(buf) } })
		else
			vim.api.nvim_cmd(p, {})
		end
	end
	local function split_cmd(p)
		local vertical = p.cmd == "vsplit" or p.cmd == "vnew" or p.mods.vertical
		return do_split(vertical and "v" or "h", p)
	end
	-- By the full name nvim_parse_cmd gives any spelling of the command.
	local routes = {
		quit = quit,
		wq = write_quit,
		xit = write_quit,
		exit = write_quit,
		qall = quit_all,
		quitall = quit_all,
		wqall = write_quit_all,
		xall = write_quit_all,
		cquit = cquit,
		close = close_target,
		hide = close_target,
		split = split_cmd,
		vsplit = split_cmd,
		new = split_cmd,
		vnew = split_cmd,
		sview = split_cmd,
		sfind = split_cmd,
		sbuffer = split_cmd,
	}
	-- :wincmd's, by its argument; any other argument stays Neovim's.
	local wincmds = {
		q = close_target,
		c = close_target,
		s = split_horizontal,
		S = split_horizontal,
		v = split_vertical,
		n = split_new,
	}
	-- nvim_parse_cmd, but a `|` after a one-character :wincmd argument starts the next command, as
	-- :wincmd itself reads it: the parse leaves it in the argument.
	local function parse_segment(line)
		local p = vim.api.nvim_parse_cmd(line, {})
		if p.cmd == "wincmd" then
			local arg, rest = (p.args[1] or ""):match("^(%S)%s*|%s*(.*)$")
			if arg ~= nil then
				p.args[1], p.nextcmd = arg, rest
			end
		end
		return p
	end
	local function route_of(p)
		if p.cmd == "wincmd" then
			return wincmds[p.args[1]]
		end
		return routes[p.cmd]
	end
	-- `line` with its first routed `|` segment and the rest handed to :WolfEx, else unchanged.
	-- See runtime/nvim/README.md#decisions
	local function intercept(line)
		local prefix, rest = "", line
		while true do
			local ok, p = pcall(parse_segment, rest)
			if not ok then
				return line
			end
			if route_of(p) ~= nil then
				return prefix .. "WolfEx " .. rest
			end
			if p.nextcmd == "" then
				return line
			end
			prefix, rest = prefix .. rest:sub(1, #rest - #p.nextcmd), p.nextcmd
		end
	end
	-- No `bar`, so the rest of the line arrives verbatim. It is skipped when the command raises or
	-- its route returns false, as every route does when it refuses.
	vim.api.nvim_create_user_command("WolfEx", function(o)
		local ok, err = pcall(function()
			local p = parse_segment(o.args)
			local route = route_of(p)
			local done = nil
			if route ~= nil then
				done = route(p)
			else
				vim.api.nvim_cmd(p, {})
			end
			if done ~= false and p.nextcmd ~= "" then
				vim.cmd(intercept(p.nextcmd))
			end
		end)
		if not ok then
			echo_error(err)
		end
	end, { nargs = "+" })
	-- A typed, mapped or :normal line, after abbreviation, before it runs: quit, close and split
	-- route by what they parse as, whatever their spelling. See runtime/nvim/README.md#decisions
	local ex_group = vim.api.nvim_create_augroup("WolfEx", { clear = true })
	vim.api.nvim_create_autocmd("CmdlineLeave", {
		group = ex_group,
		callback = function()
			if vim.v.event.cmdtype ~= ":" or vim.v.event.abort then
				return
			end
			local line = vim.fn.getcmdline()
			local routed = intercept(line)
			if routed ~= line then
				vim.fn.setcmdline(routed)
			end
		end,
	})

	-- A waited buffer closes with its last window, or when deleted or wiped; a hide only toasts.
	local wait_group = vim.api.nvim_create_augroup("WolfWait", { clear = true })
	vim.api.nvim_create_autocmd("WinClosed", {
		group = wait_group,
		callback = function(args)
			local ok, buf = pcall(vim.api.nvim_win_get_buf, tonumber(args.match))
			if ok and waits[buf] ~= nil and #vim.fn.win_findbuf(buf) <= 1 then
				end_waits(buf, 0)
			end
		end,
	})
	vim.api.nvim_create_autocmd({ "BufDelete", "BufWipeout" }, {
		group = wait_group,
		callback = function(args)
			end_waits(args.buf, 0)
		end,
	})
	vim.api.nvim_create_autocmd("BufHidden", {
		group = wait_group,
		callback = function(args)
			local buf = args.buf
			if waits[buf] == nil then
				return
			end
			-- Scheduled past the hide. See notes/runtime/nvim/init.lua.md#a-hide-asks-core
			vim.schedule(function()
				if waits[buf] == nil or #vim.fn.win_findbuf(buf) > 0 then
					return
				end
				local ok, live = pcall(vim.rpcrequest, chan, "wolf_wait_live", waits[buf])
				if ok and type(live) == "table" then
					waits[buf] = #live > 0 and live or nil
				end
				if waits[buf] ~= nil then
					local name = vim.fn.fnamemodify(vim.api.nvim_buf_get_name(buf), ":~")
					vim.api.nvim_echo({ { "wolf --wait is still waiting for " .. name } }, true, {})
				end
			end)
		end,
	})

	-- Active-window tracking: report the focused window on every WinEnter, and emit
	-- once immediately so the startup window is reflected.
	local group = vim.api.nvim_create_augroup("WolfLayout", { clear = true })
	vim.api.nvim_create_autocmd("WinEnter", {
		group = group,
		callback = function()
			vim.rpcnotify(chan, "wolf_active_win", vim.api.nvim_get_current_win())
		end,
	})
	vim.rpcnotify(chan, "wolf_active_win", vim.api.nvim_get_current_win())
end

-- Seeding package.loaded is what makes require('wolf') resolve under --clean; a global would not.
-- See specs/init-lua-contract.md#wolf_setup_commandschan-commands.
function _G.wolf_setup_commands(chan, commands)
	-- Seed the `wolf` module so `require('wolf')` resolves under --clean.
	local wolf_tbl = package.loaded["wolf"] or {}
	package.loaded["wolf"] = wolf_tbl

	for _, pair in ipairs(commands) do
		local id = pair[1]
		local ex_command = pair[2]
		local function fire()
			vim.rpcnotify(chan, "wolf_command", id)
		end
		if id == "close_tab" then
			-- Close Tab notifies only once the tab's check passes; looked up late, so setup order is moot.
			fire = function() _G.wolf_close_tab() end
		end
		-- Lua face: require('wolf').<id>()
		wolf_tbl[id] = fire
		-- Ex-command face: :<ex_command>
		vim.api.nvim_create_user_command(ex_command, fire, { nargs = 0, force = true })
	end
end

-- See specs/init-lua-helpers.md#wolf_path_cmdcmd-path-bang-mods.
function _G.wolf_path_cmd(cmd, path, bang, mods)
	-- nvim_cmd still reads a leading `+` as +cmd and `++` as ++opt, and :tcd reads `-` and `~`.
	if path ~= "" and path:sub(1, 1) ~= "/" then
		path = "./" .. path
	end
	local ok, err = pcall(vim.api.nvim_cmd, {
		cmd = cmd,
		args = { path },
		bang = bang == true,
		mods = mods,
		magic = { file = false, bar = false },
	}, {})
	if not ok then
		echo_error(err)
	end
	return ok
end

-- See specs/init-lua-helpers.md#wolf_buf_path_cmdbuf-cmd-path-bang.
function _G.wolf_buf_path_cmd(buf, cmd, path, bang)
	if not vim.api.nvim_buf_is_valid(buf) then
		echo_error(string.format("E86: Buffer %d does not exist", buf))
		return false
	end
	return vim.api.nvim_buf_call(buf, function()
		return wolf_path_cmd(cmd, path, bang)
	end)
end

-- Applies a saved view to `win`, which must be current: winrestview acts on the current window.
-- Neovim rejects a line past the buffer but clamps an over-long column itself.
local function apply_window_view(win, line, col, top_line)
	local line_count = vim.api.nvim_buf_line_count(vim.api.nvim_win_get_buf(win))
	if type(line) == "number" then
		local clamped = math.min(math.max(line, 1), line_count)
		pcall(vim.api.nvim_win_set_cursor, win, { clamped, math.max(tonumber(col) or 0, 0) })
	end
	if type(top_line) == "number" then
		vim.fn.winrestview({ topline = math.min(math.max(top_line, 1), line_count) })
	end
end

-- A front-end calls this once it has sized the window's grid, which re-scrolls the rebuilt view.
function _G.wolf_set_window_cursor(win, line, col, top_line)
	if not vim.api.nvim_win_is_valid(win) then
		return
	end
	vim.api.nvim_win_call(win, function()
		apply_window_view(win, line, col, top_line)
	end)
	refit_and_flush({ win })
end

-- Handles come back in DFS leaf order, matching the caller's depth-first leaves; a leaf Neovim
-- cannot make returns 0. See specs/init-lua-helpers.md#wolf_rebuild_layoutspec_json.
function _G.wolf_rebuild_layout(spec_json)
	local ok, spec = pcall(vim.json.decode, spec_json)
	if not ok or spec == nil then
		return {}
	end

	local function leaf_count(node)
		if node.leaf then
			return 1
		end
		local count = 0
		for _, child in ipairs(node.children or {}) do
			count = count + leaf_count(child)
		end
		return count
	end

	local zoomed_win = nil
	local focused_win = nil
	local function realize(node)
		if node.leaf then
			local win = vim.api.nvim_get_current_win()
			if node.zoomed == true and zoomed_win == nil then
				zoomed_win = win
			end
			if node.focused == true and focused_win == nil then
				focused_win = win
			end
			if node.terminal then
				-- Core starts the session and binds it here once the handles return; path is its cwd.
				return { win }
			end
			-- A load that raises keeps the window and the inherited buffer, so the leaf still returns it.
			local loaded, err = pcall(function()
				if node.preview and node.path ~= nil and node.path ~= "" then
					-- Converts this window into a preview in place, keeping its handle for the DFS order.
					wolf_preview_file(win, node.path)
				elseif node.path ~= nil and node.path ~= "" then
					wolf_path_cmd("edit", node.path)
					local cursor = type(node.cursor) == "table" and node.cursor or {}
					apply_window_view(win, cursor.line, cursor.col, node.top_line)
				end
			end)
			if not loaded then
				echo_error(err)
			end
			return { win }
		end

		local children = node.children or {}
		local n = #children
		local vertical = node.orientation == "v"

		-- Regions open rightbelow, so they read left-to-right / top-to-bottom, child 0 first. The first
		-- split Neovim refuses, as for want of room, ends the regions.
		local regions = { vim.api.nvim_get_current_win() }
		for _ = 2, n do
			local split, err = pcall(function()
				vim.api.nvim_set_current_win(regions[#regions])
				vim.cmd(vertical and "rightbelow vsplit" or "rightbelow split")
			end)
			if not split then
				echo_error(err)
				break
			end
			regions[#regions + 1] = vim.api.nvim_get_current_win()
		end

		-- Recurse into each region, gathering the DFS leaf handles in order; a child with no region
		-- gives a 0 per leaf under it.
		local handles = {}
		for i = 1, n do
			if regions[i] ~= nil then
				vim.api.nvim_set_current_win(regions[i])
				for _, h in ipairs(realize(children[i])) do
					handles[#handles + 1] = h
				end
			else
				for _ = 1, leaf_count(children[i]) do
					handles[#handles + 1] = 0
				end
			end
		end
		return handles
	end

	local handles = realize(spec)
	-- A zoom wins over a focus. Its WinEnter reports the window ahead of the barrier, so no focus
	-- move is left in flight.
	local current_win = zoomed_win or focused_win
	if current_win ~= nil and vim.api.nvim_win_is_valid(current_win) then
		vim.api.nvim_set_current_win(current_win)
	end
	-- Core reports every returned window before the RPC answers.
	if _G.wolf_sync_windows then
		_G.wolf_sync_windows()
	end
	return handles
end

-- A terminal's placeholder: unlisted, unnamed and nofile, so the path trackers never see it.
-- bufhidden=hide: closing its window hides the terminal, which keeps running.
local function placeholder_buf(id)
	local buf = vim.api.nvim_create_buf(false, true)
	vim.bo[buf].bufhidden = "hide"
	vim.bo[buf].modifiable = false
	vim.bo[buf].swapfile = false
	vim.b[buf].wolf_terminal_id = id
	vim.b[buf].wolf_full_width = true
	return buf
end

-- The buffer bound to terminal id, or nil.
local function find_placeholder(id)
	for _, b in ipairs(vim.api.nvim_list_bufs()) do
		if vim.api.nvim_buf_is_valid(b) and vim.b[b].wolf_terminal_id == id then
			return b
		end
	end
	return nil
end

-- Ids wolf_terminal_exited has handled. Ids are never reused, so a bind or toggle of one is late.
local exited_terminals = {}

-- Keeps placeholder buf in window keep alone: every other window showing it falls back to its
-- alternate buffer, or a new empty one, and a drawer closes. See specs/terminal-panes.md
local function release_terminal(buf, keep)
	for _, w in ipairs(vim.api.nvim_list_wins()) do
		if w ~= keep and vim.api.nvim_win_is_valid(w) and vim.api.nvim_win_get_buf(w) == buf then
			if vim.w[w].wolf_drawer == true then
				pcall(vim.api.nvim_win_close, w, false)
			else
				local alt = vim.api.nvim_win_call(w, function()
					return vim.fn.bufnr("#")
				end)
				-- A placeholder alternate would show, or move, another terminal unasked.
				if alt <= 0 or alt == buf or not vim.api.nvim_buf_is_valid(alt) or vim.b[alt].wolf_terminal_id ~= nil then
					alt = vim.api.nvim_create_buf(true, false)
				end
				pcall(vim.api.nvim_win_set_buf, w, alt)
			end
		end
	end
end

-- Opens, focuses or hides the drawer on terminal id. See specs/terminal-panes.md#the-drawer.
function _G.wolf_toggle_terminal(id)
	if exited_terminals[id] then
		return
	end
	local drawer = nil
	for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
		if vim.w[w].wolf_drawer == true then
			drawer = w
			break
		end
	end
	if drawer ~= nil and vim.b[vim.api.nvim_win_get_buf(drawer)].wolf_terminal_id == id then
		if drawer == vim.api.nvim_get_current_win() then
			-- Hiding keeps the terminal: its placeholder is bufhidden=hide.
			pcall(vim.api.nvim_win_close, drawer, false)
		else
			-- As a FocusWin does: its WinEnter reports it, and both front-ends follow the current window.
			vim.api.nvim_set_current_win(drawer)
		end
		return
	end
	-- Suppressed: the build's synchronous WinNew / BufEnter would report an untagged window.
	wolf_suppress_windows(function()
		if drawer ~= nil then
			vim.api.nvim_set_current_win(drawer)
		else
			vim.cmd("botright " .. math.max(1, math.floor(vim.o.lines / 3)) .. "split")
			vim.w.wolf_drawer = true
		end
		local buf = find_placeholder(id) or placeholder_buf(id)
		release_terminal(buf, vim.api.nvim_get_current_win())
		vim.api.nvim_win_set_buf(0, buf)
	end)
	-- This intent is what makes the drawer visible; guarded until wolf_setup_layout has run.
	if _G.wolf_emit_drawer then
		_G.wolf_emit_drawer(vim.api.nvim_get_current_win())
	end
	-- The autocmds fired while the build was suppressed, before the window was tagged.
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
end

-- Core terminals show in placeholder windows; core owns the pty and the shell.
-- See specs/terminal-panes.md#terminal-panes-in-the-pane-tree.
function _G.wolf_setup_terminals(chan)
	local group = vim.api.nvim_create_augroup("WolfTerminals", { clear = true })
	-- Keeps a terminal shown by :buffer, or any route that bypasses the helpers, in one window.
	vim.api.nvim_create_autocmd("BufWinEnter", {
		group = group,
		callback = function(args)
			local buf = args.buf
			if vim.b[buf].wolf_terminal_id == nil then
				return
			end
			local win = vim.api.nvim_get_current_win()
			-- Deferred: closing the drawer inside the BufWinEnter of nvim_win_set_buf into another window
			-- leaves Neovim's current buffer stale, so a later :buffer does nothing.
			vim.schedule(function()
				if vim.api.nvim_win_is_valid(win) and vim.api.nvim_win_get_buf(win) == buf then
					release_terminal(buf, win)
				end
			end)
		end,
	})
	-- Core starts a terminal in the tab's cwd and binds it here.
	function _G.wolf_open_terminal()
		pcall(vim.rpcnotify, chan, "wolf_terminal_open", vim.api.nvim_get_current_win())
	end
	-- Every prefix down to `te`; `:terminal <cmd>` expands too and fails as Lua, so only a
	-- scripted `:terminal` still makes a Neovim terminal.
	abbrev("terminal", "lua wolf_open_terminal()")
	abbrev("termina", "lua wolf_open_terminal()")
	abbrev("termin", "lua wolf_open_terminal()")
	abbrev("termi", "lua wolf_open_terminal()")
	abbrev("term", "lua wolf_open_terminal()")
	abbrev("ter", "lua wolf_open_terminal()")
	abbrev("te", "lua wolf_open_terminal()")
end

-- Returns the window the placeholder went into, or 0. Ends with wolf_sync_windows, so core's
-- snapshot holds the binding when the RPC answers.
function _G.wolf_terminal_bind(id, win, split)
	if exited_terminals[id] then
		return 0
	end
	if win == 0 then
		win = vim.api.nvim_get_current_win()
	end
	if not vim.api.nvim_win_is_valid(win) then
		return 0
	end
	local target = 0
	local created = nil
	local ok = pcall(wolf_suppress_windows, function()
		local buf = find_placeholder(id)
		if buf == nil then
			buf = placeholder_buf(id)
			created = buf
		end
		local into = win
		if split == "h" or split == "v" then
			vim.api.nvim_set_current_win(win)
			_G.wolf_do_split(split)
			into = vim.api.nvim_get_current_win()
		end
		release_terminal(buf, into)
		vim.api.nvim_win_set_buf(into, buf)
		target = into
	end)
	if not ok then
		target = 0
		if created ~= nil and vim.api.nvim_buf_is_valid(created) then
			pcall(vim.api.nvim_buf_delete, created, { force = true })
		end
	end
	-- The autocmds fired while the build was suppressed, before the buffer was tagged.
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	if _G.wolf_sync_windows then
		_G.wolf_sync_windows()
	end
	return target
end

-- A terminal's shell exited: close its windows, but give the tab's last pane, the drawer not
-- counting, an empty buffer.
function _G.wolf_terminal_exited(id)
	exited_terminals[id] = true
	local count = 0
	for _, win in ipairs(vim.api.nvim_list_wins()) do
		if vim.api.nvim_win_is_valid(win) and vim.b[vim.api.nvim_win_get_buf(win)].wolf_terminal_id == id then
			local ok
			if closable(win) then
				ok = pcall(vim.api.nvim_win_close, win, true)
			else
				-- Not :enew, which reuses an empty unnamed buffer in place and so keeps the placeholder.
				ok = pcall(function()
					vim.api.nvim_win_set_buf(win, vim.api.nvim_create_buf(true, false))
				end)
			end
			if ok then
				count = count + 1
			end
		end
	end
	-- A hidden placeholder outlives its windows; deleting it leaves none naming an exited terminal.
	for _, b in ipairs(vim.api.nvim_list_bufs()) do
		if vim.api.nvim_buf_is_valid(b) and vim.b[b].wolf_terminal_id == id then
			pcall(vim.api.nvim_buf_delete, b, { force = true })
		end
	end
	return count
end

-- Closes a placeholder window, refusing the tab's last pane as wolf_do_close does.
function _G.wolf_terminal_close(win)
	if not vim.api.nvim_win_is_valid(win) then
		return 0
	end
	if closable(win) then
		pcall(vim.api.nvim_win_close, win, false)
	end
	return 0
end

-- See specs/init-lua-helpers.md#wolf_toggle_full_width.
function _G.wolf_toggle_full_width()
	local cur = vim.api.nvim_get_current_buf()
	-- Resolve the effective buffer: the SOURCE buffer when the current pane is a
	-- preview scratch, else the current buffer.
	local buf = cur
	local source_bufnr = vim.b[cur].wolf_preview_source_bufnr
	if source_bufnr ~= nil and vim.api.nvim_buf_is_valid(source_bufnr) then
		buf = source_bufnr
	end
	vim.b[buf].wolf_full_width = not (vim.b[buf].wolf_full_width == true)
	-- Re-emit the current file and the windows, which the toggle affects (guarded: the emitters only
	-- exist once their respective setup helpers have run).
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
end

-- See specs/init-lua-contract.md#wolf_setup_tabschan; the tabpage lockout is under Decisions.
function _G.wolf_setup_tabs(chan)
	local group = vim.api.nvim_create_augroup("WolfTabs", { clear = true })
	-- The tab-local directory, else the global one; a window's :lcd does not move it.
	local function emit_tab_cwd()
		vim.rpcnotify(chan, "wolf_tab_cwd", vim.fn.getcwd(-1, 0))
	end
	vim.api.nvim_create_autocmd("DirChanged", { group = group, callback = emit_tab_cwd })
	-- Initial emit so the startup tab cwd is reflected without a change.
	emit_tab_cwd()

	-- Lock out the nvim-internal tabpage navigation/creation chords. `noremap`
	-- (the default) fully replaces the native behavior.
	local map = vim.keymap.set
	local silent = { silent = true }
	for _, lhs in ipairs({ "gt", "gT", "<C-w>gt", "<C-w>gT", "<C-PageUp>", "<C-PageDown>" }) do
		map("n", lhs, "<Nop>", silent)
	end

	-- Typed :tab* commands expand to an empty line; whole-word matching leaves :tcd/:lcd/:cd alone.
	local function lock(word)
		vim.cmd(string.format(
			"cnoreabbrev <expr> %s (getcmdtype()==':' && getcmdline()==%q) ? %q : %q",
			word,
			word,
			"",
			word
		))
	end
	for _, w in ipairs({ "tabnew", "tabnext", "tabprevious", "tabonly", "tabclose", "tabmove" }) do
		lock(w)
	end
end

-- See specs/init-lua-contract.md#wolf_setup_open_fileschan.
function _G.wolf_setup_open_files(chan)
	local group = vim.api.nvim_create_augroup("WolfOpenFiles", { clear = true })

	local function buf_is_preview(buf)
		local ok, val = pcall(vim.api.nvim_buf_get_var, buf, "wolf_preview_source")
		return ok and val ~= nil
	end

	-- Instance-wide buflisted set: survives an :edit that hides a listed buffer, unlike a window scan.
	local function listed_files()
		local seen = {}
		local files = {}
		for _, info in ipairs(vim.fn.getbufinfo({ buflisted = 1 })) do
			local buf = info.bufnr
			local name = info.name
			local special = vim.bo[buf].buftype ~= ""
			if name ~= nil and name ~= "" and not special and not buf_is_preview(buf) and not seen[name] then
				seen[name] = true
				files[#files + 1] = name
			end
		end
		return files
	end

	local function emit()
		local active_path = ""
		local abuf = vim.api.nvim_get_current_buf()
		if vim.bo[abuf].buftype == "" and not buf_is_preview(abuf) then
			active_path = vim.api.nvim_buf_get_name(abuf)
		end
		vim.rpcnotify(chan, "wolf_open_files", active_path, listed_files())
	end

	vim.api.nvim_create_autocmd({
		"BufEnter",
		"BufWinEnter",
		"BufWritePost",
		"BufFilePost",
		"WinEnter",
	}, {
		group = group,
		callback = emit,
	})
	-- BufDelete fires while its buffer is still listed, so this emit waits until the delete is done.
	vim.api.nvim_create_autocmd("BufDelete", {
		group = group,
		callback = function()
			vim.schedule(emit)
		end,
	})
	-- Initial emit so the startup open-file set is reflected without an event.
	emit()
end

-- See specs/init-lua-contract.md#wolf_setup_fs_eventschan.
function _G.wolf_setup_fs_events(chan)
	local group = vim.api.nvim_create_augroup("WolfFsEvents", { clear = true })
	vim.api.nvim_create_autocmd({ "BufWritePost", "BufFilePost", "BufDelete" }, {
		group = group,
		callback = function(args)
			-- Skip non-file buffers. pcall because args.buf can be invalid on BufDelete; failing open is safe:
			-- an extra rescan is harmless, a missed one is the bug.
			local ok, buftype = pcall(function()
				return vim.bo[args.buf].buftype
			end)
			if ok and buftype ~= "" then
				return
			end
			pcall(vim.rpcnotify, chan, "wolf_fs_changed", { args.event, vim.fn.fnamemodify(args.file, ":p") })
		end,
	})
	-- Path-less, so its own callback. "", not fnamemodify("", ":p"), which fabricates the cwd; the
	-- element must be present or core drops the 1-element payload.
	vim.api.nvim_create_autocmd({ "ShellCmdPost", "FocusGained" }, {
		group = group,
		callback = function(args)
			pcall(vim.rpcnotify, chan, "wolf_fs_changed", { args.event, "" })
		end,
	})
end

-- See specs/init-lua-contract.md#wolf_setup_view_tracking.
function _G.wolf_setup_view_tracking()
	local view_cache = {}

	local group = vim.api.nvim_create_augroup("WolfView", { clear = true })

	-- Capture the view of the pane/buffer being LEFT, keyed by (win, buf).
	vim.api.nvim_create_autocmd({ "BufLeave", "WinLeave" }, {
		group = group,
		callback = function()
			local win = vim.api.nvim_get_current_win()
			local buf = vim.api.nvim_win_get_buf(win)
			view_cache[win] = view_cache[win] or {}
			view_cache[win][buf] = vim.fn.winsaveview()
		end,
	})

	-- Prune a window's cache when it closes (ev.match is the closing window id).
	vim.api.nvim_create_autocmd("WinClosed", {
		group = group,
		callback = function(ev)
			view_cache[tonumber(ev.match)] = nil
		end,
	})

	-- Keyed on (win, buf) so a pane never borrows another pane's scroll. Returns pcall's ok flag; see
	-- specs/init-lua-helpers.md#wolf_switch_bufferwin-buf.
	function _G.wolf_switch_buffer(win, buf)
		local ok = pcall(function()
			-- A buffer win already shows keeps its live view, which a cached one, if any, predates.
			if vim.api.nvim_win_get_buf(win) == buf then
				return
			end
			vim.api.nvim_win_set_buf(win, buf)
			if view_cache[win] and view_cache[win][buf] then
				local view = view_cache[win][buf]
				vim.api.nvim_win_call(win, function()
					vim.fn.winrestview(view)
				end)
			else
				vim.api.nvim_win_call(win, function()
					vim.fn.winrestview({ lnum = 1, col = 0, topline = 1, leftcol = 0 })
				end)
			end
		end)
		return ok
	end
end

-- How long a window's rows wait after a change to its text, width or wrapping before they are
-- counted again.
local SCROLL_ROWS_RECOUNT_MS = 200
-- The options that change where a window's lines wrap.
local SCROLL_ROWS_OPTIONS = {
	"wrap",
	"linebreak",
	"breakindent",
	"breakindentopt",
	"showbreak",
	"number",
	"relativenumber",
	"numberwidth",
	"signcolumn",
	"foldcolumn",
	"statuscolumn",
}
-- Outlives a setup, so that setting up again stops a recount the last setup armed.
local scroll_rows_timer = nil

-- See specs/init-lua-contract.md#wolf_setup_scroll_rowschan.
function _G.wolf_setup_scroll_rows(chan)
	local group = vim.api.nvim_create_augroup("WolfScrollRows", { clear = true })
	scroll_rows_timer = scroll_rows_timer or assert(vim.uv.new_timer())
	scroll_rows_timer:stop()
	-- Per window, its rows and the view, changedtick and layout they were counted at.
	local counted = {}
	local sent = nil

	local function rows(win, range)
		return vim.api.nvim_win_text_height(win, range).all
	end
	local function tracked(win)
		return vim.api.nvim_win_is_valid(win)
			and vim.api.nvim_win_get_config(win).relative == ""
			and vim.api.nvim_win_get_tabpage(win) == vim.api.nvim_get_current_tabpage()
	end
	-- What a window's rows depend on beside its text and view: its buffer, text width and wrapping.
	local function layout_of(win)
		local info = vim.fn.getwininfo(win)[1]
		local key = { vim.api.nvim_win_get_buf(win), info.width - info.textoff }
		for _, name in ipairs({ "wrap", "linebreak", "breakindent", "breakindentopt", "showbreak" }) do
			key[#key + 1] = tostring(vim.api.nvim_get_option_value(name, { win = win }))
		end
		return table.concat(key, "\0")
	end
	local function tick_of(win)
		return vim.api.nvim_buf_get_changedtick(vim.api.nvim_win_get_buf(win))
	end
	local function view_of(win)
		return vim.api.nvim_win_call(win, vim.fn.winsaveview)
	end
	-- Counts win's whole document in one pass, split at its first visible row.
	local function count(win)
		local v = view_of(win)
		local before = rows(win, { end_row = v.topline - 1, end_vcol = v.skipcol })
		local from = rows(win, { start_row = v.topline - 1, start_vcol = v.skipcol })
		local c = {
			layout = layout_of(win),
			tick = tick_of(win),
			view = v,
			total = before + from,
			above = before - v.topfill,
		}
		counted[win] = c
		return c
	end
	local function same_view(a, b)
		return a.topline == b.topline and a.skipcol == b.skipcol and a.topfill == b.topfill
	end
	local function at_or_before(a, b)
		if a.topline ~= b.topline then
			return a.topline < b.topline
		end
		if a.skipcol ~= b.skipcol then
			return a.skipcol < b.skipcol
		end
		return a.topfill >= b.topfill
	end
	-- The rows from view a's first visible row to view b's, which is not before it.
	local function rows_between(win, a, b)
		local range = {
			start_row = a.topline - 1,
			start_vcol = a.skipcol,
			end_row = b.topline - 1,
			end_vcol = b.skipcol,
		}
		return rows(win, range) + a.topfill - b.topfill
	end
	-- Moves win's rows above to its view by counting the fewest lines: those the scroll crossed,
	-- those above the view, or, while the total is current, those below it.
	local function follow(win)
		local c = counted[win]
		if c == nil or c.layout ~= layout_of(win) then
			return
		end
		local v = view_of(win)
		local old = c.view
		if same_view(v, old) then
			return
		end
		local crossed = math.abs(v.topline - old.topline)
		local from_start = v.topline - 1
		local from_end = math.huge
		if c.tick == tick_of(win) then
			from_end = vim.api.nvim_buf_line_count(vim.api.nvim_win_get_buf(win)) - v.topline
		end
		if from_start <= crossed and from_start <= from_end then
			c.above = rows(win, { end_row = v.topline - 1, end_vcol = v.skipcol }) - v.topfill
		elseif from_end < crossed then
			local below = rows(win, { start_row = v.topline - 1, start_vcol = v.skipcol })
			c.above = c.total - v.topfill - below
		elseif at_or_before(old, v) then
			c.above = c.above + rows_between(win, old, v)
		else
			c.above = c.above - rows_between(win, v, old)
		end
		c.view = v
	end
	-- The rows win shows from view v's first visible row to its document's end, up to height.
	local function shown(win, v, height)
		local range = { start_row = v.topline - 1, start_vcol = v.skipcol, max_height = height }
		return rows(win, range) + v.topfill
	end
	-- Whether view v is at win's first row, any filler and virtual lines above line 1 shown, where
	-- <C-y> scrolls nothing, though its :normal! still fires ModeChanged from insert mode.
	local function at_top(win, v)
		return v.topline == 1 and rows(win, { end_row = 0, end_vcol = v.skipcol }) <= v.topfill
	end
	-- Scrolls win up by Neovim's own <C-y> while it shows rows past its document's end, a line at
	-- a time without 'smoothscroll', so that its last row is at its bottom or its first on top.
	local function clamp(win)
		local height = vim.fn.winheight(win)
		-- A window that shows its page keeps the view its refit or Neovim's own search sets.
		if height < 1 or shows_page(win) then
			return
		end
		vim.api.nvim_win_call(win, function()
			local cursor = vim.fn.winsaveview()
			local smooth = vim.wo[win].smoothscroll
			local v = cursor
			while true do
				local n = height - shown(win, v, height)
				if n <= 0 or at_top(win, v) then
					break
				end
				vim.cmd("normal! " .. (smooth and n or 1) .. "\25")
				local now = vim.fn.winsaveview()
				if same_view(now, v) then
					break
				end
				v = now
			end
			if v ~= cursor then
				follow(win)
			end
			-- In insert mode :normal! moves a cursor past its line's end onto the last character, so it
			-- is put back if it kept its line, or anywhere under 'smoothscroll', which keeps it in view.
			local now = vim.fn.winsaveview()
			local moved = now.lnum ~= cursor.lnum or now.col ~= cursor.col or now.coladd ~= cursor.coladd
			if moved and (smooth or now.lnum == cursor.lnum) then
				vim.fn.winrestview({
					lnum = cursor.lnum,
					col = cursor.col,
					coladd = cursor.coladd,
					curswant = cursor.curswant,
				})
			end
		end)
	end
	-- Sends every counted window of the tabpage, unless the list is the one sent last.
	local function emit()
		local list, flat = {}, {}
		for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
			local c = counted[win]
			if c ~= nil then
				-- The rows the window's grid shows: nvim_win_get_height keeps the layout's height.
				local entry = { win, c.total, c.above, vim.fn.winheight(win) }
				list[#list + 1] = entry
				flat[#flat + 1] = table.concat(entry, ",")
			end
		end
		local key = table.concat(flat, ";")
		if key ~= sent then
			sent = key
			vim.rpcnotify(chan, "wolf_scroll_rows", list)
		end
	end
	-- Counts each window whose text or layout changed since its count, follows the rest, stops
	-- each at its document's end and forgets closed ones.
	local function recount()
		local live = {}
		for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
			if tracked(win) then
				local c = counted[win]
				if c == nil or c.layout ~= layout_of(win) or c.tick ~= tick_of(win) then
					c = count(win)
				else
					follow(win)
				end
				live[win] = c
			end
		end
		counted = live
		for win in pairs(live) do
			clamp(win)
		end
		emit()
	end
	local function schedule()
		scroll_rows_timer:stop()
		scroll_rows_timer:start(SCROLL_ROWS_RECOUNT_MS, 0, vim.schedule_wrap(recount))
	end
	-- See specs/init-lua-helpers.md#wolf_recount_scroll_rows.
	function _G.wolf_recount_scroll_rows()
		schedule()
	end

	-- Scrolls by Neovim's own <C-e> and <C-y>, so the cursor moves as a scroll moves it, and
	-- scrolls a miss once more. See specs/init-lua-helpers.md#wolf_scroll_to_rowwin-row.
	function _G.wolf_scroll_to_row(win, row)
		if not tracked(win) then
			return
		end
		vim.api.nvim_win_call(win, function()
			local c = counted[win]
			if c == nil or c.layout ~= layout_of(win) then
				c = count(win)
			else
				follow(win)
			end
			local target = math.min(row, math.max(c.total - vim.fn.winheight(win), 0))
			for _ = 1, 2 do
				local n = target - c.above
				if n == 0 then
					break
				end
				vim.cmd("normal! " .. math.abs(n) .. (n > 0 and "\5" or "\25"))
				follow(win)
			end
		end)
		emit()
	end

	-- Follows every counted window and stops each at its document's end.
	local function stop()
		for win in pairs(counted) do
			if vim.api.nvim_win_is_valid(win) then
				follow(win)
				clamp(win)
			end
		end
		emit()
	end
	-- Stops every counted window once the redraw after a scroll is done, since the redraw can
	-- scroll a window again, and the WinScrolled for that waits for the next input.
	local settling = false
	local function settle()
		settling = false
		stop()
	end
	vim.api.nvim_create_autocmd("WinScrolled", {
		group = group,
		callback = function()
			for key in pairs(vim.v.event) do
				local win = tonumber(key)
				if win ~= nil and counted[win] ~= nil and vim.api.nvim_win_is_valid(win) then
					if counted[win].layout == layout_of(win) then
						follow(win)
					else
						schedule()
					end
					clamp(win)
				end
			end
			emit()
			if not settling then
				settling = true
				vim.schedule(settle)
			end
		end,
	})
	-- Stops, before the redraw, a window whose view moved with no WinScrolled: Neovim compares a
	-- view with the one before the last WinScrolled's clamp, so a scroll back there fires none.
	vim.api.nvim_create_autocmd("SafeState", {
		group = group,
		callback = function()
			for win, c in pairs(counted) do
				if vim.api.nvim_win_is_valid(win) and not same_view(view_of(win), c.view) then
					stop()
					return
				end
			end
		end,
	})
	-- Stops each window of a changed buffer at its end at once, where a count waits for
	-- SCROLL_ROWS_RECOUNT_MS.
	vim.api.nvim_create_autocmd({ "TextChanged", "TextChangedI" }, {
		group = group,
		callback = function(ev)
			for win in pairs(counted) do
				if vim.api.nvim_win_is_valid(win) and vim.api.nvim_win_get_buf(win) == ev.buf then
					clamp(win)
				end
			end
			schedule()
		end,
	})
	vim.api.nvim_create_autocmd({ "BufWinEnter", "WinNew" }, { group = group, callback = schedule })
	vim.api.nvim_create_autocmd("OptionSet", {
		group = group,
		pattern = SCROLL_ROWS_OPTIONS,
		callback = schedule,
	})
	recount()
end

-- Navigation-history helpers (back / forward / jump): window-scoped, never :edit.

-- The current-file re-emit is load-bearing after a background bind; the windows one is hardening.
-- See runtime/nvim/README.md#decisions.
function _G.wolf_history_set_buf(win, bufnr)
	if win == nil or bufnr == nil or win == 0 or bufnr == 0 then
		return 0
	end
	if not vim.api.nvim_win_is_valid(win) then
		return 0
	end
	if not vim.api.nvim_buf_is_valid(bufnr) then
		return 0
	end
	if not _G.wolf_switch_buffer(win, bufnr) then
		return 0
	end
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	return bufnr
end

-- Rebind an existing buffer before bufadd, so an unsaved Untitled N.md is restored, not re-read.
-- See specs/init-lua-helpers.md#wolf_history_openwin-path.
function _G.wolf_history_open(win, path)
	if path == nil or path == "" then
		return 0
	end
	if win == nil or win == 0 or not vim.api.nvim_win_is_valid(win) then
		return 0
	end
	local ok, buf = pcall(function()
		for _, b in ipairs(vim.api.nvim_list_bufs()) do
			-- Ordinary file buffers only: skips preview scratches, terminals and quickfix, and keeps resolve()
			-- off non-file names.
			if vim.api.nvim_buf_is_valid(b) and vim.bo[b].buftype == "" then
				local name = vim.api.nvim_buf_get_name(b)
				if name ~= "" and (name == path or vim.fn.resolve(name) == path) then
					vim.fn.bufload(b)
					return b
				end
			end
		end
		local added = vim.fn.bufadd(path)
		vim.fn.bufload(added)
		return added
	end)
	if not ok or buf == nil or buf == 0 then
		return 0
	end
	return _G.wolf_history_set_buf(win, buf)
end

-- Anonymous-buffer naming: Untitled.md, Untitled 2.md, ...; see runtime/nvim/README.md#decisions.

-- Normalize the stored home_replace'd owner path forward, never the query backward. pcall because
-- ~user can raise. See notes/runtime/nvim/init.lua.md#owner-path-matching.
local function swap_fname_matches(fname, abspath)
	if type(fname) ~= "string" or fname == "" then
		return false
	end
	if fname == abspath then
		return true
	end
	local ok, full = pcall(vim.fn.fnamemodify, fname, ":p")
	return ok and type(full) == "string" and full == abspath
end

-- The swap nvim itself picks: 'directory' ending in "//" selects %-mangled full-path names, and
-- findswapname raises ATTENTION only for the first (.swp) candidate. nil without WOLF_SWAP_DIR.
untitled_swap_file = function(abspath)
	local swap_dir = vim.env.WOLF_SWAP_DIR
	if type(swap_dir) ~= "string" or swap_dir == "" then
		return nil
	end
	local full = abspath
	if type(full) ~= "string" or full == "" then
		return nil
	end
	if full:sub(1, 1) ~= "/" then
		local ok, expanded = pcall(vim.fn.fnamemodify, full, ":p")
		if not ok or type(expanded) ~= "string" or expanded == "" then
			return nil
		end
		full = expanded
	end
	-- Collapse "//" (cwd "/" yields "//Untitled.md") as nvim would. Parenthesized to drop gsub's
	-- count; "%%" in the replacement is a literal "%".
	full = (full:gsub("//+", "/"))
	-- Past the cut, no swap is ever made under the uncut name this would build.
	if #full > SWAP_NAME_MAX then
		return nil
	end
	local mangled = (full:gsub("/", "%%"))
	local dir = (swap_dir:gsub("/+$", ""))
	return dir .. "/" .. mangled .. ".swp"
end

-- Two criteria, either sufficient: the exact mangled .swp, then an owner-path scan of the swap dir.
-- See specs/init-lua-helpers.md#wolf_untitled_swap_existsabspath.
function _G.wolf_untitled_swap_exists(abspath)
	local uv = vim.uv or vim.loop
	if not uv then
		return false
	end
	-- (a) The exact file nvim would find.
	local exact = untitled_swap_file(abspath)
	if exact ~= nil and uv.fs_stat(exact) ~= nil then
		return true
	end
	-- (b) The owner-path scan.
	local swap_dir = vim.env.WOLF_SWAP_DIR
	if swap_dir == nil or swap_dir == "" then
		return false
	end
	local fs = uv.fs_scandir(swap_dir)
	if not fs then
		return false
	end
	while true do
		local name = uv.fs_scandir_next(fs)
		if not name then
			break
		end
		local ok, info = pcall(vim.fn.swapinfo, swap_dir .. "/" .. name)
		if ok and type(info) == "table" and swap_fname_matches(info.fname, abspath) then
			return true
		end
	end
	return false
end

-- Pure: swap existence arrives only through extra_collision. See
-- specs/init-lua-helpers.md#wolf_next_untitledcwd-exclude_buf-extra_collision.
function _G.wolf_next_untitled(cwd, exclude_buf, extra_collision)
	local uv = vim.uv or vim.loop
	local i = 1
	-- Defensive upper bound: never expected to be hit in practice.
	while i < 10000 do
		local name = (i == 1) and "Untitled.md" or ("Untitled " .. i .. ".md")
		local abspath = cwd .. "/" .. name
		local collision = uv and uv.fs_stat(abspath) ~= nil
		if not collision and extra_collision then
			collision = extra_collision(abspath)
		end
		if not collision then
			for _, b in ipairs(vim.api.nvim_list_bufs()) do
				if b ~= exclude_buf and vim.api.nvim_buf_is_valid(b) then
					if vim.api.nvim_buf_get_name(b) == abspath then
						collision = true
						break
					end
				end
			end
		end
		if not collision then
			return name, abspath
		end
		i = i + 1
	end
	-- Fallback (never expected): a name unique enough to dodge any clash.
	local name = "Untitled " .. tostring((uv and uv.hrtime()) or os.time()) .. ".md"
	return name, cwd .. "/" .. name
end

-- pcall covers only E95. Never setlocal noswapfile to dodge a stale swap: it would lose recovery;
-- see notes/runtime/nvim/init.lua.md#swapfile-stays-on.
function _G.wolf_name_untitled(buf, extra_collision)
	local cwd = vim.fn.getcwd()
	for _ = 1, 8 do
		local _, abspath = wolf_next_untitled(cwd, buf, extra_collision)
		if pcall(vim.api.nvim_buf_set_name, buf, abspath) then
			break
		end
	end
	-- Autocmds do not nest, so BufFilePost misses the startup rename made inside VimEnter.
	sync_long_path_swap(buf)
	-- Filetype makes the in-app preview gate pass. pcall so a transient failure
	-- never surfaces as an RPC error.
	pcall(function()
		vim.bo[buf].filetype = "markdown"
	end)
end

-- The previous named buffer stays listed, so repeated calls walk Untitled 2.md, Untitled 3.md.
-- The swap check matters after a crash relaunch, where Untitled.md is free by buffer/disk rules.
function _G.wolf_new_untitled()
	vim.cmd("enew")
	wolf_name_untitled(vim.api.nvim_get_current_buf(), _G.wolf_untitled_swap_exists)
end

-- Never renames a saved file. extra_collision defaults to the swap check; see
-- specs/init-lua-helpers.md#wolf_name_untitled_currentextra_collision.
function _G.wolf_name_untitled_current(extra_collision)
	local uv = vim.uv or vim.loop
	if vim.bo.buftype ~= "" or vim.bo.modified then
		return
	end
	-- Never re-home a preview scratch pane.
	if vim.b.wolf_preview_source ~= nil then
		return
	end
	local buf = vim.api.nvim_get_current_buf()
	local name = vim.api.nvim_buf_get_name(buf)
	local ok = name == ""
	if not ok then
		-- Lua patterns cannot quantify a capture group, so match the un-numbered
		-- and numbered Untitled names separately: "Untitled.md" or "Untitled N.md".
		local base = vim.fn.fnamemodify(name, ":t")
		local is_untitled = base == "Untitled.md" or base:match("^Untitled %d+%.md$") ~= nil
		if is_untitled and uv and uv.fs_stat(name) == nil then
			ok = true
		end
	end
	if ok then
		wolf_name_untitled(buf, extra_collision or _G.wolf_untitled_swap_exists)
	end
end

-- Startup naming with one listed buffer. The swap check avoids shadowing the Tier-1 reopen of a
-- crashed Untitled.md; see runtime/nvim/README.md#decisions.
vim.api.nvim_create_autocmd("VimEnter", {
	group = vim.api.nvim_create_augroup("WolfUntitled", { clear = true }),
	callback = function()
		if #vim.fn.getbufinfo({ buflisted = 1 }) == 1 then
			wolf_name_untitled_current(_G.wolf_untitled_swap_exists)
		end
	end,
})

-- A preview's pager keys and what each counts. See specs/preview-navigation.md#the-keys
local PAGER_KEYS = { "j", "k", "<Down>", "<Up>", "<C-e>", "<C-y>", "<C-d>", "<C-u>", "<C-f>" }
vim.list_extend(PAGER_KEYS, { "<C-b>", "<PageDown>", "<PageUp>", "zt", "zz", "zb", "H", "M", "L" })
vim.list_extend(PAGER_KEYS, { "gg", "G" })
local PAGER_CELLS = { j = 1, ["<Down>"] = 1, ["<C-e>"] = 1, k = -1, ["<Up>"] = -1, ["<C-y>"] = -1 }
local PAGER_HALVES = { ["<C-d>"] = 1, ["<C-u>"] = -1 }
local PAGER_PAGES = { ["<C-f>"] = 1, ["<PageDown>"] = 1, ["<C-b>"] = -1, ["<PageUp>"] = -1 }
local PAGER_ALIGNS = { zt = "top", zz = "middle", zb = "bottom" }

-- The channel wolf_pager goes out on, which wolf_setup_preview sets.
local pager_chan = nil
-- By window: its running counts, what its last report found and sent, and its page's view.
-- See specs/preview-navigation.md#the-running-counts
local pager_counts, pager_found, pager_sent, pager_views = {}, {}, {}, {}
-- The / or ? line that holds a preview's window: its window, cmdlevel, the cursor as it opened,
-- and whether it closed. See specs/preview-navigation.md#a-search-line
local pager_line = nil

-- What the global Normal-mode mapping of `lhs` runs, as maparg reads it in the current buffer.
local function global_mapping(lhs)
	local m = vim.fn.maparg(lhs, "n", false, true)
	if vim.tbl_isempty(m) or m.buffer == 1 then
		return nil
	end
	return m.callback or m.rhs
end

-- Read once init.lua has mapped its own keys and before init_user.lua runs.
local pager_loaded = {}
for _, lhs in ipairs(PAGER_KEYS) do
	pager_loaded[lhs] = global_mapping(lhs)
end

local function pager_state(win)
	local s = pager_counts[win]
	if s == nil then
		s = { seq = 0, cells = 0, halves = 0, pages = 0, align = 0, to = "", follow = 0 }
		s.land, s.land_back = 0, false
		pager_counts[win] = s
	end
	return s
end

-- Ends the held pager line: raises its window's `land`, noting whether the cursor is back.
local function land_pager_line()
	local line = pager_line
	pager_line = nil
	if vim.api.nvim_win_is_valid(line.win) then
		local cursor = vim.api.nvim_win_get_cursor(line.win)
		local s = pager_state(line.win)
		s.land = s.land + 1
		s.land_back = cursor[1] == line.cursor[1] and cursor[2] == line.cursor[2]
	end
end

-- Notifies `win`'s cursor and counts, `moved` raising `follow`; lands its closed line outside
-- Command-line mode. See specs/preview-navigation.md#the-running-counts
local function pager_report(win, moved)
	if pager_chan == nil or not vim.api.nvim_win_is_valid(win) then
		return
	end
	local buf = vim.api.nvim_win_get_buf(win)
	if vim.b[buf].wolf_preview_source == nil then
		return
	end
	local cursor = vim.api.nvim_win_get_cursor(win)
	local s = pager_state(win)
	local was = pager_found[win]
	if moved and was ~= nil and (was[1] ~= buf or was[2] ~= cursor[1] or was[3] ~= cursor[2]) then
		s.follow = s.follow + 1
	end
	pager_found[win] = { buf, cursor[1], cursor[2] }
	local line = pager_line ~= nil and pager_line.win == win and pager_line or nil
	if line ~= nil and line.closed and vim.api.nvim_get_mode().mode:sub(1, 1) ~= "c" then
		land_pager_line()
		line = nil
	end
	local search = line ~= nil
	local back = search and cursor[1] == line.cursor[1] and cursor[2] == line.cursor[2]
	local lines = vim.api.nvim_buf_line_count(buf)
	local payload = { win, buf, cursor[1], cursor[2], lines, s.follow }
	vim.list_extend(payload, { s.seq, s.cells, s.halves, s.pages, s.align, s.to })
	vim.list_extend(payload, { search, back, s.land, s.land_back })
	-- table.concat raises on a boolean.
	local key = table.concat(vim.tbl_map(tostring, payload), " ")
	if pager_sent[win] == key then
		return
	end
	pager_sent[win] = key
	vim.rpcnotify(pager_chan, "wolf_pager", unpack(payload))
end

-- Holds a / or ? line that opens in a window showing a scratch while 'incsearch' is on, unless
-- one is open; a closed one that waits lands first. See specs/preview-navigation.md#a-search-line
local function hold_pager_line()
	local kind = vim.v.event.cmdtype
	if (kind ~= "/" and kind ~= "?") or (pager_line ~= nil and not pager_line.closed) then
		return
	end
	if pager_line ~= nil then
		local win = pager_line.win
		land_pager_line()
		pager_report(win, false)
	end
	local win = vim.api.nvim_get_current_win()
	if vim.o.incsearch and vim.b[vim.api.nvim_win_get_buf(win)].wolf_preview_source ~= nil then
		local cursor = vim.api.nvim_win_get_cursor(win)
		pager_line = { win = win, level = vim.v.event.cmdlevel, cursor = cursor, closed = false }
	end
end

-- Marks the held pager line closed as it closes at its own level.
local function close_pager_line()
	if pager_line ~= nil and not pager_line.closed and vim.v.event.cmdlevel == pager_line.level then
		pager_line.closed = true
	end
end

local function pager_forget(win)
	pager_counts[win], pager_found[win], pager_sent[win], pager_views[win] = nil, nil, nil, nil
	if pager_line ~= nil and pager_line.win == win then
		pager_line = nil
	end
end

-- H, M and L among the lines of the view held for `win`, as a jump; nothing with no view.
-- See specs/preview-navigation.md#h-m-and-l
local function pager_pick(win, lhs)
	local buf = vim.api.nvim_win_get_buf(win)
	local view = pager_views[win]
	if view == nil or view.buf ~= buf then
		return
	end
	local first, last = view.first[1], view.last[1]
	local line = first + math.floor((last - first) / 2)
	if lhs == "H" then
		line = first + vim.v.count1 - 1
	elseif lhs == "L" then
		line = last - vim.v.count1 + 1
	end
	line = math.min(math.max(line, first), last, vim.api.nvim_buf_line_count(buf))
	local col = view.first[2]
	if line ~= first or col == 0 then
		local text = vim.api.nvim_buf_get_lines(buf, line - 1, line, false)[1] or ""
		col = (text:find("%S") or 1) - 1
	end
	vim.cmd("normal! m'")
	vim.api.nvim_win_set_cursor(win, { line, col })
end

-- The pager key `lhs`, which counts its scroll, moves the cursor for gg, G, H, M, L and a counted
-- alignment, and reports. See specs/preview-navigation.md#the-keys
local function pager_key(lhs)
	return function()
		local win = vim.api.nvim_get_current_win()
		local s = pager_state(win)
		if PAGER_CELLS[lhs] then
			s.seq = s.seq + 1
			s.cells = s.cells + PAGER_CELLS[lhs] * vim.v.count1
		elseif PAGER_HALVES[lhs] then
			s.seq = s.seq + 1
			s.halves = s.halves + PAGER_HALVES[lhs]
		elseif PAGER_PAGES[lhs] then
			s.seq = s.seq + 1
			s.pages = s.pages + PAGER_PAGES[lhs]
		elseif PAGER_ALIGNS[lhs] then
			if vim.v.count > 0 then
				local line = math.min(vim.v.count, vim.api.nvim_buf_line_count(0))
				vim.api.nvim_win_set_cursor(win, { line, vim.api.nvim_win_get_cursor(win)[2] })
			end
			s.seq = s.seq + 1
			s.cells, s.halves, s.pages = 0, 0, 0
			s.align = s.seq
			s.to = PAGER_ALIGNS[lhs]
		elseif lhs == "gg" or lhs == "G" then
			vim.cmd("normal! " .. (vim.v.count > 0 and vim.v.count or "") .. lhs)
			-- A move to where the cursor stands fires no CursorMoved, and the page follows it still.
			s.follow = s.follow + 1
		else
			pager_pick(win, lhs)
		end
		pager_report(win, false)
	end
end

-- Maps the pager keys in scratch `buf`, but a key whose global mapping is no longer init.lua's.
-- See specs/preview-navigation.md#the-keys
local function pager_map(buf)
	local keep = {}
	vim.api.nvim_buf_call(buf, function()
		for _, lhs in ipairs(PAGER_KEYS) do
			keep[lhs] = global_mapping(lhs) ~= pager_loaded[lhs]
		end
	end)
	for _, lhs in ipairs(PAGER_KEYS) do
		if not keep[lhs] then
			vim.keymap.set("n", lhs, pager_key(lhs), { buffer = buf, silent = true })
		end
	end
end

-- See specs/init-lua-helpers.md#wolf_set_pager_viewwin-first_line-first_col-last_line-last_col.
function _G.wolf_set_pager_view(win, first_line, first_col, last_line, last_col)
	if not vim.api.nvim_win_is_valid(win) then
		return
	end
	local buf = vim.api.nvim_win_get_buf(win)
	if vim.b[buf].wolf_preview_source == nil then
		return
	end
	pager_views[win] = { buf = buf, first = { first_line, first_col } }
	pager_views[win].last = { last_line, last_col }
	if win == vim.api.nvim_get_current_win() and vim.api.nvim_get_mode().mode ~= "n" then
		return
	end
	local line, col = unpack(vim.api.nvim_win_get_cursor(win))
	local before = line < first_line or (line == first_line and col < first_col)
	local after = line > last_line or (line == last_line and col > last_col)
	if before or after then
		vim.api.nvim_win_set_cursor(win, { first_line, first_col })
		pager_report(win, false)
	end
end

-- Per-source preview scratch-buffer map (source bufnr -> preview bufnr), a global
-- so wolf_open_preview reuses one preview buffer per source across invocations.
_G.wolf_preview_bufs = _G.wolf_preview_bufs or {}

-- Names preview_buf "Preview: <cwd-relative source_path>".
local function name_preview_buf(preview_buf, source_buf, source_path)
	local wanted = "Preview: " .. vim.fn.fnamemodify(source_path, ":.")
	-- E95 here means a different source with the same cwd-relative name (the map catches the same
	-- source); fall back to a bufnr-suffixed name so the second preview still opens.
	if not pcall(vim.api.nvim_buf_set_name, preview_buf, wanted) then
		pcall(vim.api.nvim_buf_set_name, preview_buf, wanted .. " (" .. source_buf .. ")")
	end
end

-- See specs/init-lua-helpers.md#wolf_ensure_preview_bufsource_buf-source_path.
function _G.wolf_ensure_preview_buf(source_buf, source_path)
	local preview_buf = _G.wolf_preview_bufs[source_buf]
	-- :bdelete unloads a scratch, clears its options and variables and keeps its name, so it goes.
	if preview_buf and vim.api.nvim_buf_is_valid(preview_buf) and not vim.api.nvim_buf_is_loaded(preview_buf) then
		pcall(vim.api.nvim_buf_delete, preview_buf, { force = true })
	end
	if not preview_buf or not vim.api.nvim_buf_is_valid(preview_buf) then
		-- listed = false (the picker lists the SOURCE buffer instead), scratch =
		-- true (nofile / bufhidden=hide / noswapfile defaults).
		preview_buf = vim.api.nvim_create_buf(false, true)
		name_preview_buf(preview_buf, source_buf, source_path)
		vim.b[preview_buf].wolf_preview_source = source_path
		vim.b[preview_buf].wolf_preview_source_bufnr = source_buf
		vim.bo[preview_buf].modifiable = false
		_G.wolf_preview_bufs[source_buf] = preview_buf
		pager_map(preview_buf)
	end
	return preview_buf
end

-- See specs/init-lua-helpers.md#wolf_set_preview_textsource_buf-buf-tick-first-last-lines.
function _G.wolf_set_preview_text(source_buf, buf, tick, first, last, lines)
	local scratch = _G.wolf_preview_bufs[source_buf]
	if not scratch or not vim.api.nvim_buf_is_valid(scratch) then
		return { 0, 0 }
	end
	if buf ~= 0 and (scratch ~= buf or vim.api.nvim_buf_get_changedtick(scratch) ~= tick) then
		return { 0, 0 }
	end
	vim.bo[scratch].undolevels = -1
	vim.bo[scratch].modifiable = true
	local ok = pcall(vim.api.nvim_buf_set_lines, scratch, first, last, false, lines)
	vim.bo[scratch].modifiable = false
	if not ok then
		return { 0, 0 }
	end
	return { scratch, vim.api.nvim_buf_get_changedtick(scratch) }
end

-- See specs/init-lua-helpers.md#wolf_open_preview.
function _G.wolf_open_preview()
	if vim.bo.filetype ~= "markdown" then
		return 0
	end
	local source_buf = vim.api.nvim_get_current_buf()
	local source_path = vim.api.nvim_buf_get_name(source_buf)

	-- Sent before the bind, while this window still shows the source; a front-end follows it only
	-- once an editor pane shows the source (specs/preview.md#cursor-position).
	if _G.wolf_emit_markdown_cursor then
		_G.wolf_emit_markdown_cursor(source_buf)
	end

	local preview_buf = _G.wolf_ensure_preview_buf(source_buf, source_path)

	-- In place: replace the current window's buffer with the preview scratch.
	vim.api.nvim_win_set_buf(0, preview_buf)

	-- Hardening: BufWinEnter already re-sweeps after the bind; the explicit emit makes the update
	-- independent of autocmd ordering. See runtime/nvim/README.md#decisions.
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	-- Load-bearing: the bind's BufWinEnter ran with the scratch current; re-assert the active buffer.
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	return preview_buf
end

-- See specs/init-lua-helpers.md#wolf_edit_source.
function _G.wolf_edit_source()
	local cur_buf = vim.api.nvim_get_current_buf()
	local source_path = vim.b[cur_buf].wolf_preview_source
	if source_path == nil or source_path == "" then
		return 0
	end
	local source_bufnr = vim.b[cur_buf].wolf_preview_source_bufnr

	-- Bind the source into window `win` (0 = current). Prefer the bufnr bind; fall
	-- back to focusing the window and :editing the path when the bufnr is stale.
	local function edit_into(win)
		if source_bufnr ~= nil and vim.api.nvim_buf_is_valid(source_bufnr) then
			vim.api.nvim_win_set_buf(win, source_bufnr)
		else
			if win ~= 0 then
				vim.api.nvim_set_current_win(win)
			end
			wolf_path_cmd("edit", source_path)
		end
	end

	-- In place: replace the current window's preview with the source.
	edit_into(0)

	-- The current-file re-emit is load-bearing, windows is hardening; see
	-- runtime/nvim/README.md#decisions.
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	return source_bufnr or 0
end

-- See specs/init-lua-helpers.md#wolf_preview_bufferwin-bufnr.
function _G.wolf_preview_buffer(win, bufnr)
	if bufnr == nil or bufnr == 0 or not vim.api.nvim_buf_is_valid(bufnr) then
		return 0
	end
	local source_path = vim.api.nvim_buf_get_name(bufnr)
	if source_path == "" then
		return 0
	end

	-- Markdown gate: honor an already-set filetype, else ask vim.filetype.match
	-- (by buffer + filename) and set it; a non-markdown buffer yields 0.
	if vim.bo[bufnr].filetype ~= "markdown" then
		local ft = vim.filetype.match({ buf = bufnr, filename = source_path })
		if ft == "markdown" then
			vim.bo[bufnr].filetype = "markdown"
		else
			return 0
		end
	end

	-- A picked buffer can be buflisted yet UNLOADED (`:badd`); load it so the
	-- render pull sees its lines. No-op for an already-loaded buffer.
	vim.fn.bufload(bufnr)

	local preview_buf = _G.wolf_ensure_preview_buf(bufnr, source_path)

	-- Bind the preview into the requested window, falling back to the current
	-- window when `win` is missing/zero/invalid.
	if win and win ~= 0 and vim.api.nvim_win_is_valid(win) then
		vim.api.nvim_win_set_buf(win, preview_buf)
	else
		vim.api.nvim_win_set_buf(0, preview_buf)
	end

	-- The current-file re-emit is load-bearing, windows is hardening; see
	-- runtime/nvim/README.md#decisions.
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end

	return bufnr
end

-- path is already absolute; this does no relative-path resolution. See
-- specs/init-lua-helpers.md#wolf_preview_filewin-path.
function _G.wolf_preview_file(win, path)
	if path == nil or path == "" then
		return 0
	end
	if vim.fn.filereadable(path) == 0 then
		return 0
	end

	local source_buf = vim.fn.bufadd(path)
	vim.fn.bufload(source_buf)

	local result = _G.wolf_preview_buffer(win, source_buf)
	if result ~= 0 then
		-- List the source only on success: it gives a preview-only file its picker row, and a rejected
		-- non-markdown path must not gain one.
		vim.bo[source_buf].buflisted = true
	end
	return result
end

-- Usable other-pane target: valid, not current (that is the in-place command), not a terminal pane.
-- Anything else sends the caller down the split path.
local function wolf_other_pane_target_ok(target_win)
	if target_win == nil or target_win == 0 then
		return false
	end
	if not vim.api.nvim_win_is_valid(target_win) then
		return false
	end
	if target_win == vim.api.nvim_get_current_win() then
		return false
	end
	local buf = vim.api.nvim_win_get_buf(target_win)
	if vim.w[target_win].wolf_drawer == true or vim.b[buf].wolf_terminal_id ~= nil then
		return false
	end
	return true
end

-- Gated before any split. See specs/init-lua-helpers.md#wolf_preview_in_othertarget_win.
function _G.wolf_preview_in_other(target_win)
	if vim.bo.filetype ~= "markdown" then
		return 0
	end
	local source_buf = vim.api.nvim_get_current_buf()
	local source_path = vim.api.nvim_buf_get_name(source_buf)

	-- Sent before the bind, as in wolf_open_preview, though here the source keeps a window the scan
	-- can read its cursor from; core drops an unchanged repeat without a wake.
	if _G.wolf_emit_markdown_cursor then
		_G.wolf_emit_markdown_cursor(source_buf)
	end

	local preview_buf = _G.wolf_ensure_preview_buf(source_buf, source_path)

	if wolf_other_pane_target_ok(target_win) then
		-- Reuse: bind into the existing target; focus stays where it is.
		vim.api.nvim_win_set_buf(target_win, preview_buf)
	else
		-- wolf_do_split("v") makes the new right window current; bind there, then refocus the editor.
		local from = vim.api.nvim_get_current_win()
		_G.wolf_do_split("v")
		vim.api.nvim_win_set_buf(0, preview_buf)
		vim.api.nvim_set_current_win(from)
	end

	-- Re-emits as in wolf_open_preview: current-file is load-bearing, windows is hardening.
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	return source_buf
end

-- Returns the bound window's buffer, deliberately unlike wolf_edit_source; see
-- specs/init-lua-helpers.md#wolf_edit_in_othertarget_win.
function _G.wolf_edit_in_other(target_win)
	local cur_buf = vim.api.nvim_get_current_buf()
	local source_path = vim.b[cur_buf].wolf_preview_source
	local source_bufnr = vim.b[cur_buf].wolf_preview_source_bufnr
	-- From an edit pane the pane's own named file buffer is the source, at the pane's cursor.
	local at = nil
	if source_path == nil or source_path == "" then
		source_path = vim.api.nvim_buf_get_name(cur_buf)
		if vim.bo[cur_buf].buftype ~= "" or source_path == "" then
			return 0
		end
		source_bufnr = cur_buf
		at = vim.api.nvim_win_get_cursor(0)
	end

	-- Prefer the window-scoped bufnr bind; :edit the path when the bufnr is stale.
	local function bind_source_into(win)
		if source_bufnr ~= nil and vim.api.nvim_buf_is_valid(source_bufnr) then
			vim.api.nvim_win_set_buf(win, source_bufnr)
		else
			vim.api.nvim_set_current_win(win)
			wolf_path_cmd("edit", source_path)
		end
	end

	local bound_win
	if wolf_other_pane_target_ok(target_win) then
		-- Reuse: bind the source into the target, then focus it (the pane now
		-- editing the document).
		bind_source_into(target_win)
		vim.api.nvim_set_current_win(target_win)
		if at ~= nil then
			pcall(vim.api.nvim_win_set_cursor, target_win, at)
		end
		bound_win = target_win
	else
		-- Split: the new (right) window keeps the scratch; the ORIGINAL window
		-- becomes the editor. Bind the source into `from` and focus it.
		local from = vim.api.nvim_get_current_win()
		_G.wolf_do_split("v")
		bind_source_into(from)
		vim.api.nvim_set_current_win(from)
		bound_win = from
	end

	-- Same re-emits as wolf_edit_source: current-file is LOAD-BEARING (focus and
	-- the current buffer changed), windows is hardening.
	if _G.wolf_emit_windows then
		_G.wolf_emit_windows()
	end
	if _G.wolf_emit_current_file then
		_G.wolf_emit_current_file()
	end
	if bound_win ~= nil and vim.api.nvim_win_is_valid(bound_win) then
		return vim.api.nvim_win_get_buf(bound_win)
	end
	return 0
end

-- Opens `path` in a new window left of the whole tab, current, and returns its handle once core
-- holds it. No wolf_layout: the caller binds the window itself.
function _G.wolf_open_split_left(path)
	if not wolf_path_cmd("vsplit", path, false, { split = "topleft" }) then
		return 0
	end
	local win = vim.api.nvim_get_current_win()
	if _G.wolf_sync_windows then
		_G.wolf_sync_windows()
	end
	return win
end

-- See specs/init-lua-contract.md#wolf_setup_previewchan.
function _G.wolf_setup_preview(chan)
	local group = vim.api.nvim_create_augroup("WolfPreview", { clear = true })

	-- Only the tick and cursor of a buffer a preview or an in-place window shows are sent.
	-- See specs/init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent
	local function on_page(buf)
		return sweep()[buf] == true
	end

	-- Exposed (it closes over `chan`) so wolf_open_preview can re-emit BEFORE it binds the preview
	-- scratch into a window -- see the call site.
	_G.wolf_emit_markdown_cursor = function(buf, win)
		emit_cursor(chan, buf, win)
	end

	vim.api.nvim_create_autocmd({ "TextChanged", "TextChangedI", "BufWritePost" }, {
		group = group,
		callback = function(ev)
			if on_page(ev.buf) then
				emit_dirty(chan, ev.buf)
			end
		end,
	})

	-- A rename of a source, as :saveas, repoints its preview. The windows emitter's BufFilePost only
	-- schedules its emit, which then reads the path set here.
	vim.api.nvim_create_autocmd("BufFilePost", {
		group = group,
		callback = function(ev)
			local preview_buf = _G.wolf_preview_bufs[ev.buf]
			if not preview_buf or not vim.api.nvim_buf_is_valid(preview_buf) then
				return
			end
			vim.b[preview_buf].wolf_preview_source = vim.api.nvim_buf_get_name(ev.buf)
			name_preview_buf(preview_buf, ev.buf, vim.api.nvim_buf_get_name(ev.buf))
		end,
	})

	-- BufEnter/BufWinEnter are load-bearing: a switch to a previewed buffer that keeps the window's
	-- cursor fires no CursorMoved. See runtime/nvim/README.md#decisions.
	vim.api.nvim_create_autocmd({ "CursorMoved", "CursorMovedI", "BufEnter", "BufWinEnter" }, {
		group = group,
		callback = function(ev)
			if not on_page(ev.buf) then
				return
			end
			emit_cursor(chan, ev.buf)
		end,
	})

	-- A preview window's cursor and running counts.
	-- See specs/init-lua-contract.md#when-wolf_pager-is-sent
	pager_chan = chan
	vim.api.nvim_create_autocmd("CursorMoved", {
		group = group,
		callback = function(ev)
			if vim.b[ev.buf].wolf_preview_source ~= nil then
				pager_report(vim.api.nvim_get_current_win(), true)
			end
		end,
	})
	-- A window that shows another buffer loses its entry in core, so its next report goes out.
	vim.api.nvim_create_autocmd("BufWinEnter", {
		group = group,
		callback = function(ev)
			local win = vim.api.nvim_get_current_win()
			if vim.b[ev.buf].wolf_preview_source ~= nil then
				pager_report(win, false)
			else
				pager_sent[win] = nil
			end
		end,
	})
	vim.api.nvim_create_autocmd("WinClosed", {
		group = group,
		callback = function(ev)
			local win = tonumber(ev.match)
			if win ~= nil then
				pager_forget(win)
			end
		end,
	})

	-- Each refit runs before the redraw of the change that fired it, so core publishes its frame
	-- at the flush that carries the rows it describes.
	refit_chan = chan
	vim.api.nvim_create_autocmd({ "CursorMoved", "CursorMovedI" }, {
		group = group,
		callback = function()
			refit_changed(vim.api.nvim_get_current_win(), true)
		end,
	})
	-- Entering or leaving a selection moves an end of the range, often with no CursorMoved.
	vim.api.nvim_create_autocmd("ModeChanged", {
		group = group,
		callback = function()
			local win = vim.api.nvim_get_current_win()
			-- Leaving a search line runs before its search, with its cursor and view put back.
			-- See specs/page-search.md#a-search-command-line
			local held = search_line ~= nil and search_line.win == win
			if held and vim.v.event.old_mode:sub(1, 1) == "c" then
				return
			end
			refit_changed(win, true)
		end,
	})
	-- An edit moves the lines of every window on the buffer, the current one or not. One made
	-- while the completion menu is open fires TextChangedP, and neither of the others.
	vim.api.nvim_create_autocmd({ "TextChanged", "TextChangedI", "TextChangedP" }, {
		group = group,
		callback = function(ev)
			local current = vim.api.nvim_get_current_win()
			for _, win in ipairs(vim.fn.win_findbuf(ev.buf)) do
				refit_changed(win, win == current)
			end
		end,
	})
	-- A scroll that moves no cursor, as Neovim's own <C-e> does.
	vim.api.nvim_create_autocmd("WinScrolled", {
		group = group,
		callback = function()
			for key in pairs(vim.v.event) do
				local win = tonumber(key)
				if win ~= nil then
					refit_changed(win, false)
				end
			end
		end,
	})
	-- A resize of a window's grid, which fires no WinScrolled.
	vim.api.nvim_create_autocmd("SafeState", {
		group = group,
		callback = function()
			local resized = {}
			for win, size in pairs(refit_left) do
				if not in_place_wins[win] or not vim.api.nvim_win_is_valid(win) then
					refit_left[win], refit_sent[win], drawn_rows[win] = nil, nil, nil
				elseif size[1] ~= vim.fn.winwidth(win) or size[2] ~= vim.fn.winheight(win) then
					resized[#resized + 1] = win
				end
			end
			refit_and_flush(resized)
		end,
	})
	-- <C-g> and <C-t> move a held line's match with no CmdlineChanged.
	-- See specs/page-search.md#the-landing-range
	vim.api.nvim_create_autocmd("SafeState", {
		group = group,
		callback = function()
			if vim.api.nvim_get_mode().mode == "c" and refit_landing() then
				vim.api.nvim__redraw({ win = search_line.win, valid = true, flush = true })
			end
		end,
	})
	-- The end of a search line whose search moved no cursor, as after <Esc>.
	vim.api.nvim_create_autocmd("SafeState", {
		group = group,
		callback = function()
			if search_line ~= nil and search_line.closed then
				local win = search_line.win
				refit_and_flush({ win })
				search_line = nil
			end
		end,
	})
	-- Follows every command that can change a buffer's matches, several of which fire no other.
	vim.api.nvim_create_autocmd("SafeState", { group = group, callback = function() send_matches(chan) end })
	-- See specs/page-search.md#a-search-command-line
	vim.api.nvim_create_autocmd("CmdlineEnter", {
		group = group,
		callback = function()
			hold_line()
			open_search()
			hold_typed()
			hold_pager_line()
		end,
	})
	-- Neovim previews the typed line and moves its view before this, but flushes after it.
	-- See specs/page-search.md#a-colon-line
	vim.api.nvim_create_autocmd("CmdlineChanged", {
		group = group,
		callback = function()
			turn_line()
			read_typed(chan)
			if search_line ~= nil and vim.v.event.cmdlevel == search_line.level then
				refit_landing()
			end
		end,
	})
	vim.api.nvim_create_autocmd("CmdlineLeave", {
		group = group,
		callback = function()
			release_line()
			close_search()
			release_typed()
			close_pager_line()
		end,
	})
	-- A held pager line reports at each SafeState, which runs after each key it searches at.
	-- See specs/preview-navigation.md#a-search-line
	vim.api.nvim_create_autocmd("SafeState", {
		group = group,
		callback = function()
			if pager_line ~= nil then
				pager_report(pager_line.win, false)
			end
		end,
	})
	-- A preview's text stands only while Neovim redraws it, so only the redraw can measure it.
	-- See specs/page-search.md#a-previews-rows
	vim.api.nvim_set_decoration_provider(vim.api.nvim_create_namespace("wolf_preview_rows"), {
		on_win = function(_, win)
			follow_preview(win)
		end,
	})
	-- An option such as 'wrap' or 'number' changes the rows a line takes with no edit.
	vim.api.nvim_create_autocmd("OptionSet", {
		group = group,
		callback = function()
			range_rows = {}
		end,
	})
	-- A :set or :setlocal typed in a listed window sets the value the window takes back.
	vim.api.nvim_create_autocmd("OptionSet", {
		group = group,
		pattern = "scrolloff",
		callback = function()
			local win = vim.api.nvim_get_current_win()
			if own_scrolloff[win] ~= nil and vim.v.option_command ~= "setglobal" then
				own_scrolloff[win] = vim.wo[win][0].scrolloff
				vim.wo[win][0].scrolloff = 0
			end
		end,
	})
	-- A split copies its window's local options, so a window split from a listed one takes the
	-- 'scrolloff' that one had before the list held it at 0.
	vim.api.nvim_create_autocmd("WinNew", {
		group = group,
		callback = function()
			local from = vim.fn.win_getid(vim.fn.winnr("#"))
			if own_scrolloff[from] ~= nil then
				vim.wo[0][0].scrolloff = own_scrolloff[from]
			end
		end,
	})
end

-- Must stay the last statement, so init_user.lua overrides what init.lua sets as it loads.
-- pcall keeps startup alive; the warning must contain the literal name init_user.lua.
local runtime_user_dir = vim.env.WOLF_RUNTIME_USER_DIR
if runtime_user_dir ~= nil and runtime_user_dir ~= "" then
	local user_init = runtime_user_dir .. "/init_user.lua"
	if uv and uv.fs_stat(user_init) then
		local ok, err = pcall(dofile, user_init)
		if not ok then
			vim.notify("Wolf: error in init_user.lua: " .. tostring(err), vim.log.levels.WARN)
		end
	end
end
