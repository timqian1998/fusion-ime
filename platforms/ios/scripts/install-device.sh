#!/bin/sh
set -eu

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    echo "Usage: $0 <device name or ID>" >&2
    exit 2
fi

CDPATH='' cd "$(dirname "$0")/../../.."
. ./scripts/env.sh
output=$(sh platforms/ios/scripts/output-dir.sh)
app="$output/device/FusionIME.app"
if [ ! -f "$app/embedded.mobileprovision" ] || \
   [ ! -f "$app/PlugIns/FusionKeyboard.appex/embedded.mobileprovision" ]; then
    echo "Sign the device build with platforms/ios/scripts/sign_device.py before installing." >&2
    exit 1
fi
/usr/bin/codesign --verify --deep --strict "$app"
identifier=$(/usr/bin/plutil -extract CFBundleIdentifier raw "$app/Info.plist")
version=$(/usr/bin/plutil -extract CFBundleShortVersionString raw "$app/Info.plist")
build=$(/usr/bin/plutil -extract CFBundleVersion raw "$app/Info.plist")
xcrun devicectl device install app --device "$1" "$app"
printf 'Installed %s %s (%s)\n' "$identifier" "$version" "$build"
