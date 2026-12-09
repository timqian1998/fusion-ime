#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
. ./scripts/env.sh

cargo build --release -p fusion-playground -p fusion-cli

run_dir=$(mktemp -d "$FUSION_IME_HOME/playground-XXXXXX")
log="$run_dir/server.log"
"$CARGO_TARGET_DIR/release/fusion-playground" "$@" </dev/null >"$log" 2>&1 &
pid=$!
remaining=15
while [ "$remaining" -gt 0 ]; do
    if ! kill -0 "$pid" 2>/dev/null; then
        cat "$log" >&2
        wait "$pid"
        exit 1
    fi
    url=$(sed -n '1p' "$log")
    case "$url" in
        http://127.0.0.1:[0-9]*/)
            printf 'Playground: %s (PID %s)\n' "$url" "$pid"
            open "$url"
            exit 0
            ;;
    esac
    remaining=$((remaining - 1))
    sleep 1
done
kill "$pid" 2>/dev/null || true
printf 'Playground did not start. See %s\n' "$log" >&2
exit 1
