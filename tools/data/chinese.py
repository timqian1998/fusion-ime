"""Normalize Chinese lexicons and count Chinese/English corpus tokens."""

import base64
import re
import unicodedata
from collections import Counter, defaultdict
from functools import cache
from itertools import pairwise
from math import exp, log
from statistics import linear_regression

HAN = r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff\U00020000-\U0002ee5f\U0002f800-\U0002fa1f\U00030000-\U0003347f]"
HAN_CHAR = re.compile(HAN)
HAN_RUN = re.compile(HAN + "+")
EN_CANDIDATE = re.compile(r"[\w']+")
EN_WORD = re.compile(r"[a-z]+(?:'[a-z]+)*")
PINYIN = re.compile(r"[a-z]+")


@cache
def toneless(syllable):
    syl = unicodedata.normalize("NFC", syllable.strip().lower())
    syl = unicodedata.normalize("NFD", syl.replace("u:", "ü"))
    syl = syl.replace("u\u0308", "v").rstrip("012345")
    syl = "".join(ch for ch in syl if not unicodedata.combining(ch))
    return syl if PINYIN.fullmatch(syl) else ""


def parse_aosp(encoded):
    for line in base64.b64decode(encoded).decode("utf-16").splitlines():
        if not line.strip():
            continue
        word, weight, _gbk, *syllables = line.split()
        reading = tuple(map(toneless, syllables))
        if len(reading) == len(word) and all(reading):
            yield word, " ".join(reading), float(weight), "aosp-pinyinime"


def normalize_weights(rows):
    # Keep one row per (word, reading). Prefer the largest upstream weight.
    best = {}
    for word, pinyin, weight, source in rows:
        key = (word, pinyin)
        if key not in best or weight > best[key][0]:
            best[key] = (weight, source)
    total = sum(weight for weight, _ in best.values())
    for (word, pinyin), (weight, source) in sorted(
        best.items(), key=lambda entry: (-entry[1][0], entry[0])
    ):
        yield word, pinyin, f"{weight / total:.12g}", source


def parse_pinyin_data(lines):
    for line in lines:
        content = line.partition("#")[0].strip()
        if content:
            key, _, values = content.partition(":")
            yield key.strip(), values.strip()


def character_readings(characters):
    chars = {}
    for key, values in parse_pinyin_data(characters):
        readings = tuple(dict.fromkeys(filter(None, map(toneless, values.split(",")))))
        if readings:
            chars[chr(int(key.removeprefix("U+"), 16))] = readings
    return chars


def annotate_jieba(lines, characters, phrases):
    chars = character_readings(characters)
    exact = defaultdict(dict)
    for word, values in parse_pinyin_data(phrases):
        reading = tuple(map(toneless, values.split()))
        if len(word) == len(reading) and all(reading):
            exact[word][" ".join(reading)] = None
    for line in lines:
        if not line.strip():
            continue
        word, weight, _part_of_speech = line.split()
        if not HAN_RUN.fullmatch(word):
            continue
        count = int(weight)
        if word in exact:
            alternatives = exact[word]
            for pinyin in alternatives:
                yield word, pinyin, count / len(alternatives), "jieba-dict+phrase"
        elif len(word) == 1 and word in chars:
            for pinyin in chars[word]:
                yield word, pinyin, count / len(chars[word]), "jieba-dict+character"
        elif all(ch in chars for ch in word):
            yield word, " ".join(chars[ch][0] for ch in word), count, "jieba-dict+fallback"


def word_weights(rows):
    totals = defaultdict(float)
    for word, _, weight, _ in rows:
        totals[word] += float(weight)
    return totals


def fit_zh_frequency(reference, incoming):
    shared = sorted(reference.keys() & incoming.keys())
    slope, intercept = linear_regression(
        [log(incoming[word]) for word in shared],
        [log(reference[word]) for word in shared],
    )
    return {"method": "OLS on natural log of per-word weights",
            "overlap_words": len(shared), "slope": slope, "intercept": intercept}


def merge_zh(aosp, jieba, characters):
    aosp_weights = word_weights(aosp)
    jieba_weights = word_weights(jieba)
    calibration = fit_zh_frequency(aosp_weights, jieba_weights)
    slope, intercept = calibration["slope"], calibration["intercept"]

    added = []
    for word, reading, weight, source in jieba:
        if len(word) > 1 and word not in aosp_weights and source == "jieba-dict+phrase":
            # Calibrate the word total, then keep the source's share for each reading.
            total = jieba_weights[word]
            fitted = exp(intercept + slope * log(total)) * (float(weight) / total)
            added.append((word, reading, f"{fitted:.12g}", source))

    for word in jieba_weights.keys() - aosp_weights.keys():
        if len(word) == 1 and word in characters:
            fitted = exp(intercept + slope * log(jieba_weights[word]))
            added.append((word, characters[word][0], f"{fitted:.12g}", "jieba-dict+character"))

    rows = sorted([*aosp, *added], key=lambda row: (-float(row[2]), row[0], row[1]))
    return rows, calibration


def longest_match(text, words, max_length):
    start = 0
    while start < len(text):
        for end in range(min(len(text), start + max_length), start, -1):
            token = text[start:end]
            if token in words or end == start + 1:
                yield token
                start = end
                break


def sentence_bigrams(text, words, max_length):
    for run in HAN_RUN.findall(text):
        yield from pairwise(longest_match(run, words, max_length))


def english_tokens(text):
    # Match complete ASCII lexical words, including contractions. Treat hyphens
    # and quotation marks as boundaries, and discard tokens attached to digits.
    for match in EN_CANDIDATE.finditer(text.lower().replace("’", "'")):
        token = match[0].strip("'")
        if EN_WORD.fullmatch(token):
            yield token


def english_lexicon_counts(counts):
    # Tatoeba explicitly uses this spelling as an example of a meaningless token.
    return ((word, count) for word, count in sorted_counts(counts) if word != "xnopyt")


def tatoeba_sentences(lines, language):
    for line in lines:
        sentence_id, lang, sentence, author, *_ = line.rstrip("\r\n").split("\t")
        if lang != language or not sentence_id.isascii() or not sentence_id.isdecimal():
            raise ValueError(f"Invalid Tatoeba {language} sentence {sentence_id}")
        yield sentence_id, sentence, "" if author == r"\N" else author


def sorted_counts(counter: Counter, minimum=1):
    for key, count in sorted(counter.items(), key=lambda pair: (-pair[1], pair[0])):
        if count >= minimum:
            yield key, count
