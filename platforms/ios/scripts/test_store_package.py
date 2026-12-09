from pathlib import Path
import plistlib
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from archive import create_archive
from check_bundle import KEYBOARD, check_privacy, dictionary_sources, notices, read_plist
from sign_device import SOURCE_BUNDLES


class BundleChecks(unittest.TestCase):
    def test_privacy_manifest_must_be_present_and_match_the_audit(self):
        source = SOURCE_BUNDLES["app"]
        with tempfile.TemporaryDirectory() as temp:
            bundle = Path(temp)
            manifest = bundle / "PrivacyInfo.xcprivacy"
            with self.assertRaises(FileNotFoundError):
                check_privacy(bundle, source)
            manifest.write_bytes(source.with_name("privacyinfo.xcprivacy").read_bytes())
            check_privacy(bundle, source)
            altered = read_plist(manifest)
            altered["NSPrivacyAccessedAPITypes"][0]["NSPrivacyAccessedAPITypeReasons"] = ["3B52.1"]
            manifest.write_bytes(plistlib.dumps(altered))
            with self.assertRaisesRegex(ValueError, "Incorrect privacy manifest"):
                check_privacy(bundle, source)

    def test_each_packaged_dictionary_requires_approved_and_permissive_provenance(self):
        provenance = b'{"bundle_ok":true,"inputs":[{"tsv":"words.tsv","provenance":{"bundle_ok":true,"source_ids":["words"]}}]}'
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp)
            for kind, name in enumerate(notices.DICTIONARIES, 1):
                header = struct.pack("<8sHHI8xII48x", b"FIMEDICT", 1, kind, 80 + len(provenance), 80, len(provenance))
                (directory / f"{name}.dict").write_bytes(header + provenance)
            source = {"id": "words", "bundle_ok": True, "license": "MIT"}
            with patch.object(notices, "read_json", return_value=[source]):
                self.assertEqual(len(dictionary_sources(directory)[1]["words"]), 10)
                source["bundle_ok"] = False
                with self.assertRaisesRegex(ValueError, "without bundle_ok=true"):
                    dictionary_sources(directory)
                source["bundle_ok"] = True
                for license in ("CC-BY-SA-4.0", "GPL-3.0-only", "unknown"):
                    source["license"] = license
                    with self.assertRaisesRegex(ValueError, "unapproved or unknown license"):
                        dictionary_sources(directory)
                (directory / "extra.dict").touch()
                with self.assertRaisesRegex(ValueError, "Unexpected dictionary set"):
                    dictionary_sources(directory)


class ArchiveTests(unittest.TestCase):
    def test_publish_only_after_checking_symbols_structure_and_signature(self):
        for reject_signature in (False, True):
            with self.subTest(reject_signature=reject_signature), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                staging = root / "staging"
                app = staging / "FusionIME.app"
                keyboard = app / KEYBOARD
                keyboard.mkdir(parents=True)
                for kind, bundle in (("app", app), ("keyboard", keyboard)):
                    info = read_plist(SOURCE_BUNDLES[kind])
                    info.update(FusionDictionarySource="full", CFBundleVersion="27")
                    (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
                    (staging / "dSYMs" / f"{bundle.name}.dSYM").mkdir(parents=True)
                output = root / "FusionIME-27.xcarchive"
                identity = "Apple Development: Test Identity"

                def verify(command, *, check):
                    self.assertTrue(check)
                    self.assertFalse(output.exists())
                    if command[0].endswith("plutil"):
                        properties = read_plist(command[-1])["ApplicationProperties"]
                        self.assertEqual(properties["ApplicationPath"], "Applications/FusionIME.app")
                        self.assertEqual(properties["CFBundleVersion"], "27")
                        self.assertEqual(properties["SigningIdentity"], identity)
                    elif reject_signature:
                        raise subprocess.CalledProcessError(1, command)

                with (
                    patch("archive.uuids", return_value={("uuid", "(arm64)")}),
                    patch("archive.sign") as sign,
                    patch("archive.subprocess.check_output", return_value=f"Authority={identity}\nTeamIdentifier=ABCDE12345\n"),
                    patch("archive.subprocess.run", side_effect=verify),
                    patch("builtins.print"),
                ):
                    if reject_signature:
                        with self.assertRaises(subprocess.CalledProcessError):
                            create_archive(staging, output, "ABCDE12345")
                    else:
                        create_archive(staging, output, "ABCDE12345")
                    sign.assert_called_once_with(app, "ABCDE12345")
                self.assertEqual((output / "Products/Applications/FusionIME.app" / KEYBOARD).is_dir(),
                                 not reject_signature)
                self.assertEqual((output / "dSYMs/FusionKeyboard.appex.dSYM").is_dir(), not reject_signature)


if __name__ == "__main__":
    unittest.main()
