#!/usr/bin/env bash
# Runs markdown_check.sh over testdata/markdown (exit status, rule finding counts), then over
# scratch files of exact sizes (the size warnings) and of exact line lengths (long-line).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
checker="${here}/markdown_check.sh"
data="${here}/testdata/markdown"

if [[ ! -f "${checker}" ]]; then
  echo "FAIL: ${checker} not found (under Bazel it must be in the sh_test data)" >&2
  exit 1
fi
if [[ ! -d "${data}/notes" || ! -d "${data}/other" ]]; then
  echo "FAIL: fixtures not found under ${data} (under Bazel, glob testdata/** into data)" >&2
  exit 1
fi

failures=0
cases=0

fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# expect WANT_EXIT "RULE=COUNT ..." "FILE:LINE:RULE ..." FILE...
# Rules not named in the counts must not fire; files are passed as ./x so ^notes/ cannot match.
expect() {
  local want_exit="$1" counts="$2" located="$3"
  shift 3
  local label="markdown_check.sh $*"
  local before="${failures}"
  local output status=0
  cases=$((cases + 1))

  output="$(cd "${data}" && bash "${checker}" "$@" 2>&1)" || status=$?

  if [[ "${status}" -ne "${want_exit}" ]]; then
    fail "${label}: exit status ${status}, want ${want_exit}"
  fi

  local pair rule count got want_total=0 total
  for pair in ${counts}; do
    rule="${pair%%=*}"
    count="${pair#*=}"
    want_total=$((want_total + count))
    got="$(grep -cF ": [${rule}] " <<<"${output}" || true)"
    if [[ "${got}" -ne "${count}" ]]; then
      fail "${label}: ${got} [${rule}] finding(s), want ${count}"
    fi
  done
  total="$(grep -cE '^[^ ]+:[0-9]+: \[[a-z-]+\] ' <<<"${output}" || true)"
  if [[ "${total}" -ne "${want_total}" ]]; then
    fail "${label}: ${total} finding(s) of any rule, want ${want_total}"
  fi

  local loc file rest line
  for loc in ${located}; do
    file="${loc%%:*}"
    rest="${loc#*:}"
    line="${rest%%:*}"
    rule="${rest#*:}"
    if ! grep -qF "${file}:${line}: [${rule}] " <<<"${output}"; then
      fail "${label}: no [${rule}] finding at ${file}:${line}"
    fi
  done

  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- output of ${label} ----" >&2
    echo "${output}" >&2
    echo "----" >&2
  fi
}

# A valid header, and "now" in prose, which notes/ is exempt from.
expect 0 "" "" ./notes/good.md
expect 1 "notes-header=1" "./notes/missing.md:3:notes-header" ./notes/missing.md
expect 1 "notes-header=1" "./notes/short-sha.md:3:notes-header" ./notes/short-sha.md
expect 0 "" "" ./notes/no-h1.md
expect 0 "" "" ./notes/nested/deep.md
# No line after the H1: reported at line 1 by the end-of-file flush.
expect 1 "notes-header=1" "./notes/empty-after-h1.md:1:notes-header" ./notes/empty-after-h1.md
expect 1 "changelog=1" "./other/changelog.md:3:changelog" ./other/changelog.md
expect 0 "" "" ./other/no-sha.md

# One awk pass over several files: each header finding is blamed on its own file.
expect 1 "notes-header=1" "./notes/empty-after-h1.md:1:notes-header" \
  ./notes/empty-after-h1.md ./notes/good.md
expect 1 "notes-header=2" "./notes/missing.md:3:notes-header ./notes/short-sha.md:3:notes-header" \
  ./notes/missing.md ./notes/no-h1.md ./notes/short-sha.md ./other/no-sha.md

# A capitalised word in prose is reported, with a message suggesting a code span for one naming
# code; the same word inside a code span is exempt.
expect 1 "allcaps=1" "./other/allcaps.md:3:allcaps" ./other/allcaps.md
allcaps_want='./other/allcaps.md:3: [allcaps] "SHOUTS" reads as shouting — write it in backticks'
allcaps_want="${allcaps_want} if it names code, else use bold or lowercase it"
allcaps_out="$(cd "${data}" && bash "${checker}" ./other/allcaps.md 2>&1)" || true
if ! grep -qxF "${allcaps_want}" <<<"${allcaps_out}"; then
  fail "markdown_check.sh ./other/allcaps.md: no line is exactly '${allcaps_want}', so the" \
    "allcaps message does not suggest backticks; output:" $'\n'"${allcaps_out}"
fi

# ---- big-readme -------------------------------------------------------------

scratch="$(mktemp -d "${TEST_TMPDIR:-${TMPDIR:-/tmp}}/markdown_check_test.XXXXXX")"
trap 'rm -rf "${scratch}"' EXIT
tree="${scratch}/tree"
out="${scratch}/stdout"
err="${scratch}/stderr"
label=""
before=0
status=0

# gen FILE BYTES: writes exactly BYTES bytes as lowercase x lines of at most 80 bytes, which no
# rule finds anything in.
gen() {
  mkdir -p "$(dirname "$1")"
  awk -v n="$2" 'BEGIN { for (i = 1; i < n; i++) printf (i % 80 ? "x" : "\n"); printf "\n" }' >"$1"
}

# PATH:BYTES. The root README.md and the guide are over the README limit and under big-file's;
# sub/at/README.md is exactly at the README limit.
SIZES=("README.md:20000" "sub/README.md:15001" "sub/at/README.md:15000" "sub/guide.md:20000")
for s in "${SIZES[@]}"; do
  gen "${tree}/${s%%:*}" "${s#*:}"
  got=$(($(wc -c <"${tree}/${s%%:*}")))
  if [[ "${got}" -ne "${s#*:}" ]]; then
    echo "FAIL: gen wrote ${got} bytes to ${s%%:*}, want ${s#*:}: this host's awk does not" \
      "print the generator's bytes, so the size cases below would test the wrong sizes" >&2
    exit 1
  fi
done

# run_size LIMIT FILE: runs the checker on FILE from the tree's root into ${out} and ${err}, with
# WOLF_MD_MAX_README_BYTES at LIMIT, or unset when LIMIT is empty, and WOLF_MD_MAX_BYTES unset.
run_size() {
  local limit="$1" file="$2"
  label="markdown_check.sh ${file}${limit:+ (WOLF_MD_MAX_README_BYTES=${limit})}"
  cases=$((cases + 1))
  before="${failures}"
  status=0
  (
    cd "${tree}"
    unset WOLF_MD_MAX_README_BYTES WOLF_MD_MAX_BYTES
    if [[ -n "${limit}" ]]; then export WOLF_MD_MAX_README_BYTES="${limit}"; fi
    exec bash "${checker}" "${file}"
  ) </dev/null >"${out}" 2>"${err}" || status=$?
}

# expect_exit0: every tree file is free of findings and the size limits only warn.
expect_exit0() {
  if [[ "${status}" -ne 0 ]]; then
    fail "${label}: exit status ${status}, want 0. 1 means a size warning set the exit status" \
      "or a rule fired on the generated x lines; any other that the checker did not run through"
  fi
}

# expect_readme WANT WHY: the stdout lines holding [big-readme] are exactly WANT, or none if empty.
expect_readme() {
  local want="$1" got
  shift
  got="$(grep -F '[big-readme]' "${out}" || true)"
  if [[ "${got}" != "${want}" ]]; then
    fail "${label}: the [big-readme] lines are '${got}', want '${want}': $*"
  fi
}

done_case() {
  if [[ "${failures}" -ne "${before}" ]]; then
    echo "---- ${label} (exit ${status}) ----" >&2
    echo "-- stdout:" >&2
    cat "${out}" >&2
    echo "-- stderr:" >&2
    cat "${err}" >&2
    echo "----" >&2
  fi
}

# M1a, M1b. A README one byte over the default limit warns, and the exit status stays 0.
run_size "" ./sub/README.md
expect_exit0
want_line="./sub/README.md: warning: [big-readme] 15001 bytes exceeds the 15000-byte ceiling"
expect_readme "${want_line}" \
  "none means a 15001-byte README passes the default limit; another line that the path, the" \
  "size or the ceiling is misreported"
done_case

# M2. A README exactly at the limit is within it.
run_size "" ./sub/at/README.md
expect_exit0
expect_readme "" "a line means a 15000-byte README warns at a 15000-byte limit"
done_case

# M3, M4. The root README.md is exempt, under both spellings the gates may pass.
run_size "" README.md
expect_exit0
expect_readme "" "a line means the root README, passed as README.md, is held to the README limit"
done_case

run_size "" ./README.md
expect_exit0
expect_readme "" "a line means the root README, passed as ./README.md, is held to the README limit"
done_case

# M5. Another Markdown file between the README limit and big-file's gets no warning.
run_size "" ./sub/guide.md
expect_exit0
got="$(grep -F ': warning: [' "${out}" || true)"
if [[ -n "${got}" ]]; then
  fail "${label}: warning line(s) '${got}' for a 20000-byte guide.md, want none. A [big-readme]" \
    "means a file not named README.md is held to the README limit; a [big-file] that big-file's" \
    "limit is under 20000 bytes"
fi
done_case

# M6a, M6b. WOLF_MD_MAX_README_BYTES moves the limit both ways.
run_size 14999 ./sub/at/README.md
expect_exit0
want_line="./sub/at/README.md: warning: [big-readme] 15000 bytes exceeds the 14999-byte ceiling"
expect_readme "${want_line}" \
  "none means the variable does not lower the limit; another line that the path, the size or" \
  "the ceiling is misreported"
done_case

run_size 15001 ./sub/README.md
expect_exit0
expect_readme "" "a line means the variable does not raise the limit from 15000 to 15001"
done_case

# ---- long-line --------------------------------------------------------------

lines="${scratch}/lines"
mkdir -p "${lines}"

# xs N: prints N lowercase x, which no rule but long-line finds anything in.
xs() {
  awk -v n="$1" 'BEGIN { for (i = 0; i < n; i++) printf "x" }'
}

{ printf '# L\n\n'; xs 601; printf '\n'; } >"${lines}/line-601.md"
{ printf '# L\n\n'; xs 600; printf '\n'; } >"${lines}/line-600.md"
{ printf '# L\n\n| '; xs 597; printf ' |\n'; } >"${lines}/table-601.md"
{ printf '# L\n\n```\n'; xs 601; printf '\n```\n'; } >"${lines}/fence-601.md"

# FILE:LINE:LENGTH of the line each case below measures.
LENGTHS=("line-601.md:3:601" "line-600.md:3:600" "table-601.md:3:601" "fence-601.md:4:601")
for l in "${LENGTHS[@]}"; do
  file="${l%%:*}"
  rest="${l#*:}"
  got="$(awk -v n="${rest%%:*}" 'FNR == n { print length($0) }' "${lines}/${file}")"
  if [[ "${got}" != "${rest#*:}" ]]; then
    echo "FAIL: line ${rest%%:*} of ${file} is '${got}' bytes, want ${rest#*:}: the cases below" \
      "would test the wrong lengths" >&2
    exit 1
  fi
done

# run_line FILE: runs the checker on FILE from ${lines} into ${out} and ${err}, with
# WOLF_MD_MAX_LINE unset, so that the default limit is the one measured.
run_line() {
  label="markdown_check.sh $1"
  cases=$((cases + 1))
  before="${failures}"
  status=0
  (
    cd "${lines}"
    unset WOLF_MD_MAX_LINE
    exec bash "${checker}" "$1"
  ) </dev/null >"${out}" 2>"${err}" || status=$?
}

# expect_findings STATUS WANT WHY...: the exit status is STATUS and the finding lines are exactly
# WANT, or none if it is empty.
expect_findings() {
  local want_status="$1" want="$2" got
  shift 2
  if [[ "${status}" -ne "${want_status}" ]]; then
    fail "${label}: exit status ${status}, want ${want_status}: $*"
  fi
  got="$(grep -E '^[^ ]+:[0-9]+: \[[a-z-]+\] ' "${out}" || true)"
  if [[ "${got}" != "${want}" ]]; then
    fail "${label}: the finding lines are '${got}', want '${want}': $*"
  fi
}

# L1. A 601-byte line fails at the default limit.
run_line ./line-601.md
expect_findings 1 \
  "./line-601.md:3: [long-line] line is 601 chars (max 600); split the paragraph" \
  "exit 0 and no line mean the default limit is over 600; another line that the path, the line," \
  "the length or the limit is misreported"
done_case

# L2. A 600-byte line is within it.
run_line ./line-600.md
expect_findings 0 "" "a [long-line] line means a 600-byte line fails at the default limit"
done_case

# L3, L4. A table row and a line in a fenced code block are exempt.
run_line ./table-601.md
expect_findings 0 "" "a [long-line] line means a 601-byte table row is held to the line limit"
done_case

run_line ./fence-601.md
expect_findings 0 "" \
  "a [long-line] line means a 601-byte line in a fenced code block is held to the line limit"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "markdown_check_test: ${failures} failure(s) across ${cases} case(s)" >&2
  exit 1
fi
echo "markdown_check_test: all ${cases} case(s) passed"
