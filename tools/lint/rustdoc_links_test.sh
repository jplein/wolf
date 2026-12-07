#!/usr/bin/env bash
# Runs rustdoc_links.sh over scratch crates: a broken link in a private item must fail the run,
# and links between a public and a private item must pass unwarned. Must run under /bin/bash 3.2.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/rustdoc_links.sh"

if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found" >&2
  exit 1
fi
if [[ ! -x "${script}" ]]; then
  echo "FAIL: ${script} is not executable (the rustdoc-links gate runs it by its path)" >&2
  exit 1
fi

base="$(mktemp -d "${TMPDIR:-/tmp}/rustdoc_links_test.XXXXXX")"
trap 'rm -rf "${base}"' EXIT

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

# check LABEL LIB_RS: runs the script over a fresh crate whose src/lib.rs holds LIB_RS.
check() {
  label="$1"
  before="${failures}"
  cases=$((cases + 1))
  local scratch="${base}/case${cases}"
  mkdir -p "${scratch}/src"
  printf '%s\n' '[package]' 'name = "scratch"' 'version = "0.1.0"' 'edition = "2021"' '' \
    '[workspace]' >"${scratch}/Cargo.toml"
  printf '%s' "$2" >"${scratch}/src/lib.rs"
  status=0
  output="$(CARGO_TARGET_DIR="${scratch}/target" "${script}" --offline \
    --manifest-path "${scratch}/Cargo.toml" 2>&1)" || status=$?
}

done_case() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- output of ${label} (exit ${status}) ----" >&2
    echo "${output}" >&2
    echo "----" >&2
  fi
}

check "broken link in a private item" 'pub fn public() {}

/// Links [`Missing`].
fn private() {}
'
if [[ "${status}" -eq 0 ]]; then
  fail "${label}: exit 0, want non-zero (private items are not documented, so their links" \
    "go unresolved, or broken intra-doc links only warn)"
fi
if ! grep -qF -e 'unresolved link to `Missing`' <<<"${output}"; then
  fail "${label}: no 'unresolved link to \`Missing\`' in the output (a non-zero exit without it" \
    "means the run failed for another reason, such as a crate that does not build)"
fi
done_case

check "links between a public and a private item" '/// Calls [`private`].
pub fn public() {
    private();
}

/// Called by [`public`].
fn private() {}
'
if [[ "${status}" -ne 0 ]]; then
  fail "${label}: exit ${status}, want 0 (a resolvable link fails the run: warnings are denied" \
    "beside broken links, or cargo doc cannot run here, which leaves the broken case unproven)"
fi
if grep -qF -e 'links to private item' <<<"${output}"; then
  fail "${label}: a private_intra_doc_links warning in the output (the script must allow the" \
    "lint, since with private items documented such a link resolves)"
fi
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "rustdoc_links_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "rustdoc_links_test: all ${cases} case(s) passed"
