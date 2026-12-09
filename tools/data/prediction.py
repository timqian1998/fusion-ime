"""Build next-word counts, attribution, and held-out prediction pairs."""

import bz2
import re
import unicodedata
from collections import Counter
from itertools import pairwise
from zlib import crc32

from .chinese import EN_CANDIDATE, EN_WORD, HAN_RUN, tatoeba_sentences, word_weights
from .ja_frequency import NON_WORDS, SOURCE_IDS, TOKENIZER, TATOEBA_JA, load_tokenizer
from .storage import read_tsv
from .zh_modern import HAN_NUMERALS, make_tokenizer

HEADER = ("previous", "next", "count")
MINIMUM_COUNT = 3
HOLDOUT_MODULUS = 20
EN_NAMES = frozenset("alice anna bob david emily george john mary mike peter sarah tom thomas".split())
JA_NAMES = frozenset("トム メアリー メアリ アリス ボブ ジョン マイク".split())
JA_WORD = re.compile(r"[\u3041-\u3096\u30a1-\u30fa\u3400-\u4dbf\u4e00-\u9fff々ヶー]+")


def english(text):
    text = unicodedata.normalize("NFKC", text).replace("’", "'")
    end = 0
    initial = True
    for match in EN_CANDIDATE.finditer(text):
        gap = text[end:match.start()]
        if gap and not gap.isspace():
            yield None
            initial |= any(mark in gap for mark in ".!?")
        spelling = match[0]
        if spelling.startswith("'"):
            yield None
            initial = True
        raw = spelling.strip("'")
        word = raw.lower()
        stem = word.split("'", 1)[0]
        if (EN_WORD.fullmatch(word) and (len(word) > 1 or word in {"a", "i"})
                and stem not in EN_NAMES and word != "xnopyt"
                and (raw.islower() or stem == "i"
                     or initial and (len(raw) == 1 or raw[1:].islower()))):
            yield word
        else:
            yield None
        if spelling.endswith("'"):
            yield None
        end = match.end()
        initial = False


def japanese(tokens, surfaces):
    previous = None
    for token in tokens:
        pos = token.part_of_speech()
        surface = unicodedata.normalize("NFC", token.surface())
        valid = (not token.is_oov() and pos[0] not in NON_WORDS and pos[1] != "数詞"
                 and pos[2] != "人名" and surface not in JA_NAMES and surface in surfaces
                 and JA_WORD.fullmatch(surface))
        word = surface if valid else None
        # Sudachi C segments this polite form into a verb stem and an auxiliary.
        if previous == "ござい" and word == "ます":
            yield "ございます"
            previous = None
        else:
            if previous is not None:
                yield previous
            if word is None:
                yield None
            previous = word
    if previous is not None:
        yield previous


def pairs(tokens):
    return ((a, b) for a, b in pairwise(tokens) if a is not None and b is not None)


def is_holdout(sentence):
    normalized = " ".join(unicodedata.normalize("NFKC", sentence).casefold().split())
    normalized = normalized.replace("’", "'")
    return crc32(normalized.encode("utf-8")) % HOLDOUT_MODULUS == 0


def rows(counts, minimum):
    return ((*pair, count) for pair, count in sorted(counts.items()) if count >= minimum)


def build_language(output, asset, code, language, tokenize, ids, *, suffix="", **details):
    sources = output.sources
    corpus = sources.get(asset)
    training, held_out = Counter(), Counter()
    split = Counter()
    attribution = f"{code}_bigram{suffix}.attribution.tsv"

    def contributors():
        with bz2.open(corpus, "rt", encoding="utf-8") as stream:
            for sentence_id, sentence, author in tatoeba_sentences(stream, language):
                holdout = is_holdout(sentence)
                split["held_out" if holdout else "training"] += 1
                if holdout:
                    held_out.update(pairs(tokenize(sentence)))
                else:
                    training.update(pairs(tokenize(sentence)))
                    yield sentence_id, author

    output.tsv(attribution, ("sentence_id", "author"), contributors(), (asset.source_id,),
               bundle_ok=False, sentence_url_template="https://tatoeba.org/en/sentences/show/{sentence_id}")
    output.tsv(f"{code}_bigram{suffix}.tsv", HEADER, rows(training, MINIMUM_COUNT), ids,
               minimum_count=MINIMUM_COUNT, split=dict(split), source_snapshot=sources.lock[asset.filename],
               attribution=attribution, **details)
    output.tsv(f"{code}_prediction_holdout{suffix}.tsv", HEADER, rows(held_out, 1), ids, bundle_ok=False,
               split=dict(split), source_snapshot=sources.lock[asset.filename])


def build_predictions(output, english_asset):
    tokenize = load_tokenizer()
    build_language(output, english_asset, "en", "eng", english, (english_asset.source_id,),
                   tokenizer="NFKC, ASCII words and contractions")
    build_japanese_prediction(output, output.root / "ja_lexicon.tsv", tokenize, TOKENIZER, SOURCE_IDS)


def build_japanese_prediction(output, lexicon, tokenize, tokenizer, ids, *, suffix=""):
    surfaces = {row[0] for row in read_tsv(lexicon)}
    build_language(output, TATOEBA_JA, "ja", "jpn", lambda text: japanese(tokenize(text), surfaces),
                   ids, suffix=suffix, tokenizer=tokenizer, mode="C")


def build_chinese_holdout(output):
    root = output.root
    source = root / "eval/zho_Hans.devtest.tsv"
    lexicon = root / "zh_lexicon_merged.tsv"
    tokenize = make_tokenizer(word_weights(read_tsv(lexicon)))
    counts = Counter()
    for _, text in read_tsv(source):
        for run in HAN_RUN.findall(unicodedata.normalize("NFKC", text)):
            tokens = (None if HAN_NUMERALS.issuperset(word) else word
                      for word in tokenize.cut(run, HMM=False))
            counts.update(pairs(tokens))
    output.tsv("zh_prediction_holdout.tsv", HEADER, rows(counts, 1), ("flores-200",),
               bundle_ok=False, split="zho_Hans.devtest", tokenizer="jieba 0.42.1, HMM=False")
