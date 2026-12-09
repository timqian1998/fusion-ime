#!/usr/bin/env python3
"""Sign a FusionIME iOS device build with local development profiles."""

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
from xml.parsers.expat import ExpatError

SOURCE_BUNDLES = {
    kind: Path(__file__).resolve().parents[1] / "bundle" / kind / "info.plist"
    for kind in ("app", "keyboard")
}
APP_GROUP = "group.io.github.timqian1998.fusionime"
GROUP_ENTITLEMENT = "com.apple.security.application-groups"
TEAM_ENTITLEMENT = "com.apple.developer.team-identifier"
TEAM_ID = re.compile(r"[A-Z0-9]{10}")


@dataclass(frozen=True)
class Profile:
    path: Path
    app_identifier: str
    team: str
    devices: frozenset[str]
    created: datetime
    expires: datetime
    certificates: tuple[str, ...]

    def entitlements(self):
        return {
            "application-identifier": self.app_identifier,
            TEAM_ENTITLEMENT: self.team,
            "get-task-allow": True,
            GROUP_ENTITLEMENT: [APP_GROUP],
        }


def parse_profile(path, payload):
    """Parse a decoded plist for an explicit iOS development App ID."""
    try:
        data = plistlib.loads(payload)
        entitlements = data["Entitlements"]
        team = entitlements[TEAM_ENTITLEMENT]
        app_identifier = entitlements["application-identifier"]
        prefix, bundle_id = app_identifier.split(".", 1)
        devices = data["ProvisionedDevices"]
        certificates = data["DeveloperCertificates"]
        created, expires = data["CreationDate"], data["ExpirationDate"]
        if (
            not isinstance(data["Platform"], list) or "iOS" not in data["Platform"]
            or not TEAM_ID.fullmatch(team)
            or not isinstance(data["TeamIdentifier"], list) or team not in data["TeamIdentifier"]
            or not TEAM_ID.fullmatch(prefix)
            or not isinstance(data["ApplicationIdentifierPrefix"], list) or prefix not in data["ApplicationIdentifierPrefix"]
            or "*" in bundle_id
            or entitlements["get-task-allow"] is not True
            or not isinstance(entitlements[GROUP_ENTITLEMENT], list) or APP_GROUP not in entitlements[GROUP_ENTITLEMENT]
            or not isinstance(devices, list) or not devices
            or not isinstance(certificates, list) or not certificates
            or not all(isinstance(certificate, bytes) and certificate for certificate in certificates)
            or not isinstance(created, datetime) or not isinstance(expires, datetime)
        ):
            raise ValueError("profile does not authorize iOS development with the App Group")
        return Profile(
            path, app_identifier, team, frozenset(device.casefold() for device in devices),
            created.replace(tzinfo=timezone.utc), expires.replace(tzinfo=timezone.utc),
            tuple(hashlib.sha1(certificate).hexdigest().upper() for certificate in certificates),
        )
    except (KeyError, TypeError, AttributeError, plistlib.InvalidFileException, ExpatError) as exc:
        raise ValueError("invalid or incomplete provisioning profile plist") from exc


def select_profile(profiles, bundle_id, team, udid, now):
    matches = (
        profile for profile in profiles
        if profile.app_identifier.split(".", 1)[1] == bundle_id
        and profile.team == team
        and profile.created <= now < profile.expires
        and (udid is None or udid.casefold() in profile.devices)
    )
    result = max(matches, key=lambda profile: (profile.created, profile.expires), default=None)
    if result is None:
        raise ValueError(
            f"No matching development profile for {bundle_id} (team, expiry, App Group"
            f"{', and device UDID' if udid is not None else ''}). "
            "See the provisioning project steps in platforms/ios/README.md."
        )
    return result


def select_identity(app, keyboard, identities):
    if app.app_identifier.split(".", 1)[0] != keyboard.app_identifier.split(".", 1)[0]:
        raise ValueError("The app and keyboard profiles have different App ID prefixes. Refresh both profiles.")
    for certificate in app.certificates:
        if certificate in keyboard.certificates and certificate in identities:
            return certificate
    raise ValueError(
        "No valid local code signing identity is listed in both profiles. "
        "Check the Apple Development certificate and its private key, then refresh both profiles."
    )


def local_profiles():
    locations = (
        "Library/Developer/Xcode/UserData/Provisioning Profiles",
        "Library/MobileDevice/Provisioning Profiles",
    )
    for location in locations:
        for path in sorted((Path.home() / location).glob("*.mobileprovision")):
            decoded = subprocess.run(
                ["/usr/bin/security", "cms", "-D", "-i", path], capture_output=True, check=False,
            )
            if decoded.returncode == 0:
                try:
                    yield parse_profile(path, decoded.stdout)
                except ValueError:
                    continue


def sign(app, team, udid=None):
    keyboard_path = Path("PlugIns/FusionKeyboard.appex")
    bundles = (("app", app), ("keyboard", app / keyboard_path))
    bundle_ids = {}
    for kind, bundle in bundles:
        with SOURCE_BUNDLES[kind].open("rb") as stream:
            bundle_id = plistlib.load(stream)["CFBundleIdentifier"]
        with (bundle / "Info.plist").open("rb") as stream:
            info = plistlib.load(stream)
        if info["CFBundleIdentifier"] != bundle_id or info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
            raise ValueError(f"Expected an iPhoneOS build of {bundle_id}. Run build.sh --device first.")
        bundle_ids[kind] = bundle_id
    profiles = list(local_profiles())
    now = datetime.now(timezone.utc)
    selected = {
        kind: select_profile(profiles, bundle_id, team, udid, now)
        for kind, bundle_id in bundle_ids.items()
    }

    keychain = subprocess.check_output(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"], text=True)
    identities = set(re.findall(r"^\s*\d+\)\s+([0-9A-F]{40})\s", keychain.upper(), re.MULTILINE))
    identity = select_identity(selected["app"], selected["keyboard"], identities)
    with tempfile.TemporaryDirectory(prefix="sign-", dir=app.parent) as work:
        work = Path(work)
        staged = work / app.name
        shutil.copytree(app, staged, symlinks=True)
        for kind, bundle in (("keyboard", staged / keyboard_path), ("app", staged)):
            profile = selected[kind]
            shutil.copyfile(profile.path, bundle / "embedded.mobileprovision")
            entitlements = work / f"{kind}.entitlements"
            entitlements.write_bytes(plistlib.dumps(profile.entitlements()))
            subprocess.run([
                "/usr/bin/codesign", "--force", "--sign", identity, "--timestamp=none",
                "--entitlements", entitlements, "--generate-entitlement-der", bundle,
            ], check=True)
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", staged], check=True)
        # Only publish a fully signed and verified bundle.
        backup = work / "original.app"
        try:
            app.rename(backup)
            staged.rename(app)
        except BaseException:
            if backup.exists() and not app.exists():
                backup.rename(app)
            raise
    print(f"Signed and verified {app}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--team", required=True, help="Apple Developer Team ID")
    parser.add_argument("--udid", required=True, help="hardware UDID listed in the device provisioning profile")
    parser.add_argument("app", type=Path, help="FusionIME.app produced by build.sh --device")
    args = parser.parse_args()
    if not TEAM_ID.fullmatch(args.team):
        parser.error("--team must be a 10-character Apple Developer Team ID")
    udid = args.udid.strip()
    if not udid:
        parser.error("--udid must be the device's hardware UDID")
    app = args.app.resolve()
    if not (app / "PlugIns/FusionKeyboard.appex/Info.plist").is_file() or not (app / "Info.plist").is_file():
        parser.error("expected FusionIME.app from build.sh --device with its embedded keyboard")
    try:
        sign(app, args.team, udid)
    except subprocess.CalledProcessError as exc:
        parser.exit(1, f"{Path(exc.cmd[0]).name} failed (exit {exc.returncode}).\n")
    except (ValueError, OSError, KeyError) as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    main()
