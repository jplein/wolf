#!/usr/bin/env bash
# Times the page of an edit pane that edits in place, on the long document or a file, in the
# platform's web view through webview-probe.sh: usage below, and tools/README.md. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "${here}/.." && pwd)"
usage='page-cost.sh [--lines N | FILE] [--theme NAME]
Loads into the web view the long document the long_document example of wolf-core prints, of N
lines or of its default count, or FILE, in the theme NAME names, Traditional unless given, runs
page-cost.js in the page, and prints the shape of the document and of the page, then a line per
cost with the best and the median of its runs, in milliseconds.'

# The view and the root style of the readings: a capped page 688 px wide inside 16 px of padding.
size=900x800
root_style='box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;'
root_style="${root_style}padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto"
groups='swap frame patch previewRule neighbours slot replace turns layout typed swapAgain'

if [[ "${WOLF_DEV_SHELL:-}" != 1 ]]; then
  echo "page-cost.sh: run it in the dev shell:" \
    "nix develop --command tools/page-cost.sh ..." >&2
  exit 2
fi

usage_error() {
  echo "page-cost.sh: $1" >&2
  echo "${usage}" >&2
  exit 2
}

lines=""
file=""
theme=""
while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --lines)
      if [[ "$#" -lt 2 ]]; then
        usage_error "--lines needs a value"
      fi
      if [[ ! "$2" =~ ^[0-9]+$ ]]; then
        usage_error "--lines '$2' is not a line count"
      fi
      lines="$2"
      shift 2
      ;;
    --theme)
      if [[ "$#" -lt 2 || -z "$2" ]]; then
        usage_error "--theme needs a theme's name"
      fi
      theme="$2"
      shift 2
      ;;
    -*) usage_error "unknown option '$1'" ;;
    *)
      if [[ -n "${file}" ]]; then
        usage_error "give one FILE"
      fi
      file="$1"
      shift
      ;;
  esac
done
if [[ -n "${lines}" && -n "${file}" ]]; then
  usage_error "give --lines N or FILE, not both"
fi
if [[ -n "${file}" && ! (-f "${file}" && -r "${file}") ]]; then
  usage_error "FILE '${file}' is not a readable regular file"
fi

p="$(mktemp -d "${TMPDIR:-/tmp}/page-cost.XXXXXX")"
trap 'rm -rf "$p"' EXIT

# Each builds the example as the platform's gate does and runs it with the arguments given.
darwin_document() {
  cd "${root}" \
    && bazel build --symlink_prefix=/ --lockfile_mode=error //crates/wolf-core:long_document \
    && exec_root="$(bazel info --lockfile_mode=error execution_root)" \
    && program="$(bazel cquery --lockfile_mode=error --output=files \
      //crates/wolf-core:long_document)" \
    && "${exec_root}/${program}" "$@"
}

linux_document() {
  cd "${root}" \
    && cargo build --locked --quiet --workspace --example long_document \
    && target="${CARGO_TARGET_DIR:-target}" \
    && if [[ "${target}" != /* ]]; then target="${root}/${target}"; fi \
    && "${target}/debug/examples/long_document" "$@"
}

if [[ -n "${file}" ]]; then
  cp "${file}" "$p/doc.md"
else
  case "$(uname -s)" in
    Darwin) document=darwin_document ;;
    Linux) document=linux_document ;;
    *)
      echo "page-cost.sh: unsupported platform $(uname -s)" >&2
      exit 2
      ;;
  esac
  if ! ("${document}" ${lines:+"${lines}"}) >"$p/doc.md" 2>"$p/build.log"; then
    cat "$p/build.log" >&2
    echo "page-cost.sh: the long_document example did not build or print the document" >&2
    exit 2
  fi
fi
echo "the document: $(($(wc -l <"$p/doc.md"))) lines, $(($(wc -c <"$p/doc.md"))) bytes"

# The scenario's first step declares PREVIEW_PATCH_JS's rule as previewPatch, cut from markdown.rs,
# whose string of it holds no quote or backslash, so its text is the literal's.
rule="$(perl -0ne 'print $1 if /pub const PREVIEW_PATCH_JS: &str = "(.*?)";\n/s' \
  "${root}/crates/wolf-core/src/markdown.rs")"
if [[ -z "${rule}" ]]; then
  echo "page-cost.sh: crates/wolf-core/src/markdown.rs holds no PREVIEW_PATCH_JS to time" >&2
  exit 2
fi
{
  printf 'const previewPatch = (() => {\n%s\nreturn patch;\n})();\n' "${rule}"
  cat "${here}/page-cost.js"
} >"$p/scenario.js"
steps=(--js-file "$p/scenario.js")
for group in ${groups}; do
  steps+=(--js "return window.__wolfPageCost('${group}')")
done
status=0
"${here}/webview-probe.sh" --size "${size}" --root-style "${root_style}" \
  --theme "${theme:-traditional}" --markdown "$p/doc.md" "${steps[@]}" >"$p/answers" || status=$?

# Each answer is a JSON string whose lines' text holds no quote or backslash.
if ! awk '
  !/^".*"$/ { print "page-cost.sh: an answer is no string: " $0 > "/dev/stderr"; bad = 1; next }
  { s = substr($0, 2, length($0) - 2); gsub(/\\n/, "\n", s); print s }
  END { exit bad }
' "$p/answers"; then
  if [[ "${status}" -eq 0 ]]; then
    status=1
  fi
fi
exit "${status}"
