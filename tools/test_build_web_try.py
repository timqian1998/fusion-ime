"""Check web release metadata with synthetic dictionaries and Wasm."""

from contextlib import redirect_stderr
import gzip
import hashlib
from io import StringIO
import json
import os
from pathlib import Path
import shutil
from subprocess import CompletedProcess
import sys
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4
from zipfile import ZipFile

from tools import build_web_try as web


class BuildWebTryTest(unittest.TestCase):
    def setUp(self):
        # Inherit the parent's ACL under the Windows sandbox.
        self.root = Path(tempfile.gettempdir()) / f"fusion-web-test-{uuid4().hex}"
        self.root.mkdir()
        self.addCleanup(shutil.rmtree, self.root)

    def test_default_output_uses_environment_and_explicit_output_takes_priority(self):
        home = self.root / "cache"
        target = home / "target"
        configured = home / "web trial copy"
        explicit = self.root / "explicit"
        cases = [(None, [], home / "web-try"), ("", [], home / "web-try"),
                 (str(configured), [], configured), (str(configured), ["--out", str(explicit)], explicit)]
        for value, args, expected in cases:
            with self.subTest(value=value, args=args), patch.dict(os.environ, {
                "FUSION_IME_HOME": str(home), "CARGO_TARGET_DIR": str(target),
            }, clear=True), patch.object(sys, "argv", ["build_web_try.py", *args]), \
                    patch.object(web, "target_installed", return_value=True), patch.object(web, "build") as build:
                if value is not None:
                    os.environ["FUSION_WEB_TRY_DIR"] = value
                self.assertEqual(web.main(), 0)
                build.assert_called_once_with(expected.resolve(), home.resolve(), target)

    def test_check_rejects_bad_version_hash_and_size_without_rebuilding(self):
        out = self.root / "web trial copy"
        out.mkdir()
        wasm = out / web.WASM
        wasm.write_bytes(b"test wasm")
        metadata = web.compressed_metadata(wasm)
        manifest = {"version": 2, "wasm": metadata, "dictionaries": [], "attachments": []}
        cases = [({**manifest, "version": 1}, "manifest version 1, expected 2"),
                 ({**manifest, "wasm": {**metadata, "sha256": "0" * 64}}, f"{web.WASM}: SHA-256 mismatch"),
                 ({**manifest, "wasm": {**metadata, "gzip_bytes": 1}}, f"{web.WASM}.gz: size mismatch")]
        for contents, reason in cases:
            with self.subTest(reason=reason), patch.object(sys, "argv", ["build_web_try.py", "--check"]), \
                    patch.dict(os.environ, {"FUSION_WEB_TRY_DIR": str(out)}), \
                    patch.object(web, "target_installed") as target_installed, redirect_stderr(StringIO()) as stderr:
                manifest_file = out / "manifest.json"
                web.write_json(manifest_file, contents)
                before = manifest_file.read_bytes()
                self.assertEqual(web.main(), 1)
                target_installed.assert_not_called()
                self.assertEqual(manifest_file.read_bytes(), before)
                diagnostic = stderr.getvalue().splitlines()
                self.assertEqual(len(diagnostic), 1)
                self.assertIn(reason, diagnostic[0])
                self.assertIn(f"python tools/build_web_try.py --out '{out.resolve()}'", diagnostic[0])

    def test_two_builds_match_and_manifest_describes_every_asset(self):
        root = self.root
        home = root / "cache"
        target = home / "target"
        wasm = target / web.TARGET / "release" / web.WASM
        wasm.parent.mkdir(parents=True)
        wasm.write_bytes(b"\0asm" + b"test Wasm" * 100)
        dictionary = b"test dictionary" * 100
        (root / "data").mkdir()
        source = {"id": "sample", "name": "Sample corpus", "version": "1",
                  "license": "项目自有数据", "url": "https://example.org", "bundle_ok": True}
        web.write_json(root / "data" / "sources.json", [source])
        (home / "build").mkdir()
        attribution = b"sentence_id\tauthor\n1\tSample name\n"
        (home / "build" / "sample.attribution.tsv").write_bytes(attribution)
        dictionary_inputs = [{"tsv": "sample.tsv", "provenance": {
            "bundle_ok": True, "source_ids": ["sample"], "attribution": "sample.attribution.tsv",
        }}]

        def compile_dictionary(*args, **kwargs):
            command, full, stage, flag, people = args[-5:]
            self.assertEqual((command, full, flag, people), (
                "web-dict", home / "dict", "--people", root / "data" / "famous_people.tsv",
            ))
            (stage / "zh_lexicon.dict").write_bytes(dictionary)
            entries = [{"file": "zh_lexicon.dict", "kind": 1, "bytes": len(dictionary), "entries": 8}]
            return CompletedProcess(args, 0, json.dumps(entries))

        outputs = [root / "first", root / "second"]
        with patch.object(web, "ROOT", root), patch.object(web, "build_wasm"), \
                patch.object(web, "run", side_effect=compile_dictionary), \
                patch.object(web.notices_builder, "dictionary_metadata", return_value=dictionary_inputs), \
                patch.object(web.notices_builder, "collect_crates", return_value=[]):
            for out in outputs:
                web.build(out, home, target)
        first, second = [{path.name: path.read_bytes() for path in out.iterdir()} for out in outputs]
        self.assertEqual(first, second)
        self.assertTrue(web.check_existing_pack(outputs[0]))
        manifest = json.loads(first["manifest.json"])
        self.assertEqual(manifest["version"], 2)
        self.assertEqual(manifest["dictionary_bytes"], len(dictionary))
        self.assertEqual(manifest["wasm"]["file"], web.WASM)
        self.assertEqual(manifest["dictionaries"][0]["sources"], ["sample"])
        self.assertEqual(manifest["dictionaries"][0]["entries"], 8)
        self.assertEqual(manifest["notices"], "third-party-notices.txt")
        self.assertEqual(first[manifest["notices"]], first["third-party-notices.md"])
        with ZipFile(outputs[0] / manifest["attribution"]) as archive:
            self.assertEqual(archive.read("sample.attribution.tsv"), attribution)

        listed = {"manifest.json"}
        compressed_entries = [manifest["wasm"], *manifest["dictionaries"]]
        for entry in [*compressed_entries, *manifest["attachments"]]:
            name = entry["file"]
            listed.add(name)
            self.assertEqual(entry["bytes"], len(first[name]))
            self.assertEqual(entry["sha256"], hashlib.sha256(first[name]).hexdigest())
        for entry in compressed_entries:
            name = entry["file"] + ".gz"
            listed.add(name)
            compressed = first[name]
            self.assertEqual(entry["gzip_bytes"], len(compressed))
            self.assertEqual(entry["gzip_sha256"], hashlib.sha256(compressed).hexdigest())
            self.assertEqual(gzip.decompress(compressed), first[entry["file"]])
            self.assertEqual(compressed[:9], b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02")
        self.assertEqual(listed, first.keys())


if __name__ == "__main__":
    unittest.main()
