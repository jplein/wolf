#!/usr/bin/env bash
# Runner for `bazel run //:refresh_xcode`: makes Bazel detect the installed Xcode again.
# See build.md#after-an-xcode-update
set -euo pipefail

cd "${BUILD_WORKSPACE_DIRECTORY:?run this as: bazel run //:refresh_xcode}"
# --force evaluates every module extension, which under lockfile_mode=update rewrites the lockfile.
exec bazel fetch --configure --force --lockfile_mode=off
