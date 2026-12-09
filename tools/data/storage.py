"""Cache, verified downloads and TSV output."""

import bz2
import csv
import gzip
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import UTC, datetime
from email.utils import parsedate_to_datetime
from http.client import HTTPException
from pathlib import Path
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[2]
VERSION = "1.1.0"
HTTP_HEADERS = {"User-Agent": "Fusion-IME-Data/1.0"}


def cache_home():
    if home := os.environ.get("FUSION_IME_HOME"):
        return Path(home).expanduser().resolve()
    if sys.platform == "win32":
        return Path(os.environ["LOCALAPPDATA"]) / "fusion-ime"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Caches" / "fusion-ime"
    return Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "fusion-ime"


@contextmanager
def atomic_open(path, binary=False):
    """Keep the previous output if writing or verification fails."""
    path.parent.mkdir(parents=True, exist_ok=True)
    mode = "wb" if binary else "w"
    options = {} if binary else {"encoding": "utf-8", "newline": "\n"}
    with tempfile.NamedTemporaryFile(mode, dir=path.parent, delete=False, **options) as stream:
        temporary = Path(stream.name)
        try:
            yield stream
            stream.close()
            temporary.replace(path)
        finally:
            stream.close()
            temporary.unlink(missing_ok=True)


def write_json(path, value):
    with atomic_open(path) as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2)
        stream.write("\n")


def fingerprint(stream):
    return {"size": os.fstat(stream.fileno()).st_size,
            "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def copy_verified(origin, destination, verify):
    with atomic_open(destination, binary=True) as stream:
        temporary = Path(stream.name)
        shutil.copyfileobj(origin, stream)
        stream.flush()
        with temporary.open("rb") as check:
            return verify(check)


@dataclass(frozen=True)
class Asset:
    source_id: str
    filename: str
    url: str | None = None
    use_ranges: bool = False
    rolling: bool = False


def http_validators(headers):
    return {key: headers[key] for key in ("ETag", "Last-Modified") if headers.get(key)}


def download(url, destination, verify, use_ranges=False, validators=None):
    if not use_ranges:
        with urlopen(Request(url, headers=HTTP_HEADERS), timeout=90) as response:
            if validators is not None:
                validators.update(http_validators(response.headers))
            return copy_verified(response, destination, verify)

    # The server can stall on large unbounded responses. Bounded requests also
    # let the server fall back to an ordinary 200 response on the first request.
    chunk_size = 4 * 1024 * 1024
    start = 0
    total = None
    with atomic_open(destination, binary=True) as stream:
        while total is None or start < total:
            end = start + chunk_size - 1
            headers = {**HTTP_HEADERS, "Range": f"bytes={start}-{end}"}
            if start and validators:
                etag = validators.get("ETag", "")
                if_range = etag if etag and not etag.startswith("W/") else validators.get("Last-Modified")
                if if_range:
                    headers["If-Range"] = if_range
            request = Request(url, headers=headers)
            with urlopen(request, timeout=90) as response:
                if validators is not None:
                    current = http_validators(response.headers)
                    if start and any(validators.get(key, value) != value for key, value in current.items()):
                        raise ValueError(f"{url}: HTTP validators changed during the download")
                    validators.update(current)
                if response.status == 200 and start == 0:
                    shutil.copyfileobj(response, stream)
                    break
                interval = re.fullmatch(r"bytes (\d+)-(\d+)/(\d+)", response.headers.get("Content-Range", ""))
                if response.status != 206 or interval is None:
                    raise ValueError(f"{url}: server did not return the requested byte range")
                first, last, length = map(int, interval.groups())
                if (first != start or not first <= last <= min(end, length - 1)
                        or (total is not None and length != total)):
                    raise ValueError(f"{url}: inconsistent HTTP byte range")
                data = response.read(last - first + 1)
                if len(data) != last - first + 1:
                    raise ValueError(f"{url}: truncated HTTP byte range")
                stream.write(data)
                start, total = last + 1, length
        stream.flush()
        with Path(stream.name).open("rb") as check:
            return verify(check)


def warn_if_rolling_changed(url, record):
    try:
        with urlopen(Request(url, headers=HTTP_HEADERS, method="HEAD"), timeout=4) as response:
            current = http_validators(response.headers)
            size = response.headers.get("Content-Length", "")
        recorded = record.get("http_validators", {})
        changed = size.isdecimal() and int(size) != record["size"]
        changed |= any(key in recorded and recorded[key] != value for key, value in current.items())
        # Old locks have no validators. Compare dates at the precision they store.
        if "Last-Modified" in current and "Last-Modified" not in recorded:
            try:
                date = parsedate_to_datetime(current["Last-Modified"]).date().isoformat()
                changed |= date > record["download_date"]
            except ValueError:
                pass
    except (OSError, HTTPException, ValueError):
        return  # The verified cache is also usable when HEAD is unavailable.
    if changed:
        print(f"Warning: upstream may have changed for {record['filename']}; using locked cache. "
              f"Run --refresh {record['source_id']} to update it.", flush=True)


@contextmanager
def lock_writer(raw):
    raw.mkdir(parents=True, exist_ok=True)
    with (raw / ".sources-lock").open("a+b") as stream:
        if sys.platform == "win32":
            import msvcrt

            stream.seek(0)
            msvcrt.locking(stream.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl

            fcntl.flock(stream, fcntl.LOCK_EX)
        yield


class Sources:
    def __init__(self, home, manifest=ROOT / "data/sources.json",
                 lock_path=ROOT / "data/sources.lock.json"):
        self.raw = home / "raw"
        self.manifest = {item["id"]: item for item in json.loads(manifest.read_text("utf-8"))}
        self.lock_path = lock_path
        self.lock = self.read_lock()
        self.used = {}

    def read_lock(self):
        records = json.loads(self.lock_path.read_text("utf-8")) if self.lock_path.exists() else []
        return {entry["filename"]: entry for entry in records}

    def record(self, identity, observed, date, validators=None, refresh=False):
        record = {**identity, **observed, "download_date": date.isoformat()}
        if validators:
            record["http_validators"] = validators
        filename = identity["filename"]
        with lock_writer(self.raw):
            current = self.read_lock()
            previous = current.get(filename)
            if previous and not refresh:
                if any(previous[key] != value for key, value in (identity | observed).items()):
                    raise ValueError(f"Source lock changed during download for {filename}; retry the build")
                record = previous
            else:
                current[filename] = record
                write_json(self.lock_path, sorted(current.values(), key=lambda row: row["filename"]))
        self.lock[filename] = record

    def source_record(self, asset):
        url = asset.url or self.manifest[asset.source_id]["url"]
        identity = {"source_id": asset.source_id, "url": url, "filename": asset.filename}
        expected = self.lock.get(asset.filename)
        if expected and any(expected[key] != value for key, value in identity.items()):
            raise ValueError(f"Source identity changed for {asset.filename}; check sources.lock.json")
        return identity, expected

    def snapshot_path(self, filename, sha256):
        return self.raw / ".snapshots" / sha256 / filename

    def download_rolling(self, asset, url, verify):
        self.raw.mkdir(parents=True, exist_ok=True)
        validators = {}
        with tempfile.NamedTemporaryFile(dir=self.raw, delete=False) as temporary:
            staged = Path(temporary.name)
        try:
            print(f"Downloading {asset.filename}", flush=True)
            observed = download(url, staged, verify, asset.use_ranges, validators)
            path = self.snapshot_path(asset.filename, observed["sha256"])
            if path.is_file():
                with path.open("rb") as existing:
                    if fingerprint(existing) == observed:
                        return path, observed, validators
            path.parent.mkdir(parents=True, exist_ok=True)
            staged.replace(path)
        finally:
            staged.unlink(missing_ok=True)
        return path, observed, validators

    def refresh(self, asset):
        if not asset.rolling:
            raise ValueError(f"{asset.source_id} does not use a rolling URL")
        identity, _ = self.source_record(asset)

        def verify(stream):
            observed = fingerprint(stream)
            stream.seek(0)
            opener = bz2.open if asset.filename.endswith(".bz2") else gzip.open
            with opener(stream, "rb") as unpacked:
                if not unpacked.read(1):
                    raise ValueError(f"{asset.filename}: empty rolling snapshot")
                while unpacked.read(1024 * 1024):
                    pass
            return observed

        # Publish the new snapshot before switching the lock. A failed switch leaves
        # the previous lock and its cached bytes usable.
        path, observed, validators = self.download_rolling(asset, identity["url"], verify)
        self.record(identity, observed, datetime.now(UTC).date(), validators, refresh=True)
        self.used[asset] = path
        print(f"refreshed and locked: {asset.filename}", flush=True)
        return path

    def get(self, asset):
        if asset in self.used:
            return self.used[asset]
        identity, expected = self.source_record(asset)
        url, filename = identity["url"], asset.filename

        def verify(stream):
            observed = fingerprint(stream)
            if expected and any(expected[key] != value for key, value in observed.items()):
                raise ValueError(
                    f"{filename}: SHA-256 or size differs from sources.lock.json "
                    f"(got {observed['sha256']}); restore the locked snapshot or review the source"
                )
            return observed

        path = self.raw / filename
        if asset.rolling and expected:
            snapshot = self.snapshot_path(filename, expected["sha256"])
            if snapshot.is_file():
                path = snapshot
        previous = self.raw / "t01" / filename
        observed_at = datetime.now(UTC)
        validators = None
        if path.is_file():
            with path.open("rb") as stream:
                observed = verify(stream)
            observed_at = datetime.fromtimestamp(path.stat().st_mtime, UTC)
            action = "verified cache"
        elif previous.is_file():
            with previous.open("rb") as stream:
                observed = copy_verified(stream, path, verify)
            observed_at = datetime.fromtimestamp(previous.stat().st_mtime, UTC)
            action = "verified T01 cache"
        elif asset.rolling:
            path, observed, validators = self.download_rolling(asset, url, verify)
            action = "downloaded"
        else:
            print(f"Downloading {filename}", flush=True)
            observed = download(url, path, verify, asset.use_ranges)
            action = "downloaded"
        if expected is None:
            self.record(identity, observed, observed_at.date(), validators)
        elif asset.rolling and action.startswith("verified"):
            warn_if_rolling_changed(url, expected)
        self.used[asset] = path
        print(f"{action}: {filename}", flush=True)
        return path


def clean_field(value):
    return str(value).replace("\t", " ").replace("\r", " ").replace("\n", " ")


def write_tsv(path, header, rows):
    count = 0
    with atomic_open(path) as stream:
        stream.write("\t".join(header) + "\n")
        for row in rows:
            stream.write("\t".join(map(clean_field, row)) + "\n")
            count += 1
    print(f"{path.name}: {count:,} rows, {path.stat().st_size:,} bytes", flush=True)
    return count


def read_tsv(path):
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
        next(reader)
        yield from reader


class Output:
    def __init__(self, root, sources):
        self.root = root
        self.sources = sources

    def meta(self, path, ids, count, bundle_ok, **details):
        licenses = {key: self.sources.manifest[key]["license"] for key in ids}
        write_json(path.with_suffix(".meta.json"), {
            "source_ids": list(ids),
            "license": licenses,
            "bundle_ok": bundle_ok,
            "entry_count": count,
            "generated_at": datetime.now(UTC).isoformat(timespec="seconds"),
            "script_version": VERSION,
            **details,
        })

    def tsv(self, filename, header, rows, ids, bundle_ok=True, **details):
        path = self.root / filename
        count = write_tsv(path, header, rows)
        self.meta(path, ids, count, bundle_ok, **details)
        return path
