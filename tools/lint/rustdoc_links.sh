#!/usr/bin/env bash
# The rustdoc-links gate: every intra-doc link, in private items too, must resolve.
# Arguments follow cargo doc's own, as the test's --manifest-path does.
set -euo pipefail
exec env RUSTDOCFLAGS='-D rustdoc::broken_intra_doc_links -A rustdoc::private_intra_doc_links' \
  cargo doc --workspace --no-deps --document-private-items "$@"
