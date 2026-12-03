-- The client nvim-probe.sh runs as `nvim --clean -l`: arg[1] is its scratch directory, and the
-- rest are the steps, run in order. Steps, output and exit statuses: tools/README.md.

local USAGE = "usage: nvim-probe.sh (--lua FILE | --ex CMD | --keys KEYS | --eval EXPR"
	.. " | --mode | --lines)..."

-- How long Neovim may take to answer one step before the probe kills it and fails.
local STEP_TIMEOUT_MS = 10000

local chan, pid

-- Kills Neovim and waits for it, so that nothing writes in the directory the wrapper removes.
local function stop()
	if chan then
		vim.uv.kill(pid, "sigkill")
		vim.fn.jobwait({ chan }, STEP_TIMEOUT_MS)
	end
end

local function fail(status, message)
	io.stderr:write("nvim-probe: ", message, "\n")
	stop()
	os.exit(status)
end

local takes_value = { ["--lua"] = true, ["--ex"] = true, ["--keys"] = true, ["--eval"] = true }
local steps = {}
local i = 2
while arg[i] ~= nil do
	local opt = arg[i]
	if takes_value[opt] then
		if arg[i + 1] == nil then
			fail(2, opt .. " needs a value\n" .. USAGE)
		end
		steps[#steps + 1] = { opt, arg[i + 1] }
		i = i + 2
	elseif opt == "--mode" or opt == "--lines" then
		steps[#steps + 1] = { opt }
		i = i + 1
	else
		fail(2, "unknown argument " .. opt .. "\n" .. USAGE)
	end
end
if #steps == 0 then
	fail(2, USAGE)
end

chan = vim.fn.jobstart(
	{ vim.v.progpath, "--embed", "--headless", "--clean" },
	{ rpc = true, cwd = arg[1] }
)
pid = vim.fn.jobpid(chan)

-- One request, failed when Neovim answers with an error, or killed when it does not answer.
local function request(label, method, ...)
	local timed_out = false
	local timer = assert(vim.uv.new_timer())
	timer:start(STEP_TIMEOUT_MS, 0, function()
		timed_out = true
		vim.uv.kill(pid, "sigkill")
	end)
	local ok, result = pcall(vim.rpcrequest, chan, method, ...)
	timer:close()
	if timed_out then
		fail(1, label .. ": no answer in " .. STEP_TIMEOUT_MS .. " ms; is Neovim waiting for a key?")
	elseif not ok then
		fail(1, label .. ": " .. tostring(result))
	end
	return result
end

local function print_value(value)
	io.stdout:write(vim.json.encode(value), "\n")
end

for n, step in ipairs(steps) do
	local opt, value = step[1], step[2]
	local label = "step " .. n .. " (" .. opt .. ")"
	if opt == "--lua" then
		local path = vim.fn.fnamemodify(value, ":p")
		local result = request(label, "nvim_exec_lua", "return dofile(...)", { path })
		if result ~= vim.NIL then
			print_value(result)
		end
	elseif opt == "--ex" then
		request(label, "nvim_command", value)
	elseif opt == "--keys" then
		local written = request(label, "nvim_input", value)
		if written < #value then
			fail(1, label .. ": nvim_input took " .. written .. " of " .. #value .. " bytes")
		end
	elseif opt == "--eval" then
		print_value(request(label, "nvim_eval", value))
	elseif opt == "--mode" then
		print_value(request(label, "nvim_eval", "mode(1)"))
	else
		print_value(request(label, "nvim_buf_get_lines", 0, 0, -1, false))
	end
end

stop()
