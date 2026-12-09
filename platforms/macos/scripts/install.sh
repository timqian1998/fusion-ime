#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")/../../.."
. ./scripts/env.sh
output=$(sh platforms/macos/scripts/output-dir.sh)
if [ "$output" != "$FUSION_IME_HOME/macos" ]; then
    echo "Run install.sh from the main checkout to install FusionIME.app." >&2
    exit 1
fi
FUSION_IME_BUNDLE_DICT="$FUSION_IME_HOME/dict" sh platforms/macos/scripts/build.sh

directory="$HOME/Library/Input Methods"
app="$directory/FusionIME.app"
mkdir -p "$directory"
stage=$(mktemp -d "$directory/.fusion-install.XXXXXXXX")
old_pids=
cleanup() {
    if [ -e "$stage/previous.app" ]; then
        if [ ! -e "$app" ]; then
            mv "$stage/previous.app" "$app" || return
        elif [ -n "$old_pids" ]; then
            echo "Previous app retained at $stage/previous.app while the old process may still be running." >&2
            return
        fi
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

/usr/bin/ditto "$output/FusionIME.app" "$stage/FusionIME.app"
/usr/bin/codesign --verify --strict "$stage/FusionIME.app"
if [ ! -d "$stage/FusionIME.app/Contents/Resources/dict" ]; then
    echo "The built app does not contain a dictionary bundle." >&2
    exit 1
fi
if [ -e "$app" ]; then
    old_pids=$(sh platforms/macos/scripts/stop-installed.sh --list)
    mv "$app" "$stage/previous.app"
fi
mv "$stage/FusionIME.app" "$app"
# A rename leaves the old mappings intact. Keep the previous bundle until
# the old processes finish handling SIGTERM and release those mappings.
if ! sh platforms/macos/scripts/stop-installed.sh --wait $old_pids; then
    echo "Installed $app, but the old input method did not exit." >&2
    exit 1
fi
old_pids=
printf 'Installed %s\n' "$app"
