#!/usr/bin/env bash
# The Linux scope of markdown_check.sh: every .md git knows of, but CLAUDE.md, fixtures and .claude/
# outside its gated scope. Needs host git. See tools/lint/README.md#what-markdown-checks
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
cd "${here}/../.."
mapfile -t listed < <(git ls-files --cached --others --exclude-standard -- "*.md" \
  ":!:CLAUDE.md" ":!:.claude/*" ":!:tools/lint/testdata/*" ":!:tools/doc-lint/tests/fixtures/*")
# The .claude/ scope, as tools/lint/prettier_claude.sh and doc-lint's repo_default() hold it.
mapfile -t -O "${#listed[@]}" listed < <(git ls-files --cached --others --exclude-standard -- \
  ".claude/skills/regina/*.md" ".claude/agents/*.md" ".claude/commands/*.md")
files=()
for f in "${listed[@]}"; do
  if [[ -e "${f}" ]]; then
    files+=("${f}")
  fi
done
# --list prints the scope, one path per line, for markdown_size_check.sh on both platforms.
if [[ "${1:-}" == "--list" ]]; then
  printf '%s\n' "${files[@]}"
  exit 0
fi
exec "${here}/markdown_check.sh" "${files[@]}"
