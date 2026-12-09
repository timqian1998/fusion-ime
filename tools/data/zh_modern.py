"""Build a staged Chinese lexicon and corpus bigram model."""

import bz2
import io
import json
import re
import zipfile
from collections import Counter, defaultdict
from html import unescape
from itertools import pairwise
from math import exp, log
from xml.etree import ElementTree

from .chinese import (HAN_RUN, character_readings, fit_zh_frequency, parse_pinyin_data,
                      sorted_counts, tatoeba_sentences, toneless, word_weights)
from .japanese import opencc_pairs
from .storage import ROOT, Asset, atomic_open

THUOCL = Asset("thuocl", "thuocl.zip")
AISHELL = Asset("aishell-1-transcript", "aishell-1-transcript.txt")
WIKINEWS = Asset("zhwikinews-articles", "wikinews.xml.bz2")
PROJECT = "fusion-ime-zh-modern-sentences"
THUOCL_DOMAINS = ("IT", "caijing", "car", "food")
LEXICON_NEXT = "zh_lexicon_merged.next.tsv"
BIGRAM_NEXT = "zh_bigram.next.tsv"
MINIMUM_COUNT = 3
LEGACY_BIGRAM_MINIMUM = 3
WORD_MODEL_MINIMUM = 1
WORD_MODEL = "zh_bigram_witten_bell.tsv"
WORD_MODEL_NEXT = "zh_bigram_witten_bell.next.tsv"
NGRAM_HEADER = ("previous", "next", "count")
HOMOPHONE_CAP = 1.25
# Independently reviewed spellings can participate in AISHELL discovery even
# when the source dictionaries predate them.
REVIEWED_AISHELL_WORDS = frozenset(("吐槽", "七旬", "三公", "锂电", "碳水", "微信",
                                  "性侵", "里约", "乐视", "中网"))
AISHELL_BOUNDARY_ERRORS = {
    "被绑": "Includes 被 + 绑架/绑定 errors and productive 被 + 绑 clauses.",
    "二郎": "All old evidence is the same clipped personal name.",
}

HAN_NUMERALS = frozenset("零〇一二三四五六七八九十百千万亿兆两壹贰叁肆伍陆柒捌玖拾佰仟萬億兩")
SEED = re.compile(r"【([^】]+)】")
COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
TEMPLATE = re.compile(r"\{\{[^{}]*\}\}")
TEMPLATE_NAME = re.compile(r"\{\{\s*([^{}|\n]+)")
PUBLISHED = {"publish", "published", "已发表", "已發表"}
EXTERNAL = {
    "voa", "wikipedia", "wikisource", "translated wikinews", "glonewsroom", "竹新社",
    "柏立社", "ngocn", "jin10", "jin10-2", "source-pr", "有必要合理使用", "版权侵犯", "版權侵犯",
}
REFERENCES = re.compile(
    r"(?m)^\s*={2,}\s*(?:(?:消息|資料|资料|資訊|资讯)?[來来]源|參考[資料文獻]+|参考[资料文献]+|"
    r"[相關关]+[報报][導道]|[外內内]部[鏈链][接結结]|延伸[閱讀阅]+|注[釋释]|註[釋释]|sources?)\s*={2,}",
    re.IGNORECASE,
)
BLOCK_TAG = re.compile(r"<(ref|blockquote|gallery|table|math|poem)\b[^>]*>.*?</\1\s*>",
                       re.IGNORECASE | re.DOTALL)
QUOTE = re.compile(r"「[^」]*」|『[^』]*』|“[^”]*”|《[^》]*》|〈[^〉]*〉")
LINK = re.compile(r"\[\[([^[\]\n]*)\]\]")
EXTERNAL_LINK = re.compile(r"\[(?:https?://|//)[^\]\n]*\]|(?:https?://|//)[^\s<>]+", re.IGNORECASE)
TAG = re.compile(r"<[^>\n]+>")
VARIANT = re.compile(r"-\{([^{}\n]*)\}-")
HANS = re.compile(r"(?:^|[|;])\s*zh-(?:hans|cn)\s*:\s*([^;]+)", re.IGNORECASE)
MARKUP = re.compile(r"(?m)^\s*(?:[=*#;:!|]|\|-)|\{\{|\}\}|\[\[|\]\]")


def eligible_word(word):
    return (2 <= len(word) <= 8 and HAN_RUN.fullmatch(word) is not None
            and not HAN_NUMERALS.issuperset(word))


def thuocl_counts(archive):
    for domain in THUOCL_DOMAINS:
        suffix = f"/data/THUOCL_{domain}.txt"
        member, = (name for name in archive.namelist() if name.endswith(suffix))
        counts = Counter()
        with io.TextIOWrapper(archive.open(member), encoding="utf-8-sig") as stream:
            for line in stream:
                word, _, raw_count = map(str.strip, line.partition("\t"))
                if not raw_count.isascii() or not raw_count.isdecimal():
                    continue
                count = int(raw_count)
                if count > 0:
                    counts[word] = max(counts[word], count)
        yield domain, counts


def aishell_utterances(stream):
    seen = set()
    for line in stream:
        words = line.split()[1:]
        sentence = "".join(words)
        if sentence and sentence not in seen:
            seen.add(sentence)
            yield sentence


def project_examples(lines):
    sentences = []
    counts = Counter()
    for line in lines:
        annotated = SEED.findall(line)
        if any(not eligible_word(word) for word in annotated):
            raise ValueError("Invalid annotated word in project Chinese sentences")
        sentence = SEED.sub(r"\1", line).strip()
        if sentence:
            sentences.append(sentence)
            counts.update(annotated)
    return sentences, counts


def simplify_characters(lines):
    choices = defaultdict(set)
    for old, new in opencc_pairs(lines):
        choices[old].add(new)
    return str.maketrans({old: next(iter(variants)) for old, variants in choices.items()
                          if len(variants) == 1})


def clean_wikinews(markup):
    markup = COMMENT.sub(" ", markup)
    names = {name.strip().lower() for name in TEMPLATE_NAME.findall(markup)}
    if not names & PUBLISHED or names & EXTERNAL:
        return ""
    markup = REFERENCES.split(markup, maxsplit=1)[0]
    markup = BLOCK_TAG.sub(" ", markup)
    markup = QUOTE.sub(" ", markup)
    while TEMPLATE.search(markup):
        markup = TEMPLATE.sub(" ", markup)

    def variant(match):
        value = match[1]
        if ":" not in value:
            return value
        simplified = HANS.search(value)
        return simplified[1].strip() if simplified else " "

    def link(match):
        value = match[1]
        target, separator, label = value.partition("|")
        return " " if ":" in target else (label if separator else target)

    markup = VARIANT.sub(variant, markup)
    # Replace nested links from the inside out (e.g. a caption with a link).
    while LINK.search(markup):
        markup = LINK.sub(link, markup)
    markup = unescape(TAG.sub(" ", EXTERNAL_LINK.sub(" ", markup)))
    return "\n".join(line for line in markup.splitlines() if not MARKUP.search(line))


def wikinews_articles(stream, conversion):
    events = ElementTree.iterparse(stream, events=("start", "end"))
    _, root = next(events)
    for event, page in events:
        if event != "end" or page.tag.rsplit("}", 1)[-1] != "page":
            continue
        if page.findtext("{*}ns") == "0" and page.find("{*}redirect") is None:
            revision = page.find("{*}revision")
            if revision is not None and (revision_id := revision.findtext("{*}id")):
                article = clean_wikinews(revision.findtext("{*}text", ""))
                if HAN_RUN.search(article):
                    title = page.findtext("{*}title")
                    yield revision_id, title, article.translate(conversion)
        root.clear()


def merge_modern(base, inputs, characters, phrases, syllables):
    base_weights = word_weights(base)
    exact = defaultdict(dict)
    for word, values in parse_pinyin_data(phrases):
        reading = tuple(map(toneless, values.split()))
        if len(reading) == len(word) and syllables.issuperset(reading):
            exact[word][" ".join(reading)] = None

    calibration = {}
    additions = {}
    for source, counts, threshold, calibration_counts in inputs:
        fit = fit_zh_frequency(base_weights, calibration_counts)
        calibration[source] = fit
        max_observed = max(calibration_counts[word] for word in base_weights.keys() & calibration_counts.keys())
        for word, count in counts.items():
            if word in base_weights or count < threshold or not eligible_word(word):
                continue
            fitted = exp(fit["intercept"] + fit["slope"] * log(min(count, max_observed)))
            if word not in additions or fitted > additions[word][0]:
                additions[word] = (fitted, source)

    rows = list(base)
    for word, (weight, source) in additions.items():
        readings = exact.get(word)
        method = "phrase"
        if not readings:
            fallback = tuple(characters.get(ch, ("",))[0] for ch in word)
            if not syllables.issuperset(fallback):
                continue
            readings = (" ".join(fallback),)
            method = "fallback"
        rows.extend((word, reading, f"{weight / len(readings):.12g}", f"{source}+{method}")
                    for reading in readings)
    return sorted(rows, key=lambda row: (-float(row[2]), row[0], row[1])), calibration


def make_tokenizer(vocabulary):
    try:
        from jieba import Tokenizer
    except ImportError as error:
        raise ValueError("Install jieba==0.42.1 from tools/requirements.txt for --step zh-modern") from error
    # Build the pinned jieba version's prefix table in memory, with no default dictionary or temp cache.
    dictionary = io.BytesIO("".join(f"{word} {max(1, round(weight * 10**10))}\n"
                                    for word, weight in vocabulary.items()).encode("utf-8"))
    tokenizer = Tokenizer()
    tokenizer.FREQ, tokenizer.total = tokenizer.gen_pfdict(dictionary)
    tokenizer.initialized = True
    return tokenizer


def count_tokens(sentences, tokenizer):
    counts = Counter()
    for sentence in sentences:
        for run in HAN_RUN.findall(sentence):
            counts.update(tokenizer.cut(run, HMM=False))
    return counts


def occurrence_upper_bounds(sentences, candidates):
    prefixes = {word[:length] for word in candidates for length in range(1, len(word))}
    counts = Counter()
    for sentence in sentences:
        for start in range(len(sentence)):
            end = start + 1
            while end < len(sentence) and sentence[start:end] in prefixes:
                end += 1
                word = sentence[start:end]
                if word in candidates:
                    counts[word] += 1
    return counts


def validated_corpus_counts(sentences, trusted_weights, proposals):
    trusted = make_tokenizer(trusted_weights)
    expanded = make_tokenizer(trusted_weights | proposals)
    # Use the same normalizer for both models when comparing segmentation paths.
    trusted.total = expanded.total
    log_total = log(expanded.total)
    counts = Counter()
    for sentence in sentences:
        for run in HAN_RUN.findall(sentence):
            spans = [(word, start, end) for word, start, end in expanded.tokenize(run, HMM=False)
                     if word in proposals]
            if not spans:
                continue
            dag = trusted.get_DAG(run)
            # Compare in context to account for crossing word boundaries.
            suffix = {}
            trusted.calc(run, dag, suffix)
            prefix = [0.0] + [float("-inf")] * len(run)
            for start, ends in dag.items():
                for last in ends:
                    score = prefix[start] + log(trusted.FREQ.get(run[start:last + 1]) or 1) - log_total
                    prefix[last + 1] = max(prefix[last + 1], score)
            for word, start, end in spans:
                with_word = prefix[start] + log(expanded.FREQ[word]) - log_total + suffix[end][0]
                if with_word > suffix[0][0] + 1e-9:
                    counts[word] += 1
    return counts


def cap_homophones(rows, base):
    original = {(word, reading) for word, reading, _, _ in base}
    best = defaultdict(float)
    for _, reading, weight, _ in base:
        best[reading] = max(best[reading], float(weight))
    return [
        (word, reading, f"{HOMOPHONE_CAP * best[reading]:.12g}", source)
        if (word, reading) not in original and reading in best
        and float(weight) > HOMOPHONE_CAP * best[reading] else (word, reading, weight, source)
        for word, reading, weight, source in rows
    ]


class WordModelCounts:
    """Observed word tokens and pairs, excluding synthetic character pairs."""

    def __init__(self):
        self.unigrams = Counter()
        self.bigrams = Counter()

    def update(self, tokens, vocabulary):
        self.unigrams.update(word for word in tokens if word in vocabulary)
        self.bigrams.update((a, b) for a, b in pairwise(tokens) if a in vocabulary and b in vocabulary)

    def rows(self):
        yield from (("", word, count) for word, count in sorted(self.unigrams.items()))
        yield from ((*pair, count) for pair, count in sorted(self.bigrams.items()))


def tally_bigrams(counts, text, tokenize, vocabulary, word_model=None):
    for run in HAN_RUN.findall(text):
        tokens = list(tokenize(run))
        counts.update((a, b) for a, b in pairwise(tokens) if a in vocabulary and b in vocabulary)
        if word_model is not None:
            word_model.update(tokens, vocabulary)
        # Preserve single-character backoff inside a recognized two-character word.
        counts.update(tuple(word) for word in tokens
                      if len(word) == 2 and word[0] in vocabulary and word[1] in vocabulary)


def modern_lexicon(build, base, characters_asset, phrases_asset):
    assets = build.sources
    out = build.output
    with (ROOT / "tools/data/zh_modern_sentences.txt").open(encoding="utf-8") as stream:
        authored, authored_counts = project_examples(stream)
    with assets.get(AISHELL).open(encoding="utf-8") as stream:
        aishell = list(aishell_utterances(stream))
    thuocl_notice = "thuocl-mit.next.txt"
    with zipfile.ZipFile(assets.get(THUOCL)) as archive:
        inputs = [(f"thuocl-{domain.lower()}", counts, MINIMUM_COUNT, counts)
                  for domain, counts in thuocl_counts(archive)]
        license_member, = (name for name in archive.namelist() if name.endswith("/LICENSE"))
        with atomic_open(out.root / thuocl_notice) as notice:
            notice.write(archive.read(license_member).decode("utf-8"))
    base_weights = word_weights(base)
    baseline_counts = count_tokens(aishell, make_tokenizer(base_weights))
    authored_frequencies = baseline_counts.copy()
    authored_frequencies.update(authored_counts)
    inputs.append((PROJECT, {word: authored_frequencies[word] for word in authored_counts}, 1, baseline_counts))
    syllables = {entry["syllable"] for entry in json.loads((ROOT / "data/pinyin_syllables.json").read_text("utf-8"))}
    with build.source_text(characters_asset) as characters, build.source_text(phrases_asset) as phrases:
        characters = character_readings(characters)
        phrases = list(phrases)
    trusted_rows, _ = merge_modern(base, inputs, characters, phrases, syllables)
    trusted_weights = word_weights(cap_homophones(trusted_rows, base))
    candidates = ({word for word, _, _, _ in build.zh_lexicons[0]}
                  | {word for word, _ in parse_pinyin_data(phrases)} | REVIEWED_AISHELL_WORDS)
    candidates = {word for word in candidates - trusted_weights.keys() - AISHELL_BOUNDARY_ERRORS.keys()
                  if eligible_word(word)}
    upper_bounds = occurrence_upper_bounds(aishell, candidates)
    hypotheses = (AISHELL.source_id, upper_bounds, MINIMUM_COUNT, baseline_counts)
    proposed_rows, _ = merge_modern(base, [hypotheses], characters, phrases, syllables)
    proposals = word_weights(row for row in cap_homophones(proposed_rows, base)
                             if row[0] not in trusted_weights)
    evidence = validated_corpus_counts(aishell, trusted_weights, proposals)
    # Count all resegmented words, including established and curated terms.
    merged = make_tokenizer(trusted_weights | {word: weight for word, weight in proposals.items()
                                               if evidence[word] >= MINIMUM_COUNT})
    merged_counts = count_tokens(aishell, merged)
    counts = {word: min(count, merged_counts[word]) for word, count in evidence.items()}
    rows, calibration = merge_modern(base, [*inputs, (AISHELL.source_id, counts,
                                                     MINIMUM_COUNT, baseline_counts)],
                                     characters, phrases, syllables)
    rows = sorted(cap_homophones(rows, base), key=lambda row: (-float(row[2]), row[0], row[1]))
    return rows, calibration, authored, aishell, thuocl_notice


def build_modern(build, base, header, characters_asset, phrases_asset, ts_asset, tatoeba_asset):
    assets = build.sources
    out = build.output
    rows, calibration, authored, aishell, thuocl_notice = modern_lexicon(
        build, base, characters_asset, phrases_asset)
    if not any(word == "气哭" and reading == "qi ku" for word, reading, _, _ in rows):
        raise ValueError("The staged lexicon is missing 气哭 → qi ku")
    vocabulary = word_weights(row for row in rows if HAN_RUN.fullmatch(row[0]))
    tokenizer = make_tokenizer(vocabulary)
    counts = Counter()
    word_model = WordModelCounts()
    corpus = {}

    def tokenize(run):
        return tokenizer.cut(run, HMM=False)

    def tally(source, text):
        corpus[source] = corpus.get(source, 0) + 1
        tally_bigrams(counts, text, tokenize, vocabulary, word_model)

    for sentence in authored:
        tally(PROJECT, sentence)
    for sentence in aishell:
        tally(AISHELL.source_id, sentence)
    with build.source_text(ts_asset) as stream:
        conversion = simplify_characters(stream)

    def tatoeba_attribution():
        with bz2.open(assets.get(tatoeba_asset), "rt", encoding="utf-8") as stream:
            for sentence_id, sentence, author in tatoeba_sentences(stream, "cmn"):
                tally(tatoeba_asset.source_id, sentence.translate(conversion))
                yield sentence_id, author

    def wikinews_attribution():
        with bz2.open(assets.get(WIKINEWS), "rb") as stream:
            for revision_id, title, article in wikinews_articles(stream, conversion):
                tally(WIKINEWS.source_id, article)
                yield revision_id, title

    tatoeba_notice = "zh_bigram.next.tatoeba-attribution.tsv"
    news_notice = "zh_bigram.next.wikinews-attribution.tsv"
    out.tsv(tatoeba_notice, ("sentence_id", "author"), tatoeba_attribution(), (tatoeba_asset.source_id,),
            sentence_url_template="https://tatoeba.org/en/sentences/show/{sentence_id}")
    out.tsv(news_notice, ("revision_id", "title"), wikinews_attribution(), (WIKINEWS.source_id,),
            author="维基新闻", revision_url_template="https://zh.wikinews.org/w/index.php?oldid={revision_id}")
    required = ("气哭", "笑哭", "哭了", "吃饭", "打车")
    if any(counts[tuple(word)] < LEGACY_BIGRAM_MINIMUM for word in required):
        raise ValueError(f"Insufficient single-character bigram evidence: {[(word, counts[tuple(word)]) for word in required]}")
    lexicon_sources = ("aosp-pinyinime", "jieba-dict", characters_asset.source_id, phrases_asset.source_id,
                       THUOCL.source_id, AISHELL.source_id, PROJECT)
    out.tsv(LEXICON_NEXT, header, rows, lexicon_sources, frequency_calibration=calibration,
            baseline_rows=len(base), notice_files=[thuocl_notice])
    bigram_sources = (*lexicon_sources, ts_asset.source_id, tatoeba_asset.source_id, WIKINEWS.source_id)
    out.tsv(BIGRAM_NEXT, NGRAM_HEADER,
            ((*pair, count) for pair, count in sorted_counts(counts, LEGACY_BIGRAM_MINIMUM)),
            bigram_sources,
            corpus_records=corpus, tokenizer="jieba==0.42.1, HMM=False",
            minimum_count=LEGACY_BIGRAM_MINIMUM, lexicon=LEXICON_NEXT,
            attribution=[tatoeba_notice, news_notice],
            single_character_backoff="Also count the two characters inside recognized two-character words")
    out.tsv(WORD_MODEL_NEXT, NGRAM_HEADER, word_model.rows(), bigram_sources,
            corpus_records=corpus, tokenizer="jieba==0.42.1, HMM=False",
            minimum_count=WORD_MODEL_MINIMUM, lexicon=LEXICON_NEXT,
            attribution=[tatoeba_notice, news_notice])
