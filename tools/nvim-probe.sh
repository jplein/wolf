#!/usr/bin/env bash
# Asks the pinned Neovim a question: runs nvim-probe.lua on it, in a scratch directory it removes.
# Options, steps, output and exit statuses: tools/README.md. bash 3.2 safe.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "${WOLF_DEV_SHELL:-}" != 1 ]]; then
  echo "nvim-probe.sh: run it in the dev shell: nix develop --command tools/nvim-probe.sh ..." >&2
  exit 2
fi

p="$(mktemp -d "${TMPDIR:-/tmp}/nvim-probe.XXXXXX")"
trap 'rm -rf "$p"' EXIT

# --symlink_prefix=/ makes no bazel-* link, and --lockfile_mode=error never rewrites the lockfile.
darwin_nvim() {
  cd "${here}/.." \
    && bazel build --symlink_prefix=/ --lockfile_mode=error //bazel/nvim:nvim_tree \
    && root="$(bazel info --lockfile_mode=error execution_root)" \
    && tree="$(bazel cquery --lockfile_mode=error --output=files //bazel/nvim:nvim_tree)" \
    && echo "${root}/${tree}/nvim/bin/nvim"
}

# The two trees init.lua's treesitter gate takes from the environment, which Linux's dev shell sets.
darwin_treesitter() {
  cd "${here}/.." \
    && bazel build --symlink_prefix=/ --lockfile_mode=error \
      //bazel/nvim-treesitter:nvim_treesitter_tree //bazel/treesitter-parsers:parsers_tree \
    && root="$(bazel info --lockfile_mode=error execution_root)" \
    && queries="$(bazel cquery --lockfile_mode=error --output=files \
      //bazel/nvim-treesitter:nvim_treesitter_tree)" \
    && parsers="$(bazel cquery --lockfile_mode=error --output=files \
      //bazel/treesitter-parsers:parsers_tree)" \
    && echo "${root}/${queries}/nvim-treesitter" \
    && echo "${root}/${parsers}/parsers"
}

wolf=0
for a in "$@"; do
  if [[ "${a}" == --wolf ]]; then
    wolf=1
  fi
done

case "$(uname -s)" in
  Linux) nvim="${WOLF_NVIM_BIN:-}" ;;
  Darwin)
    if ! nvim="$(darwin_nvim 2>"$p/bazel.log")"; then
      cat "$p/bazel.log" >&2
      echo "nvim-probe.sh: Bazel could not build or locate //bazel/nvim:nvim_tree" >&2
      exit 2
    fi
    if [[ "${wolf}" == 1 ]]; then
      if ! trees="$(darwin_treesitter 2>"$p/bazel.log")"; then
        cat "$p/bazel.log" >&2
        echo "nvim-probe.sh: Bazel could not build or locate init.lua's treesitter trees" >&2
        exit 2
      fi
      export WOLF_NVIM_TREESITTER_DIR="${trees%%$'\n'*}" WOLF_PARSERS_DIR="${trees#*$'\n'}"
    fi
    ;;
  *)
    echo "nvim-probe.sh: unsupported platform $(uname -s)" >&2
    exit 2
    ;;
esac
if [[ ! -x "${nvim}" ]]; then
  echo "nvim-probe.sh: no executable Neovim at '${nvim}'; on Linux WOLF_NVIM_BIN names it" >&2
  exit 2
fi

# Neovim's state, temporary files and server socket go in the scratch directory too.
status=0
TMPDIR="$p" XDG_RUNTIME_DIR="$p" XDG_STATE_HOME="$p" \
  "${nvim}" --clean -l "${here}/nvim-probe.lua" "$p" "$@" || status=$?
exit "${status}"
