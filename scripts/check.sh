#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")/.."
. ./scripts/env.sh

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
python -B -m unittest tools.test_build_web_try
python -B tools/build_web_try.py --check --out "${FUSION_WEB_TRY_DIR:-$FUSION_IME_HOME/web-try}"
cargo test -p fusion-playground --test server browser_keyboard -- --ignored --nocapture
cargo build -p fusion-ffi

smoke=$(mktemp -d "$CARGO_TARGET_DIR/ffi-c-smoke.XXXXXXXX")
debug="$CARGO_TARGET_DIR/debug"
cargo run -p fusion-ffi --example c_fixture -- "$smoke/dict"
cargo run --quiet -p fusion-cli -- verify-dict "$smoke/dict/session"
cc -std=c11 -Wall -Wextra -Werror -I engine/fusion-ffi/include \
    engine/fusion-ffi/tests/c/smoke.c -L "$debug" -lfusion_ffi \
    "-Wl,-rpath,$debug" -o "$smoke/fusion-ffi-c-smoke"
"$smoke/fusion-ffi-c-smoke" "$smoke/dict"

python -B -m unittest discover -s tools/eval
cargo run --quiet -p fusion-cli -- eval --set data/fixtures/eval_smoke.tsv --scheme quanpin --dict fixtures

if [ "$(uname -s)" = Darwin ]; then
    output=$(sh platforms/macos/scripts/output-dir.sh)
    export FUSION_IME_TEST_DICT="$smoke/dict/session"
    sh platforms/macos/scripts/build.sh
    # SwiftPM does not relink when only the Rust library changes (it is passed
    # through unsafeFlags), so remove the test bundles to test the current engine.
    rm -rf "$(swift build --disable-sandbox --package-path platforms/macos --scratch-path "$output/swift" --arch arm64 --show-bin-path)/FusionIMEPackageTests.xctest"
    swift test --disable-sandbox --package-path platforms/macos --scratch-path "$output/swift" --arch arm64
    "$output/FusionIME.app/Contents/MacOS/fusion-imk" --self-test "$FUSION_IME_TEST_DICT"

    ios_output=$(sh platforms/ios/scripts/output-dir.sh)
    python -B -m unittest discover -s platforms/ios/scripts
    rm -rf "$(swift build --disable-sandbox --package-path platforms/ios --scratch-path "$ios_output/swift" --arch arm64 --show-bin-path)/FusionIOSPackageTests.xctest"
    swift test --disable-sandbox --package-path platforms/ios --scratch-path "$ios_output/swift" --arch arm64
    FUSION_IME_BUNDLE_DICT= sh platforms/ios/scripts/build.sh --device
    ios_app="$ios_output/FusionIME.app"
    ios_extension="$ios_app/PlugIns/FusionKeyboard.appex"
    plutil -lint "$ios_app/Info.plist" "$ios_extension/Info.plist"
    codesign --verify --strict "$ios_extension"
    codesign --verify --deep --strict "$ios_app"
fi

python tools/check_size.py
python tools/build_notices.py --check
python -B -m unittest tools.test_build_icons
if [ -f tools/test_export_public.py ]; then
    python -B -m unittest tools.test_export_public tools.test_pages_workflow
fi
python tools/build_icons.py --check
# These compare real words and names, so they need the full dictionaries.
cargo test --quiet --release -p fusion-cli --test candidates --test session -- --ignored
cargo run --quiet --release -p fusion-cli -- latency
cargo run --quiet --release -p fusion-cli -- latency --long-guard
cargo run --quiet --release -p fusion-cli -- memory
