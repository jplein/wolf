#!/usr/bin/env bash
# Runs tools/lost-sentences.sh on a scratch repository with a stub doc-lint, and asserts the trees
# it builds, the arguments it passes and its exit statuses; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/../lost-sentences.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi

unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE WOLF_DOC_LINT STUB_STATUS
root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/lost-sentences.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

# The script's own scratch trees go under TMPDIR, which a Seatbelt worker denies outside its own.
export TMPDIR="${root}/tmp"
mkdir -p "${TMPDIR}"
export HOME="${root}/home"
mkdir -p "${HOME}"
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME="lost sentences test"
export GIT_AUTHOR_EMAIL="lost-sentences-test@example.invalid"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"
export GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

out="${root}/stdout.txt"
err="${root}/stderr.txt"
cap="${root}/cap"
stub="${root}/doc-lint"
checks=0
failures=0
label=""
before=0
status=0
why=""
repo=""
base=""

fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# The stub doc-lint: its arguments one per line in cap/args, its second and third, the trees,
# copied to cap/before and cap/after, and exit STUB_STATUS.
cat >"${stub}" <<EOF
#!/bin/sh
mkdir -p "${cap}"
printf '%s\n' "\$@" >"${cap}/args"
cp -R "\$2" "${cap}/before"
cp -R "\$3" "${cap}/after"
exit "\${STUB_STATUS:-0}"
EOF
chmod +x "${stub}"

# run LABEL CWD SCRIPT ARG...: SCRIPT, a path from CWD, with the stub as doc-lint and a fresh cap.
run() {
  label="$1"
  local cwd="$2" path="$3"
  shift 3
  before="${failures}"
  status=0
  rm -rf "${cap}"
  (cd "${cwd}" && WOLF_DOC_LINT="${stub}" exec "${path}" "$@") </dev/null >"${out}" \
    2>"${err}" || status=$?
}

done_run() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- ${label}: exit ${status} ----" >&2
    echo "-- stdout --" >&2
    cat "${out}" >&2
    echo "-- stderr --" >&2
    cat "${err}" >&2
    echo "-- stub arguments --" >&2
    cat "${cap}/args" >&2 || true
    echo "----" >&2
  fi
}

want_status() {
  checks=$((checks + 1))
  if [[ "${status}" -ne "$2" ]]; then
    fail "$1: exit status ${status}, want $2 ($3)"
  fi
}

want_err_line() {
  checks=$((checks + 1))
  if ! grep -qxF -e "$2" "${err}"; then
    fail "$1: no stderr line '$2' ($3)"
  fi
}

# want_files ID DIR WHY FILE...: DIR's regular files, root-relative and sorted, are exactly FILEs.
want_files() {
  local id="$1" dir="$2" why="$3" got want
  shift 3
  checks=$((checks + 1))
  if [[ ! -d "${dir}" ]]; then
    fail "${id}: no tree at ${dir}, so the stub was not called or got no tree (${why})"
    return
  fi
  got="$(cd "${dir}" && find . -type f | sed -e 's|^\./||' | sort | tr '\n' ' ')"
  want="$(if [[ "$#" -gt 0 ]]; then printf '%s\n' "$@"; fi | sort | tr '\n' ' ')"
  if [[ "${got}" != "${want}" ]]; then
    fail "${id}: ${dir} holds '${got}', want exactly '${want}' (${why})"
  fi
}

# want_args ID WHY ARG...: the stub's arguments after its first three are exactly ARGs.
want_args() {
  local id="$1" why="$2" got want
  shift 2
  checks=$((checks + 1))
  got="$(sed -e '1,3d' "${cap}/args" 2>/dev/null | tr '\n' ' ')"
  want="$(if [[ "$#" -gt 0 ]]; then printf '%s\n' "$@"; fi | tr '\n' ' ')"
  if [[ "${got}" != "${want}" ]]; then
    fail "${id}: the stub's arguments after the trees are '${got}', want '${want}' (${why})"
  fi
}

# new_repo NAME: an empty repository with the script under tools/; sets repo.
new_repo() {
  repo="${root}/$1"
  mkdir -p "${repo}/tools"
  git init -q "${repo}"
  cp "${script}" "${repo}/tools/lost-sentences.sh"
  chmod +x "${repo}/tools/lost-sentences.sh"
}

# ---- L1, L2: the trees and the arguments ----

new_repo l1
mkdir -p "${repo}/docs"
printf '# A\n\nBase sentence.\n' >"${repo}/docs/a.md"
printf '# Gone\n' >"${repo}/docs/gone.md"
printf '# A2\n' >"${repo}/docs/a2.md"
printf 'fn main() {}\n' >"${repo}/code.rs"
printf 'ignored.md\n' >"${repo}/.gitignore"
git -C "${repo}" add docs code.rs .gitignore
git -C "${repo}" commit -q -m base
base="$(git -C "${repo}" rev-parse HEAD)"
mkdir -p "${root}/l1-base"
for f in docs/a.md docs/gone.md docs/a2.md; do
  mkdir -p "$(dirname "${root}/l1-base/${f}")"
  cp "${repo}/${f}" "${root}/l1-base/${f}"
done
printf '# Later\n' >"${repo}/docs/later.md"
git -C "${repo}" add docs/later.md
git -C "${repo}" commit -q -m later
git -C "${repo}" rm -q docs/gone.md
rm "${repo}/docs/a2.md"
printf '# A\n\nEdited sentence.\n' >"${repo}/docs/a.md"
printf '# Untracked\n' >"${repo}/docs/untracked.md"
printf '# Ignored\n' >"${repo}/ignored.md"

for case_id in L1 L2; do
  if [[ "${case_id}" == L1 ]]; then
    run "L1 from the root" "${repo}" ./tools/lost-sentences.sh "${base}" docs README.md
  else
    run "L2 from docs/" "${repo}/docs" ../tools/lost-sentences.sh "${base}" docs README.md
  fi
  want_status "${case_id}" 0 "the stub exits 0, and the script passes its status through"
  checks=$((checks + 1))
  if [[ "$(head -n 1 "${cap}/args" 2>/dev/null)" != lost-sentences ]]; then
    fail "${case_id}: the stub's first argument is '$(head -n 1 "${cap}/args" 2>/dev/null)'," \
      "want lost-sentences: empty means doc-lint was never called"
  fi
  want_args "${case_id}" "the paths after BASE must reach doc-lint as its filter, in order" \
    docs README.md
  why="the before tree is every .md of BASE: a missing gone.md or a2.md means it was read from"
  why="${why} the checkout, a later.md that it was read from HEAD"
  want_files "${case_id} before" "${cap}/before" "${why}" docs/a.md docs/a2.md docs/gone.md
  for f in docs/a.md docs/a2.md docs/gone.md; do
    checks=$((checks + 1))
    if ! cmp -s "${cap}/before/${f}" "${root}/l1-base/${f}"; then
      fail "${case_id}: the before tree's ${f} differs from BASE's, so it is not BASE's Markdown"
    fi
  done
  why="the after tree is the checkout's .md that git knows of: gone.md or a2.md means a deleted"
  why="${why} file, ignored.md an ignored one, a missing untracked.md or later.md a file left out"
  want_files "${case_id} after" "${cap}/after" "${why}" docs/a.md docs/later.md docs/untracked.md
  checks=$((checks + 1))
  if ! cmp -s "${cap}/after/docs/a.md" "${repo}/docs/a.md"; then
    fail "${case_id}: the after tree's docs/a.md is not the worktree's, so the checkout's own" \
      "edit was not read"
  fi
  done_run
done

# ---- L3: exit statuses ----

for s in 0 1 2; do
  export STUB_STATUS="${s}"
  run "L3 stub exits ${s}" "${repo}" ./tools/lost-sentences.sh "${base}"
  want_status "L3 ${s}" "${s}" "doc-lint's 0, 1 and 2 must pass through unchanged"
  done_run
done
export STUB_STATUS=3
run "L3 stub exits 3" "${repo}" ./tools/lost-sentences.sh "${base}"
unset STUB_STATUS
want_status "L3 3" 2 "a status doc-lint never gives is an error, so 2; 3 means it passed through"
want_err_line "L3 3" "ERROR: doc-lint lost-sentences exited 3" "the error must name the status"
done_run

# ---- L4, L5: errors ----

run "L4 a base that names no commit" "${repo}" ./tools/lost-sentences.sh no-such-ref
want_status "L4" 2 "no-such-ref names no commit"
want_err_line "L4" "ERROR: no-such-ref names no commit, so the change since it cannot be measured" \
  "the error must name the base"
checks=$((checks + 1))
if [[ -e "${cap}/args" ]]; then
  fail "L4: the stub was called, so the script compared trees with no base to build one from"
fi
done_run

run "L5 no argument" "${repo}" ./tools/lost-sentences.sh
want_status "L5" 2 "BASE is required"
want_err_line "L5" "ERROR: usage: lost-sentences.sh BASE [PATH...]" "a usage error prints the usage"
done_run

# ---- L6: a base with no Markdown ----

new_repo l6
printf 'fn main() {}\n' >"${repo}/code.rs"
git -C "${repo}" add code.rs
git -C "${repo}" commit -q -m base
base="$(git -C "${repo}" rev-parse HEAD)"
printf '# New\n' >"${repo}/new.md"
run "L6 a base holding no .md" "${repo}" ./tools/lost-sentences.sh "${base}"
want_status "L6" 0 "a base with no Markdown is an empty before tree, not an error"
want_files "L6 before" "${cap}/before" \
  "the before tree must exist and be empty: no tree means the stub never ran"
want_files "L6 after" "${cap}/after" "the after tree holds the untracked new.md" new.md
done_run

if [[ "${failures}" -gt 0 ]]; then
  echo "lost_sentences_test: ${failures} failure(s) across ${checks} assertion(s)" >&2
  exit 1
fi
echo "lost_sentences_test: all ${checks} assertion(s) passed"
