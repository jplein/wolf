#!/usr/bin/env bash
# Fails when two copies of a section or paragraph shared by agent definitions differ. bash 3.2 safe.
# Usage: [ROOT]. What is shared, and by which definitions, is in the check lines at the bottom.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
if [[ "$#" -gt 1 ]]; then
  echo "ERROR: usage: regina_sections_check.sh [ROOT]" >&2
  exit 2
fi
root="${1:-${here}/../..}"
agents="${root}/.claude/skills/regina/agents"
all="architect coder test-writer technical-writer reviewer retrospective"
writer_pair="technical-writer .claude/agents/technical-writer.md"
reviewer_pair="reviewer .claude/agents/reviewer.md"
status=0

# The section of file $1 headed by the line $2, up to the next `## ` heading.
section() {
  awk -v h="$2" '$0 == h { on = 1; print; next } /^## / { on = 0 } on' "$1"
}

# The line of file $1 that starts with $2 once unindented: a paragraph or list item, which prettier
# keeps on one line. Unindented, since one copy of a list item can nest deeper than another.
paragraph() {
  awk -v p="$2" '{ sub(/^[ \t]+/, "") } index($0, p) == 1' "$1"
}

# Compares what the extractor $1 finds for $2 in each named file with the first's copy. A name
# with a slash is a path under the root, and any other names one of regina's definitions.
check() {
  local kind=$1 what=$2 first="" ref="" name file got
  shift 2
  for name in "$@"; do
    case "${name}" in
      */*) file="${root}/${name}" ;;
      *)
        file="${agents}/${name}.md"
        name="${name}.md"
        ;;
    esac
    if [[ ! -f "${file}" ]]; then
      echo "FAIL: ${name}: no such definition at ${file}"
      status=1
      continue
    fi
    got="$("${kind}" "${file}" "${what}")"
    if [[ -z "${got}" ]]; then
      echo "FAIL: ${name} has no ${kind} \"${what}\""
      status=1
    elif [[ -z "${first}" ]]; then
      first="${name}"
      ref="${got}"
    elif [[ "${got}" != "${ref}" ]]; then
      echo "FAIL: ${kind} \"${what}\" in ${name} differs from its copy in ${first}"
      status=1
    fi
  done
}

check section "## The project" ${all}
check section "## In a regina worker" architect reviewer
check section "## In a regina worker" coder test-writer technical-writer retrospective
check paragraph "Before you read a plan," ${all}
check paragraph "Quote a separator," ${all}
check paragraph "A colon after a bare name starts a history modifier" ${all}
check paragraph "Regina's own documentation," ${all}
check paragraph "That walk relies on" ${all}
check section "## The notes pass" coder test-writer technical-writer
check paragraph "When the current plan carries a diff for you," coder test-writer technical-writer
check paragraph "Apply it once, in your first turn on the plan," coder test-writer technical-writer
check paragraph "The ban on counts," ${writer_pair}
check paragraph "- A test that would pass with its feature removed." ${reviewer_pair}
check paragraph "- Mocks where a real Neovim would work." ${reviewer_pair}
check paragraph "- Behavior and contracts asserted" ${reviewer_pair}
check paragraph "- A Cargo dependency or feature change" ${reviewer_pair}
check paragraph "- A new asset that a module" ${reviewer_pair}
check paragraph "- The discriminant tables in" ${reviewer_pair}
check paragraph "- Lint suppressions (" ${reviewer_pair}
check paragraph "- Documentation is the source of truth," ${reviewer_pair}

if [[ "${status}" -ne 0 ]]; then
  exit 1
fi
echo "regina_sections_check: every copy of each shared section and paragraph matches"
