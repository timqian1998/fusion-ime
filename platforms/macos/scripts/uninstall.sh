#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")"
rm -rf "$HOME/Library/Input Methods/FusionIME.app"
sh ./stop-installed.sh
