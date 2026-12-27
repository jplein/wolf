-- The client nvim-probe.sh runs as `nvim --clean -l`: arg[1] is its scratch directory, and the
-- rest are its options and steps. Options, steps, output and exit statuses: tools/README.md.

local USAGE = "usage: nvim-probe.sh [--ui COLSxROWS [--wolf] [--only NAMES] [--hide NAMES] [--hl]]"
	.. " (--lua FILE | --ex CMD | --keys KEYS | --eval EXPR | --mode | --lines"
	.. " | --resize GRID COLSxROWS)..."

-- How long Neovim may take to answer one request before the probe kills it and fails.
local STEP_TIMEOUT_MS = 10000

-- Core's options, as ui_attach in crates/wolf-core/src/nvim.rs passes them. nvim_probe_test.sh
-- fails when ui_attach passes an option this table lacks, or sets one to another value.
local UI_OPTIONS = {
	ext_linegrid = true,
	ext_multigrid = true,
	ext_popupmenu = true,
	ext_messages = true,
	rgb = true,
}

-- The helpers set_up in nvim.rs runs after the attach, in its order. nvim_probe_test.sh fails when
-- the two lists differ.
local WOLF_SETUP = {
	"wolf_setup_current_file_tracking",
	"wolf_setup_window_tracking",
	"wolf_setup_layout",
	"wolf_setup_dir_tracking",
	"wolf_setup_theme_tracking",
	"wolf_setup_commands",
	"wolf_setup_tabs",
	"wolf_setup_open_files",
	"wolf_setup_fs_events",
	"wolf_setup_view_tracking",
	"wolf_setup_preview",
	"wolf_setup_terminals",
	"wolf_setup_scroll_rows",
}

local dir = arg[1]
local process, pid
local exited, closed = false, false

-- Kills Neovim and waits for it, so that nothing writes in the directory the wrapper removes.
local function stop()
	if process then
		vim.uv.kill(pid, "sigkill")
		vim.wait(STEP_TIMEOUT_MS, function()
			return exited
		end)
	end
end

local function fail(status, message)
	io.stderr:write("nvim-probe: ", message, "\n")
	stop()
	os.exit(status)
end

local function size(opt, value)
	local cols, rows = value:match("^(%d+)x(%d+)$")
	if cols == nil or tonumber(cols) == 0 or tonumber(rows) == 0 then
		fail(2, opt .. " needs COLSxROWS, such as 80x24, not " .. value .. "\n" .. USAGE)
	end
	return tonumber(cols), tonumber(rows)
end

local function names(list)
	local set = {}
	for name in list:gmatch("[^,]+") do
		set[name] = true
	end
	return set
end

-- The values each step and option takes. An option applies to the whole run, wherever it stands.
local takes = {
	["--lua"] = 1,
	["--ex"] = 1,
	["--keys"] = 1,
	["--eval"] = 1,
	["--mode"] = 0,
	["--lines"] = 0,
	["--resize"] = 2,
}
local options = { ["--ui"] = 1, ["--only"] = 1, ["--hide"] = 1, ["--wolf"] = 0, ["--hl"] = 0 }
local given = {}
local steps = {}
local i = 2
while arg[i] ~= nil do
	local opt = arg[i]
	local count = takes[opt] or options[opt]
	if count == nil then
		fail(2, "unknown argument " .. opt .. "\n" .. USAGE)
	end
	local values = {}
	for k = 1, count do
		values[k] = arg[i + k]
		if values[k] == nil then
			fail(2, opt .. " needs " .. (count == 1 and "a value" or count .. " values") .. "\n" .. USAGE)
		end
	end
	if options[opt] == nil then
		steps[#steps + 1] = { opt, values[1], values[2] }
	elseif given[opt] ~= nil then
		fail(2, opt .. " is given twice\n" .. USAGE)
	else
		given[opt] = values[1] or true
	end
	i = i + 1 + count
end
if #steps == 0 then
	fail(2, USAGE)
end

local ui
if given["--ui"] then
	ui = {}
	ui.cols, ui.rows = size("--ui", given["--ui"])
end
for _, opt in ipairs({ "--wolf", "--only", "--hide", "--hl" }) do
	if given[opt] and not ui then
		fail(2, opt .. " needs --ui\n" .. USAGE)
	end
end
for _, step in ipairs(steps) do
	if step[1] == "--resize" then
		if not ui then
			fail(2, "--resize needs --ui\n" .. USAGE)
		elseif not step[2]:match("^%d+$") then
			fail(2, "--resize needs a grid number, not " .. step[2] .. "\n" .. USAGE)
		end
		step[2] = tonumber(step[2])
		step[3], step[4] = size("--resize", step[3])
	end
end
local only = given["--only"] and names(given["--only"])
local hide = names(given["--hide"] or "")

local argv = { "--embed", "--headless", "--clean" }
local env
if given["--wolf"] then
	-- spawn's arguments and environment in nvim.rs, directories in the scratch one. nvim_probe_test.sh
	-- fails when these arguments differ from spawn's, or spawn sets a variable left unset here.
	local root = vim.fn.fnamemodify(arg[0], ":p:h:h")
	local init_lua = vim.uv.fs_realpath(root .. "/runtime/nvim/init.lua")
	argv = { "--embed", "--clean", "-u", init_lua, "-i", "NONE" }
	local wolf = { NVIM_APPNAME = "wolf" }
	for name, sub in pairs({
		XDG_CONFIG_HOME = "config",
		XDG_DATA_HOME = "data",
		XDG_STATE_HOME = "state",
		XDG_CACHE_HOME = "cache",
		WOLF_SWAP_DIR = "swap",
		WOLF_SPELL_DIR = "spell",
		WOLF_BACKUP_DIR = "backup",
	}) do
		wolf[name] = dir .. "/" .. sub
		vim.fn.mkdir(wolf[name], "p")
	end
	local all = vim.uv.os_environ()
	env = {}
	for name, value in pairs(vim.tbl_extend("force", all, wolf)) do
		env[#env + 1] = name .. "=" .. value
	end
elseif ui then
	-- Without --headless an embedded Neovim waits for the attach before it starts, as core's does.
	argv = { "--embed", "--clean" }
end

local function print_value(value)
	io.stdout:write(vim.json.encode(value), "\n")
end

local function shown(name)
	return ui ~= nil and (only == nil or only[name] == true) and not hide[name]
end

local function log(name, args)
	if shown(name) then
		io.stdout:write(name, " ", vim.json.encode(args), "\n")
	end
end

-- One line per row: its text, or with --hl its runs of cells that share a highlight id.
local function log_grid_line(call)
	if not shown("grid_line") then
		return
	end
	local runs, text, hl = {}, {}, nil
	for _, cell in ipairs(call[4]) do
		hl = cell[2] or hl
		local piece = cell[1]:rep(cell[3] or 1)
		text[#text + 1] = piece
		local last = runs[#runs]
		if last ~= nil and last[2] == hl then
			last[1] = last[1] .. piece
		else
			runs[#runs + 1] = { piece, hl }
		end
	end
	local row = given["--hl"] and vim.json.encode(runs) or vim.json.encode(table.concat(text))
	io.stdout:write(("grid_line %d %d %d %s\n"):format(call[1], call[2], call[3], row))
end

local function log_redraw(batch)
	for _, event in ipairs(batch) do
		for k = 2, #event do
			if event[1] == "grid_line" then
				log_grid_line(event[k])
			elseif event[1] == "flush" then
				if shown("flush") then
					io.stdout:write("flush\n")
				end
			else
				log(event[1], event[k])
			end
		end
	end
end

local stdin, stdout = assert(vim.uv.new_pipe()), assert(vim.uv.new_pipe())
local handlers = {}

-- A response runs its request's handler, which prints a read in arrival order among the events.
local function receive(message)
	if message[1] == 1 then
		local handler = handlers[message[2]]
		handlers[message[2]] = nil
		if handler ~= nil then
			handler(message[3], message[4])
		end
	elseif message[1] == 2 and message[2] == "redraw" then
		log_redraw(message[3])
	elseif message[1] == 2 then
		log(message[2], message[3])
	else
		-- A request, such as init.lua's wolf_barrier: answered with nil, or Neovim would wait.
		log(message[3], message[4])
		stdin:write(vim.mpack.encode({ 1, message[2], vim.NIL, vim.NIL }))
	end
end

local function decode_handle(_, data)
	return vim.mpack.decode(data)
end
-- Neovim's buffer, window and tabpage handles arrive as msgpack ext types, and print as numbers.
local unpack = vim.mpack.Unpacker({
	ext = { [0] = decode_handle, [1] = decode_handle, [2] = decode_handle },
})

process, pid = vim.uv.spawn(vim.v.progpath, {
	args = argv,
	cwd = dir,
	env = env,
	stdio = { stdin, stdout, 2 },
}, function()
	exited = true
end)
if process == nil then
	fail(2, "cannot start " .. vim.v.progpath .. ": " .. tostring(pid))
end

-- The unpacker keeps a message cut between two reads, so each read is fed once.
stdout:read_start(function(_, data)
	if data == nil then
		closed = true
		return
	end
	local pos = 1
	while pos <= #data do
		local message
		message, pos = unpack(data, pos)
		if message ~= nil then
			receive(message)
		end
	end
end)

local next_id = 0

-- One request, failed when Neovim answers with an error, exits, or does not answer.
local function request(label, method, params, on_result)
	next_id = next_id + 1
	local answer
	handlers[next_id] = function(err, result)
		answer = { err = err, result = result }
		if err == vim.NIL and on_result ~= nil then
			on_result(result)
		end
	end
	stdin:write(vim.mpack.encode({ 0, next_id, method, params }))
	vim.wait(STEP_TIMEOUT_MS, function()
		return answer ~= nil or closed
	end)
	if answer == nil and closed then
		fail(1, label .. ": Neovim exited before it answered")
	elseif answer == nil then
		fail(1, label .. ": no answer in " .. STEP_TIMEOUT_MS .. " ms; is Neovim waiting for a key?")
	elseif answer.err ~= vim.NIL then
		local text = type(answer.err) == "table" and answer.err[2] or answer.err
		fail(1, label .. ": " .. tostring(text))
	end
	return answer.result
end

-- nvim__redraw flushes before it answers, so every event that the steps before it caused, and that
-- Neovim drew, prints before the next step. See notes/tools-decisions.md#the-neovim-probe
local function drain(label)
	request(label, "nvim_exec_lua", { "vim.api.nvim__redraw({ flush = true })", {} })
end

if ui then
	request("--ui", "nvim_ui_attach", { ui.cols, ui.rows, UI_OPTIONS })
	if given["--wolf"] then
		local chan = request("--wolf", "nvim_get_api_info", {})[1]
		for _, helper in ipairs(WOLF_SETUP) do
			request("--wolf (" .. helper .. ")", "nvim_exec_lua", { helper .. "(...)", { chan, {} } })
		end
	end
	drain("--ui")
end

for n, step in ipairs(steps) do
	local opt, value = step[1], step[2]
	local label = "step " .. n .. " (" .. opt .. ")"
	if opt == "--lua" then
		local path = vim.fn.fnamemodify(value, ":p")
		request(label, "nvim_exec_lua", { "return dofile(...)", { path } }, function(result)
			if result ~= vim.NIL then
				print_value(result)
			end
		end)
	elseif opt == "--ex" then
		request(label, "nvim_command", { value })
	elseif opt == "--keys" then
		local written = request(label, "nvim_input", { value })
		if written < #value then
			fail(1, label .. ": nvim_input took " .. written .. " of " .. #value .. " bytes")
		end
	elseif opt == "--eval" then
		request(label, "nvim_eval", { value }, print_value)
	elseif opt == "--mode" then
		request(label, "nvim_eval", { "mode(1)" }, print_value)
	elseif opt == "--lines" then
		request(label, "nvim_buf_get_lines", { 0, 0, -1, false }, print_value)
	else
		request(label, "nvim_ui_try_resize_grid", { value, step[3], step[4] })
	end
	if ui then
		drain(label)
	end
end

stop()
