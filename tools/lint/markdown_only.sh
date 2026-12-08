#!/usr/bin/env bash
# Exits 0 when every path changed since the commit BASE is Markdown outside testdata/ and fixtures/,
# 1 when one is not, 2 on an error. See notes/gates.sh.md#markdown-only-changes
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/../.."

if [[ "$#" -ne 1 ]]; then
  echo "ERROR: markdown_only.sh takes one argument, BASE, the commit to measure the change from" >&2
  exit 2
fi
base=$1
if ! git rev-parse --verify --quiet "${base}^{commit}" >/dev/null; then
  echo "ERROR: ${base} names no commit, so the change since it cannot be measured" >&2
  exit 2
fi

list="$(mktemp "${TMPDIR:-/tmp}/markdown-only.XXXXXX")"
trap 'rm -f "${list}"' EXIT
# Tracked paths that differ from BASE, a renamed file's old path among them, then untracked ones.
git diff -z --no-renames --name-only "${base}" -- >"${list}"
git ls-files -z --others --exclude-standard >>"${list}"

count=0
while IFS= read -r -d '' f; do
  count=$((count + 1))
  case "/${f}" in
    */testdata/* | */fixtures/*) ;;
    *.md) continue ;;
  esac
  echo "markdown_only: ${f} changed since ${base} and is not Markdown outside testdata/ and fixtures/"
  exit 1
done <"${list}"
echo "markdown_only: every path changed since ${base} is Markdown, ${count} in all"
