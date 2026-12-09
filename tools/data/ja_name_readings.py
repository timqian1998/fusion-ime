"""Recover Japanese personal-name readings from exact surname and given-name spellings."""

import re
import unicodedata
from collections import defaultdict
from functools import cache

from tools.eval.encoding import romaji_codes, romaji_keys

from .chinese import HAN_CHAR
from .japanese import JA_SURFACE, hiragana

KANA = re.compile(r"[ぁ-ゖー]+")
SUDACHI_NAME = {"名詞,固有名詞,人名,姓": "family", "名詞,固有名詞,人名,名": "given"}
ROMAN = re.compile(r"[a-zāīūēō]+")
LONG_VOWEL = re.compile(r"aa|ii|uu|ee|oo|ou")
MACRONS = dict(zip("aiueo", "āīūēō", strict=True))
ROMAN_FOLD = str.maketrans("âîûêô", "āīūēō")


def name_spelling(text):
    return re.sub(r"[\s・･]", "", text)


def kana_reading(text):
    return hiragana(name_spelling(text))


@cache
def hepburn_codes():
    codes = romaji_codes()
    codes.update({"ぢ": "ji", "づ": "zu", "ぢゃ": "ja", "ぢゅ": "ju", "ぢょ": "jo"})
    return codes


def hepburn(reading):
    keys = romaji_keys(reading, hepburn_codes())
    if keys is None or "xtsu" in keys:
        return None
    keys = keys.replace("cch", "tch").replace("nnn", "nn")
    if keys.endswith("nn"):
        keys = keys[:-1]
    return re.sub(r"([aiueo])-", r"\1\1", keys)


def roman_key(text):
    folded = unicodedata.normalize("NFKC", text.casefold()).translate(ROMAN_FOLD)
    return "".join(char for char in folded if not (
        char.isspace() or char in "'’ʼ" or unicodedata.category(char) == "Pd"
    ))


@cache
def hepburn_pattern(reading):
    keys = hepburn(reading)
    if keys is None or not ROMAN.fullmatch(keys.replace("'", "")):
        return None
    # A long vowel in kana may be written with repetition, a macron, or
    # without a length mark in an English name. A short vowel stays short.
    def long_vowel(match):
        vowel = match[0][0]
        return "(?:o[ouh]?|ō)" if vowel == "o" else f"(?:{vowel}{vowel}?|{MACRONS[vowel]})"

    return LONG_VOWEL.sub(long_vowel, keys).replace("'", "")


@cache
def reversible_hepburn():
    readings = defaultdict(list)
    for kana, keys in hepburn_codes().items():
        readings[keys].append(kana)
    return dict(readings)


def kana_from_hepburn(text):
    """Use an explicit component transliteration only if the spelling is reversible."""
    keys = unicodedata.normalize("NFKC", text.casefold()).replace("’", "'")
    if not re.fullmatch(r"[a-z]+(?:'[a-z]+)*", keys):
        return None
    syllables = reversible_hepburn()
    kana, i = [], 0
    while i < len(keys):
        rest = keys[i:]
        if rest.startswith("n'"):
            kana.append("ん")
            i += 2
        elif rest.startswith("n") and (len(rest) == 1 or rest[1] not in "aiueoy"):
            kana.append("ん")
            i += 1
        elif rest.startswith("tch") or re.match(r"([bcdfghjklmpqrstvwxyz])\1", rest):
            kana.append("っ")
            i += 1
        else:
            token = re.match(r"[b-df-hj-np-tv-z]*[aiueo]", rest)
            alternatives = syllables.get(token[0], ()) if token else ()
            if len(alternatives) != 1:
                return None
            kana.append(alternatives[0])
            i += len(token[0])
    reading = "".join(kana)
    return reading if hepburn(reading) == keys else None


def component_index(sudachi, wikidata):
    parts = {role: defaultdict(lambda: defaultdict(set)) for role in ("family", "given")}

    def add(role, spelling, kana, source):
        if JA_SURFACE.fullmatch(spelling) and kana and KANA.fullmatch(kana) and hepburn_pattern(kana):
            parts[role][spelling][kana].add(source)

    for spelling, kana, pos, *_ in sudachi:
        if role := SUDACHI_NAME.get(pos):
            add(role, spelling, kana, "SudachiDict")
    for role, spelling, kana, roman in wikidata:
        if kana:
            add(role, spelling, kana_reading(kana), "P1814")
        elif reading := kana_from_hepburn(roman):
            add(role, spelling, reading, "P2125")
    return parts


def matched_readings(spelling, names, components):
    """Return the matching kana and evidence across every role-correct split."""
    family, given = (components[role] for role in ("family", "given"))
    spelling = name_spelling(spelling)
    if not (JA_SURFACE.fullmatch(spelling) and HAN_CHAR.search(spelling)):
        return {}
    roman_names = {key for name in names if ROMAN.fullmatch(key := roman_key(name))}
    matches = defaultdict(set)
    for split in range(1, len(spelling)):
        left, right = spelling[:split], spelling[split:]
        for left_kana, left_sources in family.get(left, {}).items():
            for right_kana, right_sources in given.get(right, {}).items():
                a, b = hepburn_pattern(left_kana), hepburn_pattern(right_kana)
                pattern = f"(?:{a}{b}|{b}{a})"
                if any(re.fullmatch(pattern, name) for name in roman_names):
                    matches[left_kana + right_kana].update(left_sources | right_sources)
    return matches
