#!/usr/bin/env bash
# Fails on .temporaryDirectory in the macOS tests and on a TEST_TMPDIR read outside its helpers.
# Usage: [ROOT]; exits 0 clean, 1 on findings, 2 on an error; runs under /bin/bash 3.2.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "$#" -gt 1 ]]; then
  echo "ERROR: usage: macos_test_tmpdir_check.sh [ROOT]" >&2
  exit 2
fi
root="${1:-${here}/../..}"
tests="crates/wolf-macos/Tests"
helpers="${tests}/WolfMacOSTests/LiveCore.swift
${tests}/WolfKeyMapTests/ScratchDirectory.swift"
use="use LiveCore.scratchDirectory() or scratchDirectory(_:)"

if [[ ! -d "${root}/${tests}" ]]; then
  echo "ERROR: no ${tests} directory under ${root}" >&2
  exit 2
fi

# Runfiles are symlinks, so -L: a plain -type f would list nothing under Bazel.
rc=0
listed="$(cd "${root}" && find -L "${tests}" -type f -name '*.swift' | sort)" || rc=$?
if [[ "${rc}" -ne 0 ]]; then
  echo "ERROR: cannot list ${root}/${tests}" >&2
  exit 2
fi
if [[ -z "${listed}" ]]; then
  echo "ERROR: no *.swift file under ${root}/${tests}; is the Bazel data wiring broken?" >&2
  exit 2
fi

# scan HELPER PATH: the FAIL: lines of PATH's code lines; HELPER is 1 to allow its TEST_TMPDIR read.
scan() {
  awk -v helper="$1" -v path="$2" -v use="${use}" '
    /^[[:space:]]*\/\// { next }
    /\.temporaryDirectory([^[:alnum:]_]|$)/ {
      printf "FAIL: %s:%d: .temporaryDirectory is denied on the worker; %s\n", path, FNR, use
    }
    /"TEST_TMPDIR"/ {
      if (helper == 1) reads++
      else printf "FAIL: %s:%d: \"TEST_TMPDIR\" read outside its helper; %s\n", path, FNR, use
    }
    END { if (helper == 1 && reads == 0) print "STALE" }
  ' "${root}/$2"
}

findings=0
nfiles=0
present=""
stale=""
while IFS= read -r path; do
  if [[ -z "${path}" ]]; then
    continue
  fi
  nfiles=$((nfiles + 1))
  helper=0
  if grep -qxF -e "${path}" <<<"${helpers}"; then
    helper=1
    present="${present}${path}"$'\n'
  fi
  rc=0
  out="$(scan "${helper}" "${path}")" || rc=$?
  if [[ "${rc}" -ne 0 ]]; then
    echo "ERROR: cannot scan ${root}/${path}" >&2
    exit 2
  fi
  if grep -qx 'STALE' <<<"${out}"; then
    stale="${stale}${path}"$'\n'
    out="$(grep -vx 'STALE' <<<"${out}" || true)"
  fi
  if [[ -n "${out}" ]]; then
    printf '%s\n' "${out}"
    findings=$((findings + $(grep -c '' <<<"${out}")))
  fi
done <<<"${listed}"

while IFS= read -r helper; do
  if grep -qxF -e "${helper}" <<<"${stale}" || ! grep -qxF -e "${helper}" <<<"${present}"; then
    echo "FAIL: stale helper: ${helper} holds no \"TEST_TMPDIR\" read"
    findings=$((findings + 1))
  fi
done <<<"${helpers}"

if [[ "${findings}" -gt 0 ]]; then
  echo "macos_test_tmpdir_check: ${findings} finding(s)"
  exit 1
fi
echo "macos_test_tmpdir_check: ${nfiles} Swift file(s) clean"
