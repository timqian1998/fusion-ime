"""Tests with synthetic provenance, local license files, and a fake Cargo graph."""

import json
from pathlib import Path
import shutil
import struct
import unittest
from uuid import uuid4
from zipfile import ZipFile

from tools import build_notices as notices


class NoticesTest(unittest.TestCase):
    def setUp(self):
        self.root = notices.ROOT / f"tmp-notices-{uuid4().hex}"
        self.root.mkdir()
        self.addCleanup(shutil.rmtree, self.root)
        self.output = self.root / "THIRD_PARTY_NOTICES.md"
        self.manifest = {"sample": {
            "name": "Sample corpus", "version": "2000-01-01", "url": "https://example.org",
            "license": "MIT", "bundle_ok": True,
        }}
        (self.root / "dict").mkdir()
        (self.root / "build").mkdir()
        (self.root / "Cargo.toml").touch()
        (self.root / "LICENSE-MIT").write_text(
            "MIT License\n\nCopyright (c) Sample author\n\nPermission is hereby granted.\n",
            encoding="utf-8",
        )
        self.crate = {
            "name": "sample-crate", "version": "1.2.3", "license": "Apache-2.0 OR MIT",
            "manifest_path": str(self.root / "Cargo.toml"),
        }
        self.crates = [(self.crate, ["macOS", "Windows"])]
        for kind, name in enumerate(notices.DICTIONARIES, 1):
            self.write_dictionary(name, kind)

    def write_dictionary(self, name, kind):
        data = {"bundle_ok": True, "inputs": [{
            "tsv": "sample.tsv", "provenance": {
                "source_ids": ["sample"], "bundle_ok": True, "attribution": "sample.attribution.tsv",
            },
        }]}
        metadata = json.dumps(data).encode()
        header = struct.pack("<8sHHI8xII48x", b"FIMEDICT", 1, kind, 80 + len(metadata), 80, len(metadata))
        (self.root / "dict" / f"{name}.dict").write_bytes(header + metadata)
        (self.root / "build" / "sample.attribution.tsv").write_text(
            "sentence_id\tauthor\n12\tExampleAuthor\n", encoding="utf-8", newline="\n",
        )

    def run_notices(self, **kwargs):
        notices.run(self.root, self.output, self.manifest, self.crates, **kwargs)

    def test_generate_and_check(self):
        attachment = self.root / notices.ARTIFACT
        self.run_notices(attribution=attachment)
        content = self.output.read_bytes()
        self.assertNotIn(b"\r", content)
        self.assertIn(b"Sample corpus", content)
        self.assertIn(b"sample-crate | 1.2.3 | Apache-2.0 OR MIT | MIT", content)
        self.assertIn(b"Copyright (c) Sample author", content)
        self.assertIn(b"ExampleAuthor", content)
        self.assertEqual(content.count(b"Permission is hereby granted"), 1)
        with ZipFile(attachment) as zip_file:
            self.assertEqual(zip_file.read("sample.attribution.tsv"), b"sentence_id\tauthor\n12\tExampleAuthor\n")
        self.run_notices(check=True)

    def test_forbidden_and_missing_bundle_flag(self):
        self.manifest["sample"]["bundle_ok"] = False
        with self.assertRaisesRegex(ValueError, "bundle_ok=true: sample"):
            self.run_notices()
        del self.manifest["sample"]["bundle_ok"]
        with self.assertRaisesRegex(ValueError, "bundle_ok=true: sample"):
            self.run_notices(check=True)

    def test_unknown_or_required_nonpermissive_license(self):
        for expression in ("NoSuchLicense", "MIT AND GPL-3.0-only", "MIT WITH Unknown-exception"):
            with self.subTest(expression=expression):
                self.crate["license"] = expression
                with self.assertRaisesRegex(ValueError, "unapproved or unknown license"):
                    self.run_notices()
        self.assertEqual(notices.code_licenses("(Apache-2.0 OR MIT) AND BSD-3-Clause"),
                         {"MIT", "BSD-3-Clause"})

    def test_offline_tokenizer_is_only_excluded_from_count_tables(self):
        tokenizer = "sudachidict-core-python"
        manifest = {
            tokenizer: {"role": "tool", "bundle_ok": False},
            "sudachidict-small": {"bundle_ok": True},
            "sudachidict-core": {"bundle_ok": True},
        }
        item = {"tsv": "ja_bigram.tsv", "provenance": {
            "source_ids": list(manifest), "bundle_ok": True,
            "tokenizer": {"SudachiDict-core": "20000101"},
        }}
        sources, _ = notices.validated_sources(manifest, {"ja_bigram.dict": [item]})
        self.assertEqual(set(sources), {"sudachidict-small", "sudachidict-core"})
        item["tsv"] = "ja_lexicon.tsv"
        with self.assertRaisesRegex(ValueError, f"bundle_ok=true: {tokenizer}"):
            notices.validated_sources(manifest, {"ja_lexicon.dict": [item]})

    def test_check_detects_stale_data_and_code(self):
        self.run_notices()
        original = self.output.read_bytes()
        self.output.write_bytes(original.replace(b"Sample corpus", b"Old corpus"))
        with self.assertRaisesRegex(ValueError, "is stale"):
            self.run_notices(check=True)
        (self.root / "dict" / "en_words.dict").unlink()
        self.run_notices(check=True)
        self.output.write_bytes(original.replace(b"1.2.3", b"1.2.2"))
        with self.assertRaisesRegex(ValueError, "is stale"):
            self.run_notices(check=True)

    def test_walk_excludes_build_dev_and_proc_macro_only_packages(self):
        dependencies = {"root": [("lib", None), ("dev", "dev"), ("build", "build"), ("macro", None)],
                        "lib": [], "dev": [], "build": [], "macro": [("macro-helper", None)],
                        "macro-helper": []}
        metadata = {
            "workspace_members": ["root"],
            "packages": [
                {"id": name, "name": name, "targets": [{"kind": ["proc-macro" if name == "macro" else "lib"]}]}
                for name in dependencies
            ],
            "resolve": {"nodes": [
                {"id": name, "deps": [{"pkg": pkg, "dep_kinds": [{"kind": kind}]} for pkg, kind in deps]}
                for name, deps in dependencies.items()
            ]},
        }
        self.assertEqual([p["name"] for p in notices.runtime_packages(metadata, "root")], ["lib"])


if __name__ == "__main__":
    unittest.main()
