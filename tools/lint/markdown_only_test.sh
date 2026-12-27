#!/usr/bin/env bash
# Runs tools/lint/markdown_only.sh, and gates.sh with its tools stubbed, on a scratch repository,
# and asserts each change's verdict and steps, and the files fmt-gnome checks; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
helper="${here}/markdown_only.sh"
comments="${here}/comments_only.sh"
gates="${here}/../../gates.sh"
for subject in "${helper}" "${comments}" "${gates}"; do
  if [[ ! -f "${subject}" ]]; then
    echo "FAIL: ${subject} not found (under Bazel it must be in the sh_test data)" >&2
    exit 1
  fi
  if [[ ! -x "${subject}" ]]; then
    echo "FAIL: ${subject} is not executable, so gates.sh or regina could not run it" >&2
    exit 1
  fi
done

# The Linux gate exports the last three to its steps; each case sets the ones it means.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE WOLF_GATES_BASE WOLF_GATES_DOCS_PENDING WOLF_GATES_TMPDIR
unset WOLF_DOC_LINT
root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/markdown-only.XXXXXX")" && pwd -P)"
cleanup() {
  rm -rf "${root}"
}
trap cleanup EXIT

# The helper's own scratch file goes under TMPDIR, which a Seatbelt worker denies outside its own.
export TMPDIR="${root}/tmp"
mkdir -p "${TMPDIR}"
export HOME="${root}/home"
mkdir -p "${HOME}"
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME="markdown only test"
export GIT_AUTHOR_EMAIL="markdown-only-test@example.invalid"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"
export GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

out="${root}/stdout.txt"
err="${root}/stderr.txt"
calls="${root}/calls.log"
repo="${root}/repo"
bin="${root}/bin"
gates_tmp="${root}/gates-tmp"
checks=0
failures=0
label=""
before=0
status=0

fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# stub FILE NAME: an executable that appends NAME and its arguments to the call log and exits 0.
stub() {
  cat >"$1" <<EOF
#!/bin/sh
printf '%s\n' "$2 \$*" >>"${calls}"
EOF
  chmod +x "$1"
}

# ---- the scratch repository, one base commit ----

mkdir -p "${repo}/tools/lint" "${repo}/docs" "${repo}/src" "${repo}/tools/lint/testdata" \
  "${bin}" "${gates_tmp}"
git init -q "${repo}"
cp "${gates}" "${repo}/gates.sh"
cp "${helper}" "${repo}/tools/lint/markdown_only.sh"
# The real one, as a stub that exits 0 would shorten the gate for G2's change of code.
cp "${comments}" "${repo}/tools/lint/comments_only.sh"
chmod +x "${repo}/gates.sh" "${repo}/tools/lint/markdown_only.sh" \
  "${repo}/tools/lint/comments_only.sh"
stubbed=0
for path in $(grep -oE '\./tools/[A-Za-z0-9_./-]+\.sh' "${gates}" | sort -u); do
  case "${path}" in
    ./tools/lint/markdown_only.sh | ./tools/lint/comments_only.sh) continue ;;
  esac
  mkdir -p "${repo}/$(dirname "${path}")"
  stub "${repo}/${path}" "${path}"
  stubbed=$((stubbed + 1))
done
checks=$((checks + 1))
if [[ "${stubbed}" -eq 0 ]]; then
  fail "setup: gates.sh names no ./tools/*.sh script to stub, so the pattern no longer finds them" \
    "and every gates.sh case below would run the scratch repository's missing scripts"
fi
printf 'target/\n' >"${repo}/.gitignore"
printf '# Readme\n' >"${repo}/README.md"
printf '# A\n' >"${repo}/docs/a.md"
printf '# B\n' >"${repo}/docs/b.md"
printf 'fn main() {}\n' >"${repo}/src/main.rs"
printf '#!/bin/sh\necho run\n' >"${repo}/run.sh"
printf '# Fixture\n' >"${repo}/tools/lint/testdata/fixture.md"
git -C "${repo}" add -A
git -C "${repo}" commit -q -m base
base="$(git -C "${repo}" rev-parse HEAD)"

for tool in cargo bazel nix prettier xcrun sync; do
  stub "${bin}/${tool}" "${tool}"
done

# fresh: the base commit, no untracked file and an empty call log.
fresh() {
  git -C "${repo}" reset -q --hard "${base}"
  git -C "${repo}" clean -qfd
  : >"${calls}"
}

# markdown_tree: M2's change, every path Markdown: a commit after the base, an edit, a deletion
# and an untracked file.
markdown_tree() {
  mkdir -p "${repo}/notes"
  printf '# N\n' >"${repo}/notes/n.md"
  git -C "${repo}" add notes/n.md
  git -C "${repo}" commit -q -m "notes after the base"
  printf '# Readme\n\nEdited.\n' >"${repo}/README.md"
  git -C "${repo}" rm -q docs/a.md
  printf '# New\n' >"${repo}/docs/new.md"
}

# helper_run LABEL ARG...: the scratch repository's helper by path from its root, real PATH.
helper_run() {
  label="$1"
  shift
  before="${failures}"
  status=0
  (cd "${repo}" && exec ./tools/lint/markdown_only.sh "$@") </dev/null >"${out}" 2>"${err}" ||
    status=$?
}

# gates_run LABEL BRANCH [BASE]: the scratch gates.sh with uname printing BRANCH, every tool
# stubbed, and WOLF_GATES_BASE set to BASE when given.
gates_run() {
  label="$1"
  printf '#!/bin/sh\necho %s\n' "$2" >"${bin}/uname"
  chmod +x "${bin}/uname"
  before="${failures}"
  status=0
  if [[ "$#" -ge 3 ]]; then
    (cd "${repo}" && PATH="${bin}:${PATH}" WOLF_DEV_SHELL=1 WOLF_GATES_TMPDIR="${gates_tmp}" \
      WOLF_GATES_BASE="$3" exec ./gates.sh) </dev/null >"${out}" 2>"${err}" || status=$?
  else
    (cd "${repo}" && PATH="${bin}:${PATH}" WOLF_DEV_SHELL=1 WOLF_GATES_TMPDIR="${gates_tmp}" \
      exec ./gates.sh) </dev/null >"${out}" 2>"${err}" || status=$?
  fi
}

done_run() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- ${label}: exit ${status} ----" >&2
    echo "-- stdout --" >&2
    cat "${out}" >&2
    echo "-- stderr --" >&2
    cat "${err}" >&2
    echo "-- call log --" >&2
    cat "${calls}" >&2 || true
    echo "----" >&2
  fi
}

want_status() {
  checks=$((checks + 1))
  if [[ "${status}" -ne "$2" ]]; then
    fail "$1: exit status ${status}, want $2 ($3)"
  fi
}

want_empty() {
  checks=$((checks + 1))
  if [[ -s "$2" ]]; then
    fail "$1: $(basename "$2") holds $(wc -c <"$2" | tr -d ' ') byte(s), want none ($3)"
  fi
}

want_first_line_names() {
  local first=""
  checks=$((checks + 1))
  first="$(head -n 1 "${out}")"
  if [[ "${first}" != markdown_only:* || "${first}" != *"$2"* ]]; then
    fail "$1: stdout's first line is '${first}', want a markdown_only: line naming $2 ($3)"
  fi
}

want_first_line_prefix() {
  local first=""
  checks=$((checks + 1))
  first="$(head -n 1 "${out}")"
  if [[ "${first}" != "$2"* ]]; then
    fail "$1: stdout's first line is '${first}', want one beginning '$2' ($3)"
  fi
}

want_line_count() {
  local n
  checks=$((checks + 1))
  n="$(wc -l <"$2" | tr -d ' ')"
  if [[ "${n}" -ne "$3" ]]; then
    fail "$1: $(basename "$2") holds ${n} line(s), want $3 ($4)"
  fi
}

want_out_line() {
  checks=$((checks + 1))
  if ! grep -qxF -e "$2" "${out}"; then
    fail "$1: no stdout line '$2' ($3)"
  fi
}

want_out_names() {
  checks=$((checks + 1))
  if ! grep -qF -e "$2" "${out}"; then
    fail "$1: stdout does not name $2 ($3)"
  fi
}

want_err_prefix() {
  checks=$((checks + 1))
  if ! grep -q '^ERROR:' "${err}"; then
    fail "$1: no stderr line beginning 'ERROR:' ($2)"
  fi
}

# want_calls ID WANT(yes|no) WHAT REGEX WHY: whether a call-log line matches the extended REGEX.
# The lint-rust step's build of //... carries --config=lint, and is not the build.
want_calls() {
  local found=no
  checks=$((checks + 1))
  grep -vF -e '--config=lint' "${calls}" >"${root}/calls.filtered" || true
  if grep -qE -e "$4" "${root}/calls.filtered"; then
    found=yes
  fi
  if [[ "${found}" != "$2" ]]; then
    if [[ "$2" == yes ]]; then
      fail "$1: the call log holds no $3 command ($5)"
    else
      fail "$1: the call log holds the $3 command ($5)"
    fi
  fi
}

# ---- M1–M9: the helper ----

fresh
helper_run "M1 unchanged" "${base}"
want_status "M1" 0 "nothing changed since the base, and an empty change counts as Markdown alone"
want_line_count "M1" "${out}" 1 "the verdict is one line"
want_first_line_prefix "M1" "markdown_only: every path changed since" \
  "an exit 0 must say that every changed path is Markdown"
want_empty "M1" "${err}" "an unchanged tree is no error"
done_run

fresh
markdown_tree
helper_run "M2 Markdown alone" "${base}"
want_status "M2" 0 "an edit, a deletion, an untracked file and a later commit, every one a .md file"
want_first_line_prefix "M2" "markdown_only: every path changed since" \
  "an exit 0 must say that every changed path is Markdown"
done_run

fresh
markdown_tree
printf 'fn new() {}\n' >"${repo}/src/new.rs"
helper_run "M3 an untracked non-Markdown file" "${base}"
want_status "M3" 1 "src/new.rs is untracked and not Markdown; 0 means untracked files go unread"
want_out_names "M3" "src/new.rs" "the verdict must name the path that is not Markdown"
done_run

fresh
printf '#!/bin/sh\necho edited\n' >"${repo}/run.sh"
helper_run "M4 an unstaged edit" "${base}"
want_status "M4" 1 "run.sh has an unstaged edit and is not Markdown"
want_out_names "M4" "run.sh" "the verdict must name the path that is not Markdown"
done_run

fresh
printf 'fn main() { println!("x"); }\n' >"${repo}/src/main.rs"
git -C "${repo}" commit -q -a -m "code after the base"
helper_run "M5 a commit after the base" "${base}"
want_status "M5" 1 \
  "src/main.rs changed in a commit after the base on a clean tree; 0 means the change is measured" \
  "from HEAD, not from the base"
want_out_names "M5" "src/main.rs" "the verdict must name the path that is not Markdown"
done_run

fresh
git -C "${repo}" mv run.sh run.md
helper_run "M6 a rename to .md" "${base}"
want_status "M6" 1 \
  "run.sh was renamed to run.md, so a script left the tree; 0 means the rename hid its old name"
want_out_names "M6" "run.sh" "the verdict must name the old path, which is not Markdown"
done_run

fresh
printf '# Fixture\n\nEdited.\n' >"${repo}/tools/lint/testdata/fixture.md"
helper_run "M7a Markdown under testdata/" "${base}"
want_status "M7a" 1 "tests read Markdown under testdata/, so it is not a change of Markdown alone"
want_out_names "M7a" "tools/lint/testdata/fixture.md" "the verdict must name the fixture"
done_run

fresh
mkdir -p "${repo}/crates/x/tests/fixtures"
printf '# Y\n' >"${repo}/crates/x/tests/fixtures/y.md"
helper_run "M7b Markdown under fixtures/" "${base}"
want_status "M7b" 1 "tests read Markdown under fixtures/, so it is not a change of Markdown alone"
want_out_names "M7b" "crates/x/tests/fixtures/y.md" "the verdict must name the fixture"
done_run

fresh
helper_run "M8 a base that names no commit" no-such-ref
want_status "M8" 2 \
  "no-such-ref names no commit, so the change cannot be measured; 0 or 1 is a verdict on nothing," \
  "any other status a git failure the helper did not catch"
want_empty "M8" "${out}" "an error gives no verdict, which a caller could read as one"
want_err_prefix "M8" "the error must say why the change was not measured"
done_run

fresh
helper_run "M9 no argument"
want_status "M9" 2 "BASE is required; any other status means the helper went on without one"
want_err_prefix "M9" "a usage error must say what the helper takes"
done_run

# ---- G1–G3: gates.sh on each branch ----

for branch in Linux Darwin; do
  if [[ "${branch}" == Linux ]]; then
    build_re='^cargo build( |$)'
    test_re='^cargo nextest run --locked --workspace --no-fail-fast$'
    doctest_re='^cargo test --locked --workspace --doc --no-fail-fast$'
  else
    build_re='^bazel build( .*)? //\.\.\.$'
    test_re='^bazel test( .*)? //\.\.\.$'
  fi

  fresh
  markdown_tree
  gates_run "G1 ${branch}: Markdown alone" "${branch}" "${base}"
  want_status "G1 ${branch}" 0 "every step it runs is a stub that exits 0"
  want_empty "G1 ${branch}" "${err}" \
    "a skipped step must leave no trace on stderr, as a log it never wrote would"
  want_first_line_prefix "G1 ${branch}" "markdown_only: every path changed since" \
    "gates.sh must run the helper on WOLF_GATES_BASE before any step"
  for step in prettier prettier-claude regina-sections markdown markdown-size doc-lint; do
    want_out_line "G1 ${branch}" "${step} 0" \
      "${step} reads Markdown, so a Markdown-only change must still run it"
  done
  for step in build test; do
    want_out_line "G1 ${branch}" "${step} skipped" \
      "a Markdown-only change must skip ${step} and say so in place of its exit status"
  done
  want_calls "G1 ${branch}" no build "${build_re}" "a Markdown-only change must not build"
  want_calls "G1 ${branch}" no test "${test_re}" "a Markdown-only change must not run the tests"
  if [[ "${branch}" == Linux ]]; then
    want_out_line "G1 ${branch}" "doctest skipped" \
      "a Markdown-only change must skip doctest and say so in place of its exit status"
    want_calls "G1 ${branch}" no doctest "${doctest_re}" \
      "a Markdown-only change must not run the doctests"
  fi
  done_run

  fresh
  markdown_tree
  printf 'fn new() {}\n' >"${repo}/src/new.rs"
  gates_run "G2 ${branch}: one non-Markdown file" "${branch}" "${base}"
  want_status "G2 ${branch}" 0 "every step is a stub that exits 0"
  want_first_line_names "G2 ${branch}" "src/new.rs" \
    "the helper's verdict must name the path that is not Markdown"
  checks=$((checks + 1))
  if grep -q ' skipped$' "${out}"; then
    fail "G2 ${branch}: stdout holds a line ending in ' skipped', so a change with a non-Markdown" \
      "file skipped a step"
  fi
  want_out_line "G2 ${branch}" "build 0" "a change with a non-Markdown file must build"
  want_out_line "G2 ${branch}" "test 0" "a change with a non-Markdown file must run the tests"
  want_calls "G2 ${branch}" yes build "${build_re}" "build 0 must come from the build command"
  want_calls "G2 ${branch}" yes test "${test_re}" "test 0 must come from the test command"
  if [[ "${branch}" == Linux ]]; then
    want_out_line "G2 ${branch}" "doctest 0" \
      "nextest runs no doctest, so a change with a non-Markdown file must run them as a step"
    want_calls "G2 ${branch}" yes doctest "${doctest_re}" \
      "doctest 0 must come from the doctest command"
  fi
  done_run

  fresh
  markdown_tree
  gates_run "G3 ${branch}: no base" "${branch}"
  want_status "G3 ${branch}" 0 "every step is a stub that exits 0"
  checks=$((checks + 1))
  if grep -q '^markdown_only:' "${out}"; then
    fail "G3 ${branch}: stdout holds a markdown_only: line, so gates.sh ran the helper with no" \
      "WOLF_GATES_BASE set, as a person's run sets none"
  fi
  checks=$((checks + 1))
  if grep -q ' skipped$' "${out}"; then
    fail "G3 ${branch}: stdout holds a line ending in ' skipped', so a run with no base skipped" \
      "a step"
  fi
  want_out_line "G3 ${branch}" "build 0" "a run with no base must build"
  want_calls "G3 ${branch}" yes build "${build_re}" "build 0 must come from the build command"
  done_run
done

# ---- G4–G5: macOS's fmt-gnome step ----

# gnome_tree: .rs files under crates/wolf-gnome/ at each depth, tracked and untracked, beside a
# deleted one, an ignored one, another crate's and a README, which the step must not name.
gnome_tree() {
  local f
  for f in build.rs src/lib.rs src/pane/view.rs tests/smoke/main.rs src/gone.rs README.md; do
    mkdir -p "$(dirname "${repo}/crates/wolf-gnome/${f}")"
    printf 'fn a() {}\n' >"${repo}/crates/wolf-gnome/${f}"
  done
  mkdir -p "${repo}/crates/other/src"
  printf 'fn a() {}\n' >"${repo}/crates/other/src/lib.rs"
  git -C "${repo}" add -A
  git -C "${repo}" commit -q -m "wolf-gnome after the base"
  rm "${repo}/crates/wolf-gnome/src/gone.rs"
  printf 'fn a() {}\n' >"${repo}/crates/wolf-gnome/src/new.rs"
  mkdir -p "${repo}/crates/wolf-gnome/target"
  printf 'fn a() {}\n' >"${repo}/crates/wolf-gnome/target/out.rs"
}

fmt_re='^bazel run .*//tools/lint:rustfmt_files\.fix -- --check( |$)'

fresh
gnome_tree
gates_run "G4 Darwin: fmt-gnome" Darwin
want_status "G4" 0 "every step is a stub that exits 0"
want_out_line "G4" "fmt-gnome 0" "the macOS branch must run fmt-gnome as a step of its own"
checks=$((checks + 1))
grep -E -e "${fmt_re}" "${calls}" >"${root}/fmt.calls" || true
if [[ "$(wc -l <"${root}/fmt.calls" | tr -d ' ')" -ne 1 ]]; then
  fail "G4: the call log holds $(wc -l <"${root}/fmt.calls" | tr -d ' ') rustfmt_files.fix" \
    "--check command(s), want 1, so fmt-gnome did not run the check, or ran it without --check"
else
  checks=$((checks + 1))
  if ! grep -qF -e '--lockfile_mode=error' "${root}/fmt.calls"; then
    fail "G4: the rustfmt_files.fix command lacks --lockfile_mode=error, which every Bazel" \
      "command of a gate passes"
  fi
  sed -e 's/.* -- --check//' "${root}/fmt.calls" | tr ' ' '\n' | sed -e '/^$/d' | sort \
    >"${root}/fmt.files"
  printf '%s\n' crates/wolf-gnome/build.rs crates/wolf-gnome/src/lib.rs \
    crates/wolf-gnome/src/new.rs crates/wolf-gnome/src/pane/view.rs \
    crates/wolf-gnome/tests/smoke/main.rs | sort >"${root}/fmt.want"
  checks=$((checks + 1))
  if ! cmp -s "${root}/fmt.want" "${root}/fmt.files"; then
    fail "G4: fmt-gnome names $(tr '\n' ' ' <"${root}/fmt.files")but must name exactly" \
      "$(tr '\n' ' ' <"${root}/fmt.want")(every .rs file under crates/wolf-gnome/ at any depth," \
      "tracked or untracked, and no deleted, ignored, other crate's or non-.rs file)"
  fi
fi
done_run

# A bazel that fails rustfmt_files.fix with a diff, as rustfmt --check does, and passes the rest.
cat >"${bin}/bazel" <<EOF
#!/bin/sh
printf '%s\n' "bazel \$*" >>"${calls}"
case "\$*" in
  *rustfmt_files.fix*)
    echo "Diff in crates/wolf-gnome/src/lib.rs:1:"
    exit 1
    ;;
esac
EOF
fresh
gnome_tree
gates_run "G5 Darwin: fmt-gnome fails" Darwin
want_status "G5" 1 "fmt-gnome's check failed, so the gate must fail"
want_out_line "G5" "fmt-gnome 1" "the step must report the check's exit status"
checks=$((checks + 1))
if ! sed -n '/^--- fmt-gnome (exit 1): /,/^--- end fmt-gnome ---$/p' "${out}" |
  grep -qxF 'Diff in crates/wolf-gnome/src/lib.rs:1:'; then
  fail "G5: stdout's fmt-gnome failure block does not hold the check's diff line, so a red" \
    "fmt-gnome would not show what rustfmt would change"
fi
done_run
stub "${bin}/bazel" bazel

if [[ "${failures}" -gt 0 ]]; then
  echo "markdown_only_test: ${failures} failure(s) across ${checks} assertion(s)" >&2
  exit 1
fi
echo "markdown_only_test: all ${checks} assertion(s) passed"
