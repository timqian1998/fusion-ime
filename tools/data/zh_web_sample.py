"""Sample reproducible row groups from FineWeb-2 without downloading whole shards."""

import argparse
import gzip
import io
import json
import random
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from http.client import HTTPException
from pathlib import Path
from time import sleep
from urllib.request import Request, urlopen

from .storage import ROOT, atomic_open, cache_home, write_json

SOURCE = "fineweb-2-cmn-hani"
REPO = "https://huggingface.co/datasets/HuggingFaceFW/fineweb-2"
REVISION = "af9c13333eb981300149d5ca60a8e9d659b276b9"
SEED = 8102
COLUMNS = ("id", "url", "date", "language_score", "text")


class RemoteParquet(io.RawIOBase):
    """Seekable single-range reader for PyArrow's Parquet file interface."""

    def __init__(self, url, size):
        super().__init__()
        self.url = url
        self.size = size
        self.offset = 0
        self.ranges = []

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.offset

    def seek(self, offset, whence=io.SEEK_SET):
        start = {io.SEEK_SET: 0, io.SEEK_CUR: self.offset, io.SEEK_END: self.size}[whence]
        if start + offset < 0:
            raise ValueError("Negative Parquet offset")
        self.offset = start + offset
        return self.offset

    def read(self, size=-1):
        start = self.offset
        stop = self.size if size < 0 else min(start + size, self.size)
        if stop <= start:
            return b""
        end = stop - 1
        expected = f"bytes {start}-{end}/{self.size}"
        request = Request(f"{self.url}?sample_range={start}-{end}",
                          headers={"Range": f"bytes={start}-{end}"})
        for attempt in range(4):
            try:
                with urlopen(request, timeout=90) as stream:
                    if stream.status != 206 or stream.headers.get("Content-Range") != expected:
                        raise OSError(f"Incorrect Content-Range for {self.url}: {expected}")
                    data = stream.read(stop - start)
                if len(data) != stop - start:
                    raise OSError(f"Truncated Parquet range for {self.url}: {expected}")
                break
            except (OSError, HTTPException):
                if attempt == 3:
                    raise
                sleep(2 ** attempt)
        self.offset = stop
        self.ranges.append({"start": start, "size": len(data), "sha256": sha256(data).hexdigest()})
        return data


def shards():
    api = REPO.replace("/datasets/", "/api/datasets/")
    url = f"{api}/tree/{REVISION}/data/cmn_Hani/train?limit=1000"
    with urlopen(url, timeout=30) as response:
        if response.headers.get("Link"):
            raise ValueError("Expected the entire pinned shard listing")
        files = json.load(response)
    files = sorted((item for item in files if item["path"].endswith(".parquet")),
                   key=lambda item: item["path"])
    random.Random(SEED).shuffle(files)
    return files


def verify_lock(result, locked):
    for key in ("url", "size", "sha256", "row_groups"):
        if result[key] != locked[key]:
            raise ValueError(f"Locked sample {result['filename']}: {key} differs")
    encoded = json.dumps(result["ranges"], sort_keys=True, separators=(",", ":")).encode("ascii")
    if sha256(encoded).hexdigest() != locked["ranges_sha256"]:
        raise ValueError(f"Locked sample {result['filename']}: sampled range digests differ")


def sample_shard(index, item, output, groups_per_shard, first_year):
    from pyarrow.parquet import ParquetFile

    name = item["path"].rsplit("/", 1)[-1]
    url = f"{REPO}/resolve/{REVISION}/{item['path']}"
    path = output / f"{index:03d}-{name.removesuffix('.parquet')}.jsonl.gz"
    metadata = path.with_suffix(".meta.json")
    if path.is_file() and metadata.is_file():
        saved = json.loads(metadata.read_text(encoding="utf-8"))
        if (saved["url"], saved["groups_per_shard"], saved["first_year"],
                saved.get("date_filtered_groups")) == (url, groups_per_shard, first_year, True):
            with path.open("rb") as stream:
                if sha256(stream.read()).hexdigest() == saved["sample_sha256"]:
                    return saved

    with RemoteParquet(url, item["size"]) as source:
        parquet = ParquetFile(source)
        date_column = parquet.schema.names.index("date")
        eligible = []
        for group in range(parquet.num_row_groups):
            statistics = parquet.metadata.row_group(group).column(date_column).statistics
            if not statistics or not statistics.has_min_max or int(str(statistics.max)[:4]) >= first_year:
                eligible.append(group)
        groups = random.Random(f"{SEED}:{name}").sample(eligible, min(groups_per_shard, len(eligible)))
        counts = dict(rows=0, selected=0, characters=0)
        with atomic_open(path, binary=True) as stream, gzip.GzipFile(
                filename="", fileobj=stream, mode="wb", compresslevel=1, mtime=0) as compressed:
            for group in groups:
                table = parquet.read_row_group(group, columns=COLUMNS, use_threads=False)
                for batch in table.to_batches(max_chunksize=1024):
                    for row in batch.to_pylist():
                        counts["rows"] += 1
                        if (row["date"] is None or int(str(row["date"])[:4]) < first_year
                                or not row["text"] or not row["url"] or not row["id"]
                                or (row["language_score"] or 0) < 0.75):
                            continue
                        counts["selected"] += 1
                        counts["characters"] += len(row["text"])
                        record = [row["id"], row["url"], row["text"]]
                        compressed.write(json.dumps(record, ensure_ascii=False,
                                                     separators=(",", ":")).encode("utf-8") + b"\n")
        results = {"source_id": SOURCE, "url": url, "size": item["size"],
                   "sha256": item["lfs"]["oid"], "filename": name,
                   "groups_per_shard": groups_per_shard, "first_year": first_year,
                   "date_filtered_groups": True,
                   "row_groups": groups, "ranges": source.ranges, "sample": path.name,
                   "sample_sha256": sha256(path.read_bytes()).hexdigest(), **counts}
        write_json(metadata, results)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=cache_home() / "rebuild-t81b/corpus")
    parser.add_argument("--shards", type=int, default=36)
    parser.add_argument("--start-shard", type=int, default=0)
    parser.add_argument("--groups-per-shard", type=int, default=14)
    parser.add_argument("--first-year", type=int, default=2022)
    parser.add_argument("--workers", type=int, default=6)
    parser.add_argument("--allow-partial", action="store_true")
    args = parser.parse_args()
    if min(args.shards, args.groups_per_shard, args.workers) < 1 or args.start_shard < 0:
        parser.error("Shard, group and worker counts must be positive")
    files = shards()
    stop = args.start_shard + args.shards
    if stop > len(files):
        parser.error(f"Only {len(files)} shards are available")
    lock_path = ROOT / "data/sources.lock.json"
    locked = {row["filename"]: row for row in json.loads(lock_path.read_text("utf-8"))
              if row["source_id"] == SOURCE and row["first_year"] == args.first_year
              and row["groups_per_shard"] == args.groups_per_shard}
    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        pending = [(item, pool.submit(sample_shard, index, item, args.output, args.groups_per_shard,
                                     args.first_year)) for index, item in
                   enumerate(files[args.start_shard:stop], start=args.start_shard)]
        results = []
        failures = []
        for item, future in pending:
            try:
                result = future.result()
            except (OSError, HTTPException) as error:
                if not args.allow_partial:
                    raise
                failures.append({"path": item["path"], "error": str(error)})
                print(item["path"], error, flush=True)
                continue
            if expected := locked.get(result["filename"]):
                verify_lock(result, expected)
            results.append(result)
            print(result["sample"], result["row_groups"], result["selected"],
                  result["characters"], flush=True)
    write_json(args.output / "manifest.json", {
        "source_id": SOURCE, "revision": REVISION, "seed": SEED, "shards": results,
        **({"failures": failures} if failures else {}),
    })
    if not results:
        parser.exit(1, "No shard samples were downloaded\n")


if __name__ == "__main__":
    main()
