#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")/../../.."
. ./scripts/env.sh

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "FusionIME for iOS requires an Apple Silicon Mac to build." >&2
    exit 1
fi
device=false
archive=false
case "$#:${1:-}" in
    0:) ;;
    1:--device) device=true ;;
    1:--archive) archive=true ;;
    *) echo "Usage: $0 [--device | --archive]" >&2; exit 2 ;;
esac
build_number=${FUSION_IME_BUILD_NUMBER-1}
case "$build_number" in
    ''|0*|*[!0123456789]*)
        echo "FUSION_IME_BUILD_NUMBER must be a positive decimal integer without leading zeros." >&2
        exit 2 ;;
esac

# All platforms share the workspace version in the root Cargo.toml.
package=$(cargo pkgid -p fusion-ffi)
version=${package##*[#@]}

ios=platforms/ios
output=$(sh "$ios/scripts/output-dir.sh")
mkdir -p "$output"
stage=$(mktemp -d "$output/build.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

# Build host tools before exporting the iOS minimum for the cross builds.
dictionary=${FUSION_IME_BUNDLE_DICT:-}
source=full
if "$archive"; then
    dictionary=${dictionary:-$FUSION_IME_HOME/dict}
    archive_path="$output/FusionIME-$build_number.xcarchive"
    if [ -e "$archive_path" ]; then
        echo "Archive already exists: $archive_path" >&2
        exit 1
    fi
fi
if [ -z "$dictionary" ]; then
    source=fixture
    dictionary=${FUSION_IME_TEST_DICT:-}
    if [ -z "$dictionary" ]; then
        cargo run --quiet -p fusion-ffi --example c_fixture -- "$stage/fixtures"
        dictionary="$stage/fixtures/session"
    fi
fi
files="zh_lexicon zh_bigram ja_lexicon ja_kanji_mandarin ja_mixed ja_bigram en_words en_bigram loanwords radical_aux"
for name in $files; do
    if [ ! -f "$dictionary/$name.dict" ]; then
        echo "Missing dictionary: $dictionary/$name.dict" >&2
        exit 1
    fi
done
cargo build --release -p fusion-cli
verify="$CARGO_TARGET_DIR/release/fusion-cli"
"$verify" verify-dict "$dictionary"

export IPHONEOS_DEPLOYMENT_TARGET=17.0
# Panic locations in dependencies would otherwise embed this Mac's home directory.
rustflags=$(python -B tools/build_environment.py rustflags)

copy_localizations() {
    for localization in "$1/"*.lproj; do
        loc="$2/${localization##*/}"
        mkdir -p "$loc"
        cp "$localization/infoplist.strings" "$loc/InfoPlist.strings"
        /usr/bin/plutil -lint "$loc/InfoPlist.strings"
    done
}

build() {
    sdk_name=$1
    platform=$2
    rust_target=$3
    swift_target="arm64-apple-ios${IPHONEOS_DEPLOYMENT_TARGET}$4"
    scratch="$stage/$sdk_name"
    mkdir -p "$scratch/modules"
    sdk=$(xcrun --sdk "$sdk_name" --show-sdk-path)
    if "$archive"; then
        SDKROOT="$sdk" CARGO_ENCODED_RUSTFLAGS="$rustflags" CARGO_PROFILE_RELEASE_DEBUG=line-tables-only \
            cargo build --release -p fusion-ffi --target "$rust_target"
    else
        SDKROOT="$sdk" CARGO_ENCODED_RUSTFLAGS="$rustflags" \
            cargo build --release -p fusion-ffi --target "$rust_target"
    fi
    rust="$CARGO_TARGET_DIR/$rust_target/release/libfusion_ffi.a"

    app="$scratch/FusionIME.app"
    extension="$app/PlugIns/FusionKeyboard.appex"
    mkdir -p "$extension/dict" "$app/licenses"
    cp "$ios/bundle/app/info.plist" "$app/Info.plist"
    cp "$ios/bundle/keyboard/info.plist" "$extension/Info.plist"
    cp "$ios/bundle/app/privacyinfo.xcprivacy" "$app/PrivacyInfo.xcprivacy"
    cp "$ios/bundle/keyboard/privacyinfo.xcprivacy" "$extension/PrivacyInfo.xcprivacy"
    sdk_version=$(/usr/bin/plutil -extract Version raw "$sdk/SDKSettings.plist")
    sdk_build=$(/usr/bin/plutil -extract ProductBuildVersion raw "$sdk/System/Library/CoreServices/SystemVersion.plist")
    xcode_plist="$(xcode-select -p)/../version.plist"
    xcode_version=$(/usr/bin/plutil -extract CFBundleShortVersionString raw "$xcode_plist" |
        awk -F. '{ printf "%02d%d%d", $1, $2, $3 }')
    xcode_build=$(/usr/bin/plutil -extract ProductBuildVersion raw "$xcode_plist")
    for plist in "$app/Info.plist" "$extension/Info.plist"; do
        /usr/bin/plutil -replace CFBundleShortVersionString -string "$version" "$plist"
        /usr/bin/plutil -replace CFBundleVersion -string "$build_number" "$plist"
        /usr/bin/plutil -insert CFBundleSupportedPlatforms -json "[\"$platform\"]" "$plist"
        /usr/bin/plutil -insert DTPlatformName -string "$sdk_name" "$plist"
        /usr/bin/plutil -insert DTPlatformVersion -string "$sdk_version" "$plist"
        /usr/bin/plutil -insert DTPlatformBuild -string "$sdk_build" "$plist"
        /usr/bin/plutil -insert DTSDKName -string "$sdk_name$sdk_version" "$plist"
        /usr/bin/plutil -insert DTSDKBuild -string "$sdk_build" "$plist"
        /usr/bin/plutil -insert DTXcode -string "$xcode_version" "$plist"
        /usr/bin/plutil -insert DTXcodeBuild -string "$xcode_build" "$plist"
        /usr/bin/plutil -lint "$plist"
    done
    /usr/bin/plutil -insert FusionDictionarySource -string "$source" "$app/Info.plist"
    # M22: compile the Icon Composer icon into the app before signing. For the
    # iOS 17 minimum actool also writes flattened light, dark and tinted
    # images and the CFBundleIcons entries. The keyboard extension has no icon.
    if ! xcrun actool --output-format human-readable-text --errors --warnings \
        --output-partial-info-plist "$scratch/icon.plist" --app-icon fusion \
        --target-device iphone --target-device ipad \
        --minimum-deployment-target "$IPHONEOS_DEPLOYMENT_TARGET" --platform "$sdk_name" \
        --compile "$app" assets/icon/fusion.icon > "$scratch/actool.log" 2>&1; then
        cat "$scratch/actool.log" >&2
        exit 1
    fi
    /usr/libexec/PlistBuddy -c "Merge $scratch/icon.plist" "$app/Info.plist"
    /usr/bin/plutil -lint "$app/Info.plist"
    copy_localizations "$ios/bundle/app" "$app"
    copy_localizations "$ios/bundle/keyboard" "$extension"
    for name in $files; do cp -c "$dictionary/$name.dict" "$extension/dict/"; done
    "$verify" verify-dict "$extension/dict"

    # Keep the source and legal notices with the app. The dictionary itself lives only in the extension.
    cp data/fixtures/NOTICE.md "$app/licenses/"
    cp data/sources.json "$app/licenses/"
    cp data/fixtures/*.txt "$app/licenses/"
    if "$archive"; then
        python -B "$ios/scripts/check_bundle.py" "$app" --archive-notices
    else
        python -B "$ios/scripts/check_bundle.py" "$app"
    fi

    compile -parse-as-library -application-extension -module-name FusionKit \
        -emit-module -emit-module-path "$scratch/modules/FusionKit.swiftmodule" \
        -emit-object -o "$scratch/FusionKit.o" platforms/macos/fusionkit/*.swift
    compile -parse-as-library -application-extension -module-name KeyboardKit \
        -emit-module -emit-module-path "$scratch/modules/KeyboardKit.swiftmodule" \
        -emit-object -o "$scratch/KeyboardKit.o" "$ios"/keyboardkit/*.swift
    compile -module-name FusionIME -o "$scratch/FusionIME" "$ios/app/main.swift" \
        "$scratch/KeyboardKit.o" "$scratch/FusionKit.o" "$rust" -Xlinker -no_adhoc_codesign
    compile -parse-as-library -application-extension -module-name FusionKeyboard \
        -o "$scratch/FusionKeyboard" "$ios"/keyboard/*.swift \
        "$scratch/KeyboardKit.o" "$scratch/FusionKit.o" "$rust" \
        -Xlinker -e -Xlinker _NSExtensionMain -Xlinker -no_adhoc_codesign
    mv "$scratch/FusionIME" "$app/"
    mv "$scratch/FusionKeyboard" "$extension/"

    if "$archive"; then
        # swiftc -g runs dsymutil while its temporary objects still exist.
        mkdir -p "$scratch/dSYMs"
        mv "$scratch/FusionIME.dSYM" "$scratch/dSYMs/FusionIME.app.dSYM"
        mv "$scratch/FusionKeyboard.dSYM" "$scratch/dSYMs/FusionKeyboard.appex.dSYM"
    fi
    # The linker's debug map lists the absolute paths of the objects. The dSYMs keep that information.
    xcrun strip -S "$app/FusionIME" "$extension/FusionKeyboard"
    python -B tools/build_environment.py check "$app/FusionIME" "$extension/FusionKeyboard"

    if [ "$sdk_name" = iphonesimulator ]; then
        entitlements="$ios/bundle/app-group.entitlements"
        /usr/bin/codesign --force --sign - --entitlements "$entitlements" --generate-entitlement-der "$extension"
        /usr/bin/codesign --force --sign - --entitlements "$entitlements" --generate-entitlement-der "$app"
        /usr/bin/codesign --verify --strict --verbose=2 "$extension"
        /usr/bin/codesign --verify --deep --strict --verbose=2 "$app"
    fi
}

compile() {
    if "$archive"; then set -- -g "$@"; fi
    xcrun --sdk "$sdk_name" swiftc -target "$swift_target" -sdk "$sdk" -swift-version 5 \
        -O -whole-module-optimization -module-cache-path "$CLANG_MODULE_CACHE_PATH" \
        -I platforms/macos/cfusionime -I "$scratch/modules" "$@"
}

publish() {
    destination=$2
    mkdir -p "$destination"
    rm -rf "$destination/FusionIME.app"
    mv "$stage/$1/FusionIME.app" "$destination/"
    printf '%s\n' "$destination/FusionIME.app"
}

if "$archive"; then
    build iphoneos iPhoneOS aarch64-apple-ios ""
    python -B "$ios/scripts/archive.py" "$stage/iphoneos" "$archive_path"
else
    build iphonesimulator iPhoneSimulator aarch64-apple-ios-sim -simulator
    if "$device"; then build iphoneos iPhoneOS aarch64-apple-ios ""; fi
    publish iphonesimulator "$output"
    if "$device"; then publish iphoneos "$output/device"; fi
fi
