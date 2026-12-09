"""Select readable Chinese fragments and define the T09 overlap rules."""

import bz2
import hashlib
import json
import unicodedata
from collections import Counter, defaultdict

from tools.data.chinese import (
    HAN_RUN, character_readings, longest_match, merge_zh, tatoeba_sentences,
)
from tools.data.japanese import opencc_pairs
from tools.data.storage import read_tsv
from tools.eval.encoding import reading_syllables

MIN_CHARS = 4
MAX_CHARS = 7
FRAGMENTS_PER_SOURCE = 400


def selection_lexicon(home):
    """Keep the T05b lexicon for stable evaluation case selection."""
    build = home / "build"
    with (home / "raw/mozillazg-kmandarin.txt").open(encoding="utf-8") as stream:
        characters = character_readings(stream)
    rows, _ = merge_zh(list(read_tsv(build / "zh_lexicon.tsv")),
                       list(read_tsv(build / "zh_lexicon_jieba.tsv")), characters)
    ambiguous_characters = {
        char for char, readings in characters.items()
        if len({reading_syllables(reading) for reading in readings}) > 1
    }
    return rows, ambiguous_characters


def lexicon(rows, valid_syllables, ambiguous_characters=()):
    readings = defaultdict(set)
    for word, pinyin, *_ in rows:
        if HAN_RUN.fullmatch(word):
            readings[word].add(reading_syllables(pinyin))
    # Preserve ambiguous words as segmentation boundaries, but never turn them
    # into an expected reading by taking the first row or using character guesses.
    result = {}
    for word, choices in readings.items():
        reading = None
        if len(choices) == 1 and word not in ambiguous_characters:
            candidate = next(iter(choices))
            if len(candidate) == len(word) and all(syl in valid_syllables for syl in candidate):
                reading = candidate
        result[word] = reading
    return result


def han_runs(text):
    return HAN_RUN.findall(unicodedata.normalize("NFKC", text))


def simplified_forms(lines):
    variants = defaultdict(set)
    for traditional, simplified in opencc_pairs(lines):
        variants[traditional].add(simplified)
    traditional_only = {char for char, choices in variants.items() if char not in choices}
    conversion = {
        ord(char): next(iter(variants[char]))
        for char in traditional_only if len(variants[char]) == 1
    }
    return traditional_only, conversion


def fragments(text, readings, maximum, stats):
    for run in han_runs(text):
        words = list(longest_match(run, readings, maximum))
        for start in range(len(words)):
            fragment = ""
            pinyin = ()
            for word in words[start:]:
                if len(fragment) + len(word) > MAX_CHARS:
                    break
                reading = readings.get(word)
                if not reading:
                    stats["ambiguous_or_missing_boundaries"] += 1
                    break
                fragment += word
                pinyin += reading
                if len(fragment) >= MIN_CHARS and fragment not in readings:
                    yield fragment, pinyin
                    break


def stable_order(rows):
    return sorted(rows, key=lambda row: (hashlib.sha256(row[0].encode("utf-8")).digest(), row[0]))


def choose(rows, readings, maximum, used, stats, eligible=lambda _: True):
    selected = []
    for source, sentence in stable_order(rows):
        for text, pinyin in fragments(sentence, readings, maximum, stats):
            if text not in used and eligible(text):
                used.add(text)
                selected.append((source, text, pinyin))
                break
        if len(selected) == FRAGMENTS_PER_SOURCE:
            break
    return selected


def tatoeba_split_id(mandarin, selected, conversion):
    split = hashlib.sha256()
    split.update(json.dumps(conversion, sort_keys=True).encode("utf-8"))
    for rows in (mandarin, stable_order(selected)):
        for source, text in rows:
            split.update(f"{source}\t{text}\n".encode("utf-8"))
    return split.hexdigest()


def fragment_matches(runs, by_length):
    for run in runs:
        for length, fragments in by_length.items():
            for start in range(len(run) - length + 1):
                if (text := run[start:start + length]) in fragments:
                    yield text


def sentences(home, readings, traditional_only, conversion):
    build = home / "build"
    with bz2.open(home / "raw/tatoeba-cmn-detailed.tsv.bz2", "rt", encoding="utf-8") as stream:
        mandarin = [(source, sentence) for source, sentence, _ in tatoeba_sentences(stream, "cmn")]
    maximum = max(map(len, readings))
    used = set()
    stats = Counter()
    def is_simplified(fragment):
        return traditional_only.isdisjoint(fragment)

    tat = choose(mandarin, readings, maximum, used, stats, is_simplified)
    if not tat:
        raise ValueError("no readable Tatoeba holdout fragments")
    split_id = tatoeba_split_id(mandarin, [(source, text) for source, text, _ in tat], conversion)

    # Check FLORES fragments against the whole original Mandarin corpus, so
    # they stay disjoint even if a user builds the ordinary (unsplit) model.
    training_runs = {run for _, sentence in mandarin for run in han_runs(sentence.translate(conversion))}
    occupied = {run[start:start + MIN_CHARS]
                for run in training_runs for start in range(len(run) - MIN_CHARS + 1)}

    def outside_training(fragment):
        if not is_simplified(fragment):
            return False
        # Longer fragments with a shared four-character prefix need an exact check.
        if fragment[:MIN_CHARS] not in occupied:
            return True
        return len(fragment) > MIN_CHARS and not any(fragment in run for run in training_runs)

    flores = []
    for partition in ("dev", "devtest"):
        rows = read_tsv(build / f"eval/zho_Hans.{partition}.tsv")
        flores.extend(choose(((f"{partition}:{source}", text) for source, text in rows),
                             readings, maximum, used, stats, outside_training))
    if not flores:
        raise ValueError("no readable FLORES fragments outside Mandarin training")
    return (
        [(f"flores-200:{source}", text, pinyin) for source, text, pinyin in flores],
        [(f"tatoeba-cmn:{source}@{split_id}", text, pinyin) for source, text, pinyin in tat],
        dict(stats),
    )
