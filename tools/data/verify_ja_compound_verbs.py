"""Measure the first nine ranked candidates for the project-authored T65 verbs."""

import argparse
import csv
import json
import re
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, romaji_codes, romaji_keys

from .chinese import HAN
from .storage import ROOT, cache_home, write_tsv
from .verify_zh_internet import EVAL_HEADER, first_candidates, run

WORDS = ROOT / "data" / "ja_compound_verbs.tsv"
FAMILIES = ("romaji", "mandarin", "mandarin-romaji", "romaji-mandarin")
GODAN = {
    "う": ("った", "わない", "います", "って"),
    "く": ("いた", "かない", "きます", "いて"),
    "ぐ": ("いだ", "がない", "ぎます", "いで"),
    "す": ("した", "さない", "します", "して"),
    "つ": ("った", "たない", "ちます", "って"),
    "ぬ": ("んだ", "なない", "にます", "んで"),
    "ぶ": ("んだ", "ばない", "びます", "んで"),
    "む": ("んだ", "まない", "みます", "んで"),
    "る": ("った", "らない", "ります", "って"),
}
SPELLING = re.compile(rf"({HAN})([ぁ-ゖ]*)(?:({HAN})([ぁ-ゖ]+))?")
FORM_NAMES = ("dictionary", "past", "negative", "polite", "te")


def verbs(path=WORDS):
    with path.open(encoding="utf-8", newline="") as source:
        for row in csv.DictReader(source, delimiter="\t"):
            word, conjugation = row["word"], row["conjugation"]
            first, middle, last, ending = SPELLING.fullmatch(word).groups()
            if last is None:
                middle, ending = "", middle
            first_kana, last_kana = row["first_kana"], row["last_kana"]
            first_zh, last_zh = row["first_mandarin"], row["last_mandarin"]
            if conjugation == "ichidan" and ending.endswith("る"):
                suffixes = ("た", "ない", "ます", "て")
            elif conjugation == "godan":
                suffixes = GODAN[ending[-1]]
            else:
                raise ValueError(f"Unsupported conjugation for {word}: {conjugation}")
            for form, suffix in zip(FORM_NAMES, (ending[-1], *suffixes), strict=True):
                tail = ending[:-1] + suffix
                expected = first + middle + (last or "") + tail
                parts = [(first_kana, first_zh), (middle, None)]
                if last:
                    parts.append((last_kana, last_zh))
                parts.append((tail, None))
                for family in FAMILIES:
                    yield word, form, family, expected, parts


def encode(parts, family, scheme, pinyin, kana):
    runs = []
    last_kanji = 2 if len(parts) == 4 else 0
    for index, (reading, mandarin) in enumerate(parts):
        if not reading:
            continue
        use_mandarin = mandarin is not None and (
            family == "mandarin"
            or family == "mandarin-romaji" and index == 0
            or family == "romaji-mandarin" and index == last_kanji
        )
        piece = mandarin if use_mandarin else reading
        if runs and runs[-1][0] == use_mandarin:
            runs[-1][1].append(piece)
        else:
            runs.append((use_mandarin, [piece]))
    encoded = []
    for index, (is_mandarin, run) in enumerate(runs):
        if is_mandarin:
            keys = pinyin_keys(run, scheme, pinyin)
        else:
            keys = romaji_keys("".join(run), kana)
            if index + 1 < len(runs) and keys.endswith("xtsu"):
                keys = keys[:-4] + "xtu"
        encoded.append(keys)
    return "".join(encoded)


def cases(scheme):
    pinyin, kana = pinyin_codes(), romaji_codes()
    for word, form, family, expected, parts in verbs():
        keys = encode(parts, family, scheme, pinyin, kana)
        yield family, f"{word}/{form}", scheme, keys, expected, "ja", "top1", "ranked", (
            "en-eng,in-ing" if scheme == "xiaohe" else ""
        ), "0", "", "", "", "T65", ""


def measure(cli, dict_dir, output):
    for scheme in SCHEMES:
        probes = list(cases(scheme))
        path = output / f"{scheme}-cases.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        result = run(cli, output, "eval", "--set", path, "--scheme", scheme, "--dict", "full",
                     "--dict-dir", dict_dir)
        record_path = Path(result.strip().splitlines()[-1].removeprefix("Run directory: "))
        record = json.loads((record_path / "run.json").read_text(encoding="utf-8"))
        rows = [(row[0], row[1], row[3], row[4], first, rank or "")
                for row, (first, rank) in zip(probes, first_candidates(probes, record), strict=True)]
        header = ("input", "case", "keys", "expected", "first", "rank9")
        write_tsv(output / f"{scheme}-results.tsv", header, rows)
        write_tsv(output / f"{scheme}-missing.tsv", header, (row for row in rows if not row[-1]))
        for family in FAMILIES:
            group = [row for row in rows if row[0] == family]
            count = sum(bool(row[-1]) for row in group)
            print(f"{scheme} {family}: {count}/{len(group)} ({count / len(group):.2%})", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to the release fusion-cli executable")
    parser.add_argument("output", type=Path, help="Directory for per-case results")
    parser.add_argument("--dict-dir", type=Path, default=cache_home() / "dict")
    args = parser.parse_args()
    measure(args.cli.resolve(), args.dict_dir.resolve(), args.output.resolve())
