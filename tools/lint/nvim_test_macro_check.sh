#!/usr/bin/env bash
# Fails when a wolf-core or wolf-ffi tests/*.rs has mod common; but no wolf_nvim_test, or reverse.
# Usage: [ROOT]; exits 0 clean, 1 on findings, 2 on an error; runs under /bin/bash 3.2.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "$#" -gt 1 ]]; then
  echo "ERROR: usage: nvim_test_macro_check.sh [ROOT]" >&2
  exit 2
fi
root="${1:-${here}/../..}"
module='^[[:space:]]*(pub[[:space:]]+)?mod[[:space:]]+common[[:space:]]*;'

# macro_names BUILD: the first name = "<x>" of each column-0 wolf_nvim_test( call, one per line.
macro_names() {
  awk '
    /^wolf_nvim_test\(/ { incall = 1 }
    incall {
      if (match($0, /(^|[^[:alnum:]_])name[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        s = substr($0, RSTART, RLENGTH)
        sub(/^[^"]*"/, "", s)
        sub(/"$/, "", s)
        print s
        incall = 0
      } else if ($0 ~ /^\)/) {
        incall = 0
      }
    }
  ' "$1"
}

findings=0
nfiles=0
for crate in crates/wolf-core crates/wolf-ffi; do
  build="${crate}/BUILD.bazel"
  if [[ ! -f "${root}/${build}" || ! -r "${root}/${build}" ]]; then
    echo "ERROR: cannot read ${root}/${build}" >&2
    exit 2
  fi
  # Runfiles are symlinks, so -L: a plain -type f would list nothing under Bazel.
  rc=0
  files="$(cd "${root}" && find -L "${crate}/tests" -maxdepth 1 -type f -name '*.rs' | sort)" ||
    rc=$?
  if [[ "${rc}" -ne 0 ]]; then
    echo "ERROR: cannot list ${root}/${crate}/tests" >&2
    exit 2
  fi
  if [[ -z "${files}" ]]; then
    echo "ERROR: no *.rs file directly under ${root}/${crate}/tests; is the Bazel data wiring" \
      "broken?" >&2
    exit 2
  fi
  names="$(macro_names "${root}/${build}" | sort -u)"

  stems=""
  while IFS= read -r path; do
    if [[ -z "${path}" ]]; then
      continue
    fi
    rc=0
    grep -qE -e "${module}" -- "${root}/${path}" || rc=$?
    if [[ "${rc}" -gt 1 ]]; then
      echo "ERROR: grep failed on ${root}/${path}" >&2
      exit 2
    fi
    if [[ "${rc}" -ne 0 ]]; then
      continue
    fi
    nfiles=$((nfiles + 1))
    stem="$(basename "${path}" .rs)"
    stems="${stems}${stem}"$'\n'
    if ! grep -qxF -e "${stem}" <<<"${names}"; then
      echo "FAIL: ${path}: mod common; without wolf_nvim_test(name = \"${stem}\") in ${build}"
      findings=$((findings + 1))
    fi
  done <<<"${files}"

  if [[ -n "${names}" ]]; then
    while IFS= read -r name; do
      if ! grep -qxF -e "${name}" <<<"${stems}"; then
        echo "FAIL: ${build}: wolf_nvim_test(name = \"${name}\") without mod common; in" \
          "${crate}/tests/${name}.rs"
        findings=$((findings + 1))
      fi
    done <<<"${names}"
  fi
done

if [[ "${findings}" -gt 0 ]]; then
  echo "nvim_test_macro_check: ${findings} finding(s)"
  exit 1
fi
echo "nvim_test_macro_check: ${nfiles} real-Neovim test file(s) clean"
