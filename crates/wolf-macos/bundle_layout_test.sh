#!/bin/sh
# sh_test asserting Wolf.app's bundled resources, its wolf command and its Finder declarations.
# Reads files and Info.plist and runs bin/wolf once; the app may come as a directory or a zip.

set -eu

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

# Locate the runfiles roots.
RUNFILES_ROOTS=""
[ "${TEST_SRCDIR:-}" != "" ] && RUNFILES_ROOTS="$RUNFILES_ROOTS $TEST_SRCDIR"
[ "${RUNFILES_DIR:-}" != "" ] && RUNFILES_ROOTS="$RUNFILES_ROOTS $RUNFILES_DIR"
[ -d "$0.runfiles" ] && RUNFILES_ROOTS="$RUNFILES_ROOTS $0.runfiles"

# Locate the bundle: prefer an unzipped Wolf.app directory; else a Wolf archive.
APP_DIR=""
APP_ARCHIVE=""
for root in $RUNFILES_ROOTS; do
  [ -d "$root" ] || continue

  # rules_apple 4.5.3 delivers `:Wolf` as a `Wolf.zip` symlink in runfiles; probe the direct
  # paths first (`-e`/`-d` follow symlinks).
  for cand in \
    "$root"/*/crates/wolf-macos/Wolf.app \
    "$root"/crates/wolf-macos/Wolf.app
  do
    if [ -d "$cand" ]; then
      APP_DIR="$cand"
      break
    fi
  done
  [ -n "$APP_DIR" ] && break

  for cand in \
    "$root"/*/crates/wolf-macos/Wolf.zip \
    "$root"/crates/wolf-macos/Wolf.zip
  do
    if [ -e "$cand" ]; then
      APP_ARCHIVE="$cand"
      break
    fi
  done
  [ -n "$APP_ARCHIVE" ] && break

  # Fallbacks: search this runfiles root, following symlinks (-L) since runfiles
  # entries are symlinks into the output tree.
  found_dir=$(find -L "$root" -type d -name 'Wolf.app' 2>/dev/null | head -n 1 || true)
  if [ -n "$found_dir" ]; then
    APP_DIR="$found_dir"
    break
  fi

  # Otherwise an archive (zip/ipa-like) that we unzip below.
  found_zip=$(find -L "$root" -type f \
    \( -name 'Wolf.zip' -o -name 'Wolf.ipa' -o -name 'Wolf.app.zip' \) \
    2>/dev/null | head -n 1 || true)
  if [ -n "$found_zip" ]; then
    APP_ARCHIVE="$found_zip"
    break
  fi
done

if [ -z "$APP_DIR" ] && [ -n "$APP_ARCHIVE" ]; then
  echo "Found app archive: $APP_ARCHIVE"
  UNPACK_DIR=$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/wolf_app_unpack.$$")
  mkdir -p "$UNPACK_DIR"
  command -v unzip >/dev/null 2>&1 || fail "need 'unzip' to extract $APP_ARCHIVE but it is not available"
  unzip -q -o "$APP_ARCHIVE" -d "$UNPACK_DIR" || fail "failed to unzip $APP_ARCHIVE"
  APP_DIR=$(find "$UNPACK_DIR" -type d -name 'Wolf.app' 2>/dev/null | head -n 1 || true)
  [ -n "$APP_DIR" ] || fail "unzipped $APP_ARCHIVE but found no Wolf.app inside $UNPACK_DIR"
fi

[ -n "$APP_DIR" ] || fail "could not locate Wolf.app (directory or archive) in runfiles. Searched roots:${RUNFILES_ROOTS:- (none)}"

echo "Located bundle: $APP_DIR"

RES="$APP_DIR/Contents/Resources"
[ -d "$RES" ] || fail "bundle has no Contents/Resources directory: $RES"

# (a) Contents/Resources/nvim/bin/nvim exists and is executable.
NVIM="$RES/nvim/bin/nvim"
[ -f "$NVIM" ] || fail "expected bundled nvim binary at $NVIM, but it is missing"
[ -x "$NVIM" ] || fail "bundled nvim binary is not executable (exec bit lost?): $NVIM"
echo "PASS check (a): $NVIM exists and is executable"

# (b) Contents/Resources/nvim/lib/nvim/parser/markdown.so exists.
MARKDOWN_SO="$RES/nvim/lib/nvim/parser/markdown.so"
[ -f "$MARKDOWN_SO" ] || fail "expected treesitter parser at $MARKDOWN_SO, but it is missing"
echo "PASS check (b): $MARKDOWN_SO exists"

# (c) Contents/Resources/nvim/share/nvim/runtime is a directory.
RUNTIME_DIR="$RES/nvim/share/nvim/runtime"
[ -d "$RUNTIME_DIR" ] || fail "expected runtime directory at $RUNTIME_DIR, but it is missing or not a directory"
echo "PASS check (c): $RUNTIME_DIR exists and is a directory"

# (d) Contents/Resources/init.lua is a regular file.
INIT_LUA="$RES/init.lua"
[ -f "$INIT_LUA" ] || fail "expected captive config at $INIT_LUA, but it is missing or not a regular file"
echo "PASS check (d): $INIT_LUA exists and is a regular file"

# (e) Contents/Resources/orlando/plugin/orlando.lua is a regular file.
ORLANDO_PLUGIN="$RES/orlando/plugin/orlando.lua"
[ -f "$ORLANDO_PLUGIN" ] || fail "expected vendored orlando plugin at $ORLANDO_PLUGIN, but it is missing"
echo "PASS check (e): $ORLANDO_PLUGIN exists"

# (f) Contents/Resources/orlando/lua/orlando/init.lua is a regular file.
ORLANDO_INIT="$RES/orlando/lua/orlando/init.lua"
[ -f "$ORLANDO_INIT" ] || fail "expected vendored orlando module at $ORLANDO_INIT, but it is missing"
echo "PASS check (f): $ORLANDO_INIT exists"

# (g) Contents/Resources/lighthouse/colors/lighthouse.lua is a regular file.
LIGHTHOUSE_COLORS="$RES/lighthouse/colors/lighthouse.lua"
[ -f "$LIGHTHOUSE_COLORS" ] || fail "expected vendored lighthouse colorscheme at $LIGHTHOUSE_COLORS, but it is missing"
echo "PASS check (g): $LIGHTHOUSE_COLORS exists"

# (h) nvim-treesitter carries a markdown query; init.lua lights highlighting and injection from it.
TS_QUERY=""
for cand in \
  "$RES/nvim-treesitter/queries/markdown/injections.scm" \
  "$RES/nvim-treesitter/queries/markdown/highlights.scm"
do
  if [ -f "$cand" ]; then
    TS_QUERY="$cand"
    break
  fi
done
[ -n "$TS_QUERY" ] || fail "expected a vendored nvim-treesitter markdown query under $RES/nvim-treesitter/queries/markdown/, but none is present"
echo "PASS check (h): $TS_QUERY exists"

# (i) nvim-treesitter-textobjects, vendored but inert, in its main-branch self-named Lua layout.
TO_LUA_DIR="$RES/nvim-treesitter-textobjects/lua/nvim-treesitter-textobjects"
[ -d "$TO_LUA_DIR" ] || fail "expected vendored textobjects Lua module dir at $TO_LUA_DIR, but it is missing or not a directory"
echo "PASS check (i): $TO_LUA_DIR exists and is a directory"

# (j) Curated compiled parsers: go/rust/typescript/tsx/json are required and non-empty;
# swift/kotlin/java are optional under the drop-and-log policy.
for lang in go rust typescript tsx json; do
  so="$RES/parsers/parser/$lang.so"
  [ -f "$so" ] || fail "expected bundled compiled parser at $so, but it is missing"
  [ -s "$so" ] || fail "bundled compiled parser $so exists but is EMPTY (zero bytes)"
  echo "PASS check (j:$lang): $so exists and is non-empty"
done
for lang in swift kotlin java; do
  so="$RES/parsers/parser/$lang.so"
  if [ -f "$so" ] && [ -s "$so" ]; then
    echo "NOTE: optional bundled parser $so is present and non-empty"
  else
    echo "NOTE: optional bundled parser parsers/parser/$lang.so is MISSING or empty (drop+LOG policy — acceptable; see bazel/treesitter-parsers/README.md#dropping-a-grammar)"
  fi
done

# (k)-(n) The four JetBrains Mono TTFs, registered with CoreText; each a non-empty file.
for entry in \
  "k:JetBrainsMono-Regular.ttf" \
  "l:JetBrainsMono-Italic.ttf" \
  "m:JetBrainsMono-Bold.ttf" \
  "n:JetBrainsMono-BoldItalic.ttf"
do
  label="${entry%%:*}"
  ttf="${entry#*:}"
  FONT="$RES/fonts/$ttf"
  [ -f "$FONT" ] || fail "expected bundled font at $FONT, but it is missing"
  [ -s "$FONT" ] || fail "bundled font $FONT exists but is EMPTY (zero bytes)"
  echo "PASS check ($label): $FONT exists and is non-empty"
done

# (o) fonts/OFL.txt, the license shipped with the JetBrains Mono TTFs; a non-empty file.
FONT_LICENSE="$RES/fonts/OFL.txt"
[ -f "$FONT_LICENSE" ] || fail "expected bundled font license at $FONT_LICENSE, but it is missing"
[ -s "$FONT_LICENSE" ] || fail "bundled font license $FONT_LICENSE exists but is EMPTY (zero bytes)"
echo "PASS check (o): $FONT_LICENSE exists and is non-empty"

# (p)-(s) The four iA Writer Mono S TTFs, the default grid font, sharing fonts/ with JetBrains Mono.
for entry in \
  "p:iAWriterMonoS-Regular.ttf" \
  "q:iAWriterMonoS-Italic.ttf" \
  "r:iAWriterMonoS-Bold.ttf" \
  "s:iAWriterMonoS-BoldItalic.ttf"
do
  label="${entry%%:*}"
  ttf="${entry#*:}"
  FONT="$RES/fonts/$ttf"
  [ -f "$FONT" ] || fail "expected bundled font at $FONT, but it is missing"
  [ -s "$FONT" ] || fail "bundled font $FONT exists but is EMPTY (zero bytes)"
  echo "PASS check ($label): $FONT exists and is non-empty"
done

# (t) fonts/LICENSE.md, the iA Writer Mono S license, named LICENSE.md rather than OFL.txt.
IA_FONT_LICENSE="$RES/fonts/LICENSE.md"
[ -f "$IA_FONT_LICENSE" ] || fail "expected bundled iA font license at $IA_FONT_LICENSE, but it is missing"
[ -s "$IA_FONT_LICENSE" ] || fail "bundled iA font license $IA_FONT_LICENSE exists but is EMPTY (zero bytes)"
echo "PASS check (t): $IA_FONT_LICENSE exists and is non-empty"

# (u) rg/rg, the bundled ripgrep behind sidebar search, is executable: this catches exec-bit
# loss through http_archive and copy_to_directory, as check (a) does.
RG="$RES/rg/rg"
[ -f "$RG" ] || fail "expected bundled rg binary at $RG, but it is missing"
[ -x "$RG" ] || fail "bundled rg binary is not executable (exec bit lost?): $RG"
echo "PASS check (u): $RG exists and is executable"

# (v) terminfo/78/xterm-ghostty, the entry sessions get through TERMINFO, in the hex layout macOS's
# ncurses reads; a regular file, so no symlink out of the bundle stands in for it.
TERMINFO_ENTRY="$RES/terminfo/78/xterm-ghostty"
[ -f "$TERMINFO_ENTRY" ] || fail "expected the compiled xterm-ghostty entry at $TERMINFO_ENTRY, but it is missing"
[ ! -L "$TERMINFO_ENTRY" ] || fail "the compiled xterm-ghostty entry $TERMINFO_ENTRY is a symlink, not a regular file"
[ -s "$TERMINFO_ENTRY" ] || fail "the compiled xterm-ghostty entry $TERMINFO_ENTRY exists but is EMPTY (zero bytes)"
echo "PASS check (v): $TERMINFO_ENTRY exists and is a non-empty regular file"

# (w)-(y) Symbols Nerd Font Mono, the Private Use Area icon face, and its two upstream notices;
# fonts/ is shared with the editor families.
for entry in \
  "w:SymbolsNerdFontMono-Regular.ttf:icon font" \
  "x:nerd-fonts-symbols-LICENSE:icon font license (the Nerd Fonts MIT text)" \
  "y:nerd-fonts-symbols-README.md:icon font notice (the icon-set licence table)"
do
  label="${entry%%:*}"
  rest="${entry#*:}"
  name="${rest%%:*}"
  what="${rest#*:}"
  FILE="$RES/fonts/$name"
  [ -f "$FILE" ] || fail "expected bundled $what at $FILE, but it is missing"
  [ -s "$FILE" ] || fail "bundled $what $FILE exists but is EMPTY (zero bytes)"
  echo "PASS check ($label): $FILE exists and is non-empty"
done

# (z) bin/wolf, the command Install wolf Command links, is executable and answers a refused
# invocation with exit 2 and the usage, which it does before it looks for a running Wolf.
WOLF_CLI="$RES/bin/wolf"
[ -f "$WOLF_CLI" ] || fail "expected the bundled wolf command at $WOLF_CLI, but it is missing"
[ -x "$WOLF_CLI" ] || fail "the bundled wolf command is not executable (exec bit lost?): $WOLF_CLI"
cli_status=0
cli_out=$("$WOLF_CLI" --wait 2>&1) || cli_status=$?
[ "$cli_status" -eq 2 ] || fail "'wolf --wait' must exit 2 as a refused invocation; it exited $cli_status saying: $cli_out"
case "$cli_out" in
  *"usage: wolf"*) ;;
  *) fail "'wolf --wait' must print the usage; it printed: $cli_out" ;;
esac
echo "PASS check (z): $WOLF_CLI exists, is executable, and refuses 'wolf --wait' with the usage"

# The Finder declarations of specs/cli-and-file-open.md section 7, read from the built plist.
# plutil key paths split on dots; a dot inside a key is escaped with a backslash.
PLIST="$APP_DIR/Contents/Info.plist"
[ -f "$PLIST" ] || fail "bundle has no Contents/Info.plist: $PLIST"
MD_UTI="net.daringfireball.markdown"

# plist_get <keypath>: the raw value, or an array's count; fails when the key path is absent.
plist_get() {
  /usr/bin/plutil -extract "$1" raw "$PLIST" 2>/dev/null
}

# plist_has <keypath> <value>: whether the string at <keypath>, or one in the array there, is
# <value>.
plist_has() {
  kind=$(/usr/bin/plutil -type "$1" "$PLIST" 2>/dev/null) || return 1
  if [ "$kind" = "array" ]; then
    count=$(plist_get "$1") || return 1
    k=0
    while [ "$k" -lt "$count" ]; do
      [ "$(plist_get "$1.$k")" = "$2" ] && return 0
      k=$((k + 1))
    done
    return 1
  fi
  [ "$(plist_get "$1")" = "$2" ]
}

# index_of <array keypath> <field> <value>: the index of the entry whose <field> holds <value>,
# or nothing.
index_of() {
  entries=$(plist_get "$1") || return 0
  e=0
  while [ "$e" -lt "$entries" ]; do
    if plist_has "$1.$e.$2" "$3"; then
      echo "$e"
      return 0
    fi
    e=$((e + 1))
  done
}

# (aa) A document type opens Markdown as an editor at Alternate rank, naming no icon.
MD_DOC=$(index_of CFBundleDocumentTypes LSItemContentTypes "$MD_UTI")
[ -n "$MD_DOC" ] || fail "no CFBundleDocumentTypes entry lists $MD_UTI in LSItemContentTypes"
[ "$(plist_get "CFBundleDocumentTypes.$MD_DOC.LSHandlerRank")" = "Alternate" ] || fail "the Markdown document type must have LSHandlerRank Alternate, so Wolf is offered without claiming the default; it has '$(plist_get "CFBundleDocumentTypes.$MD_DOC.LSHandlerRank" || true)'"
[ "$(plist_get "CFBundleDocumentTypes.$MD_DOC.CFBundleTypeRole")" = "Editor" ] || fail "the Markdown document type must have CFBundleTypeRole Editor"
if plist_get "CFBundleDocumentTypes.$MD_DOC.CFBundleTypeIconFile" >/dev/null; then
  fail "the Markdown document type must name no CFBundleTypeIconFile, so Finder draws its generic icon"
fi
echo "PASS check (aa): CFBundleDocumentTypes.$MD_DOC opens $MD_UTI as an Editor at Alternate, with no icon"

# (ab) A document type opens folders at Alternate rank.
DIR_DOC=$(index_of CFBundleDocumentTypes LSItemContentTypes "public.folder")
[ -n "$DIR_DOC" ] || fail "no CFBundleDocumentTypes entry lists public.folder in LSItemContentTypes"
[ "$(plist_get "CFBundleDocumentTypes.$DIR_DOC.LSHandlerRank")" = "Alternate" ] || fail "the folder document type must have LSHandlerRank Alternate"
echo "PASS check (ab): CFBundleDocumentTypes.$DIR_DOC opens public.folder at Alternate"

# (ac) Markdown is imported, conforming to public.plain-text with both extensions, never exported,
# and names no icon.
MD_TYPE=$(index_of UTImportedTypeDeclarations UTTypeIdentifier "$MD_UTI")
[ -n "$MD_TYPE" ] || fail "UTImportedTypeDeclarations must declare $MD_UTI"
DECL="UTImportedTypeDeclarations.$MD_TYPE"
plist_has "$DECL.UTTypeConformsTo" "public.plain-text" || fail "the imported $MD_UTI must conform to public.plain-text"
for ext in md markdown; do
  plist_has "$DECL.UTTypeTagSpecification.public\\.filename-extension" "$ext" || fail "the imported $MD_UTI must list the filename extension $ext"
done
[ -z "$(index_of UTExportedTypeDeclarations UTTypeIdentifier "$MD_UTI")" ] || fail "$MD_UTI must be imported, not exported: Wolf does not own the type"
for icon in UTTypeIconFile UTTypeIcons; do
  if plist_get "$DECL.$icon" >/dev/null; then
    fail "the imported $MD_UTI must name no icon, but it has $icon"
  fi
done
echo "PASS check (ac): $MD_UTI is imported as public.plain-text with md and markdown, not exported, with no icon"

# (ad), (ae) The bundle version outranks every copy registered before the document types existed.
SHORT_VERSION=$(plist_get CFBundleShortVersionString || true)
[ "$SHORT_VERSION" = "0.2.0" ] || fail "CFBundleShortVersionString must be 0.2.0, so Launch Services prefers this copy over stale ones; it has '$SHORT_VERSION'"
echo "PASS check (ad): CFBundleShortVersionString is 0.2.0"
BUNDLE_VERSION=$(plist_get CFBundleVersion || true)
[ "$BUNDLE_VERSION" = "2" ] || fail "CFBundleVersion must be 2, so Launch Services prefers this copy over stale ones; it has '$BUNDLE_VERSION'"
echo "PASS check (ae): CFBundleVersion is 2"

# (af) toolbar/, the toolbar's pane mode icons: each mode's light and dark file, non-empty.
for mode in edit edit-in-place preview; do
  for look in light dark; do
    ICON="$RES/toolbar/pane-mode-$mode-$look.svg"
    [ -s "$ICON" ] || fail "expected the pane mode control's icon at $ICON, but it is missing or empty"
    echo "PASS check (af:$mode-$look): $ICON exists and is non-empty"
  done
done

echo "PASS: Wolf.app bundles nvim/bin/nvim (executable), the markdown parser, the runtime tree, init.lua, the vendored orlando plugin, the vendored lighthouse colorscheme, the vendored nvim-treesitter + textobjects plugins, the curated compiled treesitter parsers, the JetBrains Mono fonts (4 TTFs + OFL.txt), the iA Writer Mono S fonts (4 TTFs + LICENSE.md), Symbols Nerd Font Mono (TTF + LICENSE + README.md), rg/rg (executable), terminfo/78/xterm-ghostty, bin/wolf (executable), the pane mode icons under toolbar/, the Markdown and folder document types, and version 0.2.0 (2)"
