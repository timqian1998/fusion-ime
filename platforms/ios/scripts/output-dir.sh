#!/bin/sh
set -eu

# Match scripts/env.sh for task copies and the main checkout.
case "${CARGO_TARGET_DIR##*/}" in
    target) printf '%s\n' "$FUSION_IME_HOME/ios" ;;
    target-*)
        name=${CARGO_TARGET_DIR##*/}
        printf '%s\n' "$FUSION_IME_HOME/ios-${name#target-}"
        ;;
    *) echo "Unexpected Cargo target directory: $CARGO_TARGET_DIR" >&2; exit 1 ;;
esac
