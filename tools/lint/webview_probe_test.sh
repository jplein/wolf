#!/usr/bin/env bash
# Checks tools/webview-probe.sh against the platform's web view, WKWebView or WebKitGTK.
# gates.sh runs it in both dev shells; bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
probe="${here}/../webview-probe.sh"
if [[ ! -x "${probe}" ]]; then
  echo "FAIL: ${probe} is missing or not executable, so no case can run" >&2
  exit 1
fi

s="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/webview-probe-test.XXXXXX")" && pwd -P)"
trap 'rm -rf "$s"' EXIT

cases=0
failures=0
name=""
status=0
want_exit=""
problems=""
: >"$s/want"

# run_case NAME CMD...: runs CMD with stdin closed, keeping its exit status, stdout and stderr.
run_case() {
  name="$1"
  shift
  cases=$((cases + 1))
  problems=""
  want_exit="?"
  : >"$s/want"
  status=0
  "$@" </dev/null >"$s/out" 2>"$s/err" || status=$?
}

# want_status WANT WHY: the exit status is exactly WANT.
want_status() {
  want_exit="$1"
  if [[ "${status}" -ne "$1" ]]; then
    problems="${problems}; status: $2"
  fi
}

# want_stdout WHY [LINE...]: stdout is exactly the LINEs, each ended by a newline; none means empty.
want_stdout() {
  local why="$1"
  shift
  if [[ "$#" -gt 0 ]]; then
    printf '%s\n' "$@" >"$s/want"
  fi
  if ! cmp -s "$s/want" "$s/out"; then
    problems="${problems}; stdout ${why}"
  fi
}

# want_stderr TEXT WHY: stderr contains TEXT.
want_stderr() {
  if ! grep -qF -e "$1" "$s/err"; then
    problems="${problems}; stderr lacks '$1': $2"
  fi
}

done_case() {
  if [[ -n "${problems}" ]]; then
    failures=$((failures + 1))
    echo "FAIL: ${name}: exit ${status} (want ${want_exit}), stdout '$(tr '\n' '|' <"$s/out")'" \
      "(want '$(tr '\n' '|' <"$s/want")')${problems}" >&2
    echo "-- probe stderr --" >&2
    cat "$s/err" >&2
    echo "----" >&2
  fi
}

printf '%s\n' '<!doctype html><html><body><p>plain</p></body></html>' >"$s/plain.html"
tall='<div style="height:3000px">tall</div>'
printf '%s\n' "<!doctype html><html><body style=\"margin:0\">${tall}</body></html>" >"$s/tall.html"
ran='<script>document.body.setAttribute("data-ran", "yes");</script>'
printf '%s\n' "<!doctype html><html><body><p>x</p>${ran}</body></html>" >"$s/script.html"
printf '%s\n' '# Probe heading' '' 'A paragraph.' >"$s/doc.md"
printf '%s\n' 'return 6 * 7' >"$s/step.js"

# One value of each kind JSON carries, an awaited timer's included, and undefined printed as null.
run_case "each step prints its awaited value as one line of JSON" \
  "${probe}" --html "$s/plain.html" --js 'return 1 + 1' \
  --js 'return await new Promise((done) => setTimeout(() => done("later"), 10))' \
  --js 'return [1, null, "a"]' --js 'return null' --js 'return undefined'
want_status 0 "1: a step failed or answered no string, as undefined's JSON may; 2: a setup failure"
want_stdout "is not 2, \"later\", [1,null,\"a\"], null, null: a value, await or order is off" \
  2 '"later"' '[1,null,"a"]' null null
done_case

# The step before a throw keeps its answer, and the one after it never runs.
run_case "a step that throws exits 1 with its message, after the earlier answers" \
  "${probe}" --html "$s/plain.html" --js 'return 1' \
  --js 'throw new Error("webview_probe_test threw")' --js 'return 3'
want_status 1 "0 means a thrown step passed, 2 a setup failure, other a dropped or wrong status"
want_stdout "is not the one line 1: the first answer was lost, or a step after the throw ran" 1
want_stderr "webview_probe_test threw" "the failure lost WebKit's message for the thrown error"
done_case

# core's page for the Markdown file: an h1 exists only if the file's text was rendered.
run_case "--markdown loads core's rendering of the file" \
  "${probe}" --markdown "$s/doc.md" --js "return document.querySelector('h1').textContent"
want_status 0 "1 means a step failed, as reading a missing h1 does: the text was not rendered"
want_stdout "is not \"Probe heading\": the page's h1 is not the file's heading" '"Probe heading"'
done_case

# The page logic a front-end installs; without it __wolfInPlace is undefined and the step throws.
run_case "--markdown installs the edit pane's page logic" \
  "${probe}" --markdown "$s/doc.md" --js 'return typeof window.__wolfInPlace.metrics'
want_status 0 "1 means a step failed, as reading an undefined window.__wolfInPlace does"
want_stdout "is not \"function\": the page logic is there without its metrics function" \
  '"function"'
done_case

# A 3000 px page in a 300 px view, so a scroll to 100 can land; a step reads what one before did.
run_case "steps run in order against one loaded page" \
  "${probe}" --html "$s/tall.html" --size 400x300 --js 'window.scrollTo(0, 100)' \
  --js 'return window.scrollY'
want_status 0 "a step failed or timed out"
want_stdout "is not null then 100: the steps ran out of order, or each on a fresh page" null 100
done_case

# Neither the default 800x600 nor a square, so a swapped or ignored size shows.
run_case "--size sets the viewport in CSS pixels" \
  "${probe}" --html "$s/plain.html" --size 480x360 \
  --js 'return [window.innerWidth, window.innerHeight]'
want_status 0 "a step failed or timed out"
want_stdout "is not [480,360]: the view's width or height is not the size given" '[480,360]'
done_case

# The page's own script would set data-ran; the p's text shows script.html is the page loaded.
run_case "the page's own script does not run" \
  "${probe}" --html "$s/script.html" \
  --js "return [document.body.getAttribute('data-ran'), document.querySelector('p').textContent]"
want_status 0 "1 means a step failed, as reading a missing p does: script.html did not load"
want_stdout "is not [null,\"x\"]: \"yes\" means the page's script ran, against page script off" \
  '[null,"x"]'
done_case

# preview_page escapes only & and " in the root style, so the attribute is the text given.
run_case "--root-style goes on the Markdown page's root" \
  "${probe}" --markdown "$s/doc.md" --root-style 'max-width: 123px' \
  --js "return document.documentElement.getAttribute('style')"
want_status 0 "a step failed or timed out"
want_stdout "is not \"max-width: 123px\": null means the root style was dropped" \
  '"max-width: 123px"'
done_case

# The answer, 42, is in no argument, only in the file.
run_case "--js-file runs the file's text as a step" \
  "${probe}" --html "$s/plain.html" --js-file "$s/step.js"
want_status 0 "a step failed or timed out"
want_stdout "is not 42: null means the step ran without the file's text" 42
done_case

# Traditional sets the body in Source Serif 4 and Manuscript in iA Writer Mono S.
family="const family = getComputedStyle(document.body).fontFamily.split(',')[0].trim();"
run_case "--theme composes the Markdown page in that theme" \
  "${probe}" --markdown "$s/doc.md" --theme manuscript \
  --js "${family} return family.replace(/^[\"']|[\"']\$/g, '')"
want_status 0 "1 means a step failed; 2 that --theme or its name was refused"
want_stdout "is not \"iA Writer Mono S\": Source Serif 4 means the page is Traditional's" \
  '"iA Writer Mono S"'
done_case

run_case "a --theme no theme has exits 2" \
  "${probe}" --markdown "$s/doc.md" --theme nosuch --js 'return 1'
want_status 2 "0 means a page loaded in some theme for a name no theme has; 1 a step failure"
want_stdout "is not empty: the step ran on a page the probe should have refused"
want_stderr "nosuch" "the refusal does not name the theme it was given"
done_case

run_case "--theme with --html exits 2" \
  "${probe}" --html "$s/plain.html" --theme modern --js 'return 1'
want_status 2 "0 means --theme was taken for an HTML page, which no theme composes"
want_stdout "is not empty: the probe answered instead of refusing"
want_stderr "--theme" "the usage error does not name the option it refuses"
done_case

# A usage error names the option it lacks and stops before building anything.
run_case "a run with no page exits 2" "${probe}" --js 'return 1'
want_status 2 "0 means the probe ran a step with no page given; 1 a step failure, not the refusal"
want_stdout "is not empty: the probe answered instead of refusing"
want_stderr "--html" "the usage error does not name the missing option"
done_case

# Outside the dev shell the probe refuses before building anything.
run_case "a run outside the dev shell exits 2" \
  env -u WOLF_DEV_SHELL "${probe}" --html "$s/plain.html" --js 'return 1'
want_status 2 "0 means the probe ran outside the dev shell; 1 a step failure, not the refusal"
want_stdout "is not empty: the probe answered instead of refusing"
want_stderr "nix develop" "the refusal does not say how to enter the dev shell"
done_case

if [[ "${failures}" -gt 0 ]]; then
  echo "webview_probe_test: ${failures} of ${cases} case(s) failed" >&2
  exit 1
fi
echo "webview_probe_test: all ${cases} case(s) passed"
