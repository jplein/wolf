#!/usr/bin/env bash
# Checks Markdown files, passed as "$@", against the documentation rules in CLAUDE.md.
# See tools/lint/README.md#what-markdown-checks
set -euo pipefail

# MAX_LINE is CLAUDE.md's paragraph limit, since prettier keeps a paragraph on one line.
MAX_LINE="${WOLF_MD_MAX_LINE:-600}"
MAX_BYTES="${WOLF_MD_MAX_BYTES:-50000}"
MAX_README_BYTES="${WOLF_MD_MAX_README_BYTES:-15000}"

# Acronyms, proper nouns, file names and placeholders such as $ARGUMENTS; any other all-caps word
# without a digit is emphasis. Keep sorted.
ACRONYMS="ABI ANSI API APIs ARC ARGB ARGUMENTS ASCII BMP BSD BUILD CJK CLAUDE CLI CPU CRLF CSS CWD DECISIONS DEL DFS DOM EOF EOL ESC FFI FIFO GDK GNOME GNU GTK GUI GUST HTML HTTP HTTPS IDE IME JSON KVO LLDB LOC LSP MIT MODULE MRU NTP NVIM OCR OFL OOM PID PNG POSIX README RGB RHS RPC RRGGBB RTL SDK SHA SIGKILL SIGTERM SIL SVG TCC TCP TLS TMPDIR TODO TOML TSM TTF TTY URI URL URLs UTF VIMRUNTIME XDG XML YAML ZIP"

# The size limits, which markdown_size_check.sh reads so that one number governs each in both.
if [[ "${1:-}" == "--max-bytes" ]]; then
  echo "${MAX_BYTES}"
  exit 0
fi
if [[ "${1:-}" == "--max-readme-bytes" ]]; then
  echo "${MAX_README_BYTES}"
  exit 0
fi

if [[ "$#" -eq 0 ]]; then
  echo "ERROR: no Markdown files were passed to the checker." >&2
  exit 1
fi

status=0

echo "Checking $# Markdown file(s)..."
echo "  max line: ${MAX_LINE} chars | size warning: ${MAX_BYTES} bytes | README size warning: ${MAX_README_BYTES} bytes"
echo

# Both size limits only warn here; markdown_size_check.sh holds files to them against HEAD.
for f in "$@"; do
  bytes=$(($(wc -c <"${f}")))
  if [[ "${bytes}" -gt "${MAX_BYTES}" ]]; then
    echo "${f}: warning: [big-file] ${bytes} bytes exceeds the ${MAX_BYTES}-byte ceiling"
  fi
  # CLAUDE.md's source-directory README limit: the root README.md, passed from the root, is exempt.
  case "${f}" in
    ./README.md) ;;
    */README.md)
      if [[ "${bytes}" -gt "${MAX_README_BYTES}" ]]; then
        echo "${f}: warning: [big-readme] ${bytes} bytes exceeds the ${MAX_README_BYTES}-byte ceiling"
      fi
      ;;
  esac
done

awk \
  -v max_line="${MAX_LINE}" \
  -v acronyms="${ACRONYMS}" \
  '
BEGIN {
  n = split(acronyms, arr, " ")
  for (i = 1; i <= n; i++) allowed[arr[i]] = 1
  findings = 0
  header_msg = "first line must be: Last verified at commit `<40-hex sha>`."
}

function report(file, line, rule, msg) {
  printf "%s:%d: [%s] %s\n", file, line, rule, msg
  findings++
}

# Report a notes/ file that ended before its verification line, against its own name.
function close_note() {
  if (note_file != "" && note_pending)
    report(note_file, 1, "notes-header", header_msg)
  note_file = ""
  note_pending = 0
}

function is_header(line,   sha) {
  if (line !~ /^Last verified at commit `[0-9a-f]+`\.$/) return 0
  sha = line
  sub(/^Last verified at commit `/, "", sha)
  sub(/`\.$/, "", sha)
  return length(sha) == 40
}

FNR == 1 {
  close_note()
  fence = 0
  in_notes = (FILENAME ~ /(^|\/)notes\//)
  if (in_notes) {
    note_file = FILENAME
    note_pending = 1
  }
}

# ---- notes header ----------------------------------------------------------
# The first line that is neither blank nor a heading must be the verification line.
note_pending && $0 !~ /^[ \t]*$/ && $0 !~ /^(#|##|###|####|#####|######)[ \t]/ {
  note_pending = 0
  if (!is_header($0)) report(FILENAME, FNR, "notes-header", header_msg)
}

# Fenced code blocks are exempt from every content rule.
/^[ \t]*(```|~~~)/ { fence = !fence; next }
fence { next }

{
  # Strip what is not prose: inline code, link/image targets, HTML comments,
  # and bare URLs. Identifiers and paths are not emphasis and not changelog voice.
  prose = $0
  gsub(/`[^`]*`/, " ", prose)
  gsub(/\]\([^)]*\)/, "] ", prose)
  gsub(/<!--.*-->/, " ", prose)
  gsub(/https?:\/\/[^ )]*/, " ", prose)
}

# ---- line length -----------------------------------------------------------
# Table rows are exempt: a wide table is legitimate and prettier aligns it.
length($0) > max_line && $0 !~ /^[ \t]*\|/ {
  report(FILENAME, FNR, "long-line", \
         "line is " length($0) " chars (max " max_line "); split the paragraph")
}

# ---- changelog voice (notes/ is exempt) -------------------------------------
!in_notes {
  low = tolower(prose)
  if (low ~ /(^|[^a-z0-9_])now([^a-z0-9_]|$)/) report(FILENAME, FNR, "changelog", "\"now\"")
  if (low ~ /no longer/)                       report(FILENAME, FNR, "changelog", "\"no longer\"")
  if (low ~ /previously/)                      report(FILENAME, FNR, "changelog", "\"previously\"")
  if (low ~ /(^|[^a-z0-9_])the old([^a-z0-9_]|$)/) report(FILENAME, FNR, "changelog", "\"the old\"")
  if (low ~ /renamed from/)                    report(FILENAME, FNR, "changelog", "\"renamed from\"")
  if (low ~ /this increment/)                  report(FILENAME, FNR, "changelog", "\"this increment\"")
  if (low ~ /used to be/)                      report(FILENAME, FNR, "changelog", "\"used to be\"")
}

# ---- ALL-CAPS emphasis -----------------------------------------------------
{
  rest = prose
  while (match(rest, /[A-Z][A-Z0-9]{2,}/)) {
    tok = substr(rest, RSTART, RLENGTH)
    before = (RSTART > 1) ? substr(rest, RSTART - 1, 1) : " "
    after = substr(rest, RSTART + RLENGTH, 1)
    rest = substr(rest, RSTART + RLENGTH)
    # A digit means an error code, a version, or an identifier (E325, GTK4, X11).
    if (tok ~ /[0-9]/) continue
    if (tok in allowed) continue
    # A letter on either side means this is a run of capitals inside a CamelCase
    # identifier (NSMenu, CGColor, wolfAPIThing), not shouting.
    if (after ~ /[a-z]/) continue
    if (before ~ /[a-zA-Z]/) continue
    report(FILENAME, FNR, "allcaps", "\"" tok "\" reads as shouting — write it in backticks if it names code, else use bold or lowercase it")
  }
}

END {
  close_note()
  if (findings > 0) {
    printf "\n%d finding(s).\n", findings
    exit 1
  }
  print "No findings."
}
' "$@" || status=$?

exit "${status}"
