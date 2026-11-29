#!/usr/bin/env bash
# Runs prettier_claude.sh in a scratch tree of formatted and misformatted Markdown, and asserts
# which files its prettier --check reaches: the gated .claude/ directories. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/prettier_claude.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
if ! command -v prettier >/dev/null 2>&1; then
  echo "FAIL: no prettier on PATH; prettier_claude.sh runs the host prettier, so run inside the" \
    "dev shell. PATH=${PATH}" >&2
  exit 1
fi

root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/prettier-claude.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

repo="${root}/repo"
formatted() {
  mkdir -p "$(dirname "${repo}/$1")"
  printf '# T\n\ntext\n' >"${repo}/$1"
}
misformatted() {
  mkdir -p "$(dirname "${repo}/$1")"
  printf '# T\ntext\n' >"${repo}/$1"
}

mkdir -p "${repo}/tools/lint"
cp "${script}" "${repo}/tools/lint/prettier_claude.sh"
chmod +x "${repo}/tools/lint/prettier_claude.sh"
# A config of its own, so no .prettierrc above the scratch root applies.
printf '{"proseWrap": "never"}\n' >"${repo}/.prettierrc"
printf '.claude/\n' >"${repo}/.prettierignore"
printf '/.claude/agents/ignored.md\n' >"${repo}/.gitignore"
for f in .claude/skills/regina/a.md .claude/skills/regina/agents/b.md .claude/agents/c.md \
    .claude/commands/d.md; do
  formatted "${f}"
done
outside=".claude/x.md .claude/skills/other/y.md .claude/agents/ignored.md README.md"
for f in ${outside}; do
  misformatted "${f}"
done

log="${root}/log.txt"
failures=0
fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}
dump() {
  echo "---- output of prettier_claude.sh ($1) ----" >&2
  cat "${log}" >&2
  echo "----" >&2
}

# The out-of-scope files' absence below proves nothing unless prettier flags them.
status=0
(cd "${repo}" && prettier --check --ignore-path /dev/null ${outside}) >"${log}" 2>&1 || status=$?
for f in ${outside}; do
  if [[ "${status}" -ne 1 ]] || ! grep -qxF "[warn] ${f}" "${log}"; then
    fail "fixture: prettier --check exited ${status} without naming ${f}, so a misformatted file" \
      "is not what this prettier flags and the scope assertions below would prove nothing"
    dump "fixture premise"
    exit 1
  fi
done

# From the scratch root, not the repository: the script must cd to its own checkout root.
run() {
  status=0
  (cd "${root}" && bash "${repo}/tools/lint/prettier_claude.sh") >"${log}" 2>&1 || status=$?
}

run
before=${failures}
if [[ "${status}" -ne 0 ]]; then
  fail "pass: prettier_claude.sh exited ${status}, want 0 over a clean scope"
fi
if grep -qxE '\[warn\] \.claude/(skills/other/y|x)\.md' "${log}"; then
  fail "pass: a [warn] names x.md or y.md, so the scope reached the rest of .claude/"
fi
if grep -qxF '[warn] .claude/agents/ignored.md' "${log}"; then
  fail "pass: a [warn] names ignored.md, so the ignore file the script passes is not .gitignore"
fi
if grep -qxF '[warn] README.md' "${log}"; then
  fail "pass: a [warn] names README.md, so the scope left .claude/"
fi
if [[ "${status}" -eq 2 ]] && grep -qF 'No files matching' "${log}"; then
  fail "pass: exit 2 with 'No files matching', so the script did not run from its checkout root"
fi
if grep -qE '^\[(warn|error)\]' "${log}"; then
  fail "pass: a [warn] or [error] line over a scope whose files are all formatted"
fi
if [[ "${failures}" -gt "${before}" ]]; then
  dump pass
fi

# misformatted_case NAME PATH: an in-scope misformatted file must fail the check by name.
misformatted_case() {
  misformatted "$2"
  run
  rm "${repo}/$2"
  before=${failures}
  if [[ "${status}" -ne 1 ]]; then
    fail "$1: prettier_claude.sh exited ${status}, want 1 for misformatted $2: 0 means its glob" \
      "is gone or an ignore file hid it, 2 that a glob matched nothing"
  fi
  if ! grep -qxF "[warn] $2" "${log}"; then
    fail "$1: no line '[warn] $2', so prettier did not check it"
  fi
  if [[ "${failures}" -gt "${before}" ]]; then
    dump "$1"
  fi
}

misformatted_case regina .claude/skills/regina/agents/bad.md
misformatted_case agents .claude/agents/bad.md
misformatted_case commands .claude/commands/bad.md

if [[ "${failures}" -gt 0 ]]; then
  echo "prettier_claude_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "prettier_claude_test: prettier_claude.sh checks exactly its .claude/ scope"
