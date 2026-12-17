#!/usr/bin/env bash
# Builds the Nix packages and runs the ignored tests on them. Never beside another `cargo test`.
# See notes/tools/wolf-package-smoke.sh.md#why-this-script-exists
set -euo pipefail

readonly PACKAGE_ATTR=".#wolf-gnome"
readonly WOLF_PACKAGE_ATTR=".#wolf"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

echo "==> building ${PACKAGE_ATTR}"
# `--no-link` keeps `result` out of the tree and prints the store path for the report.
# A store without the packages' dependency build compiles it first: minutes, not seconds.
WOLF_PACKAGE_OUT="$(nix build "$PACKAGE_ATTR" --no-link --print-out-paths)"
export WOLF_PACKAGE_OUT

if [ -z "$WOLF_PACKAGE_OUT" ] || [ ! -d "$WOLF_PACKAGE_OUT" ]; then
	echo "wolf-package-smoke: nix build produced no usable store path (got '${WOLF_PACKAGE_OUT}')." >&2
	exit 1
fi

echo "==> WOLF_PACKAGE_OUT=${WOLF_PACKAGE_OUT}"

# Layout suite first: no compositor, milliseconds, and a mis-installed tree reports as a missing
# file rather than as a window that never drew.
echo "==> packaged layout assertions"
nix develop --command cargo test -p wolf-gnome --test packaged_layout -- --ignored --nocapture

# The `packaged::` filter selects the ignored `packaged` module of the `smoke_headless` binary.
echo "==> packaged compositor smokes"
nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --ignored --nocapture packaged::

echo "==> building ${WOLF_PACKAGE_ATTR}"
WOLF_PACKAGE_WOLF_OUT="$(nix build "$WOLF_PACKAGE_ATTR" --no-link --print-out-paths)"
export WOLF_PACKAGE_WOLF_OUT

if [ -z "$WOLF_PACKAGE_WOLF_OUT" ] || [ ! -d "$WOLF_PACKAGE_WOLF_OUT" ]; then
	echo "wolf-package-smoke: nix build produced no usable store path (got '${WOLF_PACKAGE_WOLF_OUT}')." >&2
	exit 1
fi

echo "==> WOLF_PACKAGE_WOLF_OUT=${WOLF_PACKAGE_WOLF_OUT}"

echo "==> wolf package assertions"
nix develop --command cargo test -p wolf-gnome --test packaged_wolf -- --ignored --nocapture

echo "==> packaged-artifact evidence complete for ${WOLF_PACKAGE_OUT} and ${WOLF_PACKAGE_WOLF_OUT}"
