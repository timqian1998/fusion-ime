"""Convert dictionary readings to the keystrokes used in evaluation."""

import json
import re

from tools.data.chinese import HAN_CHAR, toneless
from tools.data.storage import ROOT

SCHEMES = ("quanpin", "xiaohe", "weiruan")


def pinyin_codes():
    syllables = json.loads((ROOT / "data/pinyin_syllables.json").read_text(encoding="utf-8"))
    source = json.loads((ROOT / "data/shuangpin_schemes.json").read_text(encoding="utf-8"))
    maps = {"quanpin": {row["syllable"]: row["syllable"] for row in syllables}}
    for scheme in source["schemes"]:
        if scheme["id"] not in SCHEMES:
            continue
        codes = maps[scheme["id"]] = {}
        for row in syllables:
            syllable, initial, final = (row[field] for field in ("syllable", "initial", "final"))
            if syllable in scheme["overrides"]:
                codes[syllable] = scheme["overrides"][syllable][0]
            elif not initial:
                codes[syllable] = scheme["zero_initial"][syllable][0]
            else:
                codes[syllable] = scheme["initials"].get(initial, [initial])[0] + scheme["finals"][final][0]
    return maps


def reading_syllables(reading):
    aliases = {"lue": "lve", "nue": "nve"}
    return tuple(aliases.get(text, text) for text in map(toneless, reading.split()))


def pinyin_keys(reading, scheme, codes):
    return "".join(
        ("'" if scheme == "quanpin" and index and syl[0] in "aeo" else "") + codes[scheme][syl]
        for index, syl in enumerate(reading)
    )


def romaji_codes():
    # Reverse the parser's spellings so the evaluator and parser share one kana table.
    source = ROOT / "engine/fusion-core/src/romaji/syllables.rs"
    rows = re.findall(r'\("([a-z]+)", "([^"]+)", (\d+)\)', source.read_text(encoding="utf-8"))
    if not rows:
        raise ValueError("romaji spelling table is empty")
    preferred = set("shi chi tsu fu ji sha shu sho cha chu cho ja ju jo".split())
    codes = {}
    for keys, kana, cost in sorted(rows, key=lambda row: (int(row[2]), row[0] not in preferred, row[0])):
        codes.setdefault(kana, keys)
    return codes


def hiragana(kana):
    return "".join(chr(ord(char) - 0x60) if "ァ" <= char <= "ヶ" else char for char in kana)


def romaji_keys(reading, codes):
    kana = hiragana(reading)
    tokens = []
    start = 0
    while start < len(kana):
        char = kana[start]
        if char in "っんー":
            tokens.append(char)
            start += 1
            continue
        pair = kana[start:start + 2]
        if len(pair) == 2 and pair in codes:
            tokens.append(codes[pair])
            start += 2
        elif char in codes:
            tokens.append(codes[char])
            start += 1
        else:
            return None
    keys = []
    for index, token in enumerate(tokens):
        following = tokens[index + 1] if index + 1 < len(tokens) else ""
        if token == "っ":
            if following and following[0] not in "aeiounっんー":
                keys.append(following[0])
            else:
                keys.append("xtsu")
        elif token == "ん":
            if not following or following.startswith("n"):
                keys.append("nn")
            else:
                keys.append("n'" if following[0] in "aeiouy" else "n")
        else:
            keys.append("-" if token == "ー" else token)
    result = "".join(keys)
    return result if result and not result.startswith("-") else None


def mixed_parts(surface, mandarin, kana_codes):
    """Yield runs of Mandarin syllables and romaji for genuine mixed spellings."""
    if not HAN_CHAR.search(surface) or all(HAN_CHAR.fullmatch(char) for char in surface):
        return None
    parts = []
    start = 0
    while start < len(surface):
        is_han = bool(HAN_CHAR.fullmatch(surface[start]))
        end = start + 1
        while end < len(surface) and bool(HAN_CHAR.fullmatch(surface[end])) == is_han:
            end += 1
        run = surface[start:end]
        if is_han:
            reading = tuple(mandarin.get(char) for char in run)
            if not all(reading):
                return None
            parts.append(reading)
        else:
            keys = romaji_keys(run, kana_codes)
            if not keys:
                return None
            parts.append(keys)
        start = end
    return parts


def mixed_keys(parts, scheme, codes):
    return "".join(part if isinstance(part, str) else pinyin_keys(part, scheme, codes) for part in parts)
