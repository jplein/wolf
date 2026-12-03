#!/usr/bin/env bash
# Runs tools/nvim-probe.sh against the pinned Neovim and checks each case's exit, stdout and stderr.
# gates.sh runs it in the dev shell on both platforms; bash 3.2 safe.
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

if [[ "${failures}" -gt 0 ]]; then
  echo "nvim_probe_test: ${failures} of ${cases} case(s) failed" >&2
  exit 1
fi
echo "nvim_probe_test: all ${cases} case(s) passed"
