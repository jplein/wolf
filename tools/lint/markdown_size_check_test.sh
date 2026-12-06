#!/usr/bin/env bash
# Runs markdown_size_check.sh in scratch repositories under lowered size limits, and asserts
# each case's exit status and exact finding line. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/markdown_size_check.sh"
for f in markdown_size_check.sh markdown_all.sh markdown_check.sh; do
  if [[ ! -f "${here}/${f}" ]]; then
    echo "FAIL: ${here}/${f} not found (under Bazel it must be in the sh_test data)" >&2
    exit 1
  fi
done
# gates.sh runs the check by its path, so without the exec bit the gate step cannot start.
if [[ ! -x "${script}" ]]; then
  echo "FAIL: ${script} is not executable, so gates.sh cannot run it by its path" >&2
  exit 1
fi
if ! command -v git >/dev/null 2>&1; then
  echo "FAIL: no git on PATH; markdown_size_check.sh compares with HEAD through host git." \
    "PATH=${PATH}" >&2
  exit 1
fi
if ! bash -c 'mapfile -t x </dev/null' 2>/dev/null; then
  echo "FAIL: markdown_all.sh needs bash 4 or later on PATH for mapfile; run inside the dev" \
    "shell. bash on PATH: $(command -v bash || echo none)" >&2
  exit 1
fi

unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/markdown-size.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

# A scratch HOME and XDG_CONFIG_HOME keep a user's global excludes file out of the listing.
export HOME="${root}/home"
export XDG_CONFIG_HOME="${root}/home/.config"
mkdir -p "${XDG_CONFIG_HOME}"
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME="markdown size check test"
export GIT_AUTHOR_EMAIL="markdown-size-check-test@example.invalid"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"
export GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"
# Below the checker's defaults, the README limit under the file limit: a check that hardcodes a
# default, or holds a README to the file limit, misses C1, C10 or C12.
export WOLF_MD_MAX_BYTES=1000
export WOLF_MD_MAX_README_BYTES=500

out="${root}/stdout.txt"
err="${root}/stderr.txt"
got="${root}/got.txt"
want="${root}/want.txt"
repo=""
label=""
status=0
failures=0
before=0

fail() {
  echo "FAIL: ${label}: $*" >&2
  failures=$((failures + 1))
}

# start LABEL: a fresh repository holding copies of the three scripts, nothing committed.
start() {
  label=$1
  before=${failures}
  repo="${root}/${label}"
  mkdir -p "${repo}/tools/lint"
  for f in markdown_size_check.sh markdown_all.sh markdown_check.sh; do
    cp "${here}/${f}" "${repo}/tools/lint/${f}"
    chmod +x "${repo}/tools/lint/${f}"
  done
  git init -q -b main "${repo}"
}

# put PATH N: writes exactly N bytes to PATH in the repository, creating its directory.
put() {
  mkdir -p "$(dirname "${repo}/$1")"
  head -c "$2" /dev/zero | tr '\0' a >"${repo}/$1"
}

commit() {
  git -C "${repo}" add -A
  git -C "${repo}" commit -q -m base
}

# start_with_readme LABEL: start, plus a small README.md that keeps the listing from being empty.
start_with_readme() {
  start "$1"
  printf '# scratch\n' >"${repo}/README.md"
}

# From the scratch root, not the repository: the check must cd to its own root.
run() {
  status=0
  (cd "${root}" && "${repo}/tools/lint/markdown_size_check.sh") >"${out}" 2>"${err}" || status=$?
}

# expect_status WANT WHY: WHY says what this case's change is and what a wrong status means.
expect_status() {
  local code=$1
  shift
  if [[ "${status}" -ne "${code}" ]]; then
    fail "exited ${status}, want ${code} (0 passes the change, 1 reports a finding, 2 stops on" \
      "an error before measuring): $*"
  fi
}

# expect_findings LINE WHY: the [big-*] lines on stdout are exactly LINE, or none when empty.
expect_findings() {
  local line=$1
  shift
  grep -F '[big-' "${out}" >"${got}" || true
  if [[ -n "${line}" ]]; then
    printf '%s\n' "${line}" >"${want}"
  else
    : >"${want}"
  fi
  if ! cmp -s "${want}" "${got}"; then
    fail "the [big-*] lines on stdout are not exactly the $(wc -l <"${want}" | tr -d ' ')" \
      "line(s) wanted: $*"
  fi
}

expect_no_stderr() {
  if [[ -s "${err}" ]]; then
    fail "wrote to stderr: a script or git erred on a case the check should measure quietly"
  fi
}

# expect_error LINE: stderr holds LINE whole, the error the check owes this case.
expect_error() {
  if ! grep -Fxq -- "$1" "${err}"; then
    fail "stderr lacks the line '$1': the check stopped on another error, or on none"
  fi
}

finish() {
  if [[ "${failures}" -gt "${before}" ]]; then
    echo "---- stdout of markdown_size_check.sh (${label}) ----" >&2
    cat "${out}" >&2
    echo "---- stderr ----" >&2
    cat "${err}" >&2
    echo "----" >&2
  fi
}

grew='doc.md: [big-file-grew] 1101 bytes, 1100 in HEAD: a file over the 1000-byte limit in HEAD'
grew="${grew} may shrink but not grow"
new='doc.md: [big-file-new] 1001 bytes, absent from HEAD: a new file may not exceed the'
new="${new} 1000-byte limit"
readme_grew='sub/README.md: [big-readme-grew] 601 bytes, 600 in HEAD: a file over the 500-byte'
readme_grew="${readme_grew} limit in HEAD may shrink but not grow"
readme_new='sub/README.md: [big-readme-new] 501 bytes, absent from HEAD: a new file may not'
readme_new="${readme_new} exceed the 500-byte limit"

start_with_readme C1-grows
put doc.md 1100
commit
put doc.md 1101
run
expect_status 1 "doc.md was 1100 bytes in HEAD, over the 1000-byte limit, and grew by one byte;" \
  "0 means the growth went unreported"
expect_findings "${grew}" "want the one [big-file-grew] line for doc.md, with both sizes and the" \
  "limit the checker reports"
expect_no_stderr
finish

start_with_readme C2-shrinks
put doc.md 1100
commit
put doc.md 1099
run
expect_status 0 "doc.md was 1100 bytes in HEAD and shrank to 1099, still over the limit, which" \
  "the rule allows; 1 means a shrink was reported"
expect_findings "" "a file that shrank must not be reported"
expect_no_stderr
finish

start_with_readme C3-unchanged
put doc.md 1100
commit
run
expect_status 0 "doc.md is 1100 bytes in HEAD and in the working tree; 1 means an unchanged file" \
  "over the limit was reported"
expect_findings "" "a file over the limit that did not grow must not be reported"
expect_no_stderr
finish

start_with_readme C4-new-staged
commit
put doc.md 1001
git -C "${repo}" add doc.md
if [[ "$(git -C "${repo}" ls-files --cached -- doc.md)" != "doc.md" ]]; then
  fail "fixture: doc.md is not in the index, so this case does not test a staged new file"
fi
run
expect_status 1 "doc.md is absent from HEAD and staged at 1001 bytes, one over the limit; 0" \
  "means a new file over the limit went unreported"
expect_findings "${new}" "want the one [big-file-new] line for doc.md"
expect_no_stderr
finish

start_with_readme C5-new-at-limit
commit
put doc.md 1000
git -C "${repo}" add doc.md
run
expect_status 0 "doc.md is absent from HEAD and staged at exactly the 1000-byte limit, which the" \
  "rule allows; 1 means the limit itself was treated as over it"
expect_findings "" "a new file at the limit must not be reported"
expect_no_stderr
finish

start_with_readme C6-crosses
put doc.md 1000
commit
put doc.md 1200
run
expect_status 0 "doc.md was at the 1000-byte limit in HEAD and grew to 1200, which the rule" \
  "allows and leaves to big-file; 1 means growth was judged by the current size, not HEAD's"
expect_findings "" "a file at or under the limit in HEAD may grow past it"
expect_no_stderr
finish

start_with_readme C7-new-untracked
commit
put doc.md 1001
if [[ "$(git -C "${repo}" ls-files --others --exclude-standard -- doc.md)" != "doc.md" ]]; then
  fail "fixture: doc.md is not listed as untracked, so this case does not test an untracked file"
fi
run
expect_status 1 "doc.md is untracked, never added, at 1001 bytes; 0 means the check did not" \
  "measure untracked files"
expect_findings "${new}" "want the one [big-file-new] line for the untracked doc.md"
expect_no_stderr
finish

start C8-no-head
printf '# scratch\n' >"${repo}/README.md"
git -C "${repo}" add README.md
run
expect_status 2 "the repository has no commit, so there is no HEAD to compare with; 0 or 1" \
  "means the check measured against a base that does not exist"
expect_findings "" "nothing may be measured without a HEAD"
expect_error "ERROR: HEAD does not resolve, and the check measures the working tree against it"
finish

start C9-nothing-listed
commit
run
expect_status 2 "the repository holds no Markdown file, so the listing is empty; 0 means an" \
  "empty scope passed silently, 1 that the check measured something not listed"
expect_findings "" "an empty listing has nothing to report"
expect_error "ERROR: markdown_all.sh --list printed no file"
finish

start_with_readme C10-readme-grows
put sub/README.md 600
commit
put sub/README.md 601
run
expect_status 1 "sub/README.md was 600 bytes in HEAD, over the 500-byte README limit but under" \
  "the 1000-byte file limit, and grew by one byte; 0 means a README's growth went unreported"
expect_findings "${readme_grew}" "want the one [big-readme-grew] line for sub/README.md, with the" \
  "README limit, and no [big-file-*] line, since it is under the file limit"
expect_no_stderr
finish

start_with_readme C11-readme-shrinks
put sub/README.md 600
commit
put sub/README.md 599
run
expect_status 0 "sub/README.md was 600 bytes in HEAD and shrank to 599, still over the 500-byte" \
  "README limit, which the rule allows; 1 means a README's shrink was reported"
expect_findings "" "a README that shrank must not be reported"
expect_no_stderr
finish

start_with_readme C12-readme-new
commit
put sub/README.md 501
if [[ "$(git -C "${repo}" ls-files --others --exclude-standard -- sub/README.md)" \
  != "sub/README.md" ]]; then
  fail "fixture: sub/README.md is not listed as untracked, so this case does not test a new README"
fi
run
expect_status 1 "sub/README.md is absent from HEAD and untracked at 501 bytes, one over the" \
  "500-byte README limit and under the 1000-byte file limit; 0 means a new README over its" \
  "limit went unreported"
expect_findings "${readme_new}" "want the one [big-readme-new] line for sub/README.md, with the" \
  "README limit, and no [big-file-*] line"
expect_no_stderr
finish

start_with_readme C13-guide-between
put sub/guide.md 600
commit
put sub/guide.md 700
run
expect_status 0 "sub/guide.md, not a README, was 600 bytes in HEAD and grew to 700, between the" \
  "500-byte README limit and the 1000-byte file limit; 1 means a file that is not a README" \
  "was held to the README limit"
expect_findings "" "a non-README file under the file limit must not be reported"
expect_no_stderr
finish

start C14-root-readme
put README.md 600
commit
put README.md 700
run
expect_status 0 "the root README.md was 600 bytes in HEAD and grew to 700, over the 500-byte" \
  "README limit and under the 1000-byte file limit; 1 means the root README, which big-readme" \
  "exempts, was held to the README limit"
expect_findings "" "the root README under the file limit must not be reported"
expect_no_stderr
finish

if [[ "${failures}" -gt 0 ]]; then
  echo "markdown_size_check_test: ${failures} failure(s)" >&2
  exit 1
fi
echo "markdown_size_check_test: every case passed"
