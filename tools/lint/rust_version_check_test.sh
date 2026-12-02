#!/usr/bin/env bash
# Runs rust_version_check.sh over a scratch checkout, one edited source per case, and asserts the
# exit status and the exact FAIL: lines. bash 3.2 and BSD awk safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/rust_version_check.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi

root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/rust-version.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

repo="${root}/repo"
ok="rust_version_check: MODULE.bazel, flake.nix and the Cargo manifests all name Rust 1.96.1"
flake_line='    rustToolchain = pkgs.rust-bin.stable."1.96.1".default.override {'

# Each fixture holds a decoy version, 9.9.9, outside the call or table the check must read.
fresh() {
  rm -rf "${repo}"
  mkdir -p "${repo}/tools/lint" "${repo}/tools/doc-lint"
  cp "${script}" "${repo}/tools/lint/rust_version_check.sh"
  chmod +x "${repo}/tools/lint/rust_version_check.sh"
  cat >"${repo}/MODULE.bazel" <<'EOF'
module(name = "fixture")

rust = use_extension("@rules_rust//rust:extensions.bzl", "rust")
rust.toolchain(
    edition = "2021",
    rustfmt_version = "nightly/2026-05-28",
    versions = ["1.96.1"],
)

other = use_extension("//other:extensions.bzl", "other")
other.toolchain(
    versions = ["9.9.9"],
)
EOF
  cat >"${repo}/flake.nix" <<'EOF'
{
  outputs = { nixpkgs, rust-overlay, ... }: {
    rustToolchain = pkgs.rust-bin.stable."1.96.1".default.override {
      extensions = [ "rust-src" ];
    };
    analyzer = pkgs.rust-analyzer;
  };
}
EOF
  cat >"${repo}/Cargo.toml" <<'EOF'
[workspace]
resolver = "3"
members = [
    "crates/a",
]

[workspace.package]
edition = "2021"
rust-version = "1.96.1"

[workspace.metadata.decoy]
rust-version = "9.9.9"
EOF
  cat >"${repo}/tools/doc-lint/Cargo.toml" <<'EOF'
[package]
name = "doc-lint"
edition = "2021"
rust-version = "1.96.1"

[package.metadata.decoy]
rust-version = "9.9.9"

[workspace]
EOF
}

# edit FILE OLD NEW: replaces the line OLD of repo/FILE with NEW.
edit() {
  local file="${repo}/$1" old=$2 new=$3
  if ! grep -qxF -- "${old}" "${file}"; then
    echo "FAIL: fixture: $1 has no line '${old}' to edit" >&2
    exit 1
  fi
  awk -v o="${old}" -v n="${new}" '$0 == o { print n; next } { print }' "${file}" >"${file}.new"
  mv "${file}.new" "${file}"
}

log="${root}/log.txt"
fails="${root}/fails.txt"
status=0
failures=0
before=0
label=""

fail() {
  echo "FAIL: ${label}: $*" >&2
  failures=$((failures + 1))
}

# From the scratch root, not repo/: the script must read the checkout beside it, not the cwd.
run() {
  status=0
  (cd "${root}" && bash "${repo}/tools/lint/rust_version_check.sh") >"${log}" 2>&1 || status=$?
  grep '^FAIL: ' "${log}" >"${fails}" || true
}

start() {
  label=$1
  before=${failures}
}

finish() {
  if [[ "${failures}" -gt "${before}" ]]; then
    echo "---- output of rust_version_check.sh (${label}) ----" >&2
    cat "${log}" >&2
    echo "----" >&2
  fi
}

# expect_fails WHY LINE...: status 1 and FAIL: lines that are exactly LINE..., in order. WHY says
# what an exit 0 would mean.
expect_fails() {
  local why=$1 want got
  shift
  if [[ "${status}" -ne 1 ]]; then
    fail "exited ${status}, want 1: ${why}"
  fi
  want="$(printf '%s\n' "$@")"
  got="$(cat "${fails}")"
  if [[ "${got}" != "${want}" ]]; then
    fail "the FAIL: lines differ from the ones below. A line missing means a comparison was" \
      "skipped, an extra one that a decoy or an agreeing source was reported, and another order" \
      "or reference that MODULE.bazel is not read first:"
    printf '  want: %s\n' "$@" >&2
  fi
}

start "R1 pass"
fresh
run
if [[ "${status}" -ne 0 ]]; then
  fail "exited ${status}, want 0 over agreeing sources: the check reads a decoy 9.9.9 outside" \
    "rust.toolchain or the rust-version tables, reads the cwd instead of its own checkout, or" \
    "misparses a source"
fi
if [[ -s "${fails}" ]]; then
  fail "a FAIL: line over sources that all name 1.96.1"
fi
if ! grep -qxF -- "${ok}" "${log}"; then
  fail "no line '${ok}': the check does not report the version it found everywhere"
fi
finish

start "R2 MODULE.bazel differs"
fresh
edit MODULE.bazel '    versions = ["1.96.1"],' '    versions = ["1.85.0"],'
run
expect_fails "MODULE.bazel's rust.toolchain version is not compared with the others" \
  "FAIL: flake.nix names Rust 1.96.1, MODULE.bazel names 1.85.0" \
  "FAIL: Cargo.toml names Rust 1.96.1, MODULE.bazel names 1.85.0" \
  "FAIL: tools/doc-lint/Cargo.toml names Rust 1.96.1, MODULE.bazel names 1.85.0"
finish

start "R3 flake differs"
fresh
edit flake.nix "${flake_line}" \
  '    rustToolchain = pkgs.rust-bin.stable."1.96.0".default.override {'
run
expect_fails "flake.nix's rust-bin.stable version is not compared with MODULE.bazel's" \
  "FAIL: flake.nix names Rust 1.96.0, MODULE.bazel names 1.96.1"
finish

start "R4 Cargo.toml differs"
fresh
edit Cargo.toml 'rust-version = "1.96.1"' 'rust-version = "1.96.0"'
run
expect_fails "the workspace Cargo.toml's rust-version is not compared with MODULE.bazel's" \
  "FAIL: Cargo.toml names Rust 1.96.0, MODULE.bazel names 1.96.1"
finish

start "R5 doc-lint differs"
fresh
edit tools/doc-lint/Cargo.toml 'rust-version = "1.96.1"' 'rust-version = "1.85"'
run
expect_fails "tools/doc-lint/Cargo.toml's rust-version is not compared with MODULE.bazel's" \
  "FAIL: tools/doc-lint/Cargo.toml names Rust 1.85, MODULE.bazel names 1.96.1"
finish

start "R6 flake unpinned"
fresh
edit flake.nix "${flake_line}" \
  '    rustToolchain = pkgs.rust-bin.stable.latest.default.override {'
run
expect_fails "a flake whose toolchain is stable.latest passes, so its version can move unchecked" \
  'FAIL: flake.nix: a rust-bin toolchain is not rust-bin.stable."<version>"' \
  'FAIL: flake.nix: no rust-bin.stable."<version>" toolchain'
finish

start "R7 second, unpinned toolchain"
fresh
edit flake.nix '    analyzer = pkgs.rust-analyzer;' \
  '    analyzer = pkgs.rust-bin.stable.latest.rust-analyzer;'
run
expect_fails "a second rust-bin toolchain at stable.latest passes beside the pinned one" \
  'FAIL: flake.nix: a rust-bin toolchain is not rust-bin.stable."<version>"'
finish

start "R8 declaration missing"
fresh
edit Cargo.toml 'rust-version = "1.96.1"' 'license = "MIT"'
run
expect_fails "a Cargo.toml with no rust-version passes as if it agreed" \
  "FAIL: Cargo.toml: no rust-version in [workspace.package]"
finish

if [[ "${failures}" -gt 0 ]]; then
  echo "rust_version_check_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "rust_version_check_test: every case passed"
