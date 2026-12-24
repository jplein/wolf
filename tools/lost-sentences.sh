#!/usr/bin/env bash
# Lists the sentences a change since BASE took from every Markdown file, and those it left in more
# files than before, through doc-lint's lost-sentences. See tools/README.md#the-sentence-check
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/.."

if [[ "$#" -lt 1 ]]; then
  echo "ERROR: usage: lost-sentences.sh BASE [PATH...]" >&2
  exit 2
fi
base=$1
shift
if ! git rev-parse --verify --quiet "${base}^{commit}" >/dev/null; then
  echo "ERROR: ${base} names no commit, so the change since it cannot be measured" >&2
  exit 2
fi

scratch="$(mktemp -d "${TMPDIR:-/tmp}/lost-sentences.XXXXXX")"
trap 'rm -rf "${scratch}"' EXIT
mkdir "${scratch}/before" "${scratch}/after"
# BASE's Markdown, then the checkout's that git knows of, tracked or untracked, but for any
# deleted from the worktree.
count="$(git ls-tree -r --name-only "${base}" | awk '/\.md$/ { n++ } END { print n + 0 }')"
if [[ "${count}" -gt 0 ]]; then
  git archive --format=tar "${base}" -- '*.md' | tar -xf - -C "${scratch}/before"
fi
git ls-files -z --cached --others --exclude-standard -- '*.md' |
  while IFS= read -r -d '' f; do
    if [[ -f "${f}" ]]; then
      printf '%s\0' "${f}"
    fi
  done >"${scratch}/list"
tar --null -T "${scratch}/list" -cf - | tar -xf - -C "${scratch}/after"

status=0
if [[ -n "${WOLF_DOC_LINT:-}" ]]; then
  "${WOLF_DOC_LINT}" lost-sentences "${scratch}/before" "${scratch}/after" "$@" || status=$?
elif [[ "$(uname -s)" == Darwin ]]; then
  # Built first, since `bazel run` exits 1 for a failed build too, which reads as a finding.
  if ! bazel build --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint; then
    echo "ERROR: //tools/doc-lint:doc_lint did not build" >&2
    exit 2
  fi
  bazel run --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint -- \
    lost-sentences "${scratch}/before" "${scratch}/after" "$@" || status=$?
else
  cargo run --locked --quiet --manifest-path tools/doc-lint/Cargo.toml -- \
    lost-sentences "${scratch}/before" "${scratch}/after" "$@" || status=$?
fi
case "${status}" in
  0 | 1 | 2) exit "${status}" ;;
  *)
    echo "ERROR: doc-lint lost-sentences exited ${status}" >&2
    exit 2
    ;;
esac
