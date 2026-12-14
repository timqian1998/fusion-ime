"""Build the x64 Windows installer with both TSF architectures and release data."""

import argparse
from contextlib import contextmanager
import ctypes
import hashlib
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tomllib
from uuid import uuid4

try:
    from tools.build_environment import release_environment, require_no_local_paths
    from tools.build_notices import ARTIFACT, DICTIONARIES
    from tools.data.storage import ROOT, atomic_open, cache_home
except ModuleNotFoundError:  # python tools/package_windows.py
    from build_environment import release_environment, require_no_local_paths
    from build_notices import ARTIFACT, DICTIONARIES
    from data.storage import ROOT, atomic_open, cache_home


X64 = "x86_64-pc-windows-msvc"
X86 = "i686-pc-windows-msvc"
CHUNK = 1024 * 1024
MAX_FILE = 1024 * 1024 * 1024
MAGIC = b"FIMEPK01"
# The decoder has the same ordered allowlist. No filenames come from the payload.
PAYLOAD_FILES = (
    "fusion_tsf.dll", "x86/fusion_tsf.dll", "fusion-settings.exe",
    "LICENSE", "THIRD_PARTY_NOTICES.md", ARTIFACT,
    *(f"dict/{name}.dict" for name in DICTIONARIES),
    "fusion-setup.exe",
)

@contextmanager
def scratch_directory(parent, prefix):
    # Use inherited Windows ACLs. Python's mkdtemp uses mode 0700, which
    # excludes the restricted SID of a sandboxed build process on Windows.
    path = Path(parent) / f"{prefix}-{uuid4().hex}"
    path.mkdir()
    try:
        yield path
    finally:
        shutil.rmtree(path)


class Compressor:
    """Windows Compression API, XPRESS with Huffman encoding, in buffer mode."""

    def __enter__(self):
        dll = ctypes.WinDLL("cabinet.dll", use_last_error=True)
        ptr, size = ctypes.c_void_p, ctypes.c_size_t
        self.compress = dll.Compress
        self.compress.argtypes = [ptr, ptr, size, ptr, size, ctypes.POINTER(size)]
        self.close = dll.CloseCompressor
        self.close.argtypes = [ptr]
        create = dll.CreateCompressor
        create.argtypes = [ctypes.c_uint32, ptr, ctypes.POINTER(ptr)]
        self.handle = ptr()
        if not create(4, None, ctypes.byref(self.handle)):
            raise ctypes.WinError(ctypes.get_last_error())
        self.buffer = ctypes.create_string_buffer(CHUNK)
        return self

    def __exit__(self, *_):
        self.close(self.handle)

    def encode(self, data):
        written = ctypes.c_size_t()
        if not self.compress(self.handle, data, len(data), self.buffer, len(data) - 1,
                             ctypes.byref(written)):
            if ctypes.get_last_error() == 122:  # ERROR_INSUFFICIENT_BUFFER
                return data
            raise ctypes.WinError(ctypes.get_last_error())
        return self.buffer.raw[:written.value]


def pe_machine(path):
    with path.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError(f"invalid PE binary: {path}")
        stream.seek(0x3C)
        stream.seek(struct.unpack("<I", stream.read(4))[0])
        magic, machine = struct.unpack("<4sH", stream.read(6))
        if magic != b"PE\0\0":
            raise ValueError(f"invalid PE binary: {path}")
        return machine


def release_files(target, home, attribution):
    x64_dir, x86_dir = target / X64 / "release", target / X86 / "release"
    stub = x64_dir / "fusion-setup.exe"
    sources = (
        x64_dir / "fusion_tsf.dll", x86_dir / "fusion_tsf.dll",
        x64_dir / "fusion-settings.exe", ROOT / "LICENSE", ROOT / "THIRD_PARTY_NOTICES.md",
        attribution, *(home / name for name in PAYLOAD_FILES[6:-1]), stub,
    )
    for binary, expected in zip((stub, *sources[:3]), (0x8664, 0x8664, 0x014C, 0x8664)):
        if pe_machine(binary) != expected:
            raise ValueError(f"wrong architecture: {binary}")
        require_no_local_paths(binary)
    return stub, sources


def assemble(stub, files, output, encode, sign=None):
    if len(files) != len(PAYLOAD_FILES):
        raise ValueError("unexpected payload file count")
    with atomic_open(output, binary=True) as stream:
        with stub.open("rb") as source:
            shutil.copyfileobj(source, stream)
        start = stream.tell()
        for path in files:
            with path.open("rb") as source:
                size = os.fstat(source.fileno()).st_size
                if not 0 < size <= MAX_FILE:
                    raise ValueError(f"invalid file size: {path}")
                header = stream.tell()
                stream.write(struct.pack("<Q32x", size))
                digest = hashlib.sha256()
                remaining = size
                while remaining:
                    block = source.read(min(CHUNK, remaining))
                    if not block:
                        raise ValueError(f"file shortened during packaging: {path}")
                    digest.update(block)
                    encoded = encode(block)
                    stream.write(struct.pack("<I", len(encoded)))
                    stream.write(encoded)
                    remaining -= len(block)
                if source.read(1):
                    raise ValueError(f"file grew during packaging: {path}")
                end = stream.tell()
                stream.seek(header + 8)
                stream.write(digest.digest())
                stream.seek(end)
        length = stream.tell() - start
        # Authenticode appends its certificate table at an eight-byte boundary.
        stream.write(b"\0" * (-stream.tell() % 8))
        stream.write(struct.pack("<QQ8s", start, length, MAGIC))
        if sign:
            stream.close()
            with scratch_directory(output.parent, "sign") as directory:
                candidate = directory / output.name
                shutil.copyfile(stream.name, candidate)
                sign(candidate)
                candidate.replace(stream.name)


def signer(thumbprint, timestamp):
    command = [os.environ.get("FUSION_IME_SIGNTOOL", "signtool"), "sign",
               "/fd", "SHA256", "/sha1", thumbprint]
    if timestamp:
        command.extend(("/tr", timestamp, "/td", "SHA256"))
    return lambda path: subprocess.run([*command, str(path)], cwd=ROOT, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--certificate-thumbprint", help="Windows certificate store SHA-1 thumbprint")
    parser.add_argument("--timestamp-url", help="optional RFC 3161 signing timestamp URL")
    args = parser.parse_args()
    if args.timestamp_url and not args.certificate_thumbprint:
        parser.error("--timestamp-url requires --certificate-thumbprint")
    if sys.platform != "win32":
        parser.error("run packaging on x64 Windows with the MSVC targets installed")
    if not os.environ.get("CARGO_TARGET_DIR"):
        parser.error("load scripts/env.ps1 first")
    try:
        home = cache_home()
        target = Path(os.environ["CARGO_TARGET_DIR"])
        with (ROOT / "Cargo.toml").open("rb") as manifest:
            version = tomllib.load(manifest)["workspace"]["package"]["version"]
        for platform in (X64, X86):
            build = ["cargo", "build", "--locked", "--release", "--target", platform]
            targets = ["-p", "fusion-tsf", "--lib"]
            if platform == X64:
                targets.extend(("-p", "fusion-setup", "--bin", "fusion-settings", "--bin", "fusion-setup"))
            subprocess.run([*build, *targets], cwd=ROOT, env=release_environment(ROOT), check=True)
        subprocess.run(["cargo", "run", "--locked", "--release", "-p", "fusion-cli", "--",
                        "verify-dict", str(home / "dict")], cwd=ROOT, check=True)
        with scratch_directory(target, "package-windows") as staging:
            subprocess.run([sys.executable, "tools/build_notices.py", "--check",
                            "--attribution-dir", staging], cwd=ROOT, check=True)
            stub, files = release_files(target, home, staging / ARTIFACT)
            output = home / "dist" / f"fusion-ime-{version}-windows-setup.exe"
            sign = signer(args.certificate_thumbprint, args.timestamp_url) if args.certificate_thumbprint else None
            if sign:
                uninstaller = staging / stub.name
                shutil.copyfile(stub, uninstaller)
                sign(uninstaller)
                files = (*files[:-1], uninstaller)
            with Compressor() as compressor:
                assemble(stub, files, output, compressor.encode, sign)
        print(f"{output} ({output.stat().st_size:,} bytes)")
    except (OSError, ValueError, struct.error, subprocess.CalledProcessError) as error:
        print(f"package_windows: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
