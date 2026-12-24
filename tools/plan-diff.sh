#!/usr/bin/env bash
# A regina plan's per-owner edits: `replace` drafts one in the tree, `cut` and `pairs` append an
# owner's block, and `extract` and `apply` carry it out. See tools/README.md#the-plan-diff
set -euo pipefail
# Bytes, never characters, for every length, offset and match below, whatever the caller's locale.
export LC_ALL=C

usage="usage: plan-diff.sh extract PLAN AGENT | plan-diff.sh cut TREE PLAN AGENT PATH..."
usage="${usage} | plan-diff.sh replace FILE OLD NEW"
usage_more="usage: plan-diff.sh pairs TREE PLAN AGENT PATH... | plan-diff.sh apply PLAN AGENT"

die() {
  echo "ERROR: $1" >&2
  exit 2
}

die_usage() {
  echo "ERROR: ${usage}" >&2
  echo "ERROR: ${usage_more}" >&2
  exit 2
}

need_plan() {
  [[ -f "$1" ]] || die "no plan at $1"
}

# block_body PLAN OPEN: the body of PLAN's first block that the line OPEN opens and a line ~~~
# closes; nothing, and exit 1, when no such block is closed.
block_body() {
  awk -v open="$2" '
    $0 == open && !seen { seen = 1; on = 1; next }
    on && $0 == "~~~" { on = 0; closed = 1; next }
    on { body = body $0 "\n" }
    END { if (!closed) exit 1; printf "%s", body }
  ' "$1"
}

extract_block() {
  local plan=$1 agent=$2
  need_plan "${plan}"
  if ! block_body "${plan}" "~~~diff ${agent}"; then
    echo "FAIL: ${plan} has no closed ~~~diff ${agent} block" >&2
    exit 1
  fi
}

cut_block() {
  local tree=$1 plan=$2 agent=$3 top tree_abs path failed=0
  shift 3
  need_plan "${plan}"
  top="$(git rev-parse --show-toplevel)"
  top="$(cd "${top}" && pwd -P)"
  tree_abs="$(cd "${tree}" && pwd -P)"
  # add -N below writes the tree's index, so a tree inside the checkout would write the workspace.
  case "${tree_abs}/" in
    "${top}/"*) die "${tree} is inside the checkout ${top}" ;;
  esac
  if grep -qxF "~~~diff ${agent}" "${plan}"; then
    echo "FAIL: ${plan} already holds a ~~~diff ${agent} block" >&2
    exit 1
  fi
  # Not plain `add -N .`, which stages a deleted file's removal and so drops it from the diff.
  git -C "${tree}" add -N --ignore-removal .
  for path in "$@"; do
    if [[ -z "$(git -C "${tree}" diff --name-only -- "${path}")" ]]; then
      echo "FAIL: ${path}: no change in ${tree}" >&2
      failed=1
    fi
  done
  if [[ "${failed}" -ne 0 ]]; then
    exit 1
  fi
  patch="$(mktemp "${TMPDIR:-/tmp}/plan-diff.XXXXXX")"
  trap 'rm -f "${patch}"' EXIT
  git -C "${tree}" diff --no-color --no-ext-diff --src-prefix=a/ --dst-prefix=b/ -- "$@" >"${patch}"
  if ! (cd "${top}" && git apply --check --stat "${patch}"); then
    echo "FAIL: the ${agent} diff does not apply to ${top}" >&2
    exit 1
  fi
  append_block "${plan}" "diff" "${agent}" "${patch}"
}

# append_block PLAN KIND AGENT BODY: BODY's lines as PLAN's ~~~KIND AGENT block, after a ## Diffs
# heading that it adds when PLAN has none.
append_block() {
  if ! grep -qxF '## Diffs' "$1"; then
    printf '\n## Diffs\n' >>"$1"
  fi
  {
    printf '\n~~~%s %s\n' "$2" "$3"
    cat "$4"
    printf '~~~\n'
  } >>"$1"
}

replace_text() {
  local file=$1 old_file=$2 new_file=$3 path content old new pre
  for path in "${file}" "${old_file}" "${new_file}"; do
    [[ -f "${path}" ]] || die "no file at ${path}"
  done
  # $(...) drops every trailing newline, so a text a heredoc wrote matches mid-line.
  old="$(cat "${old_file}")"
  new="$(cat "${new_file}")"
  [[ -n "${old}" ]] || die "no text in ${old_file}"
  # The x keeps the file's own trailing newlines from $(...).
  content="$(cat "${file}" && printf x)"
  content="${content%x}"
  pre="${content%%"${old}"*}"
  if [[ "${pre}" == "${content}" ]]; then
    echo "FAIL: ${file} does not hold the text of ${old_file}" >&2
    exit 1
  fi
  # From the match's second character on, so that an overlapping second match counts too.
  if [[ "${content:$((${#pre} + 1))}" == *"${old}"* ]]; then
    echo "FAIL: ${file} holds the text of ${old_file} more than once" >&2
    exit 1
  fi
  # Written through the file rather than moved over it, so that it keeps its mode.
  printf '%s%s%s' "${pre}" "${new}" "${content:$((${#pre} + ${#old}))}" >"${file}"
}

# ---- the stage: each file an owner's moves and pairs touch, edited before any is written ----

stage=""
cleanup=()
stage_paths=()
stage_files=()
stage_pairs=()
stage_count=0
found=""
found_index=0
# The plan as the caller named it, for messages, before a mode resolves it against the cwd.
plan_shown=""

new_stage() {
  stage="$(mktemp -d "${TMPDIR:-/tmp}/plan-diff.XXXXXX")"
  cleanup+=("${stage}")
  trap 'rm -rf ${cleanup[@]+"${cleanup[@]}"}' EXIT
  stage_paths=()
  stage_files=()
  stage_pairs=()
  stage_count=0
}

# stage_find PATH: sets found to PATH's staged copy and returns 0, or returns 1 when not staged.
stage_find() {
  local i=0
  while [[ "${i}" -lt "${stage_count}" ]]; do
    if [[ "${stage_paths[${i}]}" == "$1" ]]; then
      found="${stage_files[${i}]}"
      found_index="${i}"
      return 0
    fi
    i=$((i + 1))
  done
  return 1
}

# stage_add PATH: stages PATH as the checkout holds it, or empty when the checkout has no PATH.
stage_add() {
  found="${stage}/f${stage_count}"
  found_index="${stage_count}"
  stage_paths[${stage_count}]="$1"
  stage_files[${stage_count}]="${found}"
  stage_pairs[${stage_count}]=0
  stage_count=$((stage_count + 1))
  if [[ -f "$1" ]]; then
    cat "$1" >"${found}"
  else
    : >"${found}"
  fi
}

# stage_existing PATH: stages PATH unless it is staged already; returns 1 when neither the stage
# nor the checkout holds it.
stage_existing() {
  stage_find "$1" && return 0
  [[ -f "$1" ]] || return 1
  stage_add "$1"
}

# stage_write: every staged file over its path, a new one's directories made, so that it keeps
# the mode of a file that exists.
stage_write() {
  local i=0 path
  while [[ "${i}" -lt "${stage_count}" ]]; do
    path="${stage_paths[${i}]}"
    case "${path}" in
      */*) mkdir -p "${path%/*}" ;;
    esac
    cat "${stage_files[${i}]}" >"${path}"
    i=$((i + 1))
  done
}

# ---- moves ----

move_fail() {
  echo "FAIL: $1: move $2: $3, so nothing was written" >&2
  exit 1
}

# move_one I SOURCE FROM HAS_TO TO DEST HAS_AFTER AFTER: move I of the block, on the stage.
move_one() {
  local i=$1 src=$2 from=$3 has_to=$4 to=$5 dest=$6 has_after=$7 after=$8 status=0
  local passage="${stage}/passage" rest="${stage}/rest" joined="${stage}/joined"
  stage_existing "${src}" || move_fail "${src}" "${i}" "no such file"
  : >"${passage}"
  : >"${rest}"
  PD_FROM="${from}" PD_TO="${to}" PD_HAS_TO="${has_to}" PD_PASSAGE="${passage}" PD_REST="${rest}" \
    awk '
      BEGIN { from = ENVIRON["PD_FROM"]; to = ENVIRON["PD_TO"]; has_to = ENVIRON["PD_HAS_TO"] }
      { line[NR] = $0 }
      $0 == from { nf++; fi = NR }
      has_to == "1" && $0 == to { nt++; ti = NR }
      END {
        if (nf == 0) exit 3
        if (nf > 1) exit 4
        if (has_to == "1") {
          if (nt == 0) exit 5
          if (nt > 1) exit 6
          if (ti <= fi) exit 7
          end = ti
        } else {
          end = NR + 1
        }
        last = end - 1
        while (last > fi && line[last] == "") last--
        for (k = fi; k <= last; k++) print line[k] > ENVIRON["PD_PASSAGE"]
        stop = fi - 1
        if (has_to != "1") while (stop >= 1 && line[stop] == "") stop--
        for (k = 1; k <= stop; k++) print line[k] > ENVIRON["PD_REST"]
        if (has_to == "1") for (k = ti; k <= NR; k++) print line[k] > ENVIRON["PD_REST"]
      }
    ' "${found}" || status=$?
  case "${status}" in
    0) cat "${rest}" >"${found}" ;;
    3) move_fail "${src}" "${i}" "its from heading '${from}' occurs nowhere" ;;
    4) move_fail "${src}" "${i}" "its from heading '${from}' occurs more than once" ;;
    5) move_fail "${src}" "${i}" "its to heading '${to}' occurs nowhere" ;;
    6) move_fail "${src}" "${i}" "its to heading '${to}' occurs more than once" ;;
    7) move_fail "${src}" "${i}" "its to heading '${to}' comes before its from heading" ;;
    *) die "awk exited ${status} on move ${i}" ;;
  esac
  if [[ "${has_after}" != 1 ]]; then
    if stage_find "${dest}" || [[ -e "${dest}" ]]; then
      move_fail "${dest}" "${i}" "the file exists, and a move with no after line makes a new one"
    fi
    stage_add "${dest}"
    cat "${passage}" >"${found}"
    return 0
  fi
  stage_existing "${dest}" || move_fail "${dest}" "${i}" "no such file"
  status=0
  PD_AFTER="${after}" PD_PASSAGE="${passage}" awk '
    BEGIN { after = ENVIRON["PD_AFTER"] }
    { line[NR] = $0 }
    $0 == after { n++; ai = NR }
    END {
      if (n == 0) exit 3
      if (n > 1) exit 4
      for (k = 1; k <= ai; k++) print line[k]
      print ""
      while ((getline text < ENVIRON["PD_PASSAGE"]) > 0) print text
      if (ai < NR && line[ai + 1] != "") print ""
      for (k = ai + 1; k <= NR; k++) print line[k]
    }
  ' "${found}" >"${joined}" || status=$?
  case "${status}" in
    0) cat "${joined}" >"${found}" ;;
    3) move_fail "${dest}" "${i}" "its after line '${after}' occurs nowhere" ;;
    4) move_fail "${dest}" "${i}" "its after line '${after}' occurs more than once" ;;
    *) die "awk exited ${status} on move ${i}" ;;
  esac
}

# stage_moves AGENT BODY: each move of BODY, the plan's ~~~moves AGENT block, on the stage, the
# whole block read before any move runs, so that a malformed one moves nothing.
stage_moves() {
  local agent=$1 body=$2 n=0 i=0 state=none line pass
  local src="" from="" has_to=0 to="" dest="" has_after=0 after=""
  for pass in check run; do
    n=0
    i=0
    state=none
    while IFS= read -r line || [[ -n "${line}" ]]; do
      n=$((n + 1))
      case "${state}:${line}" in
        none:"move "* | into:"move "* | after:"move "*)
          if [[ "${state}" != none && "${pass}" == run ]]; then
            move_one "${i}" "${src}" "${from}" "${has_to}" "${to}" "${dest}" "${has_after}" \
              "${after}"
          fi
          i=$((i + 1))
          src="${line#move }"
          has_to=0
          to=""
          has_after=0
          after=""
          state=move
          ;;
        move:"from #"*)
          from="${line#from }"
          state=from
          ;;
        from:"to #"*)
          to="${line#to }"
          has_to=1
          state=to
          ;;
        from:"into "* | to:"into "*)
          dest="${line#into }"
          state=into
          ;;
        into:"after "*)
          after="${line#after }"
          has_after=1
          state=after
          ;;
        *) die "${plan_shown}: the ~~~moves ${agent} block is malformed at its line ${n}" ;;
      esac
    done <"${body}"
    case "${state}" in
      into | after) ;;
      *) die "${plan_shown}: the ~~~moves ${agent} block is malformed at its line ${n}" ;;
    esac
    if [[ "${pass}" == run ]]; then
      move_one "${i}" "${src}" "${from}" "${has_to}" "${to}" "${dest}" "${has_after}" "${after}"
    fi
  done
}

# ---- pairs ----

# pair_one PATH OLD NEW: the pair on PATH's staged copy, numbered within PATH.
pair_one() {
  local path=$1 old=$2 new=$3 content pre later k
  if ! stage_existing "${path}"; then
    echo "FAIL: ${path}: no such file for its pairs, so nothing was written" >&2
    exit 1
  fi
  k=$((stage_pairs[found_index] + 1))
  stage_pairs[${found_index}]="${k}"
  content="$(cat "${found}" && printf x)"
  content="${content%x}"
  pre="${content%%"${old}"*}"
  if [[ "${pre}" == "${content}" ]]; then
    echo "FAIL: ${path}: pair ${k}: its old text occurs nowhere, so nothing was written" >&2
    exit 1
  fi
  # From the match's second byte on, so that an overlapping second match counts too.
  later="${content:$((${#pre} + 1))}"
  if [[ "${later}" == *"${old}"* ]]; then
    echo "FAIL: ${path}: pair ${k}: its old text occurs more than once, so nothing was written" >&2
    exit 1
  fi
  printf '%s%s%s' "${pre}" "${new}" "${content:$((${#pre} + ${#old}))}" >"${found}"
}

# stage_pairs_from AGENT BODY: each pair of BODY, the plan's ~~~pairs AGENT block, on the stage,
# the whole block read before any pair applies, as for the moves.
stage_pairs_from() {
  local agent=$1 body=$2 n=0 head=0 line path="" old="" new="" nold=0 nnew=0 pass
  for pass in check run; do
    n=0
    head=0
    while IFS= read -r line || [[ -n "${line}" ]]; do
      n=$((n + 1))
      case "${line}" in
        "@@ "*)
          if [[ "${head}" -ne 0 ]]; then
            [[ "${nold}" -gt 0 && -n "${old}" ]] ||
              die "${plan_shown}: the ~~~pairs ${agent} block is malformed at its line ${head}"
            if [[ "${pass}" == run ]]; then
              pair_one "${path}" "${old}" "${new}"
            fi
          fi
          head="${n}"
          path="${line#@@ }"
          old=""
          new=""
          nold=0
          nnew=0
          ;;
        -*)
          [[ "${head}" -ne 0 && "${nnew}" -eq 0 ]] ||
            die "${plan_shown}: the ~~~pairs ${agent} block is malformed at its line ${n}"
          [[ "${nold}" -eq 0 ]] || old="${old}"$'\n'
          old="${old}${line:1}"
          nold=$((nold + 1))
          ;;
        +*)
          [[ "${head}" -ne 0 && "${nold}" -gt 0 ]] ||
            die "${plan_shown}: the ~~~pairs ${agent} block is malformed at its line ${n}"
          [[ "${nnew}" -eq 0 ]] || new="${new}"$'\n'
          new="${new}${line:1}"
          nnew=$((nnew + 1))
          ;;
        *) die "${plan_shown}: the ~~~pairs ${agent} block is malformed at its line ${n}" ;;
      esac
    done <"${body}"
    [[ "${head}" -ne 0 && "${nold}" -gt 0 && -n "${old}" ]] ||
      die "${plan_shown}: the ~~~pairs ${agent} block is malformed at its line ${head}"
    if [[ "${pass}" == run ]]; then
      pair_one "${path}" "${old}" "${new}"
    fi
  done
}

# stage_owner PLAN AGENT: AGENT's moves, then its pairs, on a new stage; returns 1 when PLAN
# closes neither block.
stage_owner() {
  local plan=$1 agent=$2 any=1
  new_stage
  if block_body "${plan}" "~~~moves ${agent}" >"${stage}/moves"; then
    any=0
    stage_moves "${agent}" "${stage}/moves"
  fi
  if block_body "${plan}" "~~~pairs ${agent}" >"${stage}/pairs"; then
    any=0
    stage_pairs_from "${agent}" "${stage}/pairs"
  fi
  return "${any}"
}

apply_owner() {
  local plan=$1 agent=$2 top
  need_plan "${plan}"
  plan_shown="${plan}"
  plan="$(cd "$(dirname "${plan}")" && pwd -P)/$(basename "${plan}")"
  top="$(git rev-parse --show-toplevel)"
  cd "${top}"
  if ! stage_owner "${plan}" "${agent}"; then
    echo "FAIL: ${plan_shown} has no closed ~~~moves ${agent} or ~~~pairs ${agent} block" >&2
    exit 1
  fi
  stage_write
}

# make_pairs PATH OLD NEW: the pairs that turn the file OLD into the file NEW, each holding only
# as much unchanged text, in whole words, as makes its old text occur once where it applies.
make_pairs() {
  local path=$1 old=$2 new=$3 hunks="${stage}/hunks" old_nl=0 new_nl=0
  [[ "$(tail -c 1 "${old}" | od -An -tx1 | tr -d ' \n')" == 0a ]] && old_nl=1
  [[ "$(tail -c 1 "${new}" | od -An -tx1 | tr -d ' \n')" == 0a ]] && new_nl=1
  git diff --no-index --no-color --no-ext-diff --no-textconv -U0 -- "${old}" "${new}" \
    >"${hunks}" || [[ "$?" -eq 1 ]]
  PD_PATH="${path}" PD_OLD="${old}" PD_NEW="${new}" PD_OLD_NL="${old_nl}" PD_NEW_NL="${new_nl}" \
    awk '
      function slurp(file, nl,   text, line, n) {
        text = ""
        n = 0
        while ((getline line < file) > 0) {
          text = (n++ ? text "\n" : "") line
        }
        close(file)
        return (n && nl) ? text "\n" : text
      }
      # starts(text, at): the offset of each line of text, 1-based, into at, and the line count.
      function starts(text, at,   n, i, len) {
        len = length(text)
        n = 1
        at[1] = 1
        for (i = 1; i <= len; i++) if (substr(text, i, 1) == "\n") at[++n] = i + 1
        if (at[n] > len) n--
        at[n + 1] = len + 1
        return n
      }
      function blank(c) { return c == " " || c == "\t" || c == "\n" || c == "\r" }
      function once(text, s,   p) {
        p = index(text, s)
        return p > 0 && index(substr(text, p + 1), s) == 0
      }
      function emit(mark, text,   n, part, k) {
        if (text == "") return
        n = split(text, part, "\n")
        for (k = 1; k <= n; k++) print mark part[k]
      }
      BEGIN {
        path = ENVIRON["PD_PATH"]
        o = slurp(ENVIRON["PD_OLD"], ENVIRON["PD_OLD_NL"] == "1")
        w = slurp(ENVIRON["PD_NEW"], ENVIRON["PD_NEW_NL"] == "1")
        starts(o, os)
        starts(w, ws)
      }
      /^@@ -/ {
        split(substr($2, 2), f, ",")
        a = f[1] + 0
        b = (2 in f) ? f[2] + 0 : 1
        split(substr($3, 2), f, ",")
        c = f[1] + 0
        d = (2 in f) ? f[2] + 0 : 1
        ostart = b ? os[a] : os[a + 1]
        olen = b ? os[a + b] - os[a] : 0
        nstart = d ? ws[c] : ws[c + 1]
        nlen = d ? ws[c + d] - ws[c] : 0
        if (!b && !a) ostart = 1
        if (!d && !c) nstart = 1
        oreg = substr(o, ostart, olen)
        nreg = substr(w, nstart, nlen)
        pp = 0
        while (pp < olen && pp < nlen && substr(oreg, pp + 1, 1) == substr(nreg, pp + 1, 1)) pp++
        ss = 0
        while (ss < olen - pp && ss < nlen - pp &&
               substr(oreg, olen - ss, 1) == substr(nreg, nlen - ss, 1)) ss++
        cur = substr(w, 1, nstart - 1) substr(o, ostart)
        clen = length(cur)
        core = nstart + pp
        coreend = core + olen - pp - ss
        ncore = substr(nreg, pp + 1, nlen - pp - ss)
        l = core
        r = coreend
        while (l > 1 && !blank(substr(cur, l - 1, 1))) l--
        while (r <= clen && !blank(substr(cur, r, 1))) r++
        side = 0
        while (r == l || !once(cur, substr(cur, l, r - l))) {
          if (l == 1 && r > clen) break
          if ((side == 0 && l > 1) || r > clen) {
            while (l > 1 && blank(substr(cur, l - 1, 1))) l--
            while (l > 1 && !blank(substr(cur, l - 1, 1))) l--
          } else {
            while (r <= clen && blank(substr(cur, r, 1))) r++
            while (r <= clen && !blank(substr(cur, r, 1))) r++
          }
          side = 1 - side
        }
        print "@@ " path
        emit("-", substr(cur, l, r - l))
        emit("+", substr(cur, l, core - l) ncore substr(cur, coreend, r - coreend))
      }
    ' "${hunks}"
}

pairs_block() {
  local tree=$1 plan=$2 agent=$3 top tree_abs path old failed=0 i block bytes
  shift 3
  need_plan "${plan}"
  [[ -d "${tree}" ]] || die "no tree at ${tree}"
  plan_shown="${plan}"
  plan="$(cd "$(dirname "${plan}")" && pwd -P)/$(basename "${plan}")"
  tree_abs="$(cd "${tree}" && pwd -P)"
  top="$(git rev-parse --show-toplevel)"
  cd "${top}"
  if grep -qxF "~~~pairs ${agent}" "${plan}"; then
    echo "FAIL: ${plan_shown} already holds a ~~~pairs ${agent} block" >&2
    exit 1
  fi
  # The owner's moves run first, so its pairs start from what they leave.
  stage_owner "${plan}" "${agent}" || true
  for path in "$@"; do
    old="${path}"
    if stage_find "${path}"; then
      old="${found}"
    fi
    if [[ ! -f "${old}" || ! -f "${tree_abs}/${path}" ]]; then
      echo "FAIL: ${path}: new or deleted in ${tree}, so its edit goes in a diff" >&2
      failed=1
    elif [[ ! -s "${old}" ]]; then
      echo "FAIL: ${path}: empty in the checkout, so its edit goes in a diff" >&2
      failed=1
    elif cmp -s "${old}" "${tree_abs}/${path}"; then
      echo "FAIL: ${path}: no change in ${tree}" >&2
      failed=1
    fi
  done
  if [[ "${failed}" -ne 0 ]]; then
    exit 1
  fi
  block="${stage}/block"
  for path in "$@"; do
    old="${path}"
    if stage_find "${path}"; then
      old="${found}"
    fi
    make_pairs "${path}" "${old}" "${tree_abs}/${path}" >>"${block}"
  done
  # Applied as the owner applies them, from the checkout, before the plan holds them.
  stage_moves_and "${plan}" "${agent}" "${block}"
  for path in "$@"; do
    if ! stage_find "${path}"; then
      echo "FAIL: ${path}: the ${agent} moves and pairs do not give ${tree}'s file" >&2
      failed=1
    fi
  done
  i=0
  while [[ "${i}" -lt "${stage_count}" ]]; do
    path="${stage_paths[${i}]}"
    if ! cmp -s "${stage_files[${i}]}" "${tree_abs}/${path}"; then
      echo "FAIL: ${path}: the ${agent} moves and pairs do not give ${tree}'s file" >&2
      failed=1
    fi
    i=$((i + 1))
  done
  if [[ "${failed}" -ne 0 ]]; then
    exit 1
  fi
  bytes="$(wc -c <"${block}" | tr -d ' ')"
  echo "pairs: $(grep -c '^@@ ' "${block}") pair(s) for ${agent} in ${bytes} bytes"
  append_block "${plan}" "pairs" "${agent}" "${block}"
}

# stage_moves_and PLAN AGENT BLOCK: a new stage holding AGENT's moves from PLAN, then BLOCK's pairs.
stage_moves_and() {
  new_stage
  if block_body "$1" "~~~moves $2" >"${stage}/moves"; then
    stage_moves "$2" "${stage}/moves"
  fi
  stage_pairs_from "$2" "$3"
}

case "${1:-}" in
  extract)
    [[ "$#" -eq 3 ]] || die_usage
    extract_block "$2" "$3"
    ;;
  cut)
    [[ "$#" -ge 5 ]] || die_usage
    shift
    cut_block "$@"
    ;;
  replace)
    [[ "$#" -eq 4 ]] || die_usage
    replace_text "$2" "$3" "$4"
    ;;
  pairs)
    [[ "$#" -ge 5 ]] || die_usage
    shift
    pairs_block "$@"
    ;;
  apply)
    [[ "$#" -eq 3 ]] || die_usage
    apply_owner "$2" "$3"
    ;;
  *) die_usage ;;
esac
