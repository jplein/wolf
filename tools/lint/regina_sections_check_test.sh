#!/usr/bin/env bash
# Runs regina_sections_check.sh over scratch agent definitions, one mutation per case, and asserts
# the exit status and the FAIL: lines. bash 3.2 and BSD awk safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/regina_sections_check.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi

root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/regina-sections.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

repo="${root}/repo"
agents="${repo}/.claude/skills/regina/agents"
all="architect coder test-writer technical-writer reviewer retrospective"

# One paragraph per line, as prettier keeps them; only the listed sections are shared.
definition() {
  local name=$1
  printf '# %s\n\nOpening of %s.\n\n## The project\n\nProject.\n\n' "${name}" "${name}"
  printf '## In a regina worker\n\n'
  case "${name}" in
    architect | reviewer) printf 'Read-only worker.\n\n' ;;
    *) printf 'Writing worker.\n\nBash tool.\n\n' ;;
  esac
  printf 'Quote a separator, zsh.\n\n'
  printf "Regina's own documentation, route.\n\n"
  printf 'That walk relies on macOS, linux.\n\n'
  case "${name}" in
    coder | test-writer | technical-writer) printf '## The notes pass\n\nNotes.\n\n' ;;
  esac
  case "${name}" in
    coder | test-writer) printf '## The Linux worker\n\nLinux worker of %s.\n\n' "${name}" ;;
  esac
  printf '## Rules\n\n- Rule of %s.\n' "${name}"
}

fresh() {
  rm -rf "${repo}"
  mkdir -p "${agents}" "${repo}/tools/lint"
  cp "${script}" "${repo}/tools/lint/regina_sections_check.sh"
  chmod +x "${repo}/tools/lint/regina_sections_check.sh"
  local name
  for name in ${all}; do
    definition "${name}" >"${agents}/${name}.md"
  done
}

# edit OLD NEW NAME...: replaces the line OLD with NEW in each named definition.
edit() {
  local old=$1 new=$2 name file
  shift 2
  for name in "$@"; do
    file="${agents}/${name}.md"
    if ! grep -qxF "${old}" "${file}"; then
      echo "FAIL: fixture: ${name}.md has no line '${old}' to mutate" >&2
      exit 1
    fi
    awk -v o="${old}" -v n="${new}" '$0 == o { print n; next } { print }' "${file}" >"${file}.new"
    mv "${file}.new" "${file}"
  done
}

log="${root}/log.txt"
fails="${root}/fails.txt"
hits="${root}/hits.txt"
status=0
failures=0
before=0
label=""

fail() {
  echo "FAIL: ${label}: $*" >&2
  failures=$((failures + 1))
}

# From the scratch root, not the repository: the script must find the definitions beside itself.
run() {
  status=0
  (cd "${root}" && bash "${repo}/tools/lint/regina_sections_check.sh") >"${log}" 2>&1 || status=$?
  grep '^FAIL: ' "${log}" >"${fails}" || true
}

start() {
  label=$1
  before=${failures}
}

finish() {
  if [[ "${failures}" -gt "${before}" ]]; then
    echo "---- output of regina_sections_check.sh (${label}) ----" >&2
    cat "${log}" >&2
    echo "----" >&2
  fi
}

# expect_fail WHAT NAME: status 1, a FAIL: line holding WHAT quoted and NAME.md, and no FAIL: line
# about another section.
expect_fail() {
  local what="\"$1\"" name=$2 others
  if [[ "${status}" -ne 1 ]]; then
    fail "exited ${status}, want 1: the check does not compare ${what} across its definitions"
  fi
  grep -F "${what}" "${fails}" >"${hits}" || true
  if [[ -n "${name}" ]] && ! grep -qE " ${name}\.md( |$)" "${hits}"; then
    fail "no FAIL: line names ${what} and ${name}.md, so the changed copy went unreported"
  fi
  if [[ ! -s "${hits}" ]]; then
    fail "no FAIL: line names ${what}, so the changed copies went unreported"
  fi
  others="$(grep -cvF "${what}" "${fails}" || true)"
  if [[ "${others}" -gt 0 ]]; then
    fail "a FAIL: line names another section than ${what}, so a check compares copies that differ" \
      "by design, or the mutation leaked into another section"
  fi
}

start "T1 pass"
fresh
run
if [[ "${status}" -ne 0 ]]; then
  fail "exited ${status}, want 0: the fixture's unlisted sections and the two worker versions" \
    "differ by design, so a check compares sections that are not copies"
fi
if [[ -s "${fails}" ]]; then
  fail "a FAIL: line over definitions whose shared sections all match"
fi
finish

start "T2 project"
fresh
edit "Project." "Project, changed." retrospective
run
expect_fail "## The project" retrospective
finish

start "T3 read-only worker"
fresh
edit "Read-only worker." "Read-only worker, changed." reviewer
run
expect_fail "## In a regina worker" reviewer
finish

start "T4 writing worker"
fresh
edit "Writing worker." "Writing worker, changed." technical-writer
run
expect_fail "## In a regina worker" technical-writer
finish

start "T5 zsh"
fresh
edit "Quote a separator, zsh." "Quote a separator, bash." coder test-writer technical-writer \
  retrospective
run
expect_fail "Quote a separator," ""
finish

start "T6 route"
fresh
edit "Regina's own documentation, route." "Regina's own documentation, another route." \
  architect reviewer
run
expect_fail "Regina's own documentation," ""
finish

start "T7 Linux route"
fresh
edit "That walk relies on macOS, linux." "That walk relies on macOS, proc." coder test-writer \
  technical-writer retrospective
run
expect_fail "That walk relies on" ""
finish

start "T8 notes"
fresh
edit "Notes." "Notes, changed." test-writer
run
expect_fail "## The notes pass" test-writer
finish

start "T9 missing"
fresh
edit "## The notes pass" "## Notes" coder test-writer technical-writer
run
if [[ "${status}" -ne 1 ]]; then
  fail "exited ${status}, want 1: a definition that lost a shared section passes the check"
fi
for name in coder test-writer technical-writer; do
  if ! grep -qxF "FAIL: ${name}.md has no section \"## The notes pass\"" "${fails}"; then
    fail "no line 'FAIL: ${name}.md has no section \"## The notes pass\"': three empty copies" \
      "match one another, so only the emptiness check reports the loss"
  fi
done
finish

if [[ "${failures}" -gt 0 ]]; then
  echo "regina_sections_check_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "regina_sections_check_test: every case passed"
