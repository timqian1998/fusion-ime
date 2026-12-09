"""Generate deterministic typo sets from existing T09 Chinese and English word samples."""

import argparse
import random
from pathlib import Path

from tools.data.storage import cache_home, read_tsv, write_tsv
from tools.eval.corpus import lexicon
from tools.eval.encoding import pinyin_codes, pinyin_keys
from tools.eval.generate import Case, HEADER

SEED = 16
EDITS = ("swap", "extra", "missing", "neighbor")
QWERTY = (
    "qwsz", "vghn", "xdfv", "ersfcx", "wsdr", "rtdgvc", "tyfhbv",
    "yugjnb", "ujko", "uihkmn", "iojlm", "opk", "njk", "bhjm",
    "iklp", "ol", "wa", "edft", "weadzx", "rfgy", "yhji", "cfgb",
    "qeas", "zsdc", "tghu", "asx",
)


def mutations(syllable, edit):
    if edit == "extra":
        for i in range(len(syllable) + 1):
            for key in "abcdefghijklmnopqrstuvwxyz":
                yield syllable[:i] + key + syllable[i:]
        return
    for i, key in enumerate(syllable):
        left, right = syllable[:i], syllable[i + 1:]
        if edit == "swap" and right and key != right[0]:
            yield left + right[0] + key + right[1:]
        elif edit == "missing" and len(syllable) > 1:
            yield left + right
        elif edit == "neighbor":
            for neighbor in QWERTY[ord(key) - ord("a")]:
                yield left + neighbor + right


def typo_cases(words, readings, language, codes):
    rng = random.Random(SEED)
    for _, identity, scheme, keys, expected, *_ in words:
        if scheme not in ("*", "quanpin") or not keys.replace("'", "").isalpha() or not keys.isascii() or not keys.islower():
            continue
        if language == "zh":
            parts = readings.get(expected)
            if not parts or pinyin_keys(parts, "quanpin", codes) != keys:
                raise ValueError(f"Chinese reading for T09 row {identity} does not match")
            chunks = tuple(
                ("'" if i and part[0] in "aeo" else "", part)
                for i, part in enumerate(parts)
            )
        else:
            chunks = (("", keys),)
        for edit in EDITS:
            variants = sorted({
                "".join(sep + (typo if i == at else part)
                        for i, (sep, part) in enumerate(chunks))
                for at, (_, original) in enumerate(chunks)
                for typo in mutations(original, edit)
            })
            if variants:
                yield Case(f"typos_{language}_{edit}", identity, "quanpin",
                           rng.choice(variants), expected, language, source=f"T09+{edit}")


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sets", type=Path, default=home / "eval/sets")
    parser.add_argument("--lexicon", type=Path,
                        default=home / "eval/holdout/build/zh_lexicon_merged.tsv")
    parser.add_argument("--output", type=Path, default=home / "eval/typos")
    options = parser.parse_args()
    codes = pinyin_codes()
    han_readings = lexicon(read_tsv(options.lexicon), codes["quanpin"])
    for language in ("zh", "en"):
        cases = typo_cases(read_tsv(options.sets / f"{language}_words.tsv"),
                           han_readings, language, codes)
        count = write_tsv(options.output / f"{language}_typos.tsv", HEADER,
                          (case.row() for case in cases))
        print(f"{language}: {count} synthetic typos")


if __name__ == "__main__":
    main()
