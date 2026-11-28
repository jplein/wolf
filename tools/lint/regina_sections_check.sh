#!/usr/bin/env bash
# Fails when two copies of a section shared by regina's agent definitions differ. bash 3.2 safe.
# The sections, and the definitions that share each, are the check lines at the bottom.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
agents="${here}/../../.claude/skills/regina/agents"
all="architect coder test-writer technical-writer reviewer retrospective"
status=0

# The section of file $1 headed by the line $2, up to the next `## ` heading.
section() {
  awk -v h="$2" '$0 == h { on = 1; print; next } /^## / { on = 0 } on' "$1"
}

# The line of file $1 that starts with $2: a paragraph, which prettier keeps on one line.
paragraph() {
  awk -v p="$2" 'index($0, p) == 1' "$1"
}

# Compares what the extractor $1 finds for $2 in each named definition with the first's copy.
check() {
  local kind=$1 what=$2 first="" ref="" name file got
  shift 2
  for name in "$@"; do
    file="${agents}/${name}.md"
    if [[ ! -f "${file}" ]]; then
      echo "FAIL: ${name}.md: no such definition in ${agents}"
      status=1
      continue
    fi
    got="$("${kind}" "${file}" "${what}")"
    if [[ -z "${got}" ]]; then
      echo "FAIL: ${name}.md has no ${kind} \"${what}\""
      status=1
    elif [[ -z "${first}" ]]; then
      first="${name}"
      ref="${got}"
    elif [[ "${got}" != "${ref}" ]]; then
      echo "FAIL: ${kind} \"${what}\" in ${name}.md differs from its copy in ${first}.md"
      status=1
    fi
  done
}

check section "## The project" ${all}
check section "## In a regina worker" architect reviewer
check section "## In a regina worker" coder test-writer technical-writer retrospective
check paragraph "Quote a separator," ${all}
check paragraph "Regina's own documentation," ${all}
check paragraph "That walk relies on" ${all}
check section "## The notes pass" coder test-writer technical-writer

if [[ "${status}" -ne 0 ]]; then
  exit 1
fi
echo "regina_sections_check: every copy of each shared section matches"
