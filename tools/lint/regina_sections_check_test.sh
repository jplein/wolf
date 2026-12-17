#!/usr/bin/env bash
# Runs regina_sections_check.sh over scratch agent definitions, one mutation per run, and asserts
# the exit status and the FAIL: lines. bash 3.2 and BSD awk safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/regina_sections_check.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi

root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/regina-sections.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

repo="${root}/repo"
named="${root}/named"
agents="${repo}/.claude/skills/regina/agents"
all="architect coder test-writer technical-writer reviewer retrospective"

# The reviewer bullets the script holds across regina's reviewer and `.claude/agents/reviewer.md`.
reviewer_bullets() {
  local indent=$1
  printf '%s- A test that would pass with its feature removed. Removed.\n' "${indent}"
  printf '%s- Mocks where a real Neovim would work. Mocks.\n' "${indent}"
  printf '%s- Behavior and contracts asserted over details.\n' "${indent}"
  printf '%s- A Cargo dependency or feature change repins.\n' "${indent}"
  printf '%s- A new asset that a module includes.\n' "${indent}"
  printf '%s- The discriminant tables in the ABI.\n' "${indent}"
  printf '%s- Lint suppressions (allow) added speculatively.\n' "${indent}"
  printf '%s- Documentation is the source of truth, either way.\n' "${indent}"
}

# One paragraph per line, as prettier keeps them; only the listed sections are shared. The opening
# holds the shared paragraphs that lie outside every compared section.
definition() {
  local name=$1
  printf '# %s\n\nOpening of %s.\n\nBefore you read a plan, measure it.\n\n' "${name}" "${name}"
  case "${name}" in
    coder | test-writer | technical-writer)
      printf 'When the current plan carries a diff for you, apply it.\n\n'
      printf 'Apply it once, in your first turn on the plan, and not again.\n\n'
      ;;
  esac
  case "${name}" in
    technical-writer) printf 'The ban on counts, both copies.\n\n' ;;
    reviewer)
      printf '1. Coverage.\n\n'
      reviewer_bullets '   '
      printf '\n'
      ;;
  esac
  printf '## The project\n\nProject.\n\n'
  printf '## In a regina worker\n\n'
  case "${name}" in
    architect | reviewer) printf 'Read-only worker.\n\n' ;;
    *) printf 'Writing worker.\n\nBash tool.\n\n' ;;
  esac
  printf 'Quote a separator, zsh.\n\n'
  printf 'A colon after a bare name starts a history modifier, zsh.\n\n'
  printf "Regina's own documentation, route.\n\n"
  printf 'That walk relies on macOS, linux.\n\n'
  case "${name}" in
    coder | test-writer | technical-writer) printf '## The notes pass\n\nNotes.\n\n' ;;
  esac
  case "${name}" in
    coder | test-writer) printf '## The Linux worker\n\nLinux worker of %s.\n\n' "${name}" ;;
  esac
  printf '## Rules\n\n- Rule of %s.\n' "${name}"
}

fresh() {
  rm -rf "${repo}"
  mkdir -p "${agents}" "${repo}/tools/lint" "${repo}/.claude/agents"
  cp "${script}" "${repo}/tools/lint/regina_sections_check.sh"
  chmod +x "${repo}/tools/lint/regina_sections_check.sh"
  local name
  for name in ${all}; do
    definition "${name}" >"${agents}/${name}.md"
  done
  printf '# technical-writer\n\nOrchestrate writer.\n\nThe ban on counts, both copies.\n' \
    >"${repo}/.claude/agents/technical-writer.md"
  {
    printf '# reviewer\n\nOrchestrate reviewer.\n\n'
    reviewer_bullets ''
  } >"${repo}/.claude/agents/reviewer.md"
}

# edit OLD NEW NAME...: replaces the line OLD with NEW in each named definition. A NAME with a slash
# is a path under the scratch checkout, as the script resolves it.
edit() {
  local old=$1 new=$2 name file
  shift 2
  for name in "$@"; do
    case "${name}" in
      */*) file="${repo}/${name}" ;;
      *) file="${agents}/${name}.md" ;;
    esac
    if ! grep -qxF -- "${old}" "${file}"; then
      echo "FAIL: fixture: ${file} has no line '${old}' to mutate" >&2
      exit 1
    fi
    awk -v o="${old}" -v n="${new}" '$0 == o { print n; next } { print }' "${file}" >"${file}.new"
    mv "${file}.new" "${file}"
  done
}

# carries KIND TEXT FILE: whether the script's extractor KIND finds TEXT in FILE.
carries() {
  case "$1" in
    section) grep -qxF -- "$2" "$3" ;;
    *) awk -v p="$2" '{ sub(/^[ \t]+/, "") } index($0, p) == 1 { f = 1 } END { exit !f }' "$3" ;;
  esac
}

# drop KIND TEXT FILE: renames the heading TEXT, or deletes each line that opens the paragraph TEXT.
drop() {
  case "$1" in
    section) awk -v h="$2" '$0 == h { print "## Dropped"; next } { print }' "$3" >"$3.new" ;;
    *) awk -v p="$2" '{ l = $0; sub(/^[ \t]+/, "", l) } index(l, p) != 1' "$3" >"$3.new" ;;
  esac
  mv "$3.new" "$3"
}

log="${root}/log.txt"
fails="${root}/fails.txt"
hits="${root}/hits.txt"
status=0
failures=0
before=0
label=""

fail() {
  echo "FAIL: ${label}: $*" >&2
  failures=$((failures + 1))
}

# From the scratch root, not the repository: the script must find the definitions beside itself.
# Arguments pass to the script; a bare run checks the default root.
run() {
  status=0
  (cd "${root}" && bash "${repo}/tools/lint/regina_sections_check.sh" "$@") >"${log}" 2>&1 \
    || status=$?
  grep '^FAIL: ' "${log}" >"${fails}" || true
}

start() {
  label=$1
  before=${failures}
}

finish() {
  if [[ "${failures}" -gt "${before}" ]]; then
    echo "---- output of regina_sections_check.sh (${label}) ----" >&2
    cat "${log}" >&2
    echo "----" >&2
  fi
}

# expect_fail WHAT NAME: status 1, a FAIL: line holding WHAT quoted and NAME.md, and no FAIL: line
# about another section.
expect_fail() {
  local what="\"$1\"" name=$2 others
  if [[ "${status}" -ne 1 ]]; then
    fail "exited ${status}, want 1: the check does not compare ${what} across its definitions"
  fi
  grep -F "${what}" "${fails}" >"${hits}" || true
  if [[ -n "${name}" ]] && ! grep -qE " ${name}\.md( |$)" "${hits}"; then
    fail "no FAIL: line names ${what} and ${name}.md, so the changed copy went unreported"
  fi
  if [[ ! -s "${hits}" ]]; then
    fail "no FAIL: line names ${what}, so the changed copies went unreported"
  fi
  others="$(grep -cvF "${what}" "${fails}" || true)"
  if [[ "${others}" -gt 0 ]]; then
    fail "a FAIL: line names another section than ${what}, so a check compares copies that differ" \
      "by design, or the mutation leaked into another section"
  fi
}

start "T1 pass"
fresh
run
if [[ "${status}" -ne 0 ]]; then
  fail "exited ${status}, want 0: the fixture's unlisted sections and the two worker versions" \
    "differ by design, so a check compares sections that are not copies"
fi
if [[ -s "${fails}" ]]; then
  fail "a FAIL: line over definitions whose shared sections all match"
fi
finish

start "T2 project"
fresh
edit "Project." "Project, changed." retrospective
run
expect_fail "## The project" retrospective
finish

start "T3 read-only worker"
fresh
edit "Read-only worker." "Read-only worker, changed." reviewer
run
expect_fail "## In a regina worker" reviewer
finish

start "T4 writing worker"
fresh
edit "Writing worker." "Writing worker, changed." technical-writer
run
expect_fail "## In a regina worker" technical-writer
finish

start "T5 zsh"
fresh
edit "Quote a separator, zsh." "Quote a separator, bash." coder test-writer technical-writer \
  retrospective
run
expect_fail "Quote a separator," ""
finish

start "T6 route"
fresh
edit "Regina's own documentation, route." "Regina's own documentation, another route." \
  architect reviewer
run
expect_fail "Regina's own documentation," ""
finish

start "T7 Linux route"
fresh
edit "That walk relies on macOS, linux." "That walk relies on macOS, proc." coder test-writer \
  technical-writer retrospective
run
expect_fail "That walk relies on" ""
finish

start "T8 notes"
fresh
edit "Notes." "Notes, changed." test-writer
run
expect_fail "## The notes pass" test-writer
finish

start "T9 missing"
fresh
edit "## The notes pass" "## Notes" coder test-writer technical-writer
run
if [[ "${status}" -ne 1 ]]; then
  fail "exited ${status}, want 1: a definition that lost a shared section passes the check"
fi
for name in coder test-writer technical-writer; do
  if ! grep -qxF "FAIL: ${name}.md has no section \"## The notes pass\"" "${fails}"; then
    fail "no line 'FAIL: ${name}.md has no section \"## The notes pass\"': three empty copies" \
      "match one another, so only the emptiness check reports the loss"
  fi
done
finish

start "T10 plan paragraph dropped"
fresh
edit "Before you read a plan, measure it." "" coder
run
expect_fail "Before you read a plan," coder
want='FAIL: coder.md has no paragraph "Before you read a plan,"'
if ! grep -qxF "${want}" "${fails}"; then
  fail "no line '${want}': a definition that lost the paragraph goes unreported"
fi
finish

start "T11 count ban"
fresh
edit "The ban on counts, both copies." "The ban on counts, one copy." \
  .claude/agents/technical-writer.md
run
expect_fail "The ban on counts," .claude/agents/technical-writer
want='FAIL: paragraph "The ban on counts," in .claude/agents/technical-writer.md differs'
want="${want} from its copy in technical-writer.md"
if ! grep -qxF "${want}" "${fails}"; then
  fail "no line '${want}': the /orchestrate copy is not compared with regina's, or is reported" \
    "under another name"
fi
finish

start "T12 reviewer pair"
fresh
edit "- Mocks where a real Neovim would work. Mocks." \
  "- Mocks where a real Neovim would work. Stubs." .claude/agents/reviewer.md
run
expect_fail "- Mocks where a real Neovim would work." .claude/agents/reviewer
finish

# The named tree and the script's own tree differ, so the exit status tells which one was checked.
start "T13 root names a clean tree"
fresh
cp -R "${repo}" "${named}"
edit "Project." "Project, changed." retrospective
run "${named}"
if [[ "${status}" -ne 0 ]]; then
  fail "exited ${status}, want 0: the named tree is clean and only the script's own tree differs," \
    "so the check did not judge the tree its argument names alone"
fi
if [[ -s "${fails}" ]]; then
  fail "a FAIL: line over a named tree whose shared sections all match"
fi
rm -rf "${named}"
finish

start "T14 root names a changed tree"
fresh
edit "Project." "Project, changed." retrospective
cp -R "${repo}" "${named}"
fresh
run "${named}"
expect_fail "## The project" retrospective
rm -rf "${named}"
finish

start "T15 extra argument"
fresh
run "${repo}" extra
if [[ "${status}" -ne 2 ]]; then
  fail "exited ${status}, want 2: a second argument is not refused as a usage error"
fi
want="ERROR: usage: regina_sections_check.sh [ROOT]"
if ! grep -qxF "${want}" "${log}"; then
  fail "no line '${want}': the usage error does not say what the script takes"
fi
if [[ -s "${fails}" ]]; then
  fail "a FAIL: line: the script checked a tree despite the usage error"
fi
finish

start "T16 diff hand-off"
fresh
edit "When the current plan carries a diff for you, apply it." \
  "When the current plan carries a diff for you, retype it." technical-writer
run
expect_fail "When the current plan carries a diff for you," technical-writer
finish

start "T18 history modifier"
fresh
edit "A colon after a bare name starts a history modifier, zsh." \
  "A colon after a bare name starts a history modifier, bash." coder test-writer \
  technical-writer retrospective
run
expect_fail "A colon after a bare name starts a history modifier" ""
finish

start "T19 diff applied once"
fresh
edit "Apply it once, in your first turn on the plan, and not again." \
  "Apply it once, in your first turn on the plan, and again." technical-writer
run
expect_fail "Apply it once, in your first turn on the plan," technical-writer
finish

# T17 drops each check line's text, read from the script, from each definition here that carries it.
# A line that leaves out a member is caught only when the fixture gives that member the text too.
start "T17 check lines read"
lines="$(grep -c '^check ' "${script}" || true)"
readable="$(grep -cE '^check (section|paragraph) "[^"]+" ' "${script}" || true)"
if [[ "${lines}" -eq 0 ]]; then
  fail "no line of ${script} opens with 'check ', so this case drops nothing"
elif [[ "${readable}" -ne "${lines}" ]]; then
  fail "${readable} of the script's ${lines} check lines read as 'check KIND \"TEXT\" NAME...'"
fi
checks="${root}/checks.txt"
awk -F'"' '/^check / && !seen[$1 $2]++ { split($1, w, " "); print w[2]; print $2 }' "${script}" \
  >"${checks}"
while IFS= read -r kind <&3 && IFS= read -r what <&3; do
  fresh
  carriers=""
  for path in $(cd "${repo}" && find . -name '*.md' | sort); do
    if carries "${kind}" "${what}" "${repo}/${path#./}"; then
      carriers="${carriers} ${path#./}"
    fi
  done
  if [[ -z "${carriers}" ]]; then
    start "T17 ${kind} \"${what}\""
    fail "no definition here carries it, so this case drops it from none"
  fi
  for path in ${carriers}; do
    case "${repo}/${path}" in
      "${agents}"/*) name="${path##*/}" ;;
      *) name="${path}" ;;
    esac
    start "T17 ${kind} \"${what}\" dropped from ${name}"
    fresh
    drop "${kind}" "${what}" "${repo}/${path}"
    run
    want="FAIL: ${name} has no ${kind} \"${what}\""
    if ! grep -qxF -- "${want}" "${fails}"; then
      fail "no line '${want}': no check line holds the ${kind} in ${name}, which carries it"
    fi
    finish
  done
done 3<"${checks}"

if [[ "${failures}" -gt 0 ]]; then
  echo "regina_sections_check_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "regina_sections_check_test: every case passed"
