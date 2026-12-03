#!/usr/bin/env bash
# Prints gates.sh's doc-lint skip flags, one per line, when WOLF_GATES_DOCS_PENDING is 1.
set -euo pipefail

if [ "${WOLF_GATES_DOCS_PENDING:-}" = 1 ]; then
  printf '%s\n' --skip-doc-anchor --skip-readme-entry
fi
