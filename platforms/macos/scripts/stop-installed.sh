#!/bin/sh
set -eu

# The caller identifies the old processes before publishing the new app.
if [ "${1:-}" = --wait ]; then
    shift
    for pid do
        kill "$pid" 2>/dev/null || true
    done
    remaining=50
    while :; do
        alive=false
        for pid do
            if kill -0 "$pid" 2>/dev/null; then alive=true; fi
        done
        if [ "$alive" = false ]; then exit 0; fi
        if [ "$remaining" -eq 0 ]; then exit 1; fi
        remaining=$((remaining - 1))
        sleep 0.1
    done
fi

installed="$HOME/Library/Input Methods/FusionIME.app/Contents/MacOS/fusion-imk"
pids=$(/usr/bin/pgrep -u "$(id -u)" -x fusion-imk) || [ "$?" -eq 1 ]
for pid in $pids; do
    if ! command=$(/bin/ps -ww -p "$pid" -o comm=); then
        if [ "${1:-}" = --list ] && kill -0 "$pid" 2>/dev/null; then exit 1; fi
        continue
    fi
    if [ "$command" = "$installed" ]; then
        if [ "${1:-}" = --list ]; then
            printf '%s\n' "$pid"
        else
            kill "$pid" 2>/dev/null || true
        fi
    fi
done
