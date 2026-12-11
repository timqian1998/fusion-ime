"""Build and check the browser-local Fusion IME trial assets."""

import argparse
from contextlib import contextmanager
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import struct
import subprocess
import sys
from uuid import uuid4

try:
    from tools import build_notices as notices_builder
    from tools.data.storage import ROOT, cache_home, write_json
except ModuleNotFoundError:  # python tools/build_web_try.py
    import build_notices as notices_builder
    from data.storage import ROOT, cache_home, write_json


TARGET = "wasm32-unknown-unknown"
WASM = "fusion_web.wasm"
NOTICES = "third-party-notices.txt"
MARKDOWN_NOTICES = "third-party-notices.md"
MANIFEST_VERSION = 2
MAX_PACK_BYTES = 22_000_000
MAX_FILE_BYTES = 20_000_000
MAX_ZH_LEXICON_BYTES = 12_000_000


def run(*args, **kwargs):
    return subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def target_installed():
    path = run("rustc", "--print", "target-libdir", "--target", TARGET,
               capture_output=True, text=True, encoding="utf-8").stdout.strip()
    return any(Path(path).glob("libstd-*.rlib"))


def build_wasm():
    # Panic locations in dependencies can embed absolute paths even in release Wasm.
    env = os.environ.copy()
    encoded = env.get("CARGO_ENCODED_RUSTFLAGS")
    flags = encoded.split("\x1f") if encoded else []
    if encoded is None:
        flags = env.get("RUSTFLAGS", "").split()
    cargo_home = Path(env.get("CARGO_HOME") or Path.home() / ".cargo").resolve()
    for path, replacement in ((Path.home(), "/build-home"), (cargo_home, "/cargo"), (ROOT, "/workspace")):
        for spelling in dict.fromkeys((str(path), path.as_posix())):
            flags.append(f"--remap-path-prefix={spelling}={replacement}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    run("cargo", "build", "--locked", "--release", "-p", "fusion-web", "--target", TARGET, env=env)


def attribution_paths(home, references):
    paths = {}
    for name in sorted(references):
        if not re.fullmatch(r"[a-z0-9_.-]+\.tsv", name):
            raise ValueError(f"invalid attribution filename: {name!r}")
        published = notices_builder.PUBLISHED_ATTRIBUTION.get(name, name)
        path = home / "build" / published
        if not path.is_file():
            path = path.with_name(name)
        paths[published] = path
    return sorted(paths.items())


@contextmanager
def staging_directory(parent):
    stage = parent / f".web-try-{uuid4().hex}"
    # Inherit the parent's ACL so child processes can write here on Windows.
    stage.mkdir()
    try:
        yield stage
    finally:
        for path in stage.iterdir():
            path.unlink()
        stage.rmdir()


def file_metadata(path):
    with path.open("rb") as stream:
        return {"file": path.name, "bytes": path.stat().st_size,
                "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def compressed_metadata(path):
    compressed = path.with_suffix(path.suffix + ".gz")
    with path.open("rb") as source, compressed.open("wb") as destination:
        with gzip.GzipFile(filename="", mode="wb", fileobj=destination,
                           compresslevel=9, mtime=0) as stream:
            shutil.copyfileobj(source, stream)
    metadata = file_metadata(compressed)
    return {**file_metadata(path), "gzip_bytes": metadata["bytes"],
            "gzip_sha256": metadata["sha256"]}


def check_asset(out, name, size, sha256):
    actual = file_metadata(out / name)
    if type(size) is not int or actual["bytes"] != size:
        raise ValueError(f"{name}: size mismatch (expected {size!r}, found {actual['bytes']})")
    if actual["sha256"] != sha256:
        raise ValueError(f"{name}: SHA-256 mismatch")


def check_existing_pack(out):
    """Check the on-disk package before running Rust or Node."""
    try:
        try:
            contents = (out / "manifest.json").read_text(encoding="utf-8")
        except FileNotFoundError:
            return False
        manifest = json.loads(contents)
        version = manifest.get("version") if isinstance(manifest, dict) else None
        if type(version) is not int or version != MANIFEST_VERSION:
            raise ValueError(f"manifest version {version!r}, expected {MANIFEST_VERSION}")

        compressed = [manifest["wasm"], *manifest["dictionaries"]]
        for entry in [*compressed, *manifest["attachments"]]:
            name = entry["file"]
            if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_.-]*", name):
                raise ValueError(f"invalid asset filename {name!r}")
            check_asset(out, name, entry["bytes"], entry["sha256"])
        for entry in compressed:
            check_asset(out, entry["file"] + ".gz", entry["gzip_bytes"], entry["gzip_sha256"])
    except (OSError, KeyError, TypeError, ValueError) as error:
        if sys.platform == "win32":
            quoted_out = "'" + str(out).replace("'", "''") + "'"
        else:
            quoted_out = shlex.quote(str(out))
        raise ValueError(f"Invalid web trial package in {out} ({error}). "
                         f"Rebuild it with: python tools/build_web_try.py --out {quoted_out}") from error
    return True


def build(out, home, cargo_target):
    full = home / "dict"
    if out.resolve() == full.resolve():
        raise ValueError("web output must differ from the full dictionary directory")
    out.parent.mkdir(parents=True, exist_ok=True)
    with staging_directory(out.parent) as stage:
        build_wasm()
        compiled = run("cargo", "run", "--locked", "--release", "-p", "fusion-cli", "--",
                       "web-dict", full, stage, "--people", ROOT / "data" / "famous_people.tsv",
                       stdout=subprocess.PIPE,
                       text=True, encoding="utf-8")
        entries = json.loads(compiled.stdout)
        provenance = {entry["file"]: notices_builder.dictionary_metadata(stage / entry["file"], entry["kind"])
                      for entry in entries}
        sources_file = ROOT / "data" / "sources.json"
        manifest = {source["id"]: source for source in json.loads(
            sources_file.read_text(encoding="utf-8"))}
        sources, refs = notices_builder.validated_sources(manifest, provenance)
        for entry in entries:
            name = entry["file"]
            path = stage / name
            limit = MAX_ZH_LEXICON_BYTES if name == "zh_lexicon.dict" else MAX_FILE_BYTES
            if entry["bytes"] != path.stat().st_size or entry["bytes"] > limit:
                raise ValueError(f"{name}: exceeds the file limit or has an incorrect size")
            entry.update(compressed_metadata(path))
            entry["sources"] = sorted(source for source, names in sources.items() if name in names)
        total = sum(entry["bytes"] for entry in entries)
        if total > MAX_PACK_BYTES:
            raise ValueError(f"{total} bytes exceeds the dictionary pack limit")
        paths = attribution_paths(home, refs)
        crates = notices_builder.collect_crates({"WebAssembly": (TARGET, "fusion-web")})
        code = notices_builder.render_code(crates, web=True)
        notices = "# 融合输入法网页试打第三方声明\n" + code
        notices += notices_builder.render_data(manifest, sources, paths, code, web=True)
        # Keep the current site's Markdown link working until it switches to text.
        attachments = [NOTICES, MARKDOWN_NOTICES]
        for name in attachments:
            (stage / name).write_text(notices, encoding="utf-8", newline="\n")
        if paths:
            notices_builder.write_attribution(stage / notices_builder.ARTIFACT, paths)
            attachments.append(notices_builder.ARTIFACT)
        shutil.copyfile(cargo_target / TARGET / "release" / WASM, stage / WASM)
        write_json(stage / "manifest.json", {
            "version": MANIFEST_VERSION, "dictionaries": entries, "dictionary_bytes": total,
            "wasm": compressed_metadata(stage / WASM),
            "sources": {source: {key: manifest[source][key] for key in ("version", "url", "license")}
                        for source in sorted(sources)},
            "notices": NOTICES,
            "attribution": notices_builder.ARTIFACT if paths else None,
            "attachments": [file_metadata(stage / name) for name in attachments],
        })
        out.mkdir(parents=True, exist_ok=True)
        for path in sorted(stage.iterdir()):
            if path.name != "manifest.json":
                path.replace(out / path.name)
        (stage / "manifest.json").replace(out / "manifest.json")
    print(f"Web trial: {total:,} dictionary bytes in {out}")
    if total > 16_000_000:
        print("Web trial dictionaries exceed the 16 MB target.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, metavar="DIR",
                        help="default: FUSION_WEB_TRY_DIR, or FUSION_IME_HOME/web-try if unset")
    parser.add_argument("--check", action="store_true", help="build Wasm when installed and test existing assets")
    args = parser.parse_args()
    try:
        home = cache_home()
        out = (args.out or Path(os.environ.get("FUSION_WEB_TRY_DIR") or home / "web-try")).resolve()
        has_package = args.check and check_existing_pack(out)
        wasm_args = []
        if not target_installed():
            message = f"Rust target {TARGET} is missing. Install it with: rustup target add {TARGET}"
            if not args.check:
                raise ValueError(message)
            print(f"Skipping web Wasm build. {message}")
        elif not os.environ.get("CARGO_TARGET_DIR"):
            raise ValueError("Load scripts/env.ps1 or scripts/env.sh from the repository root first.")
        elif args.check:
            build_wasm()
            wasm_args.append(Path(os.environ["CARGO_TARGET_DIR"]) / TARGET / "release" / WASM)
        else:
            build(out, home, Path(os.environ["CARGO_TARGET_DIR"]))
        if args.check:
            if not has_package:
                print(f"Skipping web end-to-end test: no generated manifest in {out}")
            elif shutil.which("node"):
                run("node", "tools/test_web_try.mjs", out, *wasm_args)
            else:
                print("Skipping web end-to-end test: Node was not found.")
    except (OSError, KeyError, TypeError, ValueError, struct.error, subprocess.CalledProcessError) as error:
        print(f"build_web_try: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
