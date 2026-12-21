#!/usr/bin/env bash
# Runs shared_helpers_check.sh over the fake checkouts in testdata/shared_helpers.
# Each case asserts the exit status and the exact FAIL: lines; must run under /bin/bash 3.2.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
checker="${here}/shared_helpers_check.sh"
data="${here}/testdata/shared_helpers"
alpha="crates/alpha/tests"
kit="crates/wolf-macos/Tests/Kit"

if [[ ! -f "${checker}" ]]; then
  echo "FAIL: ${checker} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
for root in clean rust-copies swift-copies; do
  if [[ ! -f "${data}/${root}/${alpha}/common/mod.rs" || ! -d "${data}/${root}/${kit}" ]]; then
    echo "FAIL: ${data}/${root} not found (under Bazel, glob testdata/shared_helpers)" >&2
    exit 1
  fi
done

scratch="$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/shared_helpers_check_test.XXXXXX")"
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

# stage CASE DEST: copies a fixture tree into scratch, so a case can delete or empty a file.
stage() {
  cp -RL "${data}/$1" "${scratch}/$2"
}

rust_fails="$(printf '%s\n' \
  "FAIL: ${alpha}/copy.rs:5: fn char_key redefines a helper of ${alpha}/common/mod.rs" \
  "FAIL: ${alpha}/copy.rs:10: fn enter_key redefines a helper of ${alpha}/common/mod.rs" \
  "FAIL: ${alpha}/copy.rs:15: fn fresh_cwd redefines a helper of ${alpha}/common/mod.rs" \
  "FAIL: ${alpha}/copy.rs:17: fn deescape redefines a helper of ${alpha}/common/mod.rs" \
  "FAIL: ${alpha}/copy.rs:21: type Pair redefines a helper of ${alpha}/common/mod.rs")"

check "clean tree" "${data}/clean"
want_status 0 "1 means a name of its own was reported: beta's char_key, when the crates' names \
are pooled; deescaped or Pairs, when a name matches as a prefix; method, when common's indented \
pub fn is covered; poll_frame, when a private use is read; headless.rs's char_key, when a file \
without mod common; is scanned; UsesTests' hidden or typeEx, when a private or member helper is \
covered; OtherTests' srgbColour, when the Swift targets are pooled; Helper.swift's functions, when \
a helper file is read as a test file; 2 an error"
no_fail_lines "every definition here is a name its file's harness does not provide"
want_line "shared_helpers_check: 7 shared helper name(s) clean" \
  "the names are alpha's char_key, enter_key, deescape, fresh_cwd and Pair, beta's beta_only and \
Kit's srgbColour; another count means a private, member or indented name, or an uppercase one a \
pub use re-exports, was taken, or a re-export, a pub type or a pub(crate) one was missed"
done_case

check "Rust copies of shared helpers" "${data}/rust-copies"
want_status 1 "0 means no redefinition of a common/mod.rs name is matched; 2 an error"
want_fail_lines "${rust_fails}" \
  "a missing char_key means no definition is matched; a missing enter_key, that only column-0 \
definitions are; a missing fresh_cwd, that pub(crate) async is not accepted before fn or that \
re-exports are not covered; a missing deescape, that < after the name is not accepted or that \
a multi-line pub use is not read; a missing Pair, that a pub type is not read or a type alias is \
not matched. The comment in uses.rs that names char_key is not a definition"
want_line "shared_helpers_check: 5 finding(s)" "the summary miscounts the redefinitions"
done_case

check "Swift copies of shared helpers" "${data}/swift-copies"
want_status 1 "0 means neither Swift rule fires; 2 an error"
want_fail_lines "$(printf '%s\n' \
  "FAIL: ${kit}/CopyTests.swift:3: file-scope func srgb in a test file; move it to a helper file" \
  "FAIL: ${kit}/CopyTests.swift:8: func srgbColour redefines a helper of ${kit}/Helper.swift")" \
  "line 3 is a file-scope function in a file with an XCTestCase, whatever its name, and line 8 a \
member that takes Helper.swift's srgbColour; a missing line 3 means the file-scope rule is gone, \
a missing line 8 that helper names are not matched in members"
want_line "shared_helpers_check: 2 finding(s)" "the summary miscounts the findings"
done_case

# Runfiles are symlinks, so a listing that keeps only regular files finds nothing under Bazel.
linked="${scratch}/linked"
(cd "${data}/rust-copies" && find -L . -type f) | while IFS= read -r f; do
  f="${f#./}"
  mkdir -p "${linked}/$(dirname "${f}")"
  ln -s "${data}/rust-copies/${f}" "${linked}/${f}"
done
check "symlinked tree" "${linked}"
want_status 1 "2 means the symlinks were not listed (find -type f without -L); 0 that they went \
unread"
want_fail_lines "${rust_fails}" \
  "a symlinked tree must be checked like a regular one, its paths relative to ROOT"
done_case

stage clean empty-common
: >"${scratch}/empty-common/${alpha}/common/mod.rs"
check "common/mod.rs that provides no name" "${scratch}/empty-common"
want_status 2 "0 means a harness the checker reads no name from, as from a broken pattern, \
passes vacuously"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the nameless common/mod.rs must be named on stderr"
done_case

stage clean no-common
rm "${scratch}/no-common/${alpha}/common/mod.rs" "${scratch}/no-common/crates/beta/tests/common/mod.rs"
check "no common/mod.rs" "${scratch}/no-common"
want_status 2 "0 means a tree with no Rust harness, as from a broken Bazel data list, passes \
vacuously; 1 that it was reported as a finding"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing harness must be explained on stderr"
done_case

stage clean no-swift
rm -r "${scratch}/no-swift/crates/wolf-macos"
check "no Swift test source" "${scratch}/no-swift"
want_status 2 "0 means a tree with no Swift test source, as from a broken Bazel data list, \
passes vacuously; 1 that it was reported as a finding"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing Swift sources must be explained on stderr"
want_line "ERROR: no *.swift file under ${scratch}/no-swift/crates/wolf-macos/Tests; is the Bazel \
data wiring broken?" "the no-Swift guard must name the cause itself, since the no-helper-name \
ERROR also fires on this tree; its absence means the guard is gone or its text changed"
done_case

check "too many arguments" "${data}/clean" extra
want_status 2 "0 means a second argument was silently ignored"
no_fail_lines "a usage error must not be reported as a finding"
want_error_line "the usage error must be explained on stderr"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "shared_helpers_check_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "shared_helpers_check_test: all ${cases} case(s) passed"
