"""Format tests and an opt-in, no-system smoke test of the actual Windows package."""

import ctypes
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from time import perf_counter
import unittest
from zipfile import ZipFile

from tools import package_windows as package


class PackageTest(unittest.TestCase):
    def setUp(self):
        self.root = self.enterContext(package.scratch_directory(
            os.environ.get("CARGO_TARGET_DIR", tempfile.gettempdir()), "fusion-package"))

    def test_assemble_preserves_stub_and_indexes_all_payload_blocks(self):
        stub = self.root / "stub"
        stub.write_bytes(b"stub!")
        sources = []
        for index, _ in enumerate(package.PAYLOAD_FILES):
            path = self.root / str(index)
            path.write_bytes(bytes([index]) * (package.CHUNK + 5 if index == 0 else index + 1))
            sources.append(path)
        output = self.root / "setup.exe"
        package.assemble(stub, sources, output, lambda block: block)
        data = output.read_bytes()
        start, length, magic = struct.unpack_from("<QQ8s", data, len(data) - 24)
        self.assertEqual(data[:start], stub.read_bytes())
        self.assertEqual(magic, package.MAGIC)
        self.assertEqual(len(data) % 8, 0)
        self.assertLess(len(data) - 24 - start - length, 8)
        position = start
        for path in sources:
            original = path.read_bytes()
            size, digest = struct.unpack_from("<Q32s", data, position)
            self.assertEqual(size, len(original))
            self.assertEqual(digest, hashlib.sha256(original).digest())
            position += 40
            for offset in range(0, size, package.CHUNK):
                stored, = struct.unpack_from("<I", data, position)
                position += 4
                self.assertEqual(data[position:position + stored], original[offset:offset + package.CHUNK])
                position += stored
        self.assertEqual(position, start + length)

    def test_failed_packaging_keeps_existing_package(self):
        output = self.root / "setup.exe"
        output.write_bytes(b"previous")
        with self.assertRaises(ValueError):
            package.assemble(output, [], output, lambda data: data)
        empty = self.root / "empty"
        empty.touch()
        with self.assertRaisesRegex(ValueError, "invalid file size"):
            package.assemble(output, [empty] * len(package.PAYLOAD_FILES), output, lambda data: data)
        self.assertEqual(output.read_bytes(), b"previous")

    def test_binaries_with_local_paths_are_rejected(self):
        binary = self.root / "fusion_tsf.dll"
        binary.write_bytes(b"/cargo/registry/src/windows/lib.rs")
        package.require_no_local_paths(binary)
        for spelling in (str(Path.home()).encode(), Path.home().as_posix().upper().encode("utf-16-le")):
            binary.write_bytes(b"MZ" + spelling + b"/x.rs")
            with self.assertRaisesRegex(ValueError, "path from this machine"):
                package.require_no_local_paths(binary)

    @unittest.skipUnless(sys.platform == "win32", "Windows Compression API")
    def test_compression_and_raw_fallback(self):
        with package.Compressor() as compressor:
            self.assertLess(len(compressor.encode(b"fusion" * 1000)), 6000)
            self.assertEqual(compressor.encode(b"x"), b"x")


@unittest.skipUnless(sys.platform == "win32" and os.environ.get("FUSION_IME_TEST_INSTALLER"),
                     "set FUSION_IME_TEST_INSTALLER to exercise a built package")
class InstallerTest(unittest.TestCase):
    def setUp(self):
        self.setup = Path(os.environ["FUSION_IME_TEST_INSTALLER"]).resolve(strict=True)
        self.workspace = self.enterContext(package.scratch_directory(
            os.environ["CARGO_TARGET_DIR"], "fusion-installer"))
        self.root = self.workspace / "Fusion IME"
        # Allow non-elevated smoke tests of the real manifest-bearing image.
        # Invocations use either the read-only system check or the no-system mode.
        self.env = {**os.environ, "__COMPAT_LAYER": "RunAsInvoker"}

    def invoke(self, image, *flags, success=True):
        start = perf_counter()
        result = subprocess.run([str(image), "--install-dir", str(self.root),
                                 "--no-system", "--silent", *flags],
                                env=self.env, capture_output=True, timeout=120)
        detail = result.stderr.decode("utf-8", errors="replace")
        if success:
            self.assertEqual(result.returncode, 0, detail)
        else:
            self.assertNotEqual(result.returncode, 0, detail)
        return perf_counter() - start

    def test_real_package_system_check(self):
        import winreg

        com_key = r"SOFTWARE\Classes\CLSID\{DA600E2B-9E3B-422C-B7BE-3E29851D9631}\InprocServer32"

        def registered_dll(view):
            try:
                with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, com_key, 0,
                                    winreg.KEY_QUERY_VALUE | view) as key:
                    return winreg.QueryValueEx(key, "")[0]
            except FileNotFoundError:
                return "absent"

        views = {"x64": winreg.KEY_WOW64_64KEY, "x86": winreg.KEY_WOW64_32KEY}
        registrations = {arch: registered_dll(view) for arch, view in views.items()}
        result = subprocess.run([str(self.setup), "--check-system"],
                                cwd=self.workspace, env=self.env, capture_output=True,
                                encoding="utf-8", timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("\0", result.stdout)
        entries = dict(line.split("=", 1) for line in result.stdout.splitlines())
        for arch, name, machine in (("x64", "System32", 0x8664), ("x86", "SysWOW64", 0x014C)):
            with self.subTest(arch=arch):
                directory = Path(entries[f"system_directory_{arch}"])
                program = Path(entries[f"regsvr32_{arch}"])
                self.assertTrue(directory.is_absolute() and directory.is_dir(), directory)
                self.assertEqual(directory.name.casefold(), name.casefold())
                self.assertEqual(program, directory / "regsvr32.exe")
                self.assertTrue(program.is_file(), program)
                self.assertEqual(package.pe_machine(program), machine)
                registered = entries[f"registered_{arch}"]
                self.assertEqual(registered, registrations[arch])
                self.assertEqual(registered, registered_dll(views[arch]))
                if registered != "absent":
                    self.assertTrue(Path(registered).is_absolute(), registered)

        program_files = Path(entries["program_files"])
        common_programs = Path(entries["common_programs"])
        for directory in (program_files, common_programs):
            self.assertTrue(directory.is_absolute() and directory.is_dir(), directory)
        self.assertEqual(Path(entries["install_root"]), program_files / "Fusion IME")
        self.assertEqual(Path(entries["shortcut"]), common_programs / "融合输入法设置.lnk")
        self.assertIn(entries["installed"], {"true", "false"})
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_real_package_install_loaded_upgrade_and_uninstall(self):
        import _ctypes

        elapsed = self.invoke(self.setup)
        print(f"install: {elapsed:.3f} s")
        self.assertEqual(
            {path.relative_to(self.root).as_posix() for path in self.root.rglob("*") if path.is_file()},
            {*package.PAYLOAD_FILES, ".fusion-ime-installed"},
        )
        self.assertEqual(package.pe_machine(self.root / "fusion_tsf.dll"), 0x8664)
        self.assertEqual(package.pe_machine(self.root / "x86/fusion_tsf.dll"), 0x014C)
        self.assertEqual(package.pe_machine(self.root / "fusion-settings.exe"), 0x8664)
        for name in package.DICTIONARIES:
            relative = Path("dict", f"{name}.dict")
            with (self.root / relative).open("rb") as installed, (package.cache_home() / relative).open("rb") as cached:
                self.assertEqual(hashlib.file_digest(installed, "sha256").digest(),
                                 hashlib.file_digest(cached, "sha256").digest())
        with ZipFile(self.root / package.ARTIFACT) as archive:
            self.assertIsNone(archive.testzip())

        with (self.root / "keep.txt").open("w", encoding="utf-8") as user_file:
            user_file.write("keep")
        (self.root / "dict" / "keep.dict").touch()
        dll = ctypes.WinDLL(str(self.root / "fusion_tsf.dll"))
        try:
            elapsed = self.invoke(self.setup)
            print(f"loaded DLL upgrade: {elapsed:.3f} s")
            [parked] = self.root.glob("fusion_tsf.dll.fusion-old-*")
            self.assertTrue((self.root / "fusion_tsf.dll").is_file())
            self.assertEqual(package.pe_machine(parked), 0x8664)
        finally:
            _ctypes.FreeLibrary(dll._handle)

        elapsed = self.invoke(self.setup, "--uninstall")
        print(f"uninstall: {elapsed:.3f} s")
        self.assertEqual({path.relative_to(self.root).as_posix() for path in self.root.rglob("*") if path.is_file()},
                         {"keep.txt", "dict/keep.dict"})
        self.assertEqual((self.root / "keep.txt").read_text(encoding="utf-8"), "keep")

    def test_rejects_bad_hash_without_replacing_live_files(self):
        bad = self.workspace / "damaged.exe"
        # Use the real uninstaller image as a small stub, then make a synthetic
        # payload whose first digest fails. No full installer copy is needed.
        self.invoke(self.setup)
        executable = self.root / "fusion-setup.exe"
        sample = self.workspace / "sample"
        sample.write_bytes(b"synthetic")
        package.assemble(executable, [sample] * len(package.PAYLOAD_FILES), bad, lambda data: data)
        with bad.open("r+b") as stream:
            stream.seek(-24, os.SEEK_END)
            start, = struct.unpack("<Q", stream.read(8))
            stream.seek(start + 8)
            first = stream.read(1)
            stream.seek(start + 8)
            stream.write(bytes([first[0] ^ 1]))
        original_size = (self.root / "fusion_tsf.dll").stat().st_size
        self.invoke(bad, success=False)
        self.assertEqual((self.root / "fusion_tsf.dll").stat().st_size, original_size)
        self.assertFalse(list(self.root.glob(".fusion-stage-*")))
        self.invoke(executable, "--uninstall")
        self.assertFalse((self.root / ".fusion-ime-installed").exists())
        # A running uninstaller can park its own image until it exits.
        self.assertTrue(all(path.name.startswith("fusion-setup.exe.fusion-old-")
                            for path in self.root.glob("*")))


if __name__ == "__main__":
    unittest.main()
