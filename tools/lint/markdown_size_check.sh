#!/usr/bin/env bash
# Fails a Markdown file of markdown_all.sh's scope that grew while over markdown_check.sh's size
# limit in HEAD, or that HEAD lacks and is over it. See tools/lint/README.md#markdown_size_checksh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/../.."

if [[ "$#" -ne 0 ]]; then
  echo "ERROR: markdown_size_check.sh takes no arguments" >&2
  exit 2
fi
if ! git rev-parse --verify --quiet HEAD >/dev/null; then
  echo "ERROR: HEAD does not resolve, and the check measures the working tree against it" >&2
  exit 2
fi
max="$("${here}/markdown_check.sh" --max-bytes)"
if [[ ! "${max}" =~ ^[0-9]+$ ]]; then
  echo "ERROR: markdown_check.sh --max-bytes printed '${max}', not a byte count" >&2
  exit 2
fi
listing="$("${here}/markdown_all.sh" --list)"
if [[ -z "${listing}" ]]; then
  echo "ERROR: markdown_all.sh --list printed no file" >&2
  exit 2
fi

checked=0
findings=0
while IFS= read -r f; do
  checked=$((checked + 1))
  now=$(($(wc -c <"${f}")))
  if base=$(git cat-file -s "HEAD:${f}" 2>/dev/null); then
    if [[ "${base}" -gt "${max}" && "${now}" -gt "${base}" ]]; then
      echo "${f}: [big-file-grew] ${now} bytes, ${base} in HEAD:" \
        "a file over the ${max}-byte limit in HEAD may shrink but not grow"
      findings=$((findings + 1))
    fi
  elif [[ "${now}" -gt "${max}" ]]; then
    echo "${f}: [big-file-new] ${now} bytes, absent from HEAD:" \
      "a new file may not exceed the ${max}-byte limit"
    findings=$((findings + 1))
  fi
done <<<"${listing}"

if [[ "${findings}" -gt 0 ]]; then
  echo
  echo "${findings} finding(s)."
  exit 1
fi
echo "markdown_size_check: ${checked} file(s) against HEAD, limit ${max} bytes; no findings."
