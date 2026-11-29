#!/usr/bin/env bash
# Runs macos_test_tmpdir_check.sh over the fake checkouts in testdata/macos_test_tmpdir.
# Each case asserts the exit status and the exact FAIL: lines; must run under /bin/bash 3.2.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
checker="${here}/macos_test_tmpdir_check.sh"
data="${here}/testdata/macos_test_tmpdir"
mac="crates/wolf-macos/Tests/WolfMacOSTests"
key="crates/wolf-macos/Tests/WolfKeyMapTests"
use="use LiveCore.scratchDirectory() or scratchDirectory(_:)"

if [[ ! -f "${checker}" ]]; then
  echo "FAIL: ${checker} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
for root in clean reads stale; do
  if [[ ! -d "${data}/${root}/${mac}" || ! -d "${data}/${root}/${key}" ]]; then
    echo "FAIL: ${data}/${root} not found (under Bazel, glob testdata/macos_test_tmpdir)" >&2
    exit 1
  fi
done

scratch="$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/macos_test_tmpdir_check_test.XXXXXX")"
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

check "clean tree" "${data}/clean"
want_status 0 "1 means an allowed line was reported: a // or /// line naming TEST_TMPDIR or \
temporaryDirectory, when comment lines are scanned; the premise string, when TEST_TMPDIR is \
matched without its quotes; temporaryDirectoryName, when the identifier has no boundary after it; \
a helper's read, when the helpers are not exempt; or a stale helper, though both read; 2 an error"
no_fail_lines "the only reads are the two helpers', and NSTemporaryDirectory() is allowed"
want_line "macos_test_tmpdir_check: 3 Swift file(s) clean" \
  "a different count means a helper or SeamTests.swift was not scanned"
done_case

check "reads outside the helpers" "${data}/reads"
want_status 1 "0 means neither rule fires; 2 an error"
want_fail_lines "$(printf '%s\n' \
  "FAIL: ${key}/LiveCore.swift:5: \"TEST_TMPDIR\" read outside its helper; ${use}" \
  "FAIL: ${key}/SeamTests.swift:5: \"TEST_TMPDIR\" read outside its helper; ${use}" \
  "FAIL: ${key}/SeamTests.swift:6: \"TEST_TMPDIR\" read outside its helper; ${use}" \
  "FAIL: ${mac}/LiveCore.swift:7: .temporaryDirectory is denied on the worker; ${use}" \
  "FAIL: ${mac}/ViewTests.swift:4: .temporaryDirectory is denied on the worker; ${use}")" \
  "a missing WolfKeyMapTests LiveCore.swift line means a helper is exempt by base name rather \
than by path; a missing SeamTests.swift:6, that getenv's read is missed; a missing \
WolfMacOSTests LiveCore.swift:7, that only FileManager.default.temporaryDirectory is matched or \
that helpers are exempt from that rule too; no .temporaryDirectory line, that the rule is gone"
want_line "macos_test_tmpdir_check: 5 finding(s)" "the summary miscounts the findings"
done_case

check "stale helper paths" "${data}/stale"
want_status 1 "0 means a helper with no read, or a missing helper, keeps its exemption silently"
want_fail_lines "$(printf '%s\n' \
  "FAIL: stale helper: ${mac}/LiveCore.swift holds no \"TEST_TMPDIR\" read" \
  "FAIL: stale helper: ${key}/ScratchDirectory.swift holds no \"TEST_TMPDIR\" read")" \
  "LiveCore.swift names TEST_TMPDIR only in a comment and ScratchDirectory.swift is missing, so \
both are stale, in helper order; a missing LiveCore.swift line means its comment line counted as \
a read"
want_line "macos_test_tmpdir_check: 2 finding(s)" "a stale helper must count as a finding"
done_case

# Runfiles are symlinks, so a listing that keeps only regular files finds nothing under Bazel.
mkdir -p "${scratch}/linked/${mac}" "${scratch}/linked/${key}"
ln -s "${data}/reads/${mac}/ViewTests.swift" "${scratch}/linked/${mac}/ViewTests.swift"
ln -s "${data}/clean/${mac}/LiveCore.swift" "${scratch}/linked/${mac}/LiveCore.swift"
ln -s "${data}/clean/${key}/ScratchDirectory.swift" "${scratch}/linked/${key}/ScratchDirectory.swift"
check "symlinked sources" "${scratch}/linked"
want_status 1 "2 means the symlinks were not listed (find -type f without -L); 0 that they went \
unread"
want_fail_lines "FAIL: ${mac}/ViewTests.swift:4: .temporaryDirectory is denied on the worker; ${use}" \
  "the symlinked test file must be scanned like a regular one, its path relative to ROOT, and \
the symlinked helpers must count as present and reading"
done_case

mkdir -p "${scratch}/no-tests/crates/wolf-macos"
check "no Tests directory" "${scratch}/no-tests"
want_status 2 "0 means a wrong ROOT passes vacuously; 1 that it was reported as a finding"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing directory must be explained on stderr"
want_line "ERROR: no crates/wolf-macos/Tests directory under ${scratch}/no-tests" \
  "the guard must name the missing directory, since find's failure also prints ERROR: cannot list \
on this tree; its absence means the guard is gone or its text changed"
done_case

mkdir -p "${scratch}/no-swift/crates/wolf-macos/Tests"
printf '%s\n' "Tests with no Swift source." >"${scratch}/no-swift/crates/wolf-macos/Tests/README.txt"
check "no Swift source" "${scratch}/no-swift"
want_status 2 "0 means an empty Tests directory, as from a broken Bazel data list, passes \
vacuously; 1 that it was reported as a finding, such as the stale helpers"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the empty tree must be explained on stderr"
done_case

check "too many arguments" "${data}/clean" extra
want_status 2 "0 means a second argument was silently ignored"
no_fail_lines "a usage error must not be reported as a finding"
want_error_line "the usage error must be explained on stderr"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "macos_test_tmpdir_check_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "macos_test_tmpdir_check_test: all ${cases} case(s) passed"
