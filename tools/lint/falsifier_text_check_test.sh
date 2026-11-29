#!/usr/bin/env bash
# Runs falsifier_text_check.sh over the fake checkouts in testdata/falsifier_text.
# Each case asserts the exit status and the exact FAIL: lines; must run under /bin/bash 3.2.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
checker="${here}/falsifier_text_check.sh"
data="${here}/testdata/falsifier_text"
tests="crates/demo/tests"
src="crates/demo/src"

if [[ ! -f "${checker}" ]]; then
  echo "FAIL: ${checker} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
for root in clean headers prose src-scope; do
  if [[ ! -d "${data}/${root}/${tests}" || ! -d "${data}/${root}/${src}" ]]; then
    echo "FAIL: ${data}/${root} not found (under Bazel, glob testdata/falsifier_text)" >&2
    exit 1
  fi
done

scratch="$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/falsifier_text_check_test.XXXXXX")"
trap 'rm -rf "${scratch}"' EXIT

failures=0
cases=0
label=""
output=""
status=0
before=0

fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# check LABEL ARG...: runs the checker with the given arguments, stdout and stderr together.
check() {
  label="$1"
  shift
  before="${failures}"
  cases=$((cases + 1))
  status=0
  output="$(bash "${checker}" "$@" 2>&1)" || status=$?
}

done_case() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- output of ${label} (exit ${status}) ----" >&2
    echo "${output}" >&2
    echo "----" >&2
  fi
}

want_status() {
  if [[ "${status}" -ne "$1" ]]; then
    fail "${label}: exit status ${status}, want $1 ($2)"
  fi
}

want_line() {
  if ! grep -qxF -e "$1" <<<"${output}"; then
    fail "${label}: no line '$1' ($2)"
  fi
}

# want_fail_lines WANT WHY: the FAIL: lines, in order, are exactly WANT's lines.
want_fail_lines() {
  local got
  got="$(grep '^FAIL: ' <<<"${output}" || true)"
  if [[ "${got}" != "$1" ]]; then
    fail "${label}: FAIL: lines differ from the expected ones ($2)"
    echo "---- want ----" >&2
    echo "$1" >&2
  fi
}

no_fail_lines() {
  if grep -q '^FAIL: ' <<<"${output}"; then
    fail "${label}: printed a FAIL: line ($1)"
  fi
}

want_error_line() {
  if ! grep -q '^ERROR: ' <<<"${output}"; then
    fail "${label}: no ERROR: line ($1)"
  fi
}

prose_fails="$(printf '%s\n' \
  "FAIL: ${tests}/notes.rs:3: falsifier record: /// FALSIFYING EDIT: return early." \
  "FAIL: ${tests}/notes.rs:5: falsifier record: /// SECOND FALSIFYING EDIT: drop the guard." \
  "FAIL: ${tests}/notes.rs:7: falsifier record: /// PREDICTED: the probe fails." \
  "FAIL: ${tests}/notes.rs:9: falsifier record: /// RED: the probe fails." \
  "FAIL: ${tests}/notes.rs:11: falsifier record: /// Falsifying edits: drop both calls." \
  "FAIL: ${tests}/notes.rs:13: falsifier record: /// Falsifier: drop the call." \
  "FAIL: ${tests}/notes.rs:15: falsifier record: /// 1. The flag is set. Falsify: clear it." \
  "FAIL: ${tests}/notes.rs:17: falsifier record: /// ## Red-run reverts" \
  "FAIL: ${tests}/notes.rs:19: falsifier record: /// ## Measured red run" \
  "FAIL: ${tests}/notes.rs:21: falsifier record: const S: &str = \"#   RED: the probe fails\";")"

check "clean tree" "${data}/clean"
want_status 0 "1 means an allowed line was reported: a body row's edit cell, or the lone edit row \
with no separator, when every row is read as a header; editor or measured value, when a name is \
banned as a prefix; the src table's edit column, when the header rule reaches src/; predicted:, \
falsifying edit or red-run reverts, when the labels match case-insensitively; STORED:, RENDERED:, \
FILE_IGNORED or MEASURED:, when RED: has no boundary before it; 2 an error"
no_fail_lines "every header cell and every decoy here is allowed, and notes.txt is not a Rust source"
want_line "falsifier_text_check: 2 file(s) clean" \
  "a different count means notes.txt was counted, or legs.rs or lib.rs was not scanned"
done_case

check "banned header cells" "${data}/headers"
want_status 1 "0 means no banned header cell is matched; 2 an error"
want_fail_lines "$(printf '%s\n' \
  "FAIL: ${tests}/legs.rs:3: table header cell \"edit\"" \
  "FAIL: ${tests}/legs.rs:3: table header cell \"predicted red\"" \
  "FAIL: ${tests}/legs.rs:3: table header cell \"measured\"" \
  "FAIL: ${tests}/legs.rs:9: table header cell \"Falsifier\"" \
  "FAIL: ${tests}/legs.rs:9: table header cell \"Expected red symptom\"" \
  "FAIL: ${tests}/legs.rs:13: table header cell \"revert\"" \
  "FAIL: ${tests}/legs.rs:20: table header cell \"measured red\"")" \
  "a missing line 9 cell means cells are compared case-sensitively, or Expected red symptom that \
expected red is banned only as an exact name; a missing line 13, that the plain // marker is not \
a table row; a missing line 20, that an indented row is skipped. # and ID, smoke and step are \
allowed, a separator row is no header, and each cell is reported as written, trimmed"
want_line "falsifier_text_check: 7 finding(s)" "the summary miscounts the banned cells"
done_case

check "falsifier record labels" "${data}/prose"
want_status 1 "0 means no record label is matched; 2 an error"
want_fail_lines "${prose_fails}" \
  "each label line is reported once, trimmed, in line order: a missing FALSIFYING EDIT line means \
the label is anchored to the line start; missing Falsifying edits:, Falsifier: and Falsify: mean \
the Falsif alternative is gone; a missing line 21, that code lines are skipped. Line 1's \
Falsifier with no colon is no label"
want_line "falsifier_text_check: 10 finding(s)" "the summary miscounts the record lines"
done_case

check "record in an in-source test doc" "${data}/src-scope"
want_status 1 "0 means the prose rule skips src/, where #[cfg(test)] docs live; 2 an error"
want_fail_lines "FAIL: ${src}/lib.rs:3: falsifier record: /// FALSIFYING EDIT: return None." \
  "the record in src/ must be reported, and the src table's edit column must not be, since the \
header rule is for tests/ only"
want_line "falsifier_text_check: 1 finding(s)" "the summary miscounts the findings"
done_case

# Runfiles are symlinks, so a listing that keeps only regular files finds nothing under Bazel.
mkdir -p "${scratch}/linked/${tests}" "${scratch}/linked/${src}"
ln -s "${data}/prose/${tests}/notes.rs" "${scratch}/linked/${tests}/notes.rs"
ln -s "${data}/clean/${src}/lib.rs" "${scratch}/linked/${src}/lib.rs"
check "symlinked sources" "${scratch}/linked"
want_status 1 "2 means the symlinks were not listed (find -type f without -L); 0 that they went \
unread"
want_fail_lines "${prose_fails}" \
  "the symlinked test file must be scanned like a regular one, its path relative to ROOT"
done_case

mkdir -p "${scratch}/no-tests/${src}"
cp "${data}/clean/${src}/lib.rs" "${scratch}/no-tests/${src}/lib.rs"
check "no test source" "${scratch}/no-tests"
want_status 2 "0 means a tree with no tests/ source, as from a broken Bazel data list, passes \
vacuously"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing test sources must be explained on stderr"
done_case

mkdir -p "${scratch}/no-src/${tests}"
cp "${data}/clean/${tests}/legs.rs" "${scratch}/no-src/${tests}/legs.rs"
check "no src source" "${scratch}/no-src"
want_status 2 "0 means a tree with no src/ source, as from a broken Bazel data list, passes \
vacuously"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing src sources must be explained on stderr"
done_case

check "too many arguments" "${data}/clean" extra
want_status 2 "0 means a second argument was silently ignored"
no_fail_lines "a usage error must not be reported as a finding"
want_error_line "the usage error must be explained on stderr"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "falsifier_text_check_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "falsifier_text_check_test: all ${cases} case(s) passed"
