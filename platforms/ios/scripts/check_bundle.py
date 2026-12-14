#!/usr/bin/env python3
"""Check a built iOS app's privacy manifests, metadata, icon and dictionary sources."""

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import struct
import subprocess
import sys
import tomllib

from sign_device import SOURCE_BUNDLES

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from tools import build_notices as notices

KEYBOARD = Path("PlugIns/FusionKeyboard.appex")
REASONS = {
    "NSPrivacyAccessedAPICategoryFileTimestamp": ["C617.1"],
    "NSPrivacyAccessedAPICategorySystemBootTime": ["35F9.1"],
}


def read_plist(path):
    with path.open("rb") as stream:
        return plistlib.load(stream)


def check_privacy(bundle, source):
    expected = {
        "NSPrivacyTracking": False,
        "NSPrivacyTrackingDomains": [],
        "NSPrivacyCollectedDataTypes": [],
        "NSPrivacyAccessedAPITypes": [
            {"NSPrivacyAccessedAPIType": api, "NSPrivacyAccessedAPITypeReasons": reasons}
            for api, reasons in REASONS.items()
        ],
    }
    path = bundle / "PrivacyInfo.xcprivacy"
    manifest = read_plist(path)
    if (manifest.get("NSPrivacyTracking") is not False or manifest != expected
            or manifest != read_plist(source.with_name("privacyinfo.xcprivacy"))):
        raise ValueError(f"Incorrect privacy manifest: {path}")


def workspace_version():
    with (ROOT / "Cargo.toml").open("rb") as stream:
        return tomllib.load(stream)["workspace"]["package"]["version"]


def check_info(app, info, keyboard):
    version = workspace_version()
    for kind, bundle, metadata in (("app", app, info), ("keyboard", app / KEYBOARD, keyboard)):
        source = read_plist(SOURCE_BUNDLES[kind])
        for key in ("CFBundleIdentifier", "MinimumOSVersion", "UIDeviceFamily"):
            if metadata.get(key) != source[key]:
                raise ValueError(f"Incorrect {key}: {bundle}")
        if metadata.get("CFBundleShortVersionString") != version:
            raise ValueError(f"Expected version {version} from Cargo.toml: {bundle}")
        for locale in ("en", "zh-Hans"):
            strings = Path(f"{locale}.lproj/InfoPlist.strings")
            packed = (bundle / strings).read_bytes()
            expected = (SOURCE_BUNDLES[kind].parent / strings.parent / "infoplist.strings").read_bytes()
            if not packed or packed != expected:
                raise ValueError(f"Incorrect localization: {bundle / strings}")
    build = info.get("CFBundleVersion")
    if not re.fullmatch(r"[1-9][0-9]*", build or "") or keyboard.get("CFBundleVersion") != build:
        raise ValueError("The app and keyboard must have the same positive integer build number")
    if info.get("ITSAppUsesNonExemptEncryption") is not False or not isinstance(info.get("UILaunchScreen"), dict):
        raise ValueError("Missing export compliance or launch screen metadata")
    orientations = {f"UIInterfaceOrientation{value}" for value in (
        "Portrait", "PortraitUpsideDown", "LandscapeLeft", "LandscapeRight",
    )}
    if set(info.get("UISupportedInterfaceOrientations~ipad", [])) != orientations:
        raise ValueError("The app must support all four iPad orientations")
    if keyboard["NSExtension"]["NSExtensionAttributes"].get("RequestsOpenAccess") is not False:
        raise ValueError("The keyboard must work without full access")


def check_icon(app, info):
    for key in ("CFBundleIcons", "CFBundleIcons~ipad"):
        if info[key]["CFBundlePrimaryIcon"]["CFBundleIconName"] != "fusion":
            raise ValueError(f"Missing app icon in {key}")
    assets = json.loads(subprocess.check_output(["xcrun", "assetutil", "--info", app / "Assets.car"]))
    idioms = {asset.get("Idiom") for asset in assets if asset.get("AssetType") == "Icon Image"
              and asset.get("Name") == "fusion" and asset.get("PixelWidth") == asset.get("PixelHeight") == 1024}
    if not {"phone", "pad"} <= idioms:
        raise ValueError(f"Assets.car is missing a 1024 × 1024 fusion icon for iPhone or iPad: {app}")


def dictionary_sources(directory):
    names = {f"{name}.dict": kind for kind, name in enumerate(notices.DICTIONARIES, 1)}
    files = {path.name for path in directory.glob("*.dict") if path.is_file() and not path.is_symlink()}
    if files != names.keys() or len(list(directory.iterdir())) != len(names):
        raise ValueError(f"Unexpected dictionary set in {directory}")
    dictionaries = {name: notices.dictionary_metadata(directory / name, kind) for name, kind in names.items()}
    manifest = {source["id"]: source for source in notices.read_json(ROOT / "data/sources.json")}
    sources, refs = notices.validated_sources(manifest, dictionaries)
    for source_id in sources:
        license = manifest[source_id]["license"]
        if license in notices.DATA_LICENSES or (source_id.startswith("fusion-ime-") and license in notices.PROJECT_LICENSES):
            continue
        try:
            notices.code_licenses(license)
        except ValueError as error:
            raise ValueError(f"{source_id}: {error}") from error
    return manifest, sources, refs


def write_notices(directory, manifest, sources, refs):
    attributions = {}
    cache = Path(os.environ["FUSION_IME_HOME"]) / "build"
    for name in refs:
        if not re.fullmatch(r"[a-z0-9_.-]+\.tsv", name):
            raise ValueError(f"Invalid attribution filename: {name!r}")
        published = notices.PUBLISHED_ATTRIBUTION.get(name, name)
        path = cache / published
        if not path.is_file():
            path = cache / name
        if not path.is_file():
            raise ValueError(f"Missing attribution file for the archived dictionaries: {path}")
        attributions[published] = path
    paths = sorted(attributions.items())
    crates = notices.collect_crates({"iOS": ("aarch64-apple-ios", "fusion-ffi")})
    code = notices.render_code(crates).replace(
        "macOS 对应 arm64 的 `fusion-ffi` 静态库。Windows 对应 x64 的 `fusion_tsf.dll` 与 `fusion-settings.exe`。",
        "iOS 对应 arm64 的 `fusion-ffi` 静态库。",
    )
    text = notices.PROJECT_NOTICE + code + notices.ICON_NOTICE + notices.render_data(manifest, sources, paths, code)
    (directory / "THIRD_PARTY_NOTICES.md").write_text(text, encoding="utf-8")
    notices.write_attribution(directory / notices.ARTIFACT, paths)


def check_bundle(app, archive_notices=False):
    keyboard = app / KEYBOARD
    for kind, bundle in (("app", app), ("keyboard", keyboard)):
        check_privacy(bundle, SOURCE_BUNDLES[kind])
    info = read_plist(app / "Info.plist")
    keyboard_info = read_plist(keyboard / "Info.plist")
    check_info(app, info, keyboard_info)
    check_icon(app, info)
    platform = info["CFBundleSupportedPlatforms"]
    if platform not in (["iPhoneOS"], ["iPhoneSimulator"]) or keyboard_info["CFBundleSupportedPlatforms"] != platform:
        raise ValueError("The platform must match across the app and keyboard")
    source = info["FusionDictionarySource"]
    if source == "full":
        data = dictionary_sources(keyboard / "dict")
        if archive_notices:
            write_notices(app / "licenses", *data)
    elif source != "fixture" or archive_notices:
        raise ValueError("The archive requires full dictionaries with approved provenance")
    print(f"{platform[0]} {info['CFBundleShortVersionString']} ({info['CFBundleVersion']}): both privacy manifests, metadata and 1024 × 1024 icons OK"
          + (f", {len(data[1])} approved full dictionary sources" if source == "full" else " (development fixtures)"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--archive-notices", action="store_true", help="write release notices before signing")
    args = parser.parse_args()
    try:
        check_bundle(args.app, args.archive_notices)
    except (OSError, ValueError, KeyError, TypeError, plistlib.InvalidFileException, struct.error,
            subprocess.CalledProcessError) as exc:
        parser.exit(1, f"check_bundle: {exc}\n")


if __name__ == "__main__":
    main()
