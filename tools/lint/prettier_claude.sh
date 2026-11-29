#!/usr/bin/env bash
# Prettier over the gated .claude/ Markdown, which .prettierignore keeps out of the tree-wide step.
# markdown_all.sh, the root BUILD.bazel's markdown_srcs and doc-lint's repo_default() share it.
set -euo pipefail

cd "$(dirname "$0")/../.."
exec prettier --check --ignore-path .gitignore \
  ".claude/skills/regina/**/*.md" \
  ".claude/agents/**/*.md" \
  ".claude/commands/**/*.md"
