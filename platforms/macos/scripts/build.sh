#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")/../../.."
. ./scripts/env.sh

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "FusionIME.app requires an Apple Silicon Mac to build." >&2
    exit 1
fi

# All platforms share the workspace version in the root Cargo.toml.
package=$(cargo pkgid -p fusion-ffi)
version=${package##*[#@]}

output=$(sh platforms/macos/scripts/output-dir.sh)
mkdir -p "$output"
stage=$(mktemp -d "$output/build.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

export MACOSX_DEPLOYMENT_TARGET=13.0

# Panic locations in dependencies embed source paths. Same mapping as
# tools/build_environment.py; the last matching prefix wins.
encoded=${CARGO_ENCODED_RUSTFLAGS:-$(printf '%s' "${RUSTFLAGS:-}" | tr -s ' ' '\037')}
for map in "$HOME=/build-home" "$(cd "${CARGO_HOME:-$HOME/.cargo}" && pwd -P)=/cargo" "$PWD=/workspace"; do
    encoded="${encoded:+$encoded$(printf '\037')}--remap-path-prefix=$map"
done
export CARGO_ENCODED_RUSTFLAGS="$encoded"

dictionary=${FUSION_IME_BUNDLE_DICT:-}
if [ -n "$dictionary" ]; then
    # The release pack requires both prediction tables, which verify-dict
    # permits callers to omit.
    for name in en_bigram.dict ja_bigram.dict; do
        if [ ! -f "$dictionary/$name" ]; then
            echo "Missing dictionary: $dictionary/$name" >&2
            exit 1
        fi
    done
    cargo run --release -p fusion-cli -- verify-dict "$dictionary"

    # Package only the ten files covered by verify-dict.
    mkdir "$stage/dict"
    for name in zh_lexicon zh_bigram ja_lexicon ja_kanji_mandarin ja_mixed ja_bigram \
        en_words en_bigram loanwords radical_aux; do
        cp "$dictionary/$name.dict" "$stage/dict/"
    done
    # build-dict can replace an individual source after the first check.
    cargo run --release -p fusion-cli -- verify-dict "$stage/dict"
fi

cargo build --release -p fusion-ffi
bin=$(swift build --disable-sandbox --package-path platforms/macos --scratch-path "$output/swift" --arch arm64 -c release --show-bin-path)
# SwiftPM does not track the Rust library passed through unsafeFlags, so a
# Rust-only change would keep the old engine in fusion-imk. Force a relink.
rm -f "$bin/fusion-imk"
swift build --disable-sandbox --package-path platforms/macos --scratch-path "$output/swift" --arch arm64 -c release

app="$stage/FusionIME.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin/fusion-imk" "$app/Contents/MacOS/"
# The debug symbol table lists source and object file paths. Function names
# stay, so crash reports remain readable.
/usr/bin/strip -S "$app/Contents/MacOS/fusion-imk"
cp platforms/macos/bundle/Info.plist "$app/Contents/"
/usr/bin/plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
cp -R platforms/macos/bundle/*.lproj "$app/Contents/Resources/"
cp data/shuangpin_schemes.json "$app/Contents/Resources/"
# Distribution needs the project license and third-party notices (T47);
# release.sh refuses to publish without them.
for name in LICENSE THIRD_PARTY_NOTICES.md; do
    if [ -f "$name" ]; then
        cp "$name" "$app/Contents/Resources/"
    fi
done
# THIRD_PARTY_NOTICES.md links to this attachment by a relative path. It is
# built on Windows from data that is not in the repository (T47).
attribution=${FUSION_IME_ATTRIBUTION_ZIP:-$FUSION_IME_HOME/notices/third-party-attribution.zip}
if [ -f THIRD_PARTY_NOTICES.md ] && [ -f "$attribution" ]; then
    cp "$attribution" "$app/Contents/Resources/third-party-attribution.zip"
fi
# Icons come from assets/icon (T50). The input source template image is one
# TIFF holding the 16 px and 32 px versions, as macOS expects.
cp assets/icon/fusion.icns "$app/Contents/Resources/fusion.icns"
template="$app/Contents/Resources/fusion-template.tiff"
tiffutil -cathidpicheck assets/icon/fusion-template.png assets/icon/fusion-template@2x.png -out "$template" >/dev/null
sizes=$(tiffutil -info "$template" | sed -n 's/.*Image Width: \([0-9]*\).*/\1/p' | tr '\n' ' ')
if [ "$sizes" != "16 32 " ]; then
    echo "Unexpected input source icon sizes: $sizes" >&2
    exit 1
fi
if [ -n "$dictionary" ]; then
    mv "$stage/dict" "$app/Contents/Resources/dict"
fi

/usr/bin/plutil -lint "$app/Contents/Info.plist" "$app/Contents/Resources/"*.lproj/*.strings
/usr/bin/codesign --force --sign - "$app"
/usr/bin/codesign --verify --strict --verbose=2 "$app"

# Nothing in the app may name the home folder of the machine that built it.
# grep exits with 1 when it finds nothing and 2 when it cannot search.
leaks=$(LC_ALL=C /usr/bin/grep -rlaiF -- "$HOME" "$app") || [ $? -eq 1 ]
if [ -n "$leaks" ]; then
    printf 'These files contain a path from this machine:\n%s\n' "$leaks" >&2
    exit 1
fi

if [ -n "$dictionary" ]; then
    env -u FUSION_IME_HOME "$app/Contents/MacOS/fusion-imk" --self-test-bundled
else
    if [ -z "${FUSION_IME_TEST_DICT:-}" ]; then
        cargo run --quiet -p fusion-ffi --example c_fixture -- "$stage/fixtures"
        FUSION_IME_TEST_DICT="$stage/fixtures/session"
    fi
    "$app/Contents/MacOS/fusion-imk" --self-test "$FUSION_IME_TEST_DICT"
fi

rm -rf "$output/FusionIME.app"
mv "$app" "$output/FusionIME.app"
printf '%s\n' "$output/FusionIME.app"
