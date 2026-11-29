#!/usr/bin/env bash
# Fails on a banned leg-table header cell in a test source and on a falsifier record label.
# Usage: [ROOT]; exits 0 clean, 1 on findings, 2 on an error; runs under /bin/bash 3.2.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "$#" -gt 1 ]]; then
  echo "ERROR: usage: falsifier_text_check.sh [ROOT]" >&2
  exit 2
fi
root="${1:-${here}/../..}"

if [[ ! -d "${root}/crates" ]]; then
  echo "ERROR: no crates directory under ${root}" >&2
  exit 2
fi

# Runfiles are symlinks, so -L: a plain -type f would list nothing under Bazel.
rc=0
listed="$(cd "${root}" && find -L crates -mindepth 3 -type f -name '*.rs' | sort)" || rc=$?
if [[ "${rc}" -ne 0 ]]; then
  echo "ERROR: cannot list ${root}/crates" >&2
  exit 2
fi
# A string test, not a glob: APFS would resolve a literal tests component to Tests.
tests="$(grep -E '^crates/[^/]+/tests/' <<<"${listed}" || true)"
srcs="$(grep -E '^crates/[^/]+/src/' <<<"${listed}" || true)"
if [[ -z "${tests}" ]]; then
  echo "ERROR: no *.rs file under ${root}/crates/*/tests; is the Bazel data wiring broken?" >&2
  exit 2
fi
if [[ -z "${srcs}" ]]; then
  echo "ERROR: no *.rs file under ${root}/crates/*/src; is the Bazel data wiring broken?" >&2
  exit 2
fi

# scan HEADERS PATH: prints the FAIL: lines of one file; HEADERS is 1 to apply the header rule.
scan() {
  awk -v headers="$1" -v path="$2" '
    function trim(s) {
      sub(/^[[:space:]]+/, "", s)
      sub(/[[:space:]]+$/, "", s)
      return s
    }
    function row(s) {
      if (s !~ /^[[:space:]]*\/\/[\/!]?[[:space:]]*\|/) return ""
      sub(/^[[:space:]]*\/\/[\/!]?[[:space:]]*/, "", s)
      return s
    }
    function separator(s) {
      return s != "" && s ~ /^[|:[:space:]-]+$/ && s ~ /-/
    }
    function banned(c) {
      c = tolower(c)
      if (c ~ /^falsif/ || c ~ /^expected red/) return 1
      return c == "revert" || c == "edit" || c == "predicted red" || c == "measured red" ||
        c == "measured"
    }
    { line[NR] = $0 }
    END {
      for (n = 1; n <= NR; n++) {
        if (headers == 1 && n < NR) {
          r = row(line[n])
          if (r != "" && !separator(r) && separator(row(line[n + 1]))) {
            k = split(r, cells, "|")
            for (i = 1; i <= k; i++) {
              c = trim(cells[i])
              if (c != "" && banned(c)) {
                printf "FAIL: %s:%d: table header cell \"%s\"\n", path, n, c
              }
            }
          }
        }
        t = line[n]
        if (t ~ /FALSIFYING EDIT/ ||
            t ~ /(^|[^[:alnum:]_])Falsif(y|ier|iers|ying edits?):/ ||
            t ~ /(^|[^[:alnum:]_])PREDICTED:/ ||
            t ~ /(^|[^[:alnum:]_])RED:/ ||
            t ~ /Red-run revert/ ||
            t ~ /Measured red run/) {
          printf "FAIL: %s:%d: falsifier record: %s\n", path, n, trim(t)
        }
      }
    }
  ' "${root}/$2"
}

findings=0
nfiles=0
while IFS= read -r path; do
  nfiles=$((nfiles + 1))
  headers=0
  if grep -qE '^crates/[^/]+/tests/' <<<"${path}"; then
    headers=1
  fi
  rc=0
  out="$(scan "${headers}" "${path}")" || rc=$?
  if [[ "${rc}" -ne 0 ]]; then
    echo "ERROR: cannot scan ${root}/${path}" >&2
    exit 2
  fi
  if [[ -n "${out}" ]]; then
    printf '%s\n' "${out}"
    findings=$((findings + $(grep -c '' <<<"${out}")))
  fi
done <<<"$(printf '%s\n%s\n' "${tests}" "${srcs}" | grep -v '^$' | sort)"

if [[ "${findings}" -gt 0 ]]; then
  echo "falsifier_text_check: ${findings} finding(s)"
  exit 1
fi
echo "falsifier_text_check: ${nfiles} file(s) clean"
