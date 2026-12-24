#!/usr/bin/env bash
# Exits 0 when each path changed since BASE is Markdown or differs from BASE's only in comments,
# 1 when one does not or none is code, 2 on an error. See notes/gates.sh.md#comment-only-changes
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/../.."

if [[ "$#" -ne 1 ]]; then
  echo "ERROR: comments_only.sh takes one argument, BASE, the commit to measure the change from" >&2
  exit 2
fi
base=$1
if ! git rev-parse --verify --quiet "${base}^{commit}" >/dev/null; then
  echo "ERROR: ${base} names no commit, so the change since it cannot be measured" >&2
  exit 2
fi

scratch="$(mktemp -d "${TMPDIR:-/tmp}/comments-only.XXXXXX")"
trap 'rm -rf "${scratch}"' EXIT

refuse() {
  echo "comments_only: $1 changed since ${base} and $2"
  exit 1
}

count=0
sources=()
# check PATH STATUS OLD_MODE NEW_MODE: every rule but the comparison, which waits for every path
# to pass these, so that a refusal costs no doc-lint build.
check() {
  count=$((count + 1))
  case "/$1" in
    */testdata/* | */fixtures/*) refuse "$1" "is under testdata/ or fixtures/" ;;
    *.md) return 0 ;;
  esac
  case "$2" in
    A | '?') refuse "$1" "is new" ;;
    D) refuse "$1" "is deleted" ;;
    M) [[ "$3" == "$4" ]] || refuse "$1" "changed its mode or type" ;;
    *) refuse "$1" "changed its mode or type" ;;
  esac
  case "/$1" in
    /tools/* | /gates.sh | */build.rs | */Package.swift | */BUILD | */BUILD.bazel | *.bzl | \
      */MODULE.bazel | */MODULE.bazel.lock | */WORKSPACE* | */Cargo.toml | */Cargo.lock | \
      */Cargo.Bazel.lock | *.nix | */flake.lock)
      refuse "$1" "is under tools/, is gates.sh or is a build file"
      ;;
    *.rs | *.swift) ;;
    *) refuse "$1" "is not Rust or Swift" ;;
  esac
  # A test or a step that this shortcut skips reads each of these as text, comments included.
  case "$1" in
    crates/wolf-core/src/nvim.rs | crates/wolf-ffi/src/* | crates/wolf-ffi/generated/* | \
      crates/wolf-gnome/src/overlays/picker.rs | crates/wolf-gnome/tests/*)
      refuse "$1" "is read as text by a test or a step that a change of comments alone skips"
      ;;
  esac
  sources+=("$1")
}

# Tracked paths that differ from BASE, as raw records with both modes, then untracked ones.
git diff -z --raw --no-renames "${base}" -- >"${scratch}/tracked"
while IFS= read -r -d '' meta && IFS= read -r -d '' path; do
  check "${path}" "${meta##* }" "${meta:1:6}" "${meta:8:6}"
done <"${scratch}/tracked"
git ls-files -z --others --exclude-standard >"${scratch}/untracked"
while IFS= read -r -d '' path; do
  check "${path}" '?' '' ''
done <"${scratch}/untracked"

if [[ "${#sources[@]}" -eq 0 ]]; then
  echo "comments_only: no Rust or Swift file changed since ${base}, so no comment was compared"
  exit 1
fi

# doc-lint as WOLF_DOC_LINT names it, else as this platform's doc-lint step builds it, built
# first on macOS, where `bazel run` exits 1 for a failed build as same-code does for a difference.
platform="$(uname -s)"
if [[ -z "${WOLF_DOC_LINT:-}" && "${platform}" == Darwin ]] &&
  ! bazel build --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint \
    >"${scratch}/out" 2>&1; then
  echo "ERROR: //tools/doc-lint:doc_lint did not build, so no code was compared" >&2
  cat "${scratch}/out" >&2
  exit 2
fi
doc_lint() {
  if [[ -n "${WOLF_DOC_LINT:-}" ]]; then
    "${WOLF_DOC_LINT}" "$@"
  elif [[ "${platform}" == Darwin ]]; then
    bazel run --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint -- "$@"
  else
    cargo run --locked --quiet --manifest-path tools/doc-lint/Cargo.toml -- "$@"
  fi
}

for path in "${sources[@]}"; do
  git show "${base}:${path}" >"${scratch}/old"
  status=0
  doc_lint same-code "${scratch}/old" "${PWD}/${path}" >"${scratch}/out" 2>&1 || status=$?
  case "${status}" in
    0) ;;
    1) refuse "${path}" "differs from it in more than its comments" ;;
    *)
      echo "ERROR: doc-lint same-code exited ${status} on ${path}" >&2
      cat "${scratch}/out" >&2
      exit 2
      ;;
  esac
done
echo "comments_only: every path changed since ${base} is Markdown or differs from it only in" \
  "comments, ${count} in all, ${#sources[@]} of them code"
