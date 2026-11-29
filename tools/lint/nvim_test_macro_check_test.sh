#!/usr/bin/env bash
# Runs nvim_test_macro_check.sh over the fake checkouts in testdata/nvim_test_macro.
# Each case asserts the exit status and the exact FAIL: lines; must run under /bin/bash 3.2.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
checker="${here}/nvim_test_macro_check.sh"
data="${here}/testdata/nvim_test_macro"
core="crates/wolf-core"
ffi="crates/wolf-ffi"

if [[ ! -f "${checker}" ]]; then
  echo "FAIL: ${checker} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
for root in clean plain-rust-test macro-without-module other-crate; do
  for crate in "${core}" "${ffi}"; do
    if [[ ! -f "${data}/${root}/${crate}/BUILD.bazel.in" ]]; then
      echo "FAIL: ${data}/${root}/${crate} not found (under Bazel, glob testdata/nvim_test_macro)" >&2
      exit 1
    fi
  done
done

scratch="$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/nvim_test_macro_check_test.XXXXXX")"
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

# A BUILD.bazel under testdata would be a Bazel package, so each fixture keeps it as BUILD.bazel.in.
stage() {
  cp -RL "${data}/$1" "${scratch}/$2"
  mv "${scratch}/$2/${core}/BUILD.bazel.in" "${scratch}/$2/${core}/BUILD.bazel"
  mv "${scratch}/$2/${ffi}/BUILD.bazel.in" "${scratch}/$2/${ffi}/BUILD.bazel"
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

stage clean clean
check "clean tree" "${scratch}/clean"
want_status 0 "1 means a clean file was reported: wide.rs, when the name on a multi-line call's \
second line was not read; headless.rs, when mod common; was matched mid-line in its doc; \
suite/part.rs, when the listing descended below tests/; 2 an error"
no_fail_lines "live, wide and bridge are declared by wolf_nvim_test, headless by rust_test, and \
the load line names the macro without calling it"
want_line "nvim_test_macro_check: 3 real-Neovim test file(s) clean" \
  "a different count means headless.rs or suite/part.rs was counted, or a crate was skipped"
done_case

stage plain-rust-test plain-rust-test
check "real-Neovim file under a plain rust_test" "${scratch}/plain-rust-test"
want_status 1 "0 means a mod common; file with no wolf_nvim_test call passes, which is the \
silent skip on the Bazel host; 2 an error"
want_fail_lines "FAIL: ${ffi}/tests/bridge.rs: mod common; without wolf_nvim_test(name = \"bridge\") \
in ${ffi}/BUILD.bazel" \
  "bridge.rs must be reported against its own crate's BUILD.bazel, and wolf-core, unchanged from \
the clean tree, must report nothing"
want_line "nvim_test_macro_check: 1 finding(s)" "the summary miscounts the findings"
done_case

stage macro-without-module macro-without-module
check "wolf_nvim_test without mod common;" "${scratch}/macro-without-module"
want_status 1 "0 means a call whose file lacks mod common; passes, whether the file is headless \
or missing; 2 an error"
want_fail_lines "$(printf '%s\n' \
  "FAIL: ${core}/BUILD.bazel: wolf_nvim_test(name = \"gone\") without mod common; in \
${core}/tests/gone.rs" \
  "FAIL: ${core}/BUILD.bazel: wolf_nvim_test(name = \"headless\") without mod common; in \
${core}/tests/headless.rs")" \
  "gone has no file at all and headless.rs only quotes mod common; in its doc; both are reported, \
sorted by stem, and a mid-line match would drop headless"
want_line "nvim_test_macro_check: 2 finding(s)" "the summary miscounts the findings"
done_case

stage other-crate other-crate
check "call in the other crate's BUILD.bazel" "${scratch}/other-crate"
want_status 1 "0 means the macro names of both crates were pooled, so wolf-ffi's call excused \
wolf-core's file; 2 an error"
want_fail_lines "$(printf '%s\n' \
  "FAIL: ${core}/tests/shared.rs: mod common; without wolf_nvim_test(name = \"shared\") in \
${core}/BUILD.bazel" \
  "FAIL: ${ffi}/BUILD.bazel: wolf_nvim_test(name = \"shared\") without mod common; in \
${ffi}/tests/shared.rs")" \
  "each crate is compared with its own BUILD.bazel: wolf-core's file lacks its call and \
wolf-ffi's call lacks its file, reported wolf-core first"
want_line "nvim_test_macro_check: 2 finding(s)" "the summary miscounts the findings"
done_case

# Runfiles are symlinks, so a listing that keeps only regular files finds nothing under Bazel.
linked="${scratch}/linked"
(cd "${data}/plain-rust-test" && find -L . -type f) | while IFS= read -r f; do
  f="${f#./}"
  mkdir -p "${linked}/$(dirname "${f}")"
  ln -s "${data}/plain-rust-test/${f}" "${linked}/${f%.in}"
done
check "symlinked tree" "${linked}"
want_status 1 "2 means the symlinks were not listed (find -type f without -L); 0 that they went \
unread"
want_fail_lines "FAIL: ${ffi}/tests/bridge.rs: mod common; without wolf_nvim_test(name = \"bridge\") \
in ${ffi}/BUILD.bazel" \
  "a symlinked tree must be checked like a regular one, its paths relative to ROOT"
done_case

stage clean no-build
rm "${scratch}/no-build/${ffi}/BUILD.bazel"
check "no wolf-ffi BUILD.bazel" "${scratch}/no-build"
want_status 2 "1 means bridge.rs was reported against a missing file, 0 that wolf-ffi was \
skipped; either hides a broken Bazel data list"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the missing BUILD.bazel must be explained on stderr"
done_case

# The common/ directory stays, so only a listing that descends below tests/ finds a file.
stage clean no-test-file
rm "${scratch}/no-test-file/${core}/tests/"*.rs
check "no wolf-core test file" "${scratch}/no-test-file"
want_status 2 "1 means live and wide were reported against files the tree lacks, 0 that an \
empty test directory, as from a broken Bazel data list, passes vacuously"
no_fail_lines "an error must not be reported as a finding"
want_error_line "the empty test directory must be explained on stderr"
done_case

check "too many arguments" "${scratch}/clean" extra
want_status 2 "0 means a second argument was silently ignored"
no_fail_lines "a usage error must not be reported as a finding"
want_error_line "the usage error must be explained on stderr"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "nvim_test_macro_check_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "nvim_test_macro_check_test: all ${cases} case(s) passed"
