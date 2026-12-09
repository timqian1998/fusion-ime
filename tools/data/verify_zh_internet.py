"""Build isolated T05g dictionaries and compare their ranked candidate lists."""

import argparse
import json
import os
import subprocess
from collections import defaultdict
from hashlib import sha256
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .storage import cache_home, read_tsv, write_json, write_tsv
from .zh_internet import BIGRAM, LEXICON, SOURCE, VERIFICATION, WORDS, read_words, stage

EVAL_HEADER = ("set", "id", "scheme", "keys", "expected", "language", "check", "lane",
               "fuzzy", "aux", "context", "force", "feedback_dict", "source", "snapshot")
TATOEBA = "zh_sentences_tatoeba.tsv"


def hardlink(source, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists():
        if source.samefile(target):
            return
        target.unlink()
    target.hardlink_to(source)


def stage_build(source, destination, lexicon, bigram):
    replacements = {LEXICON: lexicon, BIGRAM: bigram}
    replacements.update({Path(name).with_suffix(".meta.json").name: path.with_suffix(".meta.json")
                         for name, path in list(replacements.items())})
    for path in source.iterdir():
        if path.is_file():
            hardlink(replacements.get(path.name, path), destination / "build" / path.name)


def run(cli, home, *args):
    result = subprocess.run([cli, *args], env={**os.environ, "FUSION_IME_HOME": str(home)},
                            capture_output=True, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(f"{cli.name} {args[0]} ({home}): {result.stderr.strip()}")
    return result.stdout


def compare(cli, output, test_set, scheme, before, after):
    records = []
    for dictionary in (before, after):
        result = run(cli, output, "eval", "--set", test_set, "--scheme", scheme, "--dict", "full",
                     "--dict-dir", dictionary / "dict", "--feedback-dict", "selected")
        run_path = Path(result.strip().splitlines()[-1].removeprefix("Run directory: ")) / "run.json"
        records.append(json.loads(run_path.read_text("utf-8")))
    old, new = records
    if ({name: value["fingerprint"] for name, value in old["sets"].items()}
            != {name: value["fingerprint"] for name, value in new["sets"].items()}):
        raise ValueError("T05g compared different evaluation cases")
    return old, new


def probe(group, identity, scheme, keys, expected):
    return group, identity, scheme, keys, expected, "zh", "top1", "ranked", "", "0", "", "", "", "T05g", ""


def sample_words(words):
    """Choose 100 pinyin entries before evaluation, balanced across popularity tiers."""
    by_tier = defaultdict(list)
    for term in words:
        if term.kind == "pinyin":
            by_tier[term.tier].append(term)
    sample = []
    for tier, size in (("常用", 55), ("一般", 35), ("少见", 10)):
        pool = sorted(by_tier[tier], key=lambda term: sha256(term.word.encode()).digest())
        if len(pool) < size:
            raise ValueError(f"Not enough pinyin entries in tier {tier}")
        sample.extend(pool[:size])
    return sample


def ordinary_probes(base, new_rows, scheme, codes):
    # Probe exact input collisions and existing words that share an added word's prefix.
    possible = set()
    for _, reading, _, _ in new_rows:
        parts = reading_syllables(reading)
        possible.update(pinyin_keys(parts[:i], scheme, codes) for i in range(2, len(parts) + 1))
    best = {}
    for word, reading, weight, _ in base:
        parts = reading_syllables(reading)
        if len(parts) < 2 or not all(part in codes[scheme] for part in parts):
            continue
        keys = pinyin_keys(parts, scheme, codes)
        if keys in possible and (keys not in best or float(weight) > best[keys][0]):
            best[keys] = float(weight), word
    return [probe("ordinary", keys, scheme, keys, word) for keys, (_, word) in sorted(best.items())]


def first_candidates(rows, record):
    failures = {(row["set"], row["id"]): row for row in record["failures"]}
    for row in rows:
        group, identity, _, keys, expected = row[:5]
        if failure := failures.get((group, identity)):
            first = failure["candidates"][0]["text"] if failure["candidates"] else ""
            yield first, failure["rank"]
        else:
            if row[6] != "top1" or row[7] != "ranked":
                raise ValueError("First-candidate comparison requires a ranked top1 assertion")
            yield expected, 1


def summarize_probes(rows, records, scheme, hot_results, changes):
    before, after = (first_candidates(rows, record) for record in records)
    for row, (old, old_rank), (new, new_rank) in zip(rows, before, after, strict=True):
        group, identity, _, keys, expected = row[:5]
        if group == "hotwords":
            hot_results.append((scheme, keys, expected, old, old_rank or "", new, new_rank or ""))
        elif old != new:
            changes.add((scheme, keys, old, new, expected, group, identity))


def verify(cli, home):
    root = home / VERIFICATION
    base_build = home / "build"
    before = root / "before"
    full_next = root / "after"
    tatoeba_before = root / "tatoeba-before"
    tatoeba_next = root / "tatoeba-after"
    baseline = base_build / LEXICON
    staged = stage(home)
    holdout = home / "eval/holdout/build" / BIGRAM
    for folder, lexicon, bigram in ((before, baseline, base_build / BIGRAM),
                                   (full_next, staged, base_build / BIGRAM),
                                   (tatoeba_before, baseline, holdout),
                                   (tatoeba_next, staged, holdout)):
        stage_build(base_build, folder, lexicon, bigram)
        print(run(cli, folder, "build-dict").splitlines()[-1], flush=True)

    sets = home / "eval/sets"
    public = root / "t09-public"
    for path in sets.glob("*.tsv"):
        if path.name not in (TATOEBA, "feedback.tsv"):
            hardlink(path, public / path.name)
    codes = pinyin_codes()
    words = list(read_words(WORDS))
    base = list(read_tsv(baseline))
    new_rows = [row for row in read_tsv(staged) if row[3] == SOURCE]
    sample = sample_words(words)
    hot_results = []
    changes = set()
    metrics = {}
    for scheme in SCHEMES:
        print(f"Evaluating {scheme}", flush=True)
        ordinary = ordinary_probes(base, new_rows, scheme, codes)
        hot = [probe("hotwords", str(index), scheme,
                     pinyin_keys(reading_syllables(term.reading), scheme, codes), term.word)
               for index, term in enumerate(sample, 1)] if scheme != "weiruan" else []
        probes = root / f"{scheme}-probes.tsv"
        write_tsv(probes, EVAL_HEADER, ordinary + hot)
        probe_runs = compare(cli, root, probes, scheme, before, full_next)
        summarize_probes(ordinary + hot, probe_runs, scheme, hot_results, changes)

        t09 = compare(cli, root, public, scheme, before, full_next)
        t09_holdout = compare(cli, root, sets / TATOEBA, scheme, tatoeba_before, tatoeba_next)
        for files, records in ((sorted(public.glob("zh_*.tsv")), t09), ([sets / TATOEBA], t09_holdout)):
            rows = [row for path in files for row in read_tsv(path)
                    if row[2] == scheme and row[6:8] == ["top1", "ranked"]]
            summarize_probes(rows, records, scheme, hot_results, changes)
        metrics[scheme] = {
            "ordinary_probe_count": len(ordinary),
            "hotwords": [record["sets"]["hotwords"] for record in probe_runs] if hot else [],
            "t09": [record["sets"] for record in t09],
            "tatoeba_holdout": [record["sets"]["zh_sentences_tatoeba"] for record in t09_holdout],
        }
        write_json(root / "metrics.json", metrics)
        write_tsv(root / "hotword-results.tsv", ("scheme", "keys", "expected", "before", "before_rank",
                                                "after", "after_rank"), hot_results)
        write_tsv(root / "ordinary-changes.tsv", ("scheme", "keys", "before", "after", "expected",
                                                  "set", "id"), sorted(changes))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to a release fusion-cli executable")
    verify(parser.parse_args().cli.resolve(), cache_home())
