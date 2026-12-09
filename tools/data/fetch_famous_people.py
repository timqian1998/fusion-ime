"""Download CC0 Wikidata human names in reproducible sitelink intervals."""

import argparse
import gzip
import hashlib
import json
import time
from datetime import datetime, timezone
from http.client import IncompleteRead
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

from .storage import ROOT, cache_home, write_json

SOURCE = "wikidata-famous-people"
RAW = "wikidata-t66b"
JA_READINGS_RAW = "wikidata-t66c"
USER_AGENT = "FusionIME/1.0 (https://github.com/timqian1998/fusion-ime)"
PREFIXES = """PREFIX wd: <http://www.wikidata.org/entity/>
PREFIX wdt: <http://www.wikidata.org/prop/direct/>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX skos: <http://www.w3.org/2004/02/skos/core#>
PREFIX wikibase: <http://wikiba.se/ontology#>
PREFIX schema: <http://schema.org/>
"""
JA_PREFIXES = PREFIXES + """PREFIX hint: <http://www.bigdata.com/queryHints#>
PREFIX p: <http://www.wikidata.org/prop/>
PREFIX ps: <http://www.wikidata.org/prop/statement/>
PREFIX pq: <http://www.wikidata.org/prop/qualifier/>
"""


def declaration():
    manifest = json.loads((ROOT / "data/sources.json").read_text(encoding="utf-8"))
    return next(row for row in manifest if row["id"] == SOURCE)


def batch_queries(source, groups=None):
    for group, template in source["queries"].items():
        if groups and group not in groups:
            continue
        bounds = source["intervals"][group]
        intervals = list(zip(bounds, [*bounds[1:], None], strict=True))
        for lower, upper in reversed(intervals):
            if upper is None:
                interval = f"FILTER (?count >= {lower})"
            else:
                interval = f"FILTER (?count >= {lower} && ?count < {upper})"
            yield f"{group}-{lower}", PREFIXES + template.replace("$interval", interval)


class Snapshot:
    def __init__(self, path, endpoint, offline=False, previous_endpoints=()):
        self.path = path
        self.endpoint = endpoint
        self.offline = offline
        self.previous_endpoints = previous_endpoints

    def select(self, batch, query):
        for endpoint in (*self.previous_endpoints, self.endpoint):
            stamp = hashlib.sha256((endpoint + "\n" + query).encode()).hexdigest()[:16]
            target = self.path / f"{batch}-{stamp}.json"
            if target.is_file():
                return json.loads(target.read_text(encoding="utf-8"))
        if self.offline:
            raise ValueError(f"Snapshot is missing {target}")
        request = Request(self.endpoint + "?" + urlencode({"query": query}), headers={
            "User-Agent": USER_AGENT, "Accept": "application/sparql-results+json",
            "Accept-Encoding": "gzip",
        })
        for attempt in range(6):
            try:
                with urlopen(request, timeout=90) as response:
                    if response.headers.get("Content-Encoding") == "gzip":
                        with gzip.GzipFile(fileobj=response) as stream:
                            data = json.load(stream)
                    else:
                        data = json.load(response)
                rows = data["results"]["bindings"]
                if data.get("meta", {}).get("result-size-total", len(rows)) != len(rows):
                    raise ValueError(f"{batch}: the endpoint returned a truncated result")
                result = {
                    "date": datetime.now(timezone.utc).date().isoformat(),
                    "endpoint": self.endpoint, "query": query, "rows": rows,
                }
                write_json(target, result)
                return result
            except (EOFError, IncompleteRead, TimeoutError, URLError) as error:
                if attempt == 5 or (isinstance(error, HTTPError) and
                                    error.code not in (429, 502, 503, 504)):
                    raise
                retry = error.headers.get("Retry-After", "") if isinstance(error, HTTPError) else ""
                delay = max(2 ** attempt, int(retry) if retry.isdecimal() else 0)
                print(f"{batch}: {error}; retry in {delay} s", flush=True)
                time.sleep(delay)
        raise AssertionError("retry loop exhausted")


def collect(snapshot, source, groups=None):
    """Yield complete batches. No evaluation data participates in selection."""
    for batch, query in batch_queries(source, groups):
        yield batch, snapshot.select(batch, query)


def reading_queries(source, groups=None):
    for group, spec in source["ja_readings"]["queries"].items():
        if not groups or group in groups:
            yield group, JA_PREFIXES + spec["query"]


def collect_readings(raw, source, offline, groups=None):
    spec = source["ja_readings"]
    endpoints = (spec["url"], *spec.get("previous_endpoints", ()))
    for batch, query in reading_queries(source, groups):
        endpoint = spec["queries"][batch].get("url", spec["url"])
        previous = tuple(url for url in endpoints if url != endpoint)
        snapshot = Snapshot(raw / JA_READINGS_RAW, endpoint, offline, previous)
        yield batch, snapshot.select(batch, query)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--group", action="append", help="Fetch only this query group")
    args = parser.parse_args()
    source = declaration()
    base_groups = source["queries"].keys()
    reading_groups = source["ja_readings"]["queries"].keys()
    if args.group and (unknown := set(args.group) - (base_groups | reading_groups)):
        parser.error(f"unknown query groups: {', '.join(sorted(unknown))}")
    raw = cache_home() / "raw"
    snapshot = Snapshot(raw / RAW, source["url"], args.offline,
                        source.get("previous_endpoints", ()))
    for batches in (collect(snapshot, source, args.group), collect_readings(raw, source, args.offline, args.group)):
        for batch, result in batches:
            print(f"{batch}: {len(result['rows']):,} rows", flush=True)
