"""Check the T05c word pairs and compare ranks on the existing full JA candidates."""

import argparse
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from functools import cache
from pathlib import Path

from .ja_frequency import FILENAME
from .japanese import hiragana
from .storage import cache_home, read_tsv

PAIRS = Path(__file__).with_name("ja_frequency_pairs.tsv")
QUERY_KEYS = ("chengri", "shiberu", "dumu", "chengru", "xingku", "jianru", "shengri")
PASS_COUNT = 36
HIT_LIMIT = 64


def pair_results(pairs, ranks):
    for common, rare, reading, _ in pairs:
        names = [(surface, reading) for surface in (common, rare)]
        if missing := [name for name in names if name not in ranks]:
            raise ValueError(f"Missing word pair entries: {missing}")
        old, new = zip(*(ranks[name] for name in names))
        yield common, rare, old[0] < old[1], new[0] < new[1]


def candidates_for_keys(cli, home):
    environ = {**os.environ, "FUSION_IME_HOME": str(home)}

    def command(*args, check=True):
        return subprocess.run([cli, *args], env=environ, encoding="utf-8",
                              capture_output=True, check=check).stdout

    @cache
    def readings(keys, complete=True):
        lines = command("romaji", keys, check=False).splitlines()
        result = []
        for line, spans in zip(lines[::2], lines[1::2]):
            if (match := re.search(r" hiragana=(\S+)", line)) and (
                    not complete or "incomplete=" not in spans):
                result.append(match[1])
        return result

    mandarin = {char: values.split()
                for char, values, _ in read_tsv(home / "build/ja_kanji_mandarin.tsv")}

    def matches_mixed(surface, keys):
        # The report inputs use exact full pinyin and complete romaji runs.
        parts = re.findall(r"[ぁ-ゖー]+|.", hiragana(surface))
        previous = ""
        offsets = {0}
        has_kanji = False
        for part in parts:
            character = previous if part == "々" else part
            if character in mandarin:
                offsets = {start + len(syllable) for start in offsets
                           for syllable in mandarin[character] if keys.startswith(syllable, start)}
                previous = character
                has_kanji = True
            else:
                offsets = {end for start in offsets for end in range(start + 1, len(keys) + 1)
                           if part in readings(keys[start:end])}
                previous = ""
            if not offsets:
                return False
        return has_kanji and len(keys) in offsets

    result = {}
    for keys in QUERY_KEYS:
        lines = command("candidates", "--dict", "full", "--limit", str(HIT_LIMIT), keys).splitlines()
        if not lines or lines[0].split("|")[1].strip() != "JA":
            raise ValueError(f"Unexpected candidate output for {keys}")
        surfaces = [line.split("|")[1].strip().split()[0] for line in lines[1:]
                    if line.split("|")[1].strip()]
        if len(surfaces) >= HIT_LIMIT:
            raise ValueError(f"Candidate limit reached for {keys}")
        result[keys] = {surface: None if matches_mixed(surface, keys) else readings(keys, False)
                        for surface in surfaces}
    return result


def compare(home, cli):
    pairs = list(read_tsv(PAIRS))
    if len(pairs) != 40:
        raise ValueError("Expected 40 Japanese frequency pairs")
    pair_keys = {(surface, reading) for common, rare, reading, _ in pairs for surface in (common, rare)}
    hit_lists = candidates_for_keys(cli, home)
    build = home / "build"
    ranks = {}
    hits = {keys: {} for keys in hit_lists}
    queries = defaultdict(list)
    for keys, surfaces in hit_lists.items():
        for surface, prefixes in surfaces.items():
            queries[surface].append((keys, prefixes))
    top = {}
    for row in read_tsv(build / FILENAME):
        surface, reading, lemma, form_count, _, new, *_, old = row
        rank = (int(old), int(new))
        key = surface, reading
        if key in pair_keys:
            keep_best(ranks, key, rank)
        for keys, prefixes in queries.get(surface, ()):
            if prefixes is None or any(reading.startswith(prefix) for prefix in prefixes):
                keep_best(hits[keys], surface, rank)
        direct = int(form_count)
        if direct:
            # Duplicate lexicon rows share the corpus count for this form.
            top[surface, reading, lemma] = direct

    results = list(pair_results(pairs, ranks))
    old_wins = sum(old for _, _, old, _ in results)
    new_wins = sum(new for _, _, _, new in results)
    for keys, options in hits.items():
        before = sorted(options, key=lambda text: (options[text][0], text))
        after = sorted(options, key=lambda text: (options[text][1], options[text][0], text))
        print(f"| `{keys}` | {'、'.join(before[:8])} | {'、'.join(after[:8])} |")
    print(f"Pairs: {old_wins}/40 -> {new_wins}/40")
    print("New-rank misses:", [(common, rare) for common, rare, _, new in results if not new])
    meta = json.loads((build / FILENAME).with_suffix(".meta.json").read_text("utf-8"))
    coverage = meta["coverage"]
    print(f"Token coverage: {coverage['matched_tokens']:,}/{coverage['tokens']:,} "
          f"({coverage['matched_tokens']/coverage['tokens']:.2%})")
    print(f"Row coverage: {coverage['matched_rows']:,}/{meta['entry_count']:,} "
          f"({coverage['matched_rows']/meta['entry_count']:.2%})")
    print(f"Rows with evidence: {coverage['rows_with_evidence']:,}/{meta['entry_count']:,} "
          f"({coverage['rows_with_evidence']/meta['entry_count']:.2%})")
    print("Top 50 by direct count:")
    for (surface, reading, lemma), direct in sorted(top.items(), key=lambda item: (-item[1], item[0]))[:50]:
        note = reading if surface == lemma else f"{reading}←{lemma}"
        print(f"{surface}（{note}）{direct:,}")
    return new_wins >= PASS_COUNT


def keep_best(ranks, key, pair):
    if key in ranks:
        pair = tuple(map(min, zip(ranks[key], pair)))
    ranks[key] = pair


def main():
    home = cache_home()
    target = Path(os.environ.get("CARGO_TARGET_DIR") or home / "target")
    name = "fusion-cli.exe" if sys.platform == "win32" else "fusion-cli"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=target / "release" / name)
    args = parser.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    if not compare(home, args.cli.resolve()):
        sys.exit("Japanese frequency regression: fewer than 36/40 pairs ranked correctly")


if __name__ == "__main__":
    main()
