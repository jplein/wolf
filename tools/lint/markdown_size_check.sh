#!/usr/bin/env bash
# Fails a Markdown file of markdown_all.sh's scope that grew while over a markdown_check.sh size
# limit in HEAD, or that HEAD lacks and is over it. See tools/lint/README.md#what-markdown-checks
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
readme_max="$("${here}/markdown_check.sh" --max-readme-bytes)"
if [[ ! "${readme_max}" =~ ^[0-9]+$ ]]; then
  echo "ERROR: markdown_check.sh --max-readme-bytes printed '${readme_max}', not a byte count" >&2
  exit 2
fi
listing="$("${here}/markdown_all.sh" --list)"
if [[ -z "${listing}" ]]; then
  echo "ERROR: markdown_all.sh --list printed no file" >&2
  exit 2
fi

checked=0
findings=0

# measure RULE LIMIT: a finding for f when it grew while over LIMIT in HEAD, or is new and over it.
measure() {
  local rule=$1 limit=$2
  if [[ -n "${base}" ]]; then
    if [[ "${base}" -gt "${limit}" && "${now}" -gt "${base}" ]]; then
      echo "${f}: [${rule}-grew] ${now} bytes, ${base} in HEAD:" \
        "a file over the ${limit}-byte limit in HEAD may shrink but not grow"
      findings=$((findings + 1))
    fi
  elif [[ "${now}" -gt "${limit}" ]]; then
    echo "${f}: [${rule}-new] ${now} bytes, absent from HEAD:" \
      "a new file may not exceed the ${limit}-byte limit"
    findings=$((findings + 1))
  fi
}

while IFS= read -r f; do
  checked=$((checked + 1))
  now=$(($(wc -c <"${f}")))
  base=$(git cat-file -s "HEAD:${f}" 2>/dev/null) || base=""
  measure big-file "${max}"
  # big-readme's set in markdown_check.sh: a README.md other than the root's.
  case "${f}" in
    */README.md) measure big-readme "${readme_max}" ;;
  esac
done <<<"${listing}"

if [[ "${findings}" -gt 0 ]]; then
  echo
  echo "${findings} finding(s)."
  exit 1
fi
echo "markdown_size_check: ${checked} file(s) against HEAD, limits ${max} bytes and" \
  "${readme_max} for a README; no findings."
