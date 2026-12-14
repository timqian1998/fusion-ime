#!/bin/sh
# Package FusionIME.app for distribution (M15): Developer ID signature with
# the hardened runtime, notarized and stapled app inside a signed, notarized
# and stapled disk image.
#
#   sh platforms/macos/scripts/release.sh          signed and notarized dmg
#   sh platforms/macos/scripts/release.sh --local  signed only, for this Mac
#
# FUSION_IME_SIGN_IDENTITY   signing identity; default: the only Developer ID
#                            Application identity in the keychain
# FUSION_IME_NOTARY_PROFILE  notarytool keychain profile; default
#                            fusion-ime-notary (create it with
#                            xcrun notarytool store-credentials)
# FUSION_IME_ATTRIBUTION_ZIP attachment that THIRD_PARTY_NOTICES.md links to;
#                            default $FUSION_IME_HOME/notices/third-party-attribution.zip
set -eu

CDPATH='' cd "$(dirname "$0")/../../.."
. ./scripts/env.sh

local_only=false
case "${1:-}" in
    "") ;;
    --local) local_only=true ;;
    *)
        echo "usage: release.sh [--local]" >&2
        exit 2
        ;;
esac

output=$(sh platforms/macos/scripts/output-dir.sh)
if [ "$output" != "$FUSION_IME_HOME/macos" ]; then
    echo "Run release.sh from the main checkout." >&2
    exit 1
fi

if ! $local_only; then
    for name in LICENSE THIRD_PARTY_NOTICES.md; do
        if [ ! -f "$name" ]; then
            echo "Missing $name. Distribution needs the license and third-party notices (T47);" >&2
            echo "use --local for a signed build for this Mac." >&2
            exit 1
        fi
    done
    attribution=${FUSION_IME_ATTRIBUTION_ZIP:-$FUSION_IME_HOME/notices/third-party-attribution.zip}
    if [ ! -f "$attribution" ]; then
        echo "Missing $attribution, which THIRD_PARTY_NOTICES.md links to (T47)." >&2
        exit 1
    fi
    # Every file in the attachment must match the SHA-256 the notices list.
    entries=$(unzip -Z1 "$attribution")
    if [ -z "$entries" ]; then
        echo "$attribution is empty or unreadable." >&2
        exit 1
    fi
    for entry in $entries; do
        want=$(grep -F "\`$entry\`" THIRD_PARTY_NOTICES.md | sed -n 's/.*SHA-256 `\([0-9a-f]*\)`.*/\1/p' | head -n 1)
        got=$(unzip -p "$attribution" "$entry" | shasum -a 256 | cut -d ' ' -f 1)
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo "$entry in $attribution does not match THIRD_PARTY_NOTICES.md." >&2
            exit 1
        fi
    done
    if [ -n "$(git status --porcelain -- platforms/macos engine data Cargo.toml Cargo.lock LICENSE THIRD_PARTY_NOTICES.md)" ]; then
        echo "Commit the changes under platforms/macos, engine and data before a release." >&2
        exit 1
    fi
fi

identity=${FUSION_IME_SIGN_IDENTITY:-}
if [ -z "$identity" ]; then
    identities=$(security find-identity -v -p codesigning | awk '/"Developer ID Application: / { print $2 }')
    count=$(printf '%s\n' "$identities" | grep -c . || true)
    if [ "$count" -ne 1 ]; then
        echo "Found $count Developer ID Application identities; set FUSION_IME_SIGN_IDENTITY." >&2
        exit 1
    fi
    identity=$identities
fi
profile=${FUSION_IME_NOTARY_PROFILE:-fusion-ime-notary}
if ! $local_only && ! xcrun notarytool history --keychain-profile "$profile" >/dev/null 2>&1; then
    echo "No notarytool credentials named $profile in the keychain. Store them once with:" >&2
    echo "  xcrun notarytool store-credentials $profile --apple-id <Apple ID> --team-id <Team ID>" >&2
    exit 1
fi

FUSION_IME_BUNDLE_DICT="$FUSION_IME_HOME/dict" sh platforms/macos/scripts/build.sh
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$output/FusionIME.app/Contents/Info.plist")
name="FusionIME-$version"
if $local_only; then
    name="$name-local"
fi

release="$FUSION_IME_HOME/release"
mkdir -p "$release"
work=$(mktemp -d "$release/.work.XXXXXXXX")
mounted=
trap 'if [ -n "$mounted" ]; then hdiutil detach -force "$mounted" >/dev/null 2>&1 || true; fi; rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

notarize() {
    result="$work/notary-$(basename "$1").plist"
    xcrun notarytool submit "$1" --keychain-profile "$profile" --wait --output-format plist >"$result" || true
    status=$(/usr/libexec/PlistBuddy -c 'Print :status' "$result" 2>/dev/null || echo unknown)
    if [ "$status" != Accepted ]; then
        echo "Notarization of $(basename "$1") ended with status: $status" >&2
        id=$(/usr/libexec/PlistBuddy -c 'Print :id' "$result" 2>/dev/null || true)
        if [ -n "$id" ]; then
            xcrun notarytool log "$id" --keychain-profile "$profile" >&2 || true
        fi
        exit 1
    fi
}

app="$work/FusionIME.app"
/usr/bin/ditto "$output/FusionIME.app" "$app"
if ! $local_only; then
    for doc in LICENSE THIRD_PARTY_NOTICES.md third-party-attribution.zip; do
        if [ ! -f "$app/Contents/Resources/$doc" ]; then
            echo "The built app lacks Contents/Resources/$doc." >&2
            exit 1
        fi
    done
fi
/usr/bin/codesign --force --options runtime --timestamp --sign "$identity" "$app"
/usr/bin/codesign --verify --strict --deep --verbose=2 "$app"
if ! /usr/bin/codesign --display --verbose=2 "$app" 2>&1 | grep -q '^CodeDirectory .*flags=.*runtime'; then
    echo "The signature lacks the hardened runtime flag." >&2
    exit 1
fi
# The hardened runtime must not break loading the bundled dictionary.
env -u FUSION_IME_HOME "$app/Contents/MacOS/fusion-imk" --self-test-bundled

if ! $local_only; then
    /usr/bin/ditto -c -k --keepParent "$app" "$work/FusionIME.zip"
    notarize "$work/FusionIME.zip"
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
fi

root="$work/dmg"
mkdir "$root"
/usr/bin/ditto "$app" "$root/FusionIME.app"
ln -s "/Library/Input Methods" "$root/Input Methods"
cp platforms/macos/bundle/dmg-readme.txt "$root/安装说明.txt"
for doc in LICENSE THIRD_PARTY_NOTICES.md third-party-attribution.zip; do
    if [ -f "$app/Contents/Resources/$doc" ]; then
        cp "$app/Contents/Resources/$doc" "$root/"
    fi
done
cp assets/icon/fusion.icns "$root/.VolumeIcon.icns"
# hdiutil does not carry the custom icon flag from the source folder, so set
# it on the mounted volume root of a writable image, then compress.
writable="$work/writable.dmg"
hdiutil create -volname "Fusion IME $version" -srcfolder "$root" -fs HFS+ -format UDRW -ov "$writable" >/dev/null
mkdir "$work/volume"
hdiutil attach -nobrowse -noautoopen -mountpoint "$work/volume" "$writable" >/dev/null
mounted="$work/volume"
# FinderInfo with kHasCustomIcon (0x0400) in the folder flags.
xattr -wx com.apple.FinderInfo 0000000000000000040000000000000000000000000000000000000000000000 "$mounted"
hdiutil detach "$mounted" >/dev/null
mounted=
dmg="$work/$name.dmg"
hdiutil convert "$writable" -format ULFO -o "$dmg" >/dev/null
/usr/bin/codesign --force --timestamp --sign "$identity" "$dmg"
/usr/bin/codesign --verify --strict --verbose=2 "$dmg"

if ! $local_only; then
    notarize "$dmg"
    xcrun stapler staple "$dmg"
    xcrun stapler validate "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
    spctl --assess --type execute --verbose=2 "$app"
fi

mv -f "$dmg" "$release/$name.dmg"
(cd "$release" && shasum -a 256 "$name.dmg" >"$name.dmg.sha256")
printf '%s\n' "$release/$name.dmg"
