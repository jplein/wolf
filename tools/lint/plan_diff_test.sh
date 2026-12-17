#!/usr/bin/env bash
# Runs tools/plan-diff.sh against throwaway checkouts, plans and files, and asserts each case's
# exit status, its exact FAIL: or ERROR: line and what it left in the plan or file; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="${here}/../plan-diff.sh"
if [[ ! -f "${script}" ]]; then
  echo "FAIL: ${script} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi

unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/plan-diff.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

# The script's own scratch file goes under TMPDIR, which a Seatbelt worker denies outside its own.
export TMPDIR="${root}/tmp"
mkdir -p "${TMPDIR}"
export HOME="${root}/home"
mkdir -p "${HOME}"
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME="plan diff test"
export GIT_AUTHOR_EMAIL="plan-diff-test@example.invalid"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"
export GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

out="${root}/stdout.txt"
err="${root}/stderr.txt"
checks=0
failures=0
label=""
before=0
status=0
case_dir=""
co=""
tree=""
plan=""
plan0=""
rdir=""

fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# run LABEL CWD ARG...: runs the script by path from CWD, so its shebang and mode are exercised.
run() {
  label="$1"
  local cwd="$2"
  shift 2
  before="${failures}"
  status=0
  (cd "${cwd}" && exec "${script}" "$@") </dev/null >"${out}" 2>"${err}" || status=$?
}

done_run() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- ${label}: exit ${status} ----" >&2
    echo "-- stdout --" >&2
    cat "${out}" >&2
    echo "-- stderr --" >&2
    cat "${err}" >&2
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

want_no_err_line() {
  checks=$((checks + 1))
  if grep -qxF -e "$2" "${err}"; then
    fail "$1: a stderr line '$2' ($3)"
  fi
}

want_empty_stdout() {
  checks=$((checks + 1))
  if [[ -s "${out}" ]]; then
    fail "$1: stdout holds $(wc -c <"${out}" | tr -d ' ') byte(s), want none ($2)"
  fi
}

# want_same ID GOT WANT WHY...: GOT and WANT are byte-identical; a failure prints both.
want_same() {
  checks=$((checks + 1))
  if ! cmp -s "$2" "$3"; then
    fail "$1: $2 differs from $3 (${*:4})"
    echo "-- got: $2 --" >&2
    cat "$2" >&2 || true
    echo "-- want: $3 --" >&2
    cat "$3" >&2 || true
  fi
}

want_path() {
  checks=$((checks + 1))
  if [[ ! -e "$2" ]]; then
    fail "$1: $2 does not exist ($3)"
  fi
}

want_no_path() {
  checks=$((checks + 1))
  if [[ -e "$2" ]]; then
    fail "$1: $2 exists ($3)"
  fi
}

# git_ok ID WHY DIR ARG...: git ARG... from DIR exits 0; a failure prints git's output.
git_ok() {
  local id="$1" why="$2" dir="$3" code=0
  shift 3
  checks=$((checks + 1))
  (cd "${dir}" && git "$@") >"${root}/git.txt" 2>&1 || code=$?
  if [[ "${code}" -ne 0 ]]; then
    fail "${id}: git $* in ${dir} exited ${code}, want 0 (${why})"
    cat "${root}/git.txt" >&2
  fi
}

# fresh NAME: a committed checkout co, its staged copy tree made as architect.md says, the drafts
# in tree, and a plan with a byte copy plan0.
fresh() {
  case_dir="${root}/$1"
  co="${case_dir}/co"
  tree="${case_dir}/tree"
  plan="${case_dir}/plan.md"
  plan0="${case_dir}/plan.orig"
  mkdir -p "${co}/src" "${tree}"
  git init -q "${co}"
  printf 'one\ntwo\nthree\n' >"${co}/src/keep.txt"
  printf 'old\n' >"${co}/src/old.txt"
  git -C "${co}" add src
  git -C "${co}" commit -q -m initial
  printf 'scratch\n' >"${co}/scratch.txt"
  (cd "${co}" && git ls-files -z -co --exclude-standard | tar --null -T - -cf -) |
    tar -xf - -C "${tree}"
  git -C "${tree}" init -q
  git -C "${tree}" add -A
  printf 'one\nTWO\nthree\n' >"${tree}/src/keep.txt"
  rm "${tree}/src/old.txt"
  mkdir -p "${tree}/bin" "${tree}/tests"
  printf '#!/bin/sh\necho new\n' >"${tree}/bin/new.sh"
  chmod +x "${tree}/bin/new.sh"
  printf 'check\n' >"${tree}/tests/check.txt"
  printf '# Plan\n\nProse.\n' >"${plan}"
  cp "${plan}" "${plan0}"
}

# ---- T1, T2: extract ----

lit="${root}/lit.md"
printf '%s\n' '# Plan' '' 'Prose.' '' '## Diffs' '' '~~~diff coder' 'coder line 1' 'coder line 2' \
  '~~~' '' '~~~diff test-writer' 'test-writer line' '~~~' '' 'After.' >"${lit}"
printf 'coder line 1\ncoder line 2\n' >"${root}/want-coder.txt"
printf 'test-writer line\n' >"${root}/want-test-writer.txt"

run "T1(a) extract coder" "${root}" extract "${lit}" coder
want_status "T1(a)" 0 "the plan holds a closed coder block"
want_same "T1(a)" "${out}" "${root}/want-coder.txt" \
  "stdout must be the coder block's body alone: a fence line in it, the test-writer block or" \
  "the prose after it means the block did not end at its ~~~, a missing last newline a truncation"
done_run

run "T1(b) extract test-writer" "${root}" extract "${lit}" test-writer
want_status "T1(b)" 0 "the plan holds a closed test-writer block"
want_same "T1(b)" "${out}" "${root}/want-test-writer.txt" \
  "stdout must be the test-writer block's body alone: coder lines mean the first diff block was" \
  "taken whatever its owner"
done_run

run "T2(a) extract a missing owner" "${root}" extract "${lit}" technical-writer
want_status "T2(a)" 1 "the plan holds no technical-writer block, so 0 would report one it lacks"
want_empty_stdout "T2(a)" "no block, so nothing may reach git apply"
want_err_line "T2(a)" "FAIL: ${lit} has no closed ~~~diff technical-writer block" \
  "the failure must name the plan and the owner"
done_run

printf '# Plan\n\n~~~diff coder\ncoder line 1\n' >"${root}/open.md"
run "T2(b) extract an unclosed block" "${root}" extract "${root}/open.md" coder
want_status "T2(b)" 1 "a block with no closing ~~~ may be truncated, so it is not a block"
want_empty_stdout "T2(b)" \
  "output from an unclosed block reaches git apply before the exit status can stop it"
done_run

# ---- T3: cut round trip ----

fresh T3
run "T3(a) cut coder" "${co}" cut "${tree}" "${plan}" coder src/keep.txt src/old.txt bin/new.sh
want_status "T3(a) coder" 0 \
  "each path has a change in tree, the deletion of src/old.txt included, and the diff applies"
done_run
run "T3(a) cut test-writer" "${co}" cut "${tree}" "${plan}" test-writer tests/check.txt
want_status "T3(a) test-writer" 0 "a second owner's cut into a plan that already has ## Diffs"
done_run

n0="$(wc -c <"${plan0}" | tr -d ' ')"
head -c "${n0}" "${plan}" >"${case_dir}/plan.head"
want_same "T3(b)" "${case_dir}/plan.head" "${plan0}" \
  "cut appends to the plan and never rewrites what is there"
diffs="$(grep -cxF '## Diffs' "${plan}" || true)"
checks=$((checks + 1))
if [[ "${diffs}" -ne 1 ]]; then
  fail "T3(c): ${diffs} line(s) '## Diffs' in the plan after two cuts, want 1: 0 means cut adds" \
    "no heading, 2 that it adds one whatever the plan holds"
fi

for owner in coder test-writer; do
  run "T3(d) extract ${owner}" "${co}" extract "${plan}" "${owner}"
  want_status "T3(d) ${owner}" 0 "cut appended a ${owner} block that extract must read back"
  done_run
  cp "${out}" "${case_dir}/${owner}.diff"
  git_ok "T3(d) ${owner}" "the extracted block must apply to the checkout it was checked against" \
    "${co}" apply --check "${case_dir}/${owner}.diff"
done

co2="${case_dir}/co2"
cp -R "${co}" "${co2}"
git_ok "T3(e)" "the coder block must apply to a copy of the checkout" \
  "${co2}" apply "${case_dir}/coder.diff"
want_same "T3(e)" "${co2}/src/keep.txt" "${tree}/src/keep.txt" "the coder diff's edit of keep.txt"
want_no_path "T3(e)" "${co2}/src/old.txt" "the coder diff must carry the deletion of src/old.txt"
want_same "T3(e)" "${co2}/bin/new.sh" "${tree}/bin/new.sh" "the coder diff's new file"
checks=$((checks + 1))
if [[ ! -x "${co2}/bin/new.sh" ]]; then
  fail "T3(e): ${co2}/bin/new.sh is not executable, so the diff lost the mode tree gave it"
fi
want_no_path "T3(e)" "${co2}/tests/check.txt" \
  "tests/check.txt is the test writer's path, so the coder diff holds paths it was not given"
git_ok "T3(f)" "the test-writer block must apply on top of the coder's" \
  "${co2}" apply "${case_dir}/test-writer.diff"
want_path "T3(f)" "${co2}/tests/check.txt" "the test-writer diff must create tests/check.txt"
if [[ -e "${co2}/tests/check.txt" ]]; then
  want_same "T3(f)" "${co2}/tests/check.txt" "${tree}/tests/check.txt" "the test-writer new file"
fi

# ---- T4: a diff that does not apply ----

fresh T4
printf 'one\nZWEI\nthree\n' >"${co}/src/keep.txt"
run "T4 cut against a changed checkout" "${co}" cut "${tree}" "${plan}" coder src/keep.txt
want_status "T4" 1 "the checkout's keep.txt no longer holds the context the diff was cut from"
want_err_line "T4" "FAIL: the coder diff does not apply to ${co}" \
  "the failure must name the owner and the checkout"
want_same "T4" "${plan}" "${plan0}" "a diff that does not apply must not reach the plan"
done_run

# ---- T5: a path with no change ----

fresh T5
run "T5 cut a path with no change" "${co}" cut "${tree}" "${plan}" coder src/keep.txt \
  src/nothere.txt
want_status "T5" 1 "src/nothere.txt has no change in tree, so the diff would silently leave it out"
want_err_line "T5" "FAIL: src/nothere.txt: no change in ${tree}" "the failure must name the path"
want_no_err_line "T5" "FAIL: src/keep.txt: no change in ${tree}" \
  "src/keep.txt has a change, so the check fails paths it should pass"
want_same "T5" "${plan}" "${plan0}" "a refused cut must append nothing"
done_run

# ---- T6: a second block for an owner ----

fresh T6
run "T6 first cut" "${co}" cut "${tree}" "${plan}" coder src/keep.txt
want_status "T6 first cut" 0 "the plan holds no coder block yet"
done_run
cp "${plan}" "${case_dir}/plan.after-first"
run "T6 second cut" "${co}" cut "${tree}" "${plan}" coder src/old.txt
want_status "T6" 1 "extract prints the first coder block, so a second one would never be applied"
want_err_line "T6" "FAIL: ${plan} already holds a ~~~diff coder block" \
  "the failure must name the plan and the owner"
want_same "T6" "${plan}" "${case_dir}/plan.after-first" "a refused cut must append nothing"
done_run

# ---- T7: the checkout as TREE ----

fresh T7
git -C "${co}" status --porcelain >"${case_dir}/status.before"
printf '?? scratch.txt\n' >"${case_dir}/status.want"
want_same "T7 premise" "${case_dir}/status.before" "${case_dir}/status.want" \
  "the fixture checkout must show scratch.txt untracked, or the after-check proves nothing"
run "T7 cut with the checkout as tree" "${co}" cut "${co}" "${plan}" coder src/keep.txt
want_status "T7" 2 "the tree is the checkout, whose index cut must not write; 1 means it went on"
want_err_line "T7" "ERROR: ${co} is inside the checkout ${co}" "the error must name both paths"
git -C "${co}" status --porcelain >"${case_dir}/status.after"
want_same "T7" "${case_dir}/status.after" "${case_dir}/status.before" \
  "' A scratch.txt' means cut ran add -N in the checkout and wrote the workspace's index"
want_same "T7" "${plan}" "${plan0}" "a refused cut must append nothing"
done_run

# ---- T8: usage and a missing plan ----

usage_line="ERROR: usage: plan-diff.sh extract PLAN AGENT | plan-diff.sh cut TREE PLAN AGENT PATH..."
usage_line="${usage_line} | plan-diff.sh replace FILE OLD NEW"
run "T8(a) no arguments" "${root}"
want_status "T8(a)" 2 "no mode is a usage error"
want_err_line "T8(a)" "${usage_line}" "a usage error must print the usage, every mode in it"
done_run

fresh T8
run "T8(b) cut into a missing plan" "${co}" cut "${tree}" "${root}/missing.md" coder src/keep.txt
want_status "T8(b)" 2 "there is no plan to append to"
want_err_line "T8(b)" "ERROR: no plan at ${root}/missing.md" "the error must name the plan"
want_no_path "T8(b)" "${root}/missing.md" "cut created the plan it was told to append to"
done_run

# fresh_text NAME TEXT: a directory rdir whose f.txt holds TEXT, with a byte copy f.orig. OLD and
# NEW are written by printf with a last newline, as a heredoc writes them.
fresh_text() {
  rdir="${root}/$1"
  mkdir -p "${rdir}"
  printf '%s' "$2" >"${rdir}/f.txt"
  cp "${rdir}/f.txt" "${rdir}/f.orig"
}

# ---- T9: replace ----

fresh_text T9a $'one two three\nfour\n'
printf 'two\n' >"${rdir}/old.txt"
printf '2\n\n' >"${rdir}/new.txt"
printf 'one 2 three\nfour\n' >"${rdir}/want.txt"
run "T9(a) replace mid-line" "${rdir}" replace f.txt old.txt new.txt
want_status "T9(a)" 0 "f.txt holds two once, mid-line, where OLD's trailing newline cannot match"
want_same "T9(a)" "${rdir}/f.txt" "${rdir}/want.txt" \
  "two must become 2 alone: a newline after 2 means NEW kept its trailing newlines, a missing" \
  "last newline that f.txt lost its own"
want_empty_stdout "T9(a)" "a replace that succeeds prints nothing"
done_run

fresh_text T9b $'#!/bin/sh\necho a\necho b\necho c\n'
chmod +x "${rdir}/f.txt"
printf 'echo a\necho b\n' >"${rdir}/old.txt"
printf 'echo ab\n' >"${rdir}/new.txt"
printf '#!/bin/sh\necho ab\necho c\n' >"${rdir}/want.txt"
run "T9(b) replace lines of an executable file" "${rdir}" replace f.txt old.txt new.txt
want_status "T9(b)" 0 "f.txt holds the lines of old.txt once"
want_same "T9(b)" "${rdir}/f.txt" "${rdir}/want.txt" "the lines of old.txt must become echo ab"
checks=$((checks + 1))
if [[ ! -x "${rdir}/f.txt" ]]; then
  fail "T9(b): f.txt is not executable after replace, so it lost the mode a plan's diff carries"
fi
done_run

fresh_text T9c $'abc a*c\n'
printf 'a*c\n' >"${rdir}/old.txt"
printf 'Z\n' >"${rdir}/new.txt"
printf 'abc Z\n' >"${rdir}/want.txt"
run "T9(c) replace a text with a glob character" "${rdir}" replace f.txt old.txt new.txt
want_status "T9(c)" 0 "f.txt holds the text a*c once, and abc, which the pattern a*c also matches"
want_same "T9(c)" "${rdir}/f.txt" "${rdir}/want.txt" "only the text a*c may become Z, never abc"
done_run

# ---- T10: replace refused ----

fresh_text T10a $'one\n'
printf 'three\n' >"${rdir}/old.txt"
printf 'B\n' >"${rdir}/new.txt"
run "T10(a) replace a text the file lacks" "${rdir}" replace f.txt old.txt new.txt
want_status "T10(a)" 1 "f.txt does not hold three"
want_err_line "T10(a)" "FAIL: f.txt does not hold the text of old.txt" \
  "the failure must name the file and OLD"
want_same "T10(a)" "${rdir}/f.txt" "${rdir}/f.orig" "a refused replace must change nothing"
done_run

fresh_text T10b $'one two two\n'
printf 'two\n' >"${rdir}/old.txt"
printf 'B\n' >"${rdir}/new.txt"
run "T10(b) replace a text the file holds twice" "${rdir}" replace f.txt old.txt new.txt
want_status "T10(b)" 1 "f.txt holds two twice, so the edit it stands for is ambiguous"
want_err_line "T10(b)" "FAIL: f.txt holds the text of old.txt more than once" \
  "the failure must name the file and OLD"
want_same "T10(b)" "${rdir}/f.txt" "${rdir}/f.orig" "a refused replace must change nothing"
done_run

fresh_text T10c 'xaaay'
printf 'aa\n' >"${rdir}/old.txt"
printf 'B\n' >"${rdir}/new.txt"
run "T10(c) replace a text whose matches overlap" "${rdir}" replace f.txt old.txt new.txt
want_status "T10(c)" 1 "aa starts at the second and at the third character of xaaay"
want_err_line "T10(c)" "FAIL: f.txt holds the text of old.txt more than once" \
  "an overlapping match is a second match"
want_same "T10(c)" "${rdir}/f.txt" "${rdir}/f.orig" "a refused replace must change nothing"
done_run

# ---- T11: replace errors ----

fresh_text T11a $'one\n'
printf 'one\n' >"${rdir}/old.txt"
run "T11(a) replace with a missing NEW" "${rdir}" replace f.txt old.txt missing.txt
want_status "T11(a)" 2 "there is no NEW to read"
want_err_line "T11(a)" "ERROR: no file at missing.txt" "the error must name the missing file"
want_same "T11(a)" "${rdir}/f.txt" "${rdir}/f.orig" "an error must change nothing"
done_run

fresh_text T11b $'one\n'
printf '\n\n' >"${rdir}/old.txt"
printf 'B\n' >"${rdir}/new.txt"
run "T11(b) replace with an OLD of newlines alone" "${rdir}" replace f.txt old.txt new.txt
want_status "T11(b)" 2 "old.txt holds no text once its trailing newlines are dropped"
want_err_line "T11(b)" "ERROR: no text in old.txt" "the error must name OLD"
want_same "T11(b)" "${rdir}/f.txt" "${rdir}/f.orig" "an error must change nothing"
done_run

run "T11(c) replace without NEW" "${rdir}" replace f.txt old.txt
want_status "T11(c)" 2 "replace takes FILE, OLD and NEW"
want_err_line "T11(c)" "${usage_line}" "a usage error must print the usage"
want_same "T11(c)" "${rdir}/f.txt" "${rdir}/f.orig" "a usage error must change nothing"
done_run

if [[ "${failures}" -gt 0 ]]; then
  echo "plan_diff_test: ${failures} failure(s) across ${checks} assertion(s)" >&2
  exit 1
fi
echo "plan_diff_test: all ${checks} assertion(s) passed"
