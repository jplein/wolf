#!/usr/bin/env bash
# A regina plan's per-owner diffs: `replace` edits a draft in the tree, `cut` appends an owner's
# block from it and `extract` prints its diff. See tools/README.md#the-plan-diff
set -euo pipefail

usage="usage: plan-diff.sh extract PLAN AGENT | plan-diff.sh cut TREE PLAN AGENT PATH..."
usage="${usage} | plan-diff.sh replace FILE OLD NEW"

die() {
  echo "ERROR: $1" >&2
  exit 2
}

need_plan() {
  [[ -f "$1" ]] || die "no plan at $1"
}

extract_block() {
  local plan=$1 agent=$2
  need_plan "${plan}"
  if ! awk -v open="~~~diff ${agent}" '
    $0 == open && !seen { seen = 1; on = 1; next }
    on && $0 == "~~~" { on = 0; closed = 1; next }
    on { body = body $0 "\n" }
    END { if (!closed) exit 1; printf "%s", body }
  ' "${plan}"; then
    echo "FAIL: ${plan} has no closed ~~~diff ${agent} block" >&2
    exit 1
  fi
}

cut_block() {
  local tree=$1 plan=$2 agent=$3 top tree_abs path failed=0
  shift 3
  need_plan "${plan}"
  top="$(git rev-parse --show-toplevel)"
  top="$(cd "${top}" && pwd -P)"
  tree_abs="$(cd "${tree}" && pwd -P)"
  # add -N below writes the tree's index, so a tree inside the checkout would write the workspace.
  case "${tree_abs}/" in
    "${top}/"*) die "${tree} is inside the checkout ${top}" ;;
  esac
  if grep -qxF "~~~diff ${agent}" "${plan}"; then
    echo "FAIL: ${plan} already holds a ~~~diff ${agent} block" >&2
    exit 1
  fi
  # Not plain `add -N .`, which stages a deleted file's removal and so drops it from the diff.
  git -C "${tree}" add -N --ignore-removal .
  for path in "$@"; do
    if [[ -z "$(git -C "${tree}" diff --name-only -- "${path}")" ]]; then
      echo "FAIL: ${path}: no change in ${tree}" >&2
      failed=1
    fi
  done
  if [[ "${failed}" -ne 0 ]]; then
    exit 1
  fi
  patch="$(mktemp "${TMPDIR:-/tmp}/plan-diff.XXXXXX")"
  trap 'rm -f "${patch}"' EXIT
  git -C "${tree}" diff --no-color --no-ext-diff --src-prefix=a/ --dst-prefix=b/ -- "$@" >"${patch}"
  if ! (cd "${top}" && git apply --check --stat "${patch}"); then
    echo "FAIL: the ${agent} diff does not apply to ${top}" >&2
    exit 1
  fi
  if ! grep -qxF '## Diffs' "${plan}"; then
    printf '\n## Diffs\n' >>"${plan}"
  fi
  {
    printf '\n~~~diff %s\n' "${agent}"
    cat "${patch}"
    printf '~~~\n'
  } >>"${plan}"
}

replace_text() {
  local file=$1 old_file=$2 new_file=$3 path content old new pre
  for path in "${file}" "${old_file}" "${new_file}"; do
    [[ -f "${path}" ]] || die "no file at ${path}"
  done
  # $(...) drops every trailing newline, so a text a heredoc wrote matches mid-line.
  old="$(cat "${old_file}")"
  new="$(cat "${new_file}")"
  [[ -n "${old}" ]] || die "no text in ${old_file}"
  # The x keeps the file's own trailing newlines from $(...).
  content="$(cat "${file}" && printf x)"
  content="${content%x}"
  pre="${content%%"${old}"*}"
  if [[ "${pre}" == "${content}" ]]; then
    echo "FAIL: ${file} does not hold the text of ${old_file}" >&2
    exit 1
  fi
  # From the match's second character on, so that an overlapping second match counts too.
  if [[ "${content:$((${#pre} + 1))}" == *"${old}"* ]]; then
    echo "FAIL: ${file} holds the text of ${old_file} more than once" >&2
    exit 1
  fi
  # Written through the file rather than moved over it, so that it keeps its mode.
  printf '%s%s%s' "${pre}" "${new}" "${content:$((${#pre} + ${#old}))}" >"${file}"
}

case "${1:-}" in
  extract)
    [[ "$#" -eq 3 ]] || die "${usage}"
    extract_block "$2" "$3"
    ;;
  cut)
    [[ "$#" -ge 5 ]] || die "${usage}"
    shift
    cut_block "$@"
    ;;
  replace)
    [[ "$#" -eq 4 ]] || die "${usage}"
    replace_text "$2" "$3" "$4"
    ;;
  *) die "${usage}" ;;
esac
