#!/usr/bin/env bash
# Runs scripts in a page loaded into the platform's web view, WKWebView or WebKitGTK.
# Options, output and exit statuses: tools/README.md. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "${here}/.." && pwd)"
usage='webview-probe.sh [--size WIDTHxHEIGHT] [--root-style STYLE] [--theme NAME] (--html FILE | --markdown FILE) STEP...
STEP is --js BODY or --js-file FILE'

if [[ "${WOLF_DEV_SHELL:-}" != 1 ]]; then
  echo "webview-probe.sh: run it in the dev shell:" \
    "nix develop --command tools/webview-probe.sh ..." >&2
  exit 2
fi

usage_error() {
  echo "webview-probe.sh: $1" >&2
  echo "${usage}" >&2
  exit 2
}

readable() {
  if [[ ! -f "$2" || ! -r "$2" ]]; then
    usage_error "$1 '$2' is not a readable regular file"
  fi
}

kind=""
page=""
size=""
root_style=""
root_style_set=0
theme=""
step_kinds=()
step_values=()
while [[ "$#" -gt 0 ]]; do
  option="$1"
  case "${option}" in
    --html | --markdown | --size | --root-style | --theme | --js | --js-file) ;;
    *) usage_error "unknown option '${option}'" ;;
  esac
  if [[ "$#" -lt 2 ]]; then
    usage_error "${option} needs a value"
  fi
  value="$2"
  shift 2
  case "${option}" in
    --html | --markdown)
      if [[ -n "${kind}" ]]; then
        usage_error "give one page, --html or --markdown, once"
      fi
      readable "${option}" "${value}"
      kind="${option#--}"
      page="${value}"
      ;;
    --size)
      if [[ -n "${size}" ]]; then
        usage_error "--size given twice"
      fi
      if [[ ! "${value}" =~ ^([0-9]{1,4})x([0-9]{1,4})$ ]] \
        || ((10#${BASH_REMATCH[1]} == 0 || 10#${BASH_REMATCH[2]} == 0)); then
        usage_error "--size '${value}' is not WIDTHxHEIGHT, each from 1 to 9999"
      fi
      size="$((10#${BASH_REMATCH[1]})) $((10#${BASH_REMATCH[2]}))"
      ;;
    --root-style)
      if [[ "${root_style_set}" == 1 ]]; then
        usage_error "--root-style given twice"
      fi
      root_style="${value}"
      root_style_set=1
      ;;
    --theme)
      if [[ -n "${theme}" ]]; then
        usage_error "--theme given twice"
      fi
      if [[ -z "${value}" ]]; then
        usage_error "--theme needs a theme's name"
      fi
      theme="${value}"
      ;;
    --js)
      step_kinds+=(js)
      step_values+=("${value}")
      ;;
    --js-file)
      readable --js-file "${value}"
      step_kinds+=(file)
      step_values+=("${value}")
      ;;
  esac
done
if [[ -z "${kind}" ]]; then
  usage_error "no page: give --html FILE or --markdown FILE"
fi
if [[ "${kind}" == html && "${root_style_set}" == 1 ]]; then
  usage_error "--root-style applies to --markdown alone"
fi
if [[ "${kind}" == html && -n "${theme}" ]]; then
  usage_error "--theme applies to --markdown alone"
fi
if [[ "${#step_kinds[@]}" -eq 0 ]]; then
  usage_error "no step: give --js BODY or --js-file FILE"
fi
read -r width height <<<"${size:-800 600}"

case "$(uname -s)" in
  Darwin | Linux) ;;
  *)
    echo "webview-probe.sh: unsupported platform $(uname -s)" >&2
    exit 2
    ;;
esac
if [[ "$(uname -s)" == Linux ]]; then
  for tool in cage dbus-run-session; do
    if ! command -v "${tool}" >/dev/null; then
      echo "webview-probe.sh: ${tool} is not on PATH" >&2
      exit 2
    fi
  done
fi

p="$(mktemp -d "${TMPDIR:-/tmp}/webview-probe.XXXXXX")"
trap 'rm -rf "$p"' EXIT

# core renders a buffer with every line ended by a newline, and render_body asks the same.
cp "${page}" "$p/page"
if [[ "${kind}" == markdown && "$(tail -c 1 "$p/page" | wc -l)" -eq 0 ]]; then
  printf '\n' >>"$p/page"
fi

# Each step's body runs in an async function whose awaited value the step answers as JSON.
steps=()
i=0
while [[ "${i}" -lt "${#step_kinds[@]}" ]]; do
  step="$p/step-$((i + 1)).js"
  {
    if [[ "${i}" -eq 0 ]]; then
      echo 'await document.fonts.ready;'
    fi
    echo 'const wolfProbeAnswer = await (async () => {'
    if [[ "${step_kinds[i]}" == js ]]; then
      printf '%s\n' "${step_values[i]}"
    else
      cat "${step_values[i]}"
      echo
    fi
    echo '})();'
    echo 'return JSON.stringify(wolfProbeAnswer) ?? "null";'
  } >"${step}"
  steps+=("${step}")
  i=$((i + 1))
done

# --symlink_prefix=/ makes no bazel-* link, and --lockfile_mode=error never rewrites the lockfile.
darwin_program() {
  cd "${root}" \
    && bazel build --symlink_prefix=/ --lockfile_mode=error //crates/wolf-macos:webview_probe \
    && exec_root="$(bazel info --lockfile_mode=error execution_root)" \
    && program="$(bazel cquery --lockfile_mode=error --output=files \
      //crates/wolf-macos:webview_probe)" \
    && echo "${exec_root}/${program}"
}

# --workspace selects every member, as the gate's build does.
# See notes/tools-decisions.md#the-web-view-probe
linux_program() {
  cd "${root}" \
    && cargo build --locked --quiet --workspace --example webview_probe \
    && target="${CARGO_TARGET_DIR:-target}" \
    && if [[ "${target}" != /* ]]; then target="${root}/${target}"; fi \
    && echo "${target}/debug/examples/webview_probe"
}

if [[ "$(uname -s)" == Darwin ]]; then
  build=darwin_program
else
  build=linux_program
fi
if ! program="$("${build}" 2>"$p/build.log")" || [[ ! -x "${program}" ]]; then
  cat "$p/build.log" >&2
  echo "webview-probe.sh: the build could not build or locate the probe's program" >&2
  exit 2
fi

args=("$p/answers" "$p/error" "${width}" "${height}" "${kind}" "$p/page" "${root_style}"
  "${theme:-traditional}")
status=0
if [[ "$(uname -s)" == Darwin ]]; then
  "${program}" "${args[@]}" "${steps[@]}" </dev/null >"$p/program.log" 2>&1 || status=$?
else
  # The smokes' cage: SMOKE_BUS_CONFIG_TEMPLATE's bus and cage_command's environment.
  # See crates/wolf-gnome/tests/smoke_headless/main.rs
  cat >"$p/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=$p</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
  mkdir "$p/cache" "$p/data" "$p/config"
  env -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY \
    HOME="$p" XDG_RUNTIME_DIR="$p" XDG_CACHE_HOME="$p/cache" XDG_DATA_HOME="$p/data" \
    XDG_CONFIG_HOME="$p/config" GSETTINGS_BACKEND=memory WLR_BACKENDS=headless \
    WLR_LIBINPUT_NO_DEVICES=1 \
    cage -- dbus-run-session --config-file="$p/bus.conf" -- \
    "${program}" "${args[@]}" "${steps[@]}" </dev/null >"$p/program.log" 2>&1 || status=$?
fi

if [[ -f "$p/answers" ]]; then
  cat "$p/answers"
fi
error=""
if [[ -s "$p/error" ]]; then
  error="$(head -n 1 "$p/error")"
fi
case "${status}" in
  0) exit 0 ;;
  1)
    echo "webview-probe.sh: ${error}" >&2
    exit 1
    ;;
  *)
    echo "webview-probe.sh: the program exited ${status}" >&2
    if [[ -n "${error}" ]]; then
      echo "webview-probe.sh: ${error}" >&2
    fi
    tail -n 40 "$p/program.log" >&2
    exit 2
    ;;
esac
