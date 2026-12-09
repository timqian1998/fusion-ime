from datetime import datetime, timedelta, timezone
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from sign_device import (
    APP_GROUP,
    GROUP_ENTITLEMENT,
    TEAM_ENTITLEMENT,
    parse_profile,
    select_identity,
    select_profile,
    sign,
)

APP = "io.github.timqian1998.fusionime.ios"
KEYBOARD = f"{APP}.keyboard"
TEAM = "TESTTEAM00"
UDID = "00000000-000000000000ABCD"
NOW = datetime(2030, 1, 20, tzinfo=timezone.utc)
TODAY = NOW.replace(tzinfo=None)


def sample(bundle=APP, *, team=TEAM, prefix=TEAM, days_old=1, expires_in=7, devices=(UDID,),
           certificates=(b"test certificate",)):
    return {
        "ApplicationIdentifierPrefix": [prefix],
        "TeamIdentifier": [team],
        "CreationDate": TODAY - timedelta(days=days_old),
        "ExpirationDate": TODAY + timedelta(days=expires_in),
        "Platform": ["iOS"],
        "ProvisionedDevices": list(devices),
        "DeveloperCertificates": list(certificates),
        "Entitlements": {
            "application-identifier": f"{prefix}.{bundle}",
            TEAM_ENTITLEMENT: team,
            "get-task-allow": True,
            GROUP_ENTITLEMENT: [APP_GROUP, "group.example.unused"],
            "keychain-access-groups": [f"{prefix}.*"],
        },
    }


def parsed(data, name="test", *, fmt=plistlib.FMT_XML):
    return parse_profile(Path(f"{name}.mobileprovision"), plistlib.dumps(data, fmt=fmt))


class ProfileTests(unittest.TestCase):
    def test_parse_xml_and_binary_plists(self):
        for fmt in (plistlib.FMT_XML, plistlib.FMT_BINARY):
            with self.subTest(fmt=fmt):
                profile = parsed(sample(), fmt=fmt)
                self.assertEqual(profile.created, NOW - timedelta(days=1))
                self.assertEqual(profile.expires, NOW + timedelta(days=7))
                self.assertEqual(profile.team, TEAM)
                self.assertEqual(profile.devices, {UDID.lower()})
                self.assertEqual(profile.certificates, ("EF5C2CCB8965288CED56BC278E413D0DCD93EBC7",))

    def test_entitlements_include_only_required_values_and_preserve_legacy_prefix(self):
        profile = parsed(sample(KEYBOARD, prefix="LEGACYPRE0"))
        entitlements = profile.entitlements()
        self.assertEqual(plistlib.loads(plistlib.dumps(entitlements)), {
            "application-identifier": f"LEGACYPRE0.{KEYBOARD}",
            TEAM_ENTITLEMENT: TEAM,
            "get-task-allow": True,
            GROUP_ENTITLEMENT: [APP_GROUP],
        })

    def test_reject_profiles_without_required_entitlements(self):
        for key, value in (
            ("application-identifier", f"{TEAM}.*"),
            (TEAM_ENTITLEMENT, "OTHERTEAM0"),
            ("get-task-allow", False),
            (GROUP_ENTITLEMENT, ["group.example.other"]),
        ):
            with self.subTest(key=key):
                data = sample()
                data["Entitlements"][key] = value
                with self.assertRaises(ValueError):
                    parsed(data)

    def test_reject_other_platform_missing_devices_or_malformed_plist(self):
        for key, value in (("Platform", ["OSX"]), ("ProvisionedDevices", []), ("DeveloperCertificates", [])):
            with self.subTest(key=key):
                data = sample()
                data[key] = value
                with self.assertRaises(ValueError):
                    parsed(data)
        with self.assertRaises(ValueError):
            parse_profile(Path("broken.mobileprovision"), b'<?xml version="1.0"?><plist>')

    def test_select_newest_profile_that_matches_bundle_team_expiry_and_device(self):
        profiles = [
            parsed(sample(days_old=3, expires_in=30), "old"),
            parsed(sample(days_old=2, devices=(UDID.lower(),)), "new"),
            parsed(sample(KEYBOARD), "keyboard"),
            parsed(sample(team="OTHERTEAM0", prefix="OTHERTEAM0"), "other-team"),
            parsed(sample(expires_in=0), "expired"),
            parsed(sample(days_old=-1), "future"),
            parsed(sample(devices=("device-2",)), "other-device"),
        ]
        self.assertEqual(select_profile(profiles, APP, TEAM, UDID.upper(), NOW).path.stem, "new")
        self.assertEqual(select_profile(profiles, APP, TEAM, None, NOW).path.stem, "other-device")
        self.assertEqual(select_profile(profiles, KEYBOARD, TEAM, UDID, NOW).path.stem, "keyboard")

    def test_missing_profile_points_to_provisioning_step(self):
        with self.assertRaisesRegex(ValueError, "provisioning project"):
            select_profile([parsed(sample())], KEYBOARD, TEAM, UDID, NOW)

    def test_identity_requires_a_common_local_certificate(self):
        app = parsed(sample(certificates=(b"app only", b"common")))
        keyboard = parsed(sample(KEYBOARD, certificates=(b"common", b"keyboard only")))
        common = app.certificates[1]
        self.assertEqual(select_identity(app, keyboard, set(app.certificates)), common)
        with self.assertRaisesRegex(ValueError, "No valid local"):
            select_identity(app, keyboard, {app.certificates[0], keyboard.certificates[1]})

    def test_identity_rejects_mismatched_app_id_prefixes(self):
        app = parsed(sample())
        keyboard = parsed(sample(KEYBOARD, prefix="LEGACYPRE0"))
        with self.assertRaisesRegex(ValueError, "different App ID prefixes"):
            select_identity(app, keyboard, set(app.certificates))


class SigningTests(unittest.TestCase):
    def test_signing_stages_both_profiles_and_publishes_only_after_verifying(self):
        for reject_signature in (False, True):
            with self.subTest(reject_signature=reject_signature), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                app = root / "FusionIME.app"
                keyboard = app / "PlugIns/FusionKeyboard.appex"
                keyboard.mkdir(parents=True)
                profiles = []
                for bundle, bundle_id in ((app, APP), (keyboard, KEYBOARD)):
                    (bundle / "Info.plist").write_bytes(plistlib.dumps({
                        "CFBundleIdentifier": bundle_id, "CFBundleSupportedPlatforms": ["iPhoneOS"],
                    }))
                    payload = plistlib.dumps(sample(bundle_id, days_old=0, expires_in=7))
                    path = root / f"{bundle.name}.mobileprovision"
                    path.write_bytes(payload)
                    profiles.append(parse_profile(path, payload))

                commands = []

                def codesign(command, *, check):
                    self.assertTrue(check)
                    bundle = command[-1]
                    commands.append((command[1], bundle.name))
                    self.assertFalse((app / "embedded.mobileprovision").exists())
                    if command[1] == "--force":
                        profile = profiles[0 if bundle.name == app.name else 1]
                        self.assertEqual((bundle / "embedded.mobileprovision").read_bytes(), profile.path.read_bytes())
                        self.assertEqual(plistlib.loads(command[-3].read_bytes()), profile.entitlements())
                    elif reject_signature:
                        raise subprocess.CalledProcessError(1, command)

                with (
                    patch("sign_device.local_profiles", return_value=profiles),
                    patch("sign_device.datetime") as clock,
                    patch("sign_device.subprocess.check_output", return_value=f'  1) {profiles[0].certificates[0]} "Test"'),
                    patch("sign_device.subprocess.run", side_effect=codesign),
                    patch("builtins.print"),
                ):
                    clock.now.return_value = NOW
                    if reject_signature:
                        with self.assertRaises(subprocess.CalledProcessError):
                            sign(app, TEAM, UDID)
                    else:
                        sign(app, TEAM, UDID)
                self.assertEqual(commands, [("--force", keyboard.name), ("--force", app.name), ("--verify", app.name)])
                for bundle in (app, keyboard):
                    self.assertEqual((bundle / "embedded.mobileprovision").is_file(), not reject_signature)


if __name__ == "__main__":
    unittest.main()
