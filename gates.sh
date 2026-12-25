#!/usr/bin/env bash
# Runs every deterministic quality gate for this platform and reports each one's exit status.
# The output and the exit codes are documented in build.md, under "The verification gate".
set -uo pipefail

trap 'exit 130' INT
trap 'exit 143' TERM

cd "$(dirname "${BASH_SOURCE[0]}")" || exit 2

if [ "$#" -ne 0 ]; then
  echo "gates.sh: takes no arguments" >&2
  exit 2
fi

case "$(uname -s)" in
  Linux) platform=linux ;;
  Darwin) platform=darwin ;;
  *)
    echo "gates.sh: unsupported platform $(uname -s)" >&2
    exit 2
    ;;
esac

logs="$PWD/target/gates"

# Linux only: a short base under /tmp, never nested in nix develop's TMPDIR, for the cage sockets.
# See notes/gates.sh.md#temporary-directory
make_tmpdir() {
  tmp=$(mktemp -d /tmp/wolf-gates.XXXXXX) || exit 2
  trap 'rm -rf "$tmp"' EXIT
  export TMPDIR="$tmp" WOLF_GATES_TMPDIR="$tmp"
}

# Outside the dev shell, enter it once as a child and report what the inner run reports.
# See notes/gates.sh.md#dev-shell-entry
if [ "${WOLF_DEV_SHELL:-}" != 1 ]; then
  if [ -n "${WOLF_GATES_REENTERED:-}" ]; then
    echo "gates.sh: nix develop did not export WOLF_DEV_SHELL; check flake.nix's shellHook" >&2
    exit 2
  fi
  if ! command -v nix >/dev/null 2>&1; then
    echo "gates.sh: nix not found; outside the dev shell gates.sh needs nix to enter it" >&2
    exit 2
  fi
  rm -rf "$logs" || exit 2
  if [ "$platform" = linux ]; then
    make_tmpdir
  fi
  echo "gates.sh: entering the dev shell" >&2
  WOLF_GATES_REENTERED=1 nix --extra-experimental-features 'nix-command flakes' \
    develop --command ./gates.sh
  rc=$?
  if [ ! -d "$logs" ]; then
    echo "gates.sh: nix develop or the inner run failed (exit $rc) before any gate ran" >&2
    exit 2
  fi
  exit "$rc"
fi

rm -rf "$logs" || exit 2
mkdir -p "$logs" || exit 2

if [ "$platform" = linux ]; then
  if [ -n "${WOLF_GATES_TMPDIR:-}" ]; then
    export TMPDIR="$WOLF_GATES_TMPDIR"
  else
    make_tmpdir
  fi
fi

if [ "$platform" = darwin ] && ! xcrun --find swift-format >/dev/null 2>&1; then
  echo "gates.sh: xcrun cannot find swift-format under DEVELOPER_DIR=${DEVELOPER_DIR:-<unset>};" \
    "the gates need the Xcode at /Applications/Xcode.app (under regina, its \`xcode\` key)" >&2
  exit 2
fi

# A change of Markdown alone since WOLF_GATES_BASE runs only the steps that read Markdown.
# See notes/gates.sh.md#markdown-only-changes
markdown_only=0
comments_only=0
if [ -n "${WOLF_GATES_BASE:-}" ]; then
  ./tools/lint/markdown_only.sh "$WOLF_GATES_BASE"
  case $? in
    0) markdown_only=1 ;;
    1) ./tools/lint/comments_only.sh "$WOLF_GATES_BASE" && comments_only=1 ;;
  esac
fi
markdown_steps=" prettier prettier-claude regina-sections markdown markdown-size doc-lint "
# One of comments and Markdown skips only the steps that build, run, package or probe the code.
# See notes/gates.sh.md#comment-only-changes
code_steps=" build writeback webview-probe-test test local-hop nvim-probe-test package"
code_steps="$code_steps package-layout package-smokes package-wolf package-wolf-tests "
code_steps="$code_steps page-cost-test "

status=0
failed=""

run() {
  local name=$1
  shift
  local log="$logs/$name.log"
  local start=$SECONDS
  local rc
  if [ "$markdown_only" = 1 ]; then
    case "$markdown_steps" in
      *" $name "*) ;;
      *)
        echo "$name skipped"
        return 0
        ;;
    esac
  elif [ "$comments_only" = 1 ]; then
    case "$code_steps" in
      *" $name "*)
        echo "$name skipped"
        return 0
        ;;
    esac
  fi
  echo "gates.sh: $name: $*" >"$log"
  "$@" </dev/null >>"$log" 2>&1
  rc=$?
  echo "gates.sh: $name exited $rc after $((SECONDS - start))s" >>"$log"
  echo "$name $rc"
  if [ "$rc" -ne 0 ]; then
    status=1
    failed="$failed $name:$rc"
  fi
}

# A remote run is diagnosed from stdout alone: a short log whole, a long one as excerpt plus tail.
# See notes/gates.sh.md#failure-output
excerpt_patterns='^---- .* stdout ----$|^error(\[E[0-9]+\])?: |^(ERROR|FAIL): '
excerpt_patterns="$excerpt_patterns"'|^==================== Test output for |^Diff in |^\[warn\] '
excerpt_patterns="$excerpt_patterns"'|^ *(FAIL|FAIL \+ LEAK|LEAK-FAIL|TIMEOUT|XFAIL|ABORT|SIG[A-Z0-9]+) \[|^  stderr '

print_failure() {
  local name=$1
  local rc=$2
  local log="$logs/$name.log"
  local lines
  lines=$(($(wc -l <"$log")))
  echo "--- $name (exit $rc): $log ---"
  if [ "$lines" -le 150 ]; then
    cat "$log"
  else
    echo "gates.sh: $lines lines; matching lines with context, then the last 150 lines"
    grep -n -E -A 40 "$excerpt_patterns" "$log" | head -n 400
    echo "gates.sh: last 150 lines"
    tail -n 150 "$log"
  fi
  echo "--- end $name ---"
}

# Crate names only, across every target, so macOS-only deps count. See notes/gates.sh.md#linux-gates
core_deps_cargo() {
  cargo tree --locked -e no-dev -p wolf-core -p wolf-test-support --target all --prefix none \
    --format '{p}' \
    | cut -d ' ' -f 1 | sort -u | ./tools/lint/wolf_core_deps_check.sh
}

# Linux only: builds the package and exports its store path, empty when the build fails, so the
# packaged tests then fail naming a failed build. See notes/gates.sh.md#package-gates
package_build() {
  WOLF_PACKAGE_OUT=$(nix --extra-experimental-features 'nix-command flakes' build .#wolf-gnome \
    --no-link --print-out-paths)
  local rc=$?
  export WOLF_PACKAGE_OUT
  echo "WOLF_PACKAGE_OUT=$WOLF_PACKAGE_OUT"
  return "$rc"
}

# Linux only: as package_build, for the `wolf` package with no GTK.
package_wolf_build() {
  WOLF_PACKAGE_WOLF_OUT=$(nix --extra-experimental-features 'nix-command flakes' build .#wolf \
    --no-link --print-out-paths)
  local rc=$?
  export WOLF_PACKAGE_WOLF_OUT
  echo "WOLF_PACKAGE_WOLF_OUT=$WOLF_PACKAGE_WOLF_OUT"
  return "$rc"
}

# A package step's store path or libtest result lines, on stdout even when it passes, so the log
# names the package and each packaged test that ran. See notes/gates.sh.md#package-gates
print_packaged() {
  [ -f "$logs/$1.log" ] || return 0
  grep -E '^(WOLF_PACKAGE_OUT=|WOLF_PACKAGE_WOLF_OUT=|test .* \.\.\. |test result: )' "$logs/$1.log" | sed "s/^/$1: /"
}

# kind(rule, …) keeps source paths such as libc's glibc/ out. See notes/gates.sh.md#macos-gates
core_deps_bazel() {
  bazel query --lockfile_mode=error --color=no --curses=no \
    'kind(rule, deps(//crates/wolf-core:wolf_core) + deps(//crates/wolf-test-support:wolf_test_support))' \
    | ./tools/lint/wolf_core_deps_check.sh
}

# macOS builds no wolf-gnome, so it names the crate's .rs files to rules_rust's rustfmt, tracked or
# untracked, but for any deleted from the worktree. See notes/gates.sh.md#macos-gates
fmt_gnome() {
  local files=() f
  while IFS= read -r f; do
    if [ -f "$f" ]; then
      files+=("$f")
    fi
  done < <(git ls-files --cached --others --exclude-standard -- 'crates/wolf-gnome/*.rs')
  bazel run "$@" //tools/lint:rustfmt_files.fix -- --check ${files[@]+"${files[@]}"}
}

# Every doc-lint rule, or all but doc-anchor under WOLF_GATES_DOCS_PENDING=1.
# See notes/gates.sh.md#doc-anchor
doc_lint_scope=(--root "$PWD" $(./tools/lint/doc_lint_scope.sh))

# Each Bazel command passes --lockfile_mode=error and each resolving cargo command --locked.
# See notes/gates.sh.md#lockfiles

# Fast to slow, so a formatting slip fails in seconds. See notes/gates.sh.md#gate-order
if [ "$platform" = linux ]; then
  # See notes/gates.sh.md#linux-gates
  run fmt cargo fmt --all -- --check
  run fmt-doc-lint cargo fmt --manifest-path tools/doc-lint/Cargo.toml -- --check
  run prettier prettier --check "**/*.md" "**/*.css"
  run prettier-claude ./tools/lint/prettier_claude.sh
  run regina-sections ./tools/lint/regina_sections_check.sh
  run rust-version ./tools/lint/rust_version_check.sh
  run markdown ./tools/lint/markdown_all.sh
  run markdown-size ./tools/lint/markdown_size_check.sh
  run markdown-check-test ./tools/lint/markdown_check_test.sh
  run markdown-all-test ./tools/lint/markdown_all_test.sh
  run markdown-size-check-test ./tools/lint/markdown_size_check_test.sh
  run prettier-claude-test ./tools/lint/prettier_claude_test.sh
  run regina-sections-check-test ./tools/lint/regina_sections_check_test.sh
  run rust-version-check-test ./tools/lint/rust_version_check_test.sh
  run doc-lint-scope-test ./tools/lint/doc_lint_scope_test.sh
  run markdown-only-test ./tools/lint/markdown_only_test.sh
  run comments-only-test ./tools/lint/comments_only_test.sh
  run wolf-core-deps-check-test ./tools/lint/wolf_core_deps_check_test.sh
  run wolf-gnome-wording ./tools/lint/wolf_gnome_wording_check.sh
  run wolf-gnome-wording-check-test ./tools/lint/wolf_gnome_wording_check_test.sh
  run nvim-test-macro ./tools/lint/nvim_test_macro_check.sh
  run nvim-test-macro-check-test ./tools/lint/nvim_test_macro_check_test.sh
  run falsifier-text ./tools/lint/falsifier_text_check.sh
  run falsifier-text-check-test ./tools/lint/falsifier_text_check_test.sh
  run shared-helpers ./tools/lint/shared_helpers_check.sh
  run shared-helpers-check-test ./tools/lint/shared_helpers_check_test.sh
  run macos-test-tmpdir ./tools/lint/macos_test_tmpdir_check.sh
  run macos-test-tmpdir-check-test ./tools/lint/macos_test_tmpdir_check_test.sh
  run rustfmt-files-test ./tools/lint/rustfmt_files_test.sh
  run dev-shell-test ./tools/lint/dev_shell_test.sh
  run regina-run-clean-test ./tools/lint/regina_run_clean_test.sh
  run plan-diff-test ./tools/lint/plan_diff_test.sh
  run lost-sentences-test ./tools/lint/lost_sentences_test.sh
  run nvim-probe-test ./tools/lint/nvim_probe_test.sh
  run clippy-doc-lint cargo clippy --locked --manifest-path tools/doc-lint/Cargo.toml \
    --all-targets -- -D warnings
  run test-doc-lint cargo test --locked --manifest-path tools/doc-lint/Cargo.toml
  run doc-lint cargo run --locked --quiet --manifest-path tools/doc-lint/Cargo.toml -- \
    "${doc_lint_scope[@]}"
  run wolf-core-deps core_deps_cargo
  run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
  run rustdoc-links-test ./tools/lint/rustdoc_links_test.sh
  run rustdoc-links ./tools/lint/rustdoc_links.sh --locked
  run build cargo build --locked --workspace --all-targets
  # Flush the build's output first, or the tests' file operations stall behind its writeback.
  # See notes/gates.sh.md#linux-gates
  run writeback sync
  # After build, whose output the probe's own build reuses in part.
  # See notes/gates.sh.md#linux-gates
  run webview-probe-test ./tools/lint/webview_probe_test.sh
  run page-cost-test ./tools/lint/page_cost_test.sh
  # nextest runs each test in a process of its own, within .config/nextest.toml's bounds, and runs
  # no doctest, so the doctest step does. See notes/gates.sh.md#linux-gates
  run test cargo nextest run --locked --workspace --no-fail-fast
  run doctest cargo test --locked --workspace --doc --no-fail-fast
  # See notes/gates.sh.md#local-hop
  run local-hop cargo run --locked --release -p wolf-core --example local_hop
  # The package and its #[ignore]d tests last, each a step of its own.
  # See notes/gates.sh.md#package-gates
  run package package_build
  print_packaged package
  run package-layout cargo test --locked --workspace --test packaged_layout -- --ignored
  print_packaged package-layout
  run package-smokes cargo test --locked --workspace --test smoke_headless -- --ignored packaged::
  print_packaged package-smokes
  run package-wolf package_wolf_build
  print_packaged package-wolf
  run package-wolf-tests cargo test --locked --workspace --test packaged_wolf -- --ignored
  print_packaged package-wolf-tests
else
  # See notes/gates.sh.md#macos-gates
  bazel_flags=(--keep_going --color=no --curses=no --show_progress_rate_limit=30
    --lockfile_mode=error)
  test_flags=(--test_output=errors --test_summary=short)
  run prettier prettier --check "**/*.md" "**/*.css"
  run prettier-claude ./tools/lint/prettier_claude.sh
  run regina-sections ./tools/lint/regina_sections_check.sh
  run rust-version ./tools/lint/rust_version_check.sh
  # The markdown checker runs inside lint, which a Markdown-only change skips.
  if [ "$markdown_only" = 1 ]; then
    run markdown bazel test "${bazel_flags[@]}" "${test_flags[@]}" //tools/lint:markdown
  fi
  run markdown-size ./tools/lint/markdown_size_check.sh
  run fmt-gnome fmt_gnome "${bazel_flags[@]}"
  run doc-lint bazel run --lockfile_mode=error --color=no --curses=no //tools/doc-lint:doc_lint \
    -- "${doc_lint_scope[@]}"
  run wolf-core-deps core_deps_bazel
  run lint bazel test "${bazel_flags[@]}" "${test_flags[@]}" //tools/lint:check
  run lint-rust bazel build "${bazel_flags[@]}" --config=lint //...
  run bazelignore ./tools/lint/bazelignore_check.sh
  run build bazel build "${bazel_flags[@]}" //...
  run test bazel test "${bazel_flags[@]}" "${test_flags[@]}" //...
  # See notes/gates.sh.md#local-hop
  run local-hop bazel run "${bazel_flags[@]}" -c opt //crates/wolf-core:local_hop
  # Last, since each probe's bazel info makes the next Bazel build configure its targets again.
  # See notes/gates.sh.md#macos-gates
  run nvim-probe-test ./tools/lint/nvim_probe_test.sh
  run webview-probe-test ./tools/lint/webview_probe_test.sh
  run page-cost-test ./tools/lint/page_cost_test.sh
fi

for entry in $failed; do
  print_failure "${entry%:*}" "${entry##*:}"
done

echo "logs: $logs"
exit "$status"
