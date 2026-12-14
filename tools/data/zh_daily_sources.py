"""Read the locked, editorially screened open additions for T81."""

import json
import zipfile
from collections import defaultdict

from tools.eval.encoding import pinyin_codes, reading_syllables

from .chinese import HAN_RUN
from .storage import ROOT, Asset, Sources, read_tsv
from .zh_modern import simplify_characters

WIKIDATA = "wikidata-zh-daily"
THUOCL = Asset("thuocl", "thuocl.zip")
VARIANTS = Asset("opencc-japanese-variants", "TSCharacters.txt", url=(
    "https://raw.githubusercontent.com/BYVoid/OpenCC/ver.1.1.9/data/dictionary/TSCharacters.txt"))
REVIEW = ROOT / "data/zh_daily_open_review.tsv"
LABELS = {"zh-hans": 0, "zh-cn": 1, "zh": 2}


def wikidata_items(sources):
    declaration = sources.manifest[WIKIDATA]
    items = defaultdict(list)
    for spec in declaration["snapshots"]:
        reference = sources.get(Asset(WIKIDATA, spec["filename"], url=spec["url"]))
        payload = json.loads(reference.read_text("utf-8"))
        for row in payload["rows"]:
            label = row["label"]
            count = int(row["count"]["value"])
            language = label["xml:lang"]
            if count >= spec["min_sitelinks"] and language in LABELS:
                identity = row["item"]["value"].rsplit("/", 1)[1]
                items[identity].append((LABELS[language], -count, label["value"]))
    return items


def thuocl_items(sources):
    counts = {}
    with zipfile.ZipFile(sources.get(THUOCL)) as archive:
        for name in archive.namelist():
            if name.rsplit("/", 1)[-1] not in {
                    "THUOCL_IT.txt", "THUOCL_food.txt", "THUOCL_medical.txt",
                    "THUOCL_car.txt", "THUOCL_caijing.txt", "THUOCL_law.txt"}:
                continue
            for raw in archive.read(name).decode("utf-8-sig").splitlines():
                word, _, count = raw.strip().partition("\t")
                if count.isdecimal() and int(count) >= 100:
                    counts[word] = max(counts.get(word, 0), int(count))
    return counts


def external_rows(home):
    sources = Sources(home)
    items = wikidata_items(sources)
    thuocl = thuocl_items(sources)
    with sources.get(VARIANTS).open(encoding="utf-8") as stream:
        conversion = simplify_characters(stream)
    inventory = set.intersection(*(set(keys) for keys in pinyin_codes().values()))
    seen = set()
    for source, reference, raw in read_tsv(REVIEW):
        if source == WIKIDATA and reference in items:
            labels = (label.translate(conversion) for _, _, label in sorted(items[reference]))
            word = next((label for label in labels if len(label) >= 2 and HAN_RUN.fullmatch(label)), "")
        elif source == THUOCL.source_id and reference in thuocl:
            word = reference
        else:
            raise ValueError(f"T81 open entry {reference}: absent from the locked data")
        reading = reading_syllables(raw)
        if (not HAN_RUN.fullmatch(word) or len(word) != len(reading) or not inventory.issuperset(reading)
                or (source, reference) in seen):
            raise ValueError(f"T81 open entry {reference}: incompatible reading for {word!r}")
        seen.add((source, reference))
        yield word, reading, source
