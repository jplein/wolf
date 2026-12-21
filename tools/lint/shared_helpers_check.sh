#!/usr/bin/env bash
# Fails when a Rust or Swift test file defines again a helper its tests/common or helper file holds.
# Usage: [ROOT]; exits 0 clean, 1 on findings, 2 on an error; runs under /bin/bash 3.2.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "$#" -gt 1 ]]; then
  echo "ERROR: usage: shared_helpers_check.sh [ROOT]" >&2
  exit 2
fi
root="${1:-${here}/../..}"
module='^[[:space:]]*(pub[[:space:]]+)?mod[[:space:]]+common[[:space:]]*;'

if [[ ! -d "${root}/crates" ]]; then
  echo "ERROR: no crates directory under ${root}" >&2
  exit 2
fi

# Runfiles are symlinks, so -L: a plain -type f would list nothing under Bazel.
rc=0
listed="$(cd "${root}" && find -L crates -mindepth 3 -type f \( -name '*.rs' -o -name '*.swift' \) |
  sort)" || rc=$?
if [[ "${rc}" -ne 0 ]]; then
  echo "ERROR: cannot list ${root}/crates" >&2
  exit 2
fi
# String tests, not globs: APFS would resolve a literal Tests component to tests and back.
commons="$(grep -E '^crates/[^/]+/tests/common/mod\.rs$' <<<"${listed}" || true)"
swift="$(grep -E '^crates/wolf-macos/Tests/[^/]+/.*\.swift$' <<<"${listed}" || true)"
if [[ -z "${commons}" ]]; then
  echo "ERROR: no crates/*/tests/common/mod.rs under ${root}; is the Bazel data wiring broken?" >&2
  exit 2
fi
if [[ -z "${swift}" ]]; then
  echo "ERROR: no *.swift file under ${root}/crates/wolf-macos/Tests; is the Bazel data wiring" \
    "broken?" >&2
  exit 2
fi

# rust_names COMMON: each column-0 pub fn and pub type name, and each lowercase name a pub use
# re-exports.
rust_names() {
  awk '
    function trim(s) {
      sub(/^[[:space:]]+/, "", s)
      sub(/[[:space:]]+$/, "", s)
      return s
    }
    function reexports(s,   k, parts, i, p) {
      sub(/^pub(\([a-z]+\))?[[:space:]]+use[[:space:]]+/, "", s)
      sub(/;.*/, "", s)
      gsub(/[{}]/, ",", s)
      k = split(s, parts, ",")
      for (i = 1; i <= k; i++) {
        p = trim(parts[i])
        if (match(p, /[[:space:]]as[[:space:]]+[A-Za-z_][A-Za-z0-9_]*$/)) {
          p = substr(p, RSTART)
          sub(/^[[:space:]]as[[:space:]]+/, "", p)
        } else {
          sub(/.*::/, "", p)
        }
        if (p ~ /^[a-z_][A-Za-z0-9_]*$/ && p != "self" && p != "_") print p
      }
    }
    inuse {
      buf = buf " " $0
      if ($0 ~ /;/) {
        reexports(buf)
        inuse = 0
      }
      next
    }
    /^pub(\([a-z]+\))?[[:space:]]+use[[:space:]]/ {
      buf = $0
      if ($0 ~ /;/) reexports(buf)
      else inuse = 1
      next
    }
    match($0, /^pub(\([a-z]+\))?[[:space:]]+((async|const|unsafe)[[:space:]]+)*fn[[:space:]]+[A-Za-z_][A-Za-z0-9_]*/) {
      s = substr($0, RSTART, RLENGTH)
      sub(/.*fn[[:space:]]+/, "", s)
      print s
    }
    match($0, /^pub(\([a-z]+\))?[[:space:]]+type[[:space:]]+[A-Za-z_][A-Za-z0-9_]*/) {
      s = substr($0, RSTART, RLENGTH)
      sub(/.*type[[:space:]]+/, "", s)
      print s
    }
  ' "$1"
}

# rust_scan NAMES COMMON PATH: the FAIL: lines for PATH's definitions of a name in NAMES.
rust_scan() {
  awk -v names="$1" -v common="$2" -v path="$3" '
    BEGIN {
      k = split(names, a, " ")
      for (i = 1; i <= k; i++) want[a[i]] = 1
    }
    match($0, /^[[:space:]]*((pub(\([a-z]+\))?|async|const|unsafe)[[:space:]]+)*fn[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*[<(]/) {
      s = substr($0, RSTART, RLENGTH)
      sub(/[[:space:]]*[<(]$/, "", s)
      sub(/.*fn[[:space:]]+/, "", s)
      if (s in want) printf "FAIL: %s:%d: fn %s redefines a helper of %s\n", path, FNR, s, common
    }
    match($0, /^[[:space:]]*(pub(\([a-z]+\))?[[:space:]]+)?type[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*[<=]/) {
      s = substr($0, RSTART, RLENGTH)
      sub(/[[:space:]]*[<=]$/, "", s)
      sub(/.*type[[:space:]]+/, "", s)
      if (s in want) printf "FAIL: %s:%d: type %s redefines a helper of %s\n", path, FNR, s, common
    }
  ' "${root}/$3"
}

# swift_scan FILE...: run from ROOT over one target's files, in path order. Prints "names <k>",
# then the FAIL: lines; a file with no XCTestCase subclass is a helper file.
swift_scan() {
  awk '
    function filescope(t) {
      return match(t, /^((@[A-Za-z]+|public|internal|nonisolated|private|fileprivate)[[:space:]]+)*func[[:space:]]+[A-Za-z_][A-Za-z0-9_]*/)
    }
    FNR == 1 { nf++; file[nf] = FILENAME }
    {
      text[nf, FNR] = $0
      lines[nf] = FNR
      if ($0 ~ /:[[:space:]]*XCTestCase([^[:alnum:]_]|$)/) test[nf] = 1
    }
    END {
      count = 0
      for (f = 1; f <= nf; f++) {
        if (f in test) continue
        for (n = 1; n <= lines[f]; n++) {
          if (!filescope(text[f, n])) continue
          s = substr(text[f, n], RSTART, RLENGTH)
          mods = s
          sub(/func[[:space:]]+[A-Za-z_][A-Za-z0-9_]*$/, "", mods)
          if (mods ~ /(^|[[:space:]])(private|fileprivate)[[:space:]]/) continue
          sub(/.*func[[:space:]]+/, "", s)
          if (!(s in helper)) {
            helper[s] = file[f]
            count++
          }
        }
      }
      print "names " count
      for (f = 1; f <= nf; f++) {
        if (!(f in test)) continue
        for (n = 1; n <= lines[f]; n++) {
          t = text[f, n]
          if (filescope(t)) {
            s = substr(t, RSTART, RLENGTH)
            sub(/.*func[[:space:]]+/, "", s)
            printf "FAIL: %s:%d: file-scope func %s in a test file; move it to a helper file\n",
              file[f], n, s
            continue
          }
          if (t ~ /^[[:space:]]*\/\//) continue
          if (match(t, /(^|[^[:alnum:]_])func[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*[<(]/)) {
            s = substr(t, RSTART, RLENGTH)
            sub(/[[:space:]]*[<(]$/, "", s)
            sub(/.*func[[:space:]]+/, "", s)
            if (s in helper) {
              printf "FAIL: %s:%d: func %s redefines a helper of %s\n", file[f], n, s, helper[s]
            }
          }
        }
      }
    }
  ' "$@"
}

findings=0
nnames=0
out=""

# add_out TEXT: prints TEXT's FAIL: lines and counts them.
add_out() {
  if [[ -n "$1" ]]; then
    printf '%s\n' "$1"
    findings=$((findings + $(grep -c '' <<<"$1")))
  fi
}

while IFS= read -r common; do
  if [[ -z "${common}" ]]; then
    continue
  fi
  crate="${common%/tests/common/mod.rs}"
  rc=0
  names="$(rust_names "${root}/${common}" | sort -u)" || rc=$?
  if [[ "${rc}" -ne 0 ]]; then
    echo "ERROR: cannot read ${root}/${common}" >&2
    exit 2
  fi
  if [[ -z "${names}" ]]; then
    echo "ERROR: ${common} yields no pub fn, pub type or pub use name; is the pattern broken?" >&2
    exit 2
  fi
  nnames=$((nnames + $(grep -c '' <<<"${names}")))
  names="$(tr '\n' ' ' <<<"${names}")"
  while IFS= read -r path; do
    case "${path}" in
      "${crate}/tests/common/"*) continue ;;
      "${crate}/tests/"*.rs) ;;
      *) continue ;;
    esac
    rc=0
    grep -qE -e "${module}" -- "${root}/${path}" || rc=$?
    if [[ "${rc}" -gt 1 ]]; then
      echo "ERROR: grep failed on ${root}/${path}" >&2
      exit 2
    fi
    if [[ "${rc}" -ne 0 ]]; then
      continue
    fi
    rc=0
    out="$(rust_scan "${names}" "${common}" "${path}")" || rc=$?
    if [[ "${rc}" -ne 0 ]]; then
      echo "ERROR: cannot scan ${root}/${path}" >&2
      exit 2
    fi
    add_out "${out}"
  done <<<"${listed}"
done <<<"${commons}"

targets="$(sed -E 's|^(crates/wolf-macos/Tests/[^/]+)/.*|\1|' <<<"${swift}" | sort -u)"
swift_names=0
while IFS= read -r target; do
  if [[ -z "${target}" ]]; then
    continue
  fi
  files=()
  while IFS= read -r path; do
    case "${path}" in
      "${target}/"*) files+=("${path}") ;;
    esac
  done <<<"${swift}"
  rc=0
  out="$(cd "${root}" && swift_scan "${files[@]}")" || rc=$?
  if [[ "${rc}" -ne 0 ]]; then
    echo "ERROR: cannot scan ${root}/${target}" >&2
    exit 2
  fi
  count="$(head -n 1 <<<"${out}")"
  swift_names=$((swift_names + ${count#names }))
  add_out "$(tail -n +2 <<<"${out}")"
done <<<"${targets}"
if [[ "${swift_names}" -eq 0 ]]; then
  echo "ERROR: no Swift helper function read under ${root}/crates/wolf-macos/Tests; is the" \
    "pattern broken?" >&2
  exit 2
fi
nnames=$((nnames + swift_names))

if [[ "${findings}" -gt 0 ]]; then
  echo "shared_helpers_check: ${findings} finding(s)"
  exit 1
fi
echo "shared_helpers_check: ${nnames} shared helper name(s) clean"
