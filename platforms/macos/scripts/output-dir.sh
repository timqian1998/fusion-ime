#!/bin/sh
set -eu

# Use the same copy name as scripts/env.sh. Source env.sh at the repo root first.
case "${CARGO_TARGET_DIR##*/}" in
    target) printf '%s\n' "$FUSION_IME_HOME/macos" ;;
    target-*)
        name=${CARGO_TARGET_DIR##*/}
        printf '%s\n' "$FUSION_IME_HOME/macos-${name#target-}"
        ;;
    *) echo "Unexpected Cargo target directory: $CARGO_TARGET_DIR" >&2; exit 1 ;;
esac
