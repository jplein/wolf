#!/usr/bin/env bash
# Checks that tools/page-cost.sh prints a number for each cost on a short document, so that its
# scenario fails the gate when the page logic changes under it. gates.sh runs it; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
command="${here}/../page-cost.sh"
if [[ ! -x "${command}" ]]; then
  echo "FAIL: ${command} is missing or not executable, so no cost can print" >&2
  exit 1
fi

s="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/page-cost-test.XXXXXX")" && pwd -P)"
trap 'rm -rf "$s"' EXIT

# Every cost tools/page-cost.js times, each a line of its label, its best time and its median.
costs=(
  'swap() of the whole body'
  'the layout after the swap'
  'a new body: swap() and present()'
  'a new body: the layout after them'
  'a new body by a patch: patch() and present()'
  'a split by a patch: patch() and present()'
  'a new body by the preview patch rule'
  'present() of the unit after the active one'
  'present() of the unit before it'
  'the slot loses a row, near the top'
  'the slot gains a row, near the top'
  'the slot loses a row, in the middle'
  'the slot gains a row, in the middle'
  'a paragraph replaced by a copy, near the top'
  'a paragraph replaced by half, near the top'
  'a paragraph replaced by a copy, in the middle'
  'a paragraph replaced by half, in the middle'
  'the turn to the window shown whole'
  'a typed redraw shown whole'
  'the turn back'
  'a landing with a row'
  'a layout of the whole body'
  'present() of a typed character'
  'view() after it'
  'swap() after the typed group'
)
times='^ +[0-9]+\.[0-9] +[0-9]+\.[0-9]$'

status=0
"${command}" --lines 300 </dev/null >"$s/out" 2>"$s/err" || status=$?
problems=""
if [[ "${status}" -ne 0 ]]; then
  problems="${problems}; exit ${status}, want 0: a step of page-cost.js threw, or a build failed"
fi
for cost in "${costs[@]}"; do
  line="$(awk -v cost="${cost}" 'index($0, cost) == 1 { print; exit }' "$s/out")"
  if [[ -z "${line}" ]]; then
    problems="${problems}; no line names '${cost}'"
  elif [[ ! "${line#"${cost}"}" =~ ${times} ]]; then
    problems="${problems}; '${cost}' prints no best and median: '${line}'"
  fi
done

if [[ -n "${problems}" ]]; then
  echo "FAIL: page-cost.sh --lines 300${problems}" >&2
  echo "-- stdout --" >&2
  cat "$s/out" >&2
  echo "-- stderr --" >&2
  cat "$s/err" >&2
  exit 1
fi
echo "page_cost_test: every cost of ${#costs[@]} printed a best and a median time"
