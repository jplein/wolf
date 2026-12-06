#!/usr/bin/env bash
# Runs doc_lint_scope.sh with WOLF_GATES_DOCS_PENDING unset, 1 and 0, and asserts its exact stdout,
# its exit status and an empty stderr. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/doc_lint_scope.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
# gates.sh runs the script by its path; without the exec bit it silently drops the skips.
if [[ ! -x "${script}" ]]; then
  echo "FAIL: ${script} is not executable, so gates.sh cannot run it by its path" >&2
  exit 1
fi

root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/doc-lint-scope.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

out="${root}/stdout.txt"
err="${root}/stderr.txt"
want="${root}/want.txt"
status=0
failures=0
before=0
label=""

# Exported so that the unset case proves its unset reaches the script: the caller may export it.
export WOLF_GATES_DOCS_PENDING=1

fail() {
  echo "FAIL: ${label}: $*" >&2
  failures=$((failures + 1))
}

# run VALUE: runs the script with the variable at VALUE, or unset when VALUE is "-".
run() {
  status=0
  if [[ "$1" == "-" ]]; then
    (unset WOLF_GATES_DOCS_PENDING && exec "${script}") >"${out}" 2>"${err}" || status=$?
  else
    WOLF_GATES_DOCS_PENDING="$1" "${script}" >"${out}" 2>"${err}" || status=$?
  fi
}

start() {
  label=$1
  before=${failures}
}

finish() {
  if [[ "${failures}" -gt "${before}" ]]; then
    echo "---- stdout of doc_lint_scope.sh (${label}) ----" >&2
    cat "${out}" >&2
    echo "---- stderr ----" >&2
    cat "${err}" >&2
    echo "----" >&2
  fi
}

# expect_clean_exit: status 0 and nothing on stderr, which gates.sh would not show as a failure.
expect_clean_exit() {
  if [[ "${status}" -ne 0 ]]; then
    fail "exited ${status}, want 0: gates.sh ignores this status, so the failure goes unseen" \
      "and doc-lint runs with whatever was printed"
  fi
  if [[ -s "${err}" ]]; then
    fail "wrote to stderr: the script errs or warns where it should only print its flags"
  fi
}

# expect_every_rule WHY: no output at all, so that doc-lint runs every rule. WHY names the value.
expect_every_rule() {
  expect_clean_exit
  if [[ -s "${out}" ]]; then
    fail "printed output, want none: $1 must run every doc-lint rule, and anything printed" \
      "here becomes an argument to doc-lint, a skip flag or a stray word it rejects"
  fi
}

start "unset"
run -
expect_every_rule "an unset WOLF_GATES_DOCS_PENDING, a person's plain ./gates.sh,"
finish

start "WOLF_GATES_DOCS_PENDING=1"
run 1
expect_clean_exit
printf '%s\n' --skip-doc-anchor >"${want}"
if ! cmp -s "${want}" "${out}"; then
  fail "stdout is not exactly the one line --skip-doc-anchor. Nothing means 1 does not restore" \
    "the skip, so regina's implementation gate fails on headings the technical writer has yet" \
    "to write; anything more is an argument that doc-lint's --root refuses as a usage error," \
    "which fails the gate's doc-lint step"
fi
finish

start "WOLF_GATES_DOCS_PENDING=0"
run 0
expect_every_rule "WOLF_GATES_DOCS_PENDING=0, a value other than 1,"
finish

if [[ "${failures}" -gt 0 ]]; then
  echo "doc_lint_scope_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "doc_lint_scope_test: every case passed"
