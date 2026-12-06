#!/usr/bin/env bash
# Launcher template for the `fix_all` rule: rustfmt, `cargo clippy --fix`, then swift-format,
# in place. It is not hermetic: see tools/lint/README.md#how-each-target-works
set -euo pipefail

# --- Resolve the staged cargo from the runfiles tree -------------------------
RUNFILES_DIR="${RUNFILES_DIR:-}"
if [[ -z "${RUNFILES_DIR}" && -d "${0}.runfiles" ]]; then
  RUNFILES_DIR="${0}.runfiles"
fi

CARGO_SHORT_PATH="@@CARGO_SHORT_PATH@@"
CARGO=""
if [[ -n "${RUNFILES_DIR}" && -x "${RUNFILES_DIR}/_main/${CARGO_SHORT_PATH}" ]]; then
  CARGO="${RUNFILES_DIR}/_main/${CARGO_SHORT_PATH}"
elif [[ -n "${RUNFILES_DIR}" ]]; then
  CARGO="$(find "${RUNFILES_DIR}" -type f -name cargo -perm -u+x 2>/dev/null | head -n1 || true)"
fi

if [[ -z "${CARGO}" || ! -x "${CARGO}" ]]; then
  echo "ERROR: could not locate the staged cargo binary in the runfiles tree." >&2
  echo "       RUNFILES_DIR=${RUNFILES_DIR}" >&2
  exit 1
fi
CARGO_BIN_DIR="$(cd "$(dirname "${CARGO}")" && pwd)"
export PATH="${CARGO_BIN_DIR}:${PATH}"

if [[ -z "${BUILD_WORKSPACE_DIRECTORY:-}" ]]; then
  echo "ERROR: BUILD_WORKSPACE_DIRECTORY is unset; run this via 'bazel run'." >&2
  exit 1
fi
cd "${BUILD_WORKSPACE_DIRECTORY}"

# The rustfmt toolchain's binary, since the rust toolchain's links the wrong librustc_driver. With
# no `cargo fmt`, it runs on the files of the crates Bazel builds, never GTK wolf-gnome.
RUSTFMT_SHORT_PATH="@@RUSTFMT_SHORT_PATH@@"
RUSTFMT=""
if [[ -n "${RUNFILES_DIR}" && -x "${RUNFILES_DIR}/_main/${RUSTFMT_SHORT_PATH}" ]]; then
  RUSTFMT="${RUNFILES_DIR}/_main/${RUSTFMT_SHORT_PATH}"
elif [[ -n "${RUNFILES_DIR}" ]]; then
  RUSTFMT="$(find "${RUNFILES_DIR}" -type f -name rustfmt -perm -u+x 2>/dev/null | head -n1 || true)"
fi
if [[ -z "${RUSTFMT}" || ! -x "${RUSTFMT}" ]]; then
  echo "ERROR: could not locate the staged rustfmt binary in the runfiles tree." >&2
  exit 1
fi

echo "==> [1/3] rustfmt"
mapfile -t RS_FILES < <(find \
  "${BUILD_WORKSPACE_DIRECTORY}/crates/wolf-core" \
  "${BUILD_WORKSPACE_DIRECTORY}/crates/wolf-ffi" \
  "${BUILD_WORKSPACE_DIRECTORY}/crates/wolf-test-support" \
  "${BUILD_WORKSPACE_DIRECTORY}/crates/wolf-vt" \
  -type f -name '*.rs' 2>/dev/null | sort)
if [[ "${#RS_FILES[@]}" -gt 0 ]]; then
  "${RUSTFMT}" --edition 2021 "${RS_FILES[@]}"
fi

# wolf-vt's build.rs links lib/libghostty-vt.a from WOLF_GHOSTTY_VT_DIR, so the staged Bazel
# archive is given a scratch prefix of its own.
GHOSTTY_VT_ARCHIVE="${RUNFILES_DIR}/_main/@@GHOSTTY_VT_SHORT_PATH@@"
if [[ ! -f "${GHOSTTY_VT_ARCHIVE}" ]]; then
  echo "ERROR: could not locate the staged libghostty-vt archive in the runfiles tree." >&2
  echo "       RUNFILES_DIR=${RUNFILES_DIR}" >&2
  exit 1
fi
GHOSTTY_VT_ARCHIVE="$(cd "$(dirname "${GHOSTTY_VT_ARCHIVE}")" && pwd)/libghostty-vt.a"
GHOSTTY_VT_PREFIX="$(mktemp -d "${TMPDIR:-/tmp}/wolf-ghostty-vt.XXXXXX")"
trap 'rm -rf "${GHOSTTY_VT_PREFIX}"' EXIT
mkdir -p "${GHOSTTY_VT_PREFIX}/lib"
ln -s "${GHOSTTY_VT_ARCHIVE}" "${GHOSTTY_VT_PREFIX}/lib/libghostty-vt.a"
export WOLF_GHOSTTY_VT_DIR="${GHOSTTY_VT_PREFIX}"

echo "==> [2/3] clippy --fix (cargo clippy --fix)"
"${CARGO}" clippy --fix --allow-dirty --allow-staged -p wolf-core -p wolf-ffi

echo "==> [3/3] swift-format (:swift_format.fix over the wolf-macos sources and tests)"
SWIFT_FORMAT_FIX="${RUNFILES_DIR}/_main/@@SWIFT_FORMAT_FIX_SHORT_PATH@@"
if [[ ! -x "${SWIFT_FORMAT_FIX}" ]]; then
  echo "ERROR: could not locate the staged swift_format.fix in the runfiles tree." >&2
  echo "       RUNFILES_DIR=${RUNFILES_DIR}" >&2
  exit 1
fi
"${SWIFT_FORMAT_FIX}"

echo "All fixers completed."
