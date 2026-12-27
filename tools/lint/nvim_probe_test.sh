#!/usr/bin/env bash
# Checks tools/nvim-probe.sh against the pinned Neovim, and its copies of how core starts Neovim
# against crates/wolf-core/src/nvim.rs. gates.sh runs it in both dev shells; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
probe="${here}/../nvim-probe.sh"
if [[ ! -x "${probe}" ]]; then
  echo "FAIL: ${probe} is missing or not executable, so no case can run" >&2
  exit 1
fi

s="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/nvim-probe-test.XXXXXX")" && pwd -P)"
trap 'rm -rf "$s"' EXIT

cases=0
failures=0
name=""
status=0
want_exit=""
problems=""
: >"$s/want"

# run_case NAME CMD...: runs CMD with stdin closed, keeping its exit status, stdout and stderr.
run_case() {
  name="$1"
  shift
  cases=$((cases + 1))
  problems=""
  want_exit="?"
  : >"$s/want"
  status=0
  "$@" </dev/null >"$s/out" 2>"$s/err" || status=$?
}

# want_status WANT WHY: the exit status is exactly WANT.
want_status() {
  want_exit="$1"
  if [[ "${status}" -ne "$1" ]]; then
    problems="${problems}; status: $2"
  fi
}

# want_stdout WHY [LINE...]: stdout is exactly the LINEs, each ended by a newline; none means empty.
want_stdout() {
  local why="$1"
  shift
  if [[ "$#" -gt 0 ]]; then
    printf '%s\n' "$@" >"$s/want"
  fi
  if ! cmp -s "$s/want" "$s/out"; then
    problems="${problems}; stdout ${why}"
  fi
}

# want_stderr TEXT WHY: stderr contains TEXT.
want_stderr() {
  if ! grep -qF -e "$1" "$s/err"; then
    problems="${problems}; stderr lacks '$1': $2"
  fi
}

# want_stdout_from MARK WHY [LINE...]: from its first line MARK on, stdout is MARK and the LINEs.
want_stdout_from() {
  local mark="$1" why="$2"
  shift 2
  printf '%s\n' "${mark}" "$@" >"$s/want"
  awk -v mark="${mark}" 'from || $0 == mark { from = 1; print }' "$s/out" >"$s/from"
  if ! cmp -s "$s/want" "$s/from"; then
    problems="${problems}; stdout from ${mark} ${why}"
  fi
}

# want_line REGEX WHY: some line of stdout matches the extended regular expression REGEX.
want_line() {
  if ! grep -qE -e "$1" "$s/out"; then
    problems="${problems}; no stdout line matches '$1': $2"
  fi
}

# want_found WHAT TEXT: TEXT, read from nvim.rs, is not empty, so the case compared something.
want_found() {
  if [[ -z "$2" ]]; then
    problems="${problems}; found no $1 in crates/wolf-core/src/nvim.rs, so nothing was compared"
  fi
}

done_case() {
  if [[ -n "${problems}" ]]; then
    failures=$((failures + 1))
    echo "FAIL: ${name}: exit ${status} (want ${want_exit}), stdout '$(tr '\n' '|' <"$s/out")'" \
      "(want '$(tr '\n' '|' <"$s/want")')${problems}" >&2
    echo "-- probe stderr --" >&2
    cat "$s/err" >&2
    echo "----" >&2
  fi
}

# Keys that set a variable, then a read of it: 42 appears only if Neovim evaluated the fed :let.
run_case "fed keys set a variable that --eval prints" \
  "${probe}" --keys ':let g:probe = 6 * 7<CR>' --eval g:probe
want_status 0 "1 means a step failed: g:probe undefined says the keys never reached Neovim"
want_stdout "is not the one line 42: the expression's value went unprinted or the keys were lost" \
  42
done_case

# A Lua file that raises. Exit 2 is a setup failure, which must not pass for the raise.
printf '%s\n' 'error("nvim_probe_test raised")' >"$s/raise.lua"
run_case "a raising Lua file exits 1 with its error" "${probe}" --lua "$s/raise.lua"
want_status 1 "0 means a failed step passed, 2 a setup failure, other a dropped or wrong status"
want_stdout "is not empty: a step that raised printed a value"
want_stderr "nvim_probe_test raised" "the failure lost Neovim's error text"
done_case

# Typed text, then the mode and the lines: insert mode and the typed line, in step order.
run_case "fed keys leave the mode and line that --mode and --lines print" \
  "${probe}" --keys ihello --mode --lines
want_status 0 "a read failed or timed out after keys that leave Neovim in insert mode"
want_stdout "is not \"i\" then [\"hello\"]: the mode or the line read is wrong, or out of order" \
  '"i"' '["hello"]'
done_case

# An Ex command's effect, read back through a Lua file's return value.
printf '%s\n' 'return vim.g.ex' >"$s/ret.lua"
run_case "an --ex command's effect reads back through a --lua return value" \
  "${probe}" --ex 'let g:ex = "ran"' --lua "$s/ret.lua"
want_status 0 "a step failed where both should run"
want_stdout "is not \"ran\": --ex did not run, or a --lua return value went unprinted" '"ran"'
done_case

# About three times what nvim_input takes in one call, as one argument.
run_case "keys beyond what nvim_input takes exit 1" \
  "${probe}" --keys "i$(printf '%050000d' 0)"
want_status 1 "0 means a short nvim_input write passed silently; 2 is a setup failure"
want_stdout "is not empty: a step that only feeds keys printed something"
want_stderr "nvim_input took" "the short write was not reported as one"
done_case

# Outside the dev shell the probe refuses before resolving Neovim.
run_case "a run outside the dev shell exits 2" env -u WOLF_DEV_SHELL "${probe}" --mode
want_status 2 "0 means the probe ran outside the dev shell; 1 a Neovim failure, not the refusal"
want_stdout "is not empty: the probe read the mode instead of refusing"
want_stderr "nix develop" "the refusal does not say how to enter the dev shell"
done_case

# The UI cases set no status line or ruler, so a typed key redraws its own row alone, and print
# from a marker read on, past the attach's events. Grid 2 is the first window's, as win_pos reports.
run_case "--ui prints a typed row as text, then its flush, then the next read" \
  "${probe}" --ui 20x3 --only grid_line,flush --ex 'set laststatus=0 noruler' --eval '"mark"' \
  --keys ihello --mode
want_status 0 "a step failed or timed out with a UI attached"
want_stdout_from '"mark"' \
  "is not the row, a flush, then \"i\": a text, a flush or the order is wrong" \
  'grid_line 2 0 0 "hello"' flush '"i"'
done_case

# A notification sent while a step redraws arrives after the flush before it and before its own.
printf '%s\n' 'vim.fn.setline(1, "two")' 'vim.rpcnotify(0, "probe_note", "sent")' >"$s/note.lua"
run_case "an rpcnotify prints between the flush before its step and its step's own" \
  "${probe}" --ui 20x3 --only grid_line,flush,probe_note --ex 'set laststatus=0 noruler' \
  --eval '"mark"' --ex 'call setline(1, "one")' --lua "$s/note.lua"
want_status 0 "a step failed or timed out with a UI attached"
want_stdout_from '"mark"' \
  "misplaces the notification, or lost the last step's row or flush" \
  'grid_line 2 0 0 "one"' flush 'probe_note ["sent"]' 'grid_line 2 0 0 "two"' flush
done_case

# --hide wins over --only, so the typed row goes and the flush stays.
run_case "--hide hides the events it names" \
  "${probe}" --ui 20x3 --only grid_line,flush --hide grid_line --ex 'set laststatus=0 noruler' \
  --eval '"mark"' --keys ihello --mode
want_status 0 "a step failed or timed out with a UI attached"
want_stdout_from '"mark"' \
  "is not a flush then \"i\": --hide kept the row or hid what it does not name" \
  flush '"i"'
done_case

run_case "--only prints the events it names and no other" \
  "${probe}" --ui 20x3 --only win_viewport,flush --ex 'set laststatus=0 noruler' --eval '"mark"' \
  --keys ihello
want_status 0 "a step failed or timed out with a UI attached"
want_stdout_from '"mark"' \
  "is not the viewport then a flush: --only printed another event or hid one" \
  'win_viewport [2,1000,0,2,0,5,1,0]' flush
done_case

# Error's highlight id is the pinned Neovim's to number, so only its being nonzero is asserted.
run_case "--hl prints a row as runs of cells that share a highlight id" \
  "${probe}" --ui 20x3 --hl --only grid_line --ex 'set laststatus=0 noruler' \
  --ex 'match Error /l/' --eval '"mark"' --keys ihello
want_status 0 "a step failed or timed out with a UI attached"
want_line '^grid_line 2 0 0 \[\["he",0\],\["ll",[1-9][0-9]*\],\["o",0\]\]$' \
  "the typed row is not three runs with the matched one highlighted"
done_case

run_case "--resize resizes one window's grid as a front-end does" \
  "${probe}" --ui 20x5 --only grid_resize,flush --eval '"mark"' --resize 2 30x8
want_status 0 "nvim_ui_try_resize_grid failed or went unanswered"
want_stdout_from '"mark"' \
  "is not grid 2 at 30x8: the step resized another grid or the whole UI" \
  'grid_resize [2,30,8]' flush
done_case

run_case "--wolf without --ui exits 2" "${probe}" --wolf --mode
want_status 2 "0 or 1 means it started Wolf's runtime with no UI, which core never does"
want_stdout "is not empty: the probe read the mode instead of refusing"
want_stderr "--wolf needs --ui" "the refusal does not name the missing option"
done_case

# init.lua's window tracking sends wolf_windows at once; a setup helper that fails exits 1.
run_case "--wolf runs Wolf's runtime, whose window tracking sends wolf_windows" \
  "${probe}" --ui 40x6 --wolf --only wolf_windows --eval '"mark"'
want_status 0 "1 means init.lua did not load or one of its setup helpers failed"
want_line '^wolf_windows \[' "no wolf_windows printed: Wolf's setup did not run"
done_case

core="${here}/../../crates/wolf-core/src/nvim.rs"

# ui_attach's options: each line of its opts vec is one (Value::from("NAME"), Value::from(VALUE)).
pair='^ *(Value::from("\([a-z_]*\)"), Value::from(\([^)]*\))),$'
opts="$(sed -n '/pub async fn ui_attach(/,/^    }$/p' "${core}" \
  | sed -n '/let opts = vec!\[/,/\];/p' | sed '1d;$d')"
odd_opts="$(grep -v -e "${pair}" <<<"${opts}" || true)"
fields="$(sed -n "s/${pair}/  \1 = \2,/p" <<<"${opts}")"
{
  echo 'local want = {'
  printf '%s\n' "${fields}"
  cat <<'LUA'
}
local ui, wrong = vim.api.nvim_list_uis()[1], {}
for name, value in pairs(want) do
	if ui[name] ~= value then
		wrong[#wrong + 1] = name
	end
end
table.sort(wrong)
return table.concat(wrong, " ")
LUA
} >"$s/options.lua"

# Neovim's own account of the attach, nvim_list_uis(), against each option ui_attach passes.
run_case "--ui attaches with the options ui_attach in nvim.rs passes" \
  "${probe}" --ui 20x5 --only '' --lua "$s/options.lua"
want_status 0 "a step failed with a UI attached"
want_stdout "is not \"\": it names the options the probe's attach lacks or sets otherwise" '""'
want_found "option in ui_attach" "${fields}"
if [[ -n "${odd_opts}" ]]; then
  problems="${problems}; ui_attach holds an option this case cannot read: ${odd_opts}"
fi
done_case

# spawn's command, between Command::new and .stdin: each line one .arg(EXPR) or .env("NAME", EXPR).
arg_re='^ *\(cmd\)\{0,1\}\.arg(\(.*\))$'
env_re='^ *\.env("\([A-Z_]*\)", .*)$'
chain="$(sed -n '/Command::new(&cfg.nvim_bin);$/,/\.stdin(/p' "${core}" | sed '1d;$d')"
odd_chain="$(grep -v -e "${arg_re}" -e "${env_re}" <<<"${chain}" || true)"
init_lua="$(cd "${here}/../.." && pwd -P)/runtime/nvim/init.lua"
argv=""
while IFS= read -r a; do
  case "${a}" in
    '"'*'"') ;;
    '&cfg.init_lua') a="\"${init_lua}\"" ;;
    *) odd_chain="${odd_chain} ${a}" ;;
  esac
  argv="${argv:+${argv},}${a}"
done < <(sed -n "s/${arg_re}/\2/p" <<<"${chain}")
envs="$(sed -n "s/${env_re}/'\1'/p" <<<"${chain}" | paste -s -d , -)"

# The child's own v:argv, against spawn's arguments with init.lua's path for &cfg.init_lua.
run_case "--wolf starts Neovim with the arguments spawn in nvim.rs passes" \
  "${probe}" --ui 20x5 --wolf --only '' --eval 'v:argv[1:]'
want_status 0 "1 means init.lua did not load or one of its setup helpers failed"
want_stdout "is not spawn's arguments: the probe's command line differs from core's" "[${argv}]"
want_found "argument in spawn" "${argv}"
if [[ -n "${odd_chain}" ]]; then
  problems="${problems}; spawn's command holds a line this case cannot read: ${odd_chain}"
fi
done_case

run_case "--wolf sets every variable spawn in nvim.rs sets" \
  "${probe}" --ui 20x5 --wolf --only '' --eval "filter([${envs}], {_, n -> getenv(n) is v:null})"
want_status 0 "1 means init.lua did not load or one of its setup helpers failed"
want_stdout "is not []: it names the variables core sets and the probe leaves unset" '[]'
want_found "variable in spawn" "${envs}"
done_case

# set_up's helpers, each self.setup_NAME( a wolf_setup_NAME, against the probe's WOLF_SETUP lines.
sed -n '/async fn set_up(/,/^    }$/p' "${core}" \
  | sed -n 's/.*self\.setup_\([a-z_]*\)(.*/wolf_setup_\1/p' >"$s/core_setup"
sed -n '/^local WOLF_SETUP = {$/,/^}$/p' "${here}/../nvim-probe.lua" \
  | sed -n 's/^[[:space:]]*"\(wolf_setup_[a-z_]*\)",$/\1/p' >"$s/probe_setup"
run_case "--wolf runs the helpers set_up in nvim.rs runs, in its order" \
  diff "$s/core_setup" "$s/probe_setup"
want_status 0 "1 means WOLF_SETUP in nvim-probe.lua and set_up differ in a helper or the order"
want_found "setup helper in set_up" "$(cat "$s/core_setup")"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "nvim_probe_test: ${failures} of ${cases} case(s) failed" >&2
  exit 1
fi
echo "nvim_probe_test: all ${cases} case(s) passed"
