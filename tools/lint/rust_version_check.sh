#!/usr/bin/env bash
# Fails when MODULE.bazel, flake.nix and the Cargo manifests name different Rust versions.
# bash 3.2 and BSD awk safe. The sources, and where in each the version is, are the check lines.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/../.."

status=0
ref=""
ref_file=""

fail() {
  echo "FAIL: $*"
  status=1
}

# Compares version $3 of file $1 with the first one found, or fails naming what $1 lacks, $2.
check() {
  if [[ -z "$3" ]]; then
    fail "$1: no $2"
  elif [[ -z "${ref}" ]]; then
    ref=$3
    ref_file=$1
  elif [[ "$3" != "${ref}" ]]; then
    fail "$1 names Rust $3, ${ref_file} names ${ref}"
  fi
}

# The lines of file $1 after the line $2, up to the next line that starts with $3.
block() {
  awk -v start="$2" -v stop="$3" \
    'on && index($0, stop) == 1 { on = 0 } on { print } $0 == start { on = 1 }' "$1"
}

# The one string of the `versions` list in MODULE.bazel's rust.toolchain call.
module_version() {
  block MODULE.bazel "rust.toolchain(" ")" | sed -n 's/^ *versions = \["\([^"]*\)"\],\{0,1\}$/\1/p'
}

# The `rust-version` of TOML file $1's table $2.
rust_version() {
  block "$1" "$2" "[" | sed -n 's/^rust-version = "\([^"]*\)"$/\1/p'
}

# The version of each rust-bin.stable."<version>" in flake.nix, and how many rust-bin.* there are.
pins="$(grep -o 'rust-bin\.stable\."[^"]*"' flake.nix | sed 's/^[^"]*"\([^"]*\)"$/\1/' || true)"
refs="$( (grep -o 'rust-bin\.' flake.nix || true) | wc -l | tr -d ' ')"

check MODULE.bazel 'versions = ["<version>"] in rust.toolchain' "$(module_version)"
if [[ "$(printf '%s' "${pins}" | grep -c '')" -ne "${refs}" ]]; then
  fail 'flake.nix: a rust-bin toolchain is not rust-bin.stable."<version>"'
fi
if [[ -z "${pins}" ]]; then
  check flake.nix 'rust-bin.stable."<version>" toolchain' ""
fi
for pin in ${pins}; do
  check flake.nix 'rust-bin.stable."<version>" toolchain' "${pin}"
done
check Cargo.toml "rust-version in [workspace.package]" \
  "$(rust_version Cargo.toml "[workspace.package]")"
check tools/doc-lint/Cargo.toml "rust-version in [package]" \
  "$(rust_version tools/doc-lint/Cargo.toml "[package]")"

if [[ "${status}" -ne 0 ]]; then
  exit 1
fi
echo "rust_version_check: MODULE.bazel, flake.nix and the Cargo manifests all name Rust ${ref}"
