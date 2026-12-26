#!/usr/bin/env bash
# Runs tools/lint/comments_only.sh, and gates.sh with its tools stubbed, on a scratch repository,
# and asserts each change's verdict and the steps a change of comments alone skips; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
helper="${here}/comments_only.sh"
markdown="${here}/markdown_only.sh"
gates="${here}/../../gates.sh"
checkout="$(cd "${here}/../.." && pwd)"
for subject in "${helper}" "${markdown}" "${gates}"; do
  if [[ ! -f "${subject}" ]]; then
    echo "FAIL: ${subject} not found (under Bazel it must be in the sh_test data)" >&2
    exit 1
  fi
  if [[ ! -x "${subject}" ]]; then
    echo "FAIL: ${subject} is not executable, so gates.sh or regina could not run it" >&2
    exit 1
  fi
done

# The C-cases' doc-lint: Bazel's, named relative to the runfiles directory, else Cargo's, read
# before HOME changes below, and HOME may be unset, as it is in Bazel's test environment.
doc_lint=""
case "${WOLF_DOC_LINT:-}" in
  "") ;;
  /*) doc_lint="${WOLF_DOC_LINT}" ;;
  *) doc_lint="${PWD}/${WOLF_DOC_LINT}" ;;
esac
cargo_home="${CARGO_HOME:-${HOME:+${HOME}/.cargo}}"
cargo_bin="$(command -v cargo || true)"

# The Linux gate exports the WOLF_GATES ones to its steps; each case sets the ones it means.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE WOLF_GATES_BASE WOLF_GATES_DOCS_PENDING WOLF_GATES_TMPDIR
unset WOLF_DOC_LINT
root="$(cd "$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/comments-only.XXXXXX")" && pwd -P)"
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
export GIT_AUTHOR_NAME="comments only test"
export GIT_AUTHOR_EMAIL="comments-only-test@example.invalid"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"
export GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

if [[ -z "${doc_lint}" ]]; then
  if [[ -z "${cargo_bin}" ]]; then
    echo "FAIL: no doc-lint for same-code: WOLF_DOC_LINT is unset, as the sh_test sets it, and no" \
      "cargo is on PATH, as the Linux gate's dev shell puts it" >&2
    exit 1
  fi
  doc_lint="${root}/doc-lint"
  cat >"${doc_lint}" <<EOF
#!/bin/sh
CARGO_HOME="${cargo_home}" exec "${cargo_bin}" run --locked --quiet \
  --manifest-path "${checkout}/tools/doc-lint/Cargo.toml" -- "\$@"
EOF
  chmod +x "${doc_lint}"
fi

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
why=""
DOC_LINT=""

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

# put PATH TEXT: the scratch repository's PATH holds TEXT exactly, its directories made.
put() {
  mkdir -p "$(dirname "${repo}/$1")"
  printf '%s' "$2" >"${repo}/$1"
}

# comment PATH [LINE]: appends a word to the comment on LINE, the first by default, of PATH,
# keeping its mode.
comment() {
  local f="${repo}/$1"
  sed -e "${2:-1}s/\$/ Edited./" "${f}" >"${root}/edit.tmp"
  cat "${root}/edit.tmp" >"${f}"
}

# ---- the scratch repository, one base commit ----

# main_rs is src/main.rs at the base; main_comments edits its comments alone, main_string a string.
main_rs=$'// Entry point.\n/// Runs the program.\nfn main() {\n    let word = "a";\n'
main_rs="${main_rs}"$'    println!("{word}");\n}\n'
main_comments=$'// Entry point.\n/// Runs it.\nfn main() {\n    // Added.\n    let word = "a";\n'
main_comments="${main_comments}"$'    println!("{word}");\n}\n'
main_string=$'// Entry point.\n/// Runs the program.\nfn main() {\n    let word = "b";\n'
main_string="${main_string}"$'    println!("{word}");\n}\n'

mkdir -p "${repo}/tools/lint" "${bin}" "${gates_tmp}"
git init -q "${repo}"
cp "${gates}" "${repo}/gates.sh"
cp "${markdown}" "${repo}/tools/lint/markdown_only.sh"
cp "${helper}" "${repo}/tools/lint/comments_only.sh"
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
put .gitignore $'target/\n'
put README.md $'# Readme\n'
put docs/a.md $'# A\n'
put src/main.rs "${main_rs}"
put src/lib.rs $'// The library.\npub fn lib() {}\n'
put Sources/A.swift $'// Greets.\nfunc greet() -> String { "a" }\n'
put scripts/a.py $'# Prints.\nprint(1)\n'
put runtime/a.lua $'-- Sets.\nlocal x = 1\n'
put crates/x/build.rs $'// Builds.\nfn main() {}\n'
put crates/x/BUILD.bazel $'# The package.\nexports_files(["build.rs"])\n'
put crates/x/tests/testdata/a.rs $'// A fixture.\nfn t() {}\n'
put crates/x/tests/fixtures/a.rs $'// A fixture.\nfn t() {}\n'
put tools/x/a.rs $'// A tool.\nfn main() {}\n'
put crates/wolf-core/src/nvim.rs $'// The client.\npub fn nvim() {}\n'
put crates/wolf-ffi/src/lib.rs $'// The bridge.\npub fn ffi() {}\n'
put crates/wolf-ffi/generated/wolf-ffi.swift $'// Generated.\nfunc ffi() {}\n'
put crates/wolf-gnome/src/overlays/picker.rs $'// The picker.\npub fn picker() {}\n'
put crates/wolf-gnome/tests/smoke_headless/main.rs $'// The smokes.\nfn main() {}\n'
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

# helper_run LABEL ARG...: the scratch repository's helper by path from its root, real PATH, with
# WOLF_DOC_LINT naming DOC_LINT, the C-cases' doc-lint unless the caller sets another.
helper_run() {
  label="$1"
  shift
  before="${failures}"
  status=0
  (cd "${repo}" && WOLF_DOC_LINT="${DOC_LINT:-${doc_lint}}" exec ./tools/lint/comments_only.sh \
    "$@") </dev/null >"${out}" 2>"${err}" || status=$?
}

# gates_run LABEL BRANCH [BASE]: the scratch gates.sh with uname printing BRANCH, every tool
# stubbed, no WOLF_DOC_LINT, and WOLF_GATES_BASE set to BASE when given.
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

# want_line ID N TEXT WHY: stdout's line N is exactly TEXT.
want_line() {
  local got
  checks=$((checks + 1))
  got="$(sed -n "$2p" "${out}")"
  if [[ "${got}" != "$3" ]]; then
    fail "$1: stdout's line $2 is '${got}', want '$3' ($4)"
  fi
}

# want_line_prefix ID N PREFIX WHY: stdout's line N begins with PREFIX.
want_line_prefix() {
  local got
  checks=$((checks + 1))
  got="$(sed -n "$2p" "${out}")"
  if [[ "${got}" != "$3"* ]]; then
    fail "$1: stdout's line $2 is '${got}', want one beginning '$3' ($4)"
  fi
}

want_out_line() {
  checks=$((checks + 1))
  if ! grep -qxF -e "$2" "${out}"; then
    fail "$1: no stdout line '$2' ($3)"
  fi
}

want_err_line() {
  checks=$((checks + 1))
  if ! grep -qxF -e "$2" "${err}"; then
    fail "$1: no stderr line '$2' ($3)"
  fi
}

want_err_prefix() {
  checks=$((checks + 1))
  if ! grep -q '^ERROR:' "${err}"; then
    fail "$1: no stderr line beginning 'ERROR:' ($2)"
  fi
}

# want_no_out ID REGEX WHY: no stdout line matches the extended REGEX.
want_no_out() {
  checks=$((checks + 1))
  if grep -qE -e "$2" "${out}"; then
    fail "$1: stdout holds a line matching '$2' ($3)"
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

# want_skipped ID WHY NAME...: the steps stdout reports skipped, sorted, are exactly NAMEs.
want_skipped() {
  local id="$1" why="$2" got want
  shift 2
  checks=$((checks + 1))
  got="$(sed -n -e 's/^\([a-z0-9-]*\) skipped$/\1/p' "${out}" | sort | tr '\n' ' ')"
  want="$(if [[ "$#" -gt 0 ]]; then printf '%s\n' "$@"; fi | sort | tr '\n' ' ')"
  if [[ "${got}" != "${want}" ]]; then
    fail "${id}: the skipped steps are '${got}', want exactly '${want}' (${why})"
  fi
}

# verdict REST: the helper's verdict line, comments_only: and REST.
verdict() {
  echo "comments_only: $1"
}

accepted() {
  verdict "every path changed since ${base} is Markdown or differs from it only in comments, $1"
}

# ---- C1–C3: a change of comments alone ----

fresh
put src/main.rs "${main_comments}"
helper_run "C1 Rust comments" "${base}"
want_status "C1" 0 "src/main.rs differs from the base in a // comment and a /// doc comment alone"
want_line "C1" 1 "$(accepted "1 in all, 1 of them code")" \
  "the verdict must count the one changed path, and it as code"
done_run

fresh
comment Sources/A.swift
helper_run "C2 a Swift comment" "${base}"
want_status "C2" 0 "Sources/A.swift differs from the base in a comment alone"
want_line "C2" 1 "$(accepted "1 in all, 1 of them code")" \
  "the verdict must count the one changed path, and it as code"
done_run

fresh
put src/main.rs "${main_comments}"
comment Sources/A.swift
put README.md $'# Readme\n\nEdited.\n'
git -C "${repo}" rm -q docs/a.md
put docs/new.md $'# New\n'
helper_run "C3 comments beside Markdown" "${base}"
want_status "C3" 0 \
  "two sources differ in comments alone beside an edited, a deleted and an untracked .md file"
want_line "C3" 1 "$(accepted "5 in all, 2 of them code")" \
  "the verdict must count every changed path, untracked docs/new.md included, and two as code"
done_run

# ---- C4–C17: refusals ----

fresh
put src/main.rs "${main_rs//word/term}"
helper_run "C4 a changed token" "${base}"
want_status "C4" 1 "an identifier of src/main.rs changed, which a comment edit cannot do"
why="src/main.rs changed since ${base} and differs from it in more than its comments"
want_line "C4" 1 "$(verdict "${why}")" "the verdict must name the path same-code found different"
done_run

fresh
put src/main.rs "${main_string}"
helper_run "C5 a changed string" "${base}"
want_status "C5" 1 "a string of src/main.rs changed, and a string is no comment"
want_line "C5" 1 "$(verdict "${why}")" "the verdict must name the path same-code found different"
done_run

for how in untracked staged; do
  fresh
  put src/new.rs $'// New.\nfn new() {}\n'
  if [[ "${how}" == staged ]]; then
    git -C "${repo}" add src/new.rs
  fi
  helper_run "C6 a new file, ${how}" "${base}"
  want_status "C6 ${how}" 1 "a new source has no base to compare its comments with"
  want_line "C6 ${how}" 1 "$(verdict "src/new.rs changed since ${base} and is new")" \
    "the verdict must name the new path and say why"
  done_run
done

fresh
rm "${repo}/src/lib.rs"
helper_run "C7 a deleted file" "${base}"
want_status "C7" 1 "a deleted source is a change of code"
want_line "C7" 1 "$(verdict "src/lib.rs changed since ${base} and is deleted")" \
  "the verdict must name the deleted path and say why"
done_run

fresh
git -C "${repo}" mv src/main.rs src/renamed.rs
helper_run "C8 a renamed file" "${base}"
want_status "C8" 1 "a rename moves code, which no comparison of comments covers"
want_line "C8" 1 "$(verdict "src/main.rs changed since ${base} and is deleted")" \
  "a rename is read as its old path's deletion, the first path in order"
done_run

for path in crates/x/tests/testdata/a.rs crates/x/tests/fixtures/a.rs; do
  fresh
  comment "${path}"
  helper_run "C9/C10 ${path}" "${base}"
  want_status "C9/C10 ${path}" 1 "a test reads a file under testdata/ or fixtures/ whole"
  want_line "C9/C10 ${path}" 1 \
    "$(verdict "${path} changed since ${base} and is under testdata/ or fixtures/")" \
    "the verdict must name the fixture and say why"
  done_run
done

for path in scripts/a.py runtime/a.lua; do
  fresh
  comment "${path}"
  helper_run "C11 ${path}" "${base}"
  want_status "C11 ${path}" 1 "only Rust and Swift are admitted"
  want_line "C11 ${path}" 1 "$(verdict "${path} changed since ${base} and is not Rust or Swift")" \
    "the verdict must name the path in a language not admitted"
  done_run
done

for spec in tools/x/a.rs:1 gates.sh:2 crates/x/build.rs:1 crates/x/BUILD.bazel:1; do
  path="${spec%:*}"
  fresh
  comment "${path}" "${spec##*:}"
  helper_run "C12-C14 ${path}" "${base}"
  want_status "C12-C14 ${path}" 1 \
    "a tool, gates.sh or a build file decides what the gate runs, so it is never judged short"
  why="${path} changed since ${base} and is under tools/, is gates.sh or is a build file"
  want_line "C12-C14 ${path}" 1 "$(verdict "${why}")" "the verdict must name the path and say why"
  done_run
done

for path in crates/wolf-core/src/nvim.rs crates/wolf-ffi/src/lib.rs \
  crates/wolf-ffi/generated/wolf-ffi.swift crates/wolf-gnome/src/overlays/picker.rs \
  crates/wolf-gnome/tests/smoke_headless/main.rs; do
  fresh
  comment "${path}"
  helper_run "C15 ${path}" "${base}"
  want_status "C15 ${path}" 1 "a skipped test or step reads ${path} as text, comments included"
  why="${path} changed since ${base} and is read as text by a test or a step that a change of"
  why="${why} comments alone skips"
  want_line "C15 ${path}" 1 "$(verdict "${why}")" "the verdict must name the path and say why"
  done_run
done

fresh
chmod +x "${repo}/src/main.rs"
helper_run "C16 a mode change" "${base}"
want_status "C16" 1 "src/main.rs became executable, a change no comparison of text sees"
want_line "C16" 1 "$(verdict "src/main.rs changed since ${base} and changed its mode or type")" \
  "the verdict must name the path and say why"
done_run
chmod -x "${repo}/src/main.rs"

for how in markdown nothing; do
  fresh
  if [[ "${how}" == markdown ]]; then
    put README.md $'# Readme\n\nEdited.\n'
  fi
  helper_run "C17 ${how}" "${base}"
  want_status "C17 ${how}" 1 \
    "with no source compared the change is not one of comments; markdown_only.sh judges the rest"
  want_line "C17 ${how}" 1 \
    "$(verdict "no Rust or Swift file changed since ${base}, so no comment was compared")" \
    "the verdict must say that no source was compared"
  done_run
done

# ---- C18–C21: errors and order ----

fresh
helper_run "C18 a base that names no commit" no-such-ref
want_status "C18" 2 "no-such-ref names no commit, so the change cannot be measured"
want_empty "C18" "${out}" "an error gives no verdict, which a caller could read as one"
want_err_line "C18" \
  "ERROR: no-such-ref names no commit, so the change since it cannot be measured" \
  "the error must name the base"
done_run

fresh
helper_run "C19 no argument"
want_status "C19" 2 "BASE is required; any other status means the helper went on without one"
want_err_prefix "C19" "a usage error must say what the helper takes"
done_run

fresh
put src/main.rs "${main_rs//word/term}"
put src/new.rs $'// New.\nfn new() {}\n'
helper_run "C20 every path checked before any comparison" "${base}"
want_status "C20" 1 "src/new.rs is new"
want_line "C20" 1 "$(verdict "src/new.rs changed since ${base} and is new")" \
  "src/main.rs's token change is refused only by a comparison, so naming it means a doc-lint run" \
  "came before every path was checked"
done_run

printf '#!/bin/sh\nexit 3\n' >"${root}/doc-lint-3"
chmod +x "${root}/doc-lint-3"
fresh
put src/main.rs "${main_comments}"
DOC_LINT="${root}/doc-lint-3"
helper_run "C21 a doc-lint that exits 3" "${base}"
DOC_LINT=""
want_status "C21" 2 "same-code exits 0 or 1, so 3 is a failure of the tool and no verdict"
want_err_line "C21" "ERROR: doc-lint same-code exited 3 on src/main.rs" \
  "the error must name the status and the path"
done_run

# ---- G1–G5: gates.sh on each branch ----

for branch in Linux Darwin; do
  if [[ "${branch}" == Linux ]]; then
    build_re='^cargo build( |$)'
    test_re='^cargo nextest run( |$)'
    same_re='^cargo run --locked --quiet --manifest-path tools/doc-lint/Cargo\.toml -- same-code '
    skipped="build local-hop nvim-probe-test package package-layout package-smokes package-wolf"
    skipped="${skipped} package-wolf-tests page-cost-test test webview-probe-test writeback"
    ran="clippy doctest rustdoc-links fmt"
  else
    build_re='^bazel build( .*)? //\.\.\.$'
    test_re='^bazel test( .*)? //\.\.\.$'
    same_re='^bazel run --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint'
    same_re="${same_re} -- same-code "
    skipped="build local-hop nvim-probe-test page-cost-test test webview-probe-test"
    ran="lint lint-rust fmt-gnome"
  fi

  fresh
  put src/main.rs "${main_comments}"
  put README.md $'# Readme\n\nEdited.\n'
  gates_run "G1 ${branch}: comments and Markdown" "${branch}" "${base}"
  want_status "G1 ${branch}" 0 "every step it runs is a stub that exits 0"
  want_skipped "G1 ${branch}" \
    "a change of comments alone skips the steps that build, run, package or probe the code" \
    ${skipped}
  for step in ${ran}; do
    want_out_line "G1 ${branch}" "${step} 0" \
      "${step} formats, lints or checks a comment, so a change of comments must still run it"
  done
  want_line_prefix "G1 ${branch}" 2 "comments_only: every path changed since" \
    "gates.sh must run the comment helper after the Markdown helper refuses"
  want_calls "G1 ${branch}" no build "${build_re}" "a change of comments alone must not build"
  want_calls "G1 ${branch}" no test "${test_re}" "a change of comments alone must not run the tests"
  want_calls "G1 ${branch}" yes same-code "${same_re}" \
    "the helper must compare src/main.rs through this platform's doc-lint"
  done_run

  gates_run "G2 ${branch}: no base" "${branch}"
  want_status "G2 ${branch}" 0 "every step is a stub that exits 0"
  want_skipped "G2 ${branch}" "a run with no base skips no step"
  want_no_out "G2 ${branch}" '^comments_only:' \
    "gates.sh ran the comment helper with no WOLF_GATES_BASE set, as a person's run sets none"
  want_out_line "G2 ${branch}" "build 0" "a run with no base must build"
  done_run

  fresh
  put src/new.rs $'// New.\nfn new() {}\n'
  gates_run "G3 ${branch}: a new file" "${branch}" "${base}"
  want_status "G3 ${branch}" 0 "every step is a stub that exits 0"
  want_skipped "G3 ${branch}" "a change with a new source skips no step"
  want_line "G3 ${branch}" 2 "$(verdict "src/new.rs changed since ${base} and is new")" \
    "the comment helper's verdict must name the path that refuses"
  done_run

  fresh
  put README.md $'# Readme\n\nEdited.\n'
  gates_run "G4 ${branch}: Markdown alone" "${branch}" "${base}"
  want_status "G4 ${branch}" 0 "every step it runs is a stub that exits 0"
  want_no_out "G4 ${branch}" '^comments_only:' \
    "gates.sh ran the comment helper on a change the Markdown helper accepted"
  markdown_steps="$(sed -n -e 's/^markdown_steps="\(.*\)"$/\1/p' "${repo}/gates.sh")"
  checks=$((checks + 1))
  if [[ -z "${markdown_steps}" ]]; then
    fail "G4 ${branch}: gates.sh holds no markdown_steps=\"...\" line to read the steps from"
  fi
  awk 'NF == 2 && $1 ~ /^[a-z0-9-]+$/ && ($2 == "skipped" || $2 ~ /^[0-9]+$/)' "${out}" \
    >"${root}/steps"
  checks=$((checks + 1))
  if [[ ! -s "${root}/steps" ]]; then
    fail "G4 ${branch}: stdout holds no step line"
  fi
  while read -r step result; do
    checks=$((checks + 1))
    case " ${markdown_steps} " in
      *" ${step} "*)
        if [[ "${result}" == skipped ]]; then
          fail "G4 ${branch}: ${step} skipped, but it reads Markdown and a change of it runs it"
        fi
        ;;
      *)
        if [[ "${result}" != skipped ]]; then
          fail "G4 ${branch}: '${step} ${result}', but a change of Markdown alone skips every" \
            "step outside markdown_steps"
        fi
        ;;
    esac
  done <"${root}/steps"
  done_run

  fresh
  put src/main.rs "${main_comments}"
  gates_run "G5 ${branch}: a base that names no commit" "${branch}" no-such-ref
  want_status "G5 ${branch}" 0 "every step is a stub that exits 0"
  want_skipped "G5 ${branch}" "a base that names no commit measures no change, so skips no step"
  want_no_out "G5 ${branch}" '^comments_only:' \
    "gates.sh ran the comment helper after the Markdown helper's error"
  done_run
done

if [[ "${failures}" -gt 0 ]]; then
  echo "comments_only_test: ${failures} failure(s) across ${checks} assertion(s)" >&2
  exit 1
fi
echo "comments_only_test: all ${checks} assertion(s) passed"
