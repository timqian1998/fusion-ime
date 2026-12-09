#!/usr/bin/env python3
"""Development-sign a staged device build and publish an Xcode application archive."""

import argparse
import os
import re
from datetime import datetime, timezone
from pathlib import Path
import plistlib
import subprocess

from check_bundle import KEYBOARD, read_plist
from sign_device import sign

EXPORT_OPTIONS = Path(__file__).resolve().parents[1] / "bundle/export-options.plist"
TEAM_ID = re.compile(r"[A-Z0-9]{10}")


def team_id():
    """The Apple team stays out of the repository: FUSION_IOS_TEAM_ID, else $FUSION_IME_HOME/ios-team-id."""
    team = os.environ.get("FUSION_IOS_TEAM_ID", "").strip()
    if not team and os.environ.get("FUSION_IME_HOME"):
        path = Path(os.environ["FUSION_IME_HOME"]) / "ios-team-id"
        if path.is_file():
            team = path.read_text(encoding="utf-8").strip()
    if not TEAM_ID.fullmatch(team):
        raise ValueError("Set FUSION_IOS_TEAM_ID or write the 10-character Apple team ID to $FUSION_IME_HOME/ios-team-id")
    return team


def export_options_path(destination):
    return destination.with_name(f"{destination.stem}-export-options.plist")


def archive_info(app, team, identity):
    info = read_plist(app / "Info.plist")
    return {
        "ApplicationProperties": {
            "ApplicationPath": f"Applications/{app.name}",
            "Architectures": ["arm64"],
            "CFBundleIdentifier": info["CFBundleIdentifier"],
            "CFBundleShortVersionString": info["CFBundleShortVersionString"],
            "CFBundleVersion": info["CFBundleVersion"],
            "SigningIdentity": identity,
            "Team": team,
        },
        "ArchiveVersion": 2,
        "CreationDate": datetime.now(timezone.utc).replace(tzinfo=None),
        "Name": "FusionIME",
        "SchemeName": "FusionIME",
    }


def uuids(path):
    output = subprocess.check_output(["xcrun", "dwarfdump", "--uuid", path], text=True)
    return {tuple(line.split()[1:3]) for line in output.splitlines() if line.startswith("UUID: ")}


def create_archive(staging, destination, team):
    app = staging / "FusionIME.app"
    symbols = staging / "dSYMs"
    archive = staging / destination.name
    if destination.exists():
        raise ValueError(f"Archive already exists: {destination}")
    if read_plist(app / "Info.plist").get("FusionDictionarySource") != "full":
        raise ValueError("The archive requires full dictionaries")
    for bundle in (app, app / KEYBOARD):
        binary = bundle / read_plist(bundle / "Info.plist")["CFBundleExecutable"]
        binary_uuids = uuids(binary)
        if not binary_uuids or binary_uuids != uuids(symbols / f"{bundle.name}.dSYM"):
            raise ValueError(f"Missing or mismatched dSYM for {binary.name}")
    print("Verified matching dSYM UUIDs for the app and keyboard", flush=True)

    sign(app, team)
    details = subprocess.check_output(["/usr/bin/codesign", "-dv", "--verbose=4", app],
                                      stderr=subprocess.STDOUT, text=True).splitlines()
    authority = next((line.removeprefix("Authority=") for line in details if line.startswith("Authority=")), "")
    if f"TeamIdentifier={team}" not in details or not authority.startswith(("Apple Development:", "iPhone Developer:")):
        raise ValueError("The archive requires an Apple Development signing identity for the configured team")
    info = archive_info(app, team, authority)

    applications = archive / "Products/Applications"
    applications.mkdir(parents=True)
    archived_app = app.rename(applications / app.name)
    symbols.rename(archive / "dSYMs")
    plist = archive / "Info.plist"
    plist.write_bytes(plistlib.dumps(info))
    subprocess.run(["/usr/bin/plutil", "-lint", plist], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", archived_app], check=True)
    archive.rename(destination)
    options = read_plist(EXPORT_OPTIONS)
    options["teamID"] = team
    export_options_path(destination).write_bytes(plistlib.dumps(options))
    print(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("staging", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        create_archive(args.staging, args.destination, team_id())
    except (OSError, ValueError, KeyError, plistlib.InvalidFileException, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"archive: {exc}\n")


if __name__ == "__main__":
    main()
