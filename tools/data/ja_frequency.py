"""Count Tatoeba Japanese word forms and distribute lemma evidence."""

import bz2
import unicodedata
from collections import Counter
from importlib.metadata import PackageNotFoundError, version

from .chinese import tatoeba_sentences
from .japanese import CORE_FIXTURE_WORDS, hiragana
from .storage import Asset, atomic_open, read_tsv, write_tsv

TATOEBA_JA = Asset("tatoeba-jpn", "tatoeba-jpn-detailed.tsv.bz2", rolling=True)
TOKENIZER = {"SudachiPy": "0.6.11", "SudachiDict-small": "20260723"}
SOURCE_IDS = (TATOEBA_JA.source_id, "sudachidict-small", "sudachidict-small-python")
FILENAME = "ja_word_freq.tsv"
AUTHORS = "tatoeba-ja-authors.txt"
HEADER = ("surface", "reading", "lemma", "form_count", "lemma_count", "rank_cost",
          "pos", "conjugation_type", "conjugation_form", "sudachi_cost")
SCORE_SCALE = 1024
MIN_SUDACHI_COST = -32768
UNKNOWN_SUDACHI_COST = 32768  # One past the positive signed 16-bit Sudachi range.
NON_WORDS = {"補助記号", "記号", "空白"}


def load_tokenizer(dictionary_path=None):
    required = TOKENIZER if dictionary_path is None else {"SudachiPy": TOKENIZER["SudachiPy"]}
    try:
        for package, expected in required.items():
            installed = version(package)
            if installed != expected:
                raise ValueError(f"{package} {installed} is installed; expected {expected}")
        from sudachipy import Dictionary, SplitMode
    except (ImportError, PackageNotFoundError) as error:
        raise ValueError(
            "Install tools/requirements.txt in a virtual environment under FUSION_IME_HOME "
            "and run the Japanese frequency build with that Python"
        ) from error
    dictionary = Dictionary(dict="small" if dictionary_path is None else str(dictionary_path))
    tokenizer = dictionary.create(SplitMode.C)
    return tokenizer.tokenize


def form_key(surface, reading, lemma):
    return (unicodedata.normalize("NFC", surface), hiragana(reading),
            unicodedata.normalize("NFC", lemma))


def lemma_key(form, conjugation):
    surface, reading, lemma = form
    if conjugation == "*":
        return (surface, reading, lemma, conjugation)
    return (lemma, conjugation)


def reading_group(form, pos):
    surface, _, lemma = form
    return surface, lemma, pos


class CorpusCounts:
    def __init__(self, *, share_readings=False):
        self.forms = Counter()
        self.lemmas = Counter()
        self.shared_readings = Counter()
        self.share_readings = share_readings
        self.sentences = 0
        self.tokens = 0

    def add(self, tokens):
        self.sentences += 1
        for token in tokens:
            pos = token.part_of_speech()
            if pos[0] in NON_WORDS:
                continue
            self.tokens += 1
            if token.is_oov():
                continue
            form = form_key(token.surface(), token.reading_form(), token.dictionary_form())
            self.forms[form] += 1
            self.lemmas[lemma_key(form, pos[4])] += 1
            if self.share_readings and pos[4] == "*":
                group = reading_group(form, ",".join(pos[:4]).rstrip(",*"))
                self.shared_readings[group] += 1


def rank_cost(form_count, lemma_count, forms_in_lemma, sudachi_cost):
    score = form_count * SCORE_SCALE
    if forms_in_lemma:
        score += lemma_count * (SCORE_SCALE // 2) // forms_in_lemma
    if form_count or lemma_count:
        return -max(1, score)
    cost = sudachi_cost if sudachi_cost > 0 else UNKNOWN_SUDACHI_COST
    return cost - MIN_SUDACHI_COST


def frequency_rows(lexicon, counts, coverage):
    paradigms = {}
    reading_variants = {}
    for surface, reading, pos, conjugation, _, lemma, _ in read_tsv(lexicon):
        form = form_key(surface, reading, lemma)
        if conjugation != "*":
            group = lemma_key(form, conjugation)
            if counts.lemmas[group]:
                paradigms.setdefault(group, set()).add(form)
        elif counts.share_readings:
            group = reading_group(form, pos)
            if counts.shared_readings[group]:
                reading_variants.setdefault(group, set()).add(form[1])

    matched = set()
    for surface, reading, pos, conjugation, conjugation_form, lemma, cost in read_tsv(lexicon):
        form = form_key(surface, reading, lemma)
        group = lemma_key(form, conjugation)
        direct = counts.forms[form]
        total = counts.lemmas[group]
        smoothing_count = total
        forms_in_lemma = len(paradigms.get(group, ()))
        if counts.share_readings and conjugation == "*":
            group = reading_group(form, pos)
            alternatives = len(reading_variants.get(group, ()))
            if alternatives > 1:
                smoothing_count = counts.shared_readings[group]
                forms_in_lemma = alternatives
                total = max(total, smoothing_count)
        if direct:
            coverage["matched_rows"] += 1
            matched.add(form)
        if direct or total:
            coverage["rows_with_evidence"] += 1
        ranking = rank_cost(direct, smoothing_count, forms_in_lemma, int(cost))
        yield (surface, reading, lemma, direct, total, ranking, pos, conjugation,
               conjugation_form, cost)
    coverage["matched_tokens"] = sum(counts.forms[form] for form in matched)


def write_fixture(full, fixtures):
    def lexicon_fields(row):
        surface, reading, lemma, _, _, _, pos, conjugation, conjugation_form, cost = row
        return [surface, reading, pos, conjugation, conjugation_form, lemma, cost]

    sample = list(map(tuple, read_tsv(fixtures / "ja_lexicon.tsv")))
    wanted = set(sample)
    indexed = {}
    for row in read_tsv(full):
        key = tuple(lexicon_fields(row))
        if key in wanted:
            indexed[key] = row
    existing = fixtures / FILENAME
    if existing.is_file() and wanted - indexed.keys():
        for row in read_tsv(existing):
            key = tuple(lexicon_fields(row))
            if key[0] in CORE_FIXTURE_WORDS and key in wanted:
                indexed.setdefault(key, row)
    missing = wanted - indexed.keys()
    if missing:
        raise ValueError(f"Frequency table is missing {len(missing)} Japanese fixture rows")
    write_tsv(fixtures / FILENAME, HEADER, (indexed[key] for key in sample))


def write_frequencies(output, lexicon, tokenize, tokenizer, source_ids, *, suffix="",
                      share_readings=False):
    sources = output.sources
    corpus = sources.get(TATOEBA_JA)
    counts = CorpusCounts(share_readings=share_readings)
    authors = set()
    attribution_name = f"ja_word_freq{suffix}.attribution.tsv"

    def attribution():
        with bz2.open(corpus, "rt", encoding="utf-8") as stream:
            for sentence_id, sentence, author in tatoeba_sentences(stream, "jpn"):
                counts.add(tokenize(sentence))
                if author:
                    authors.add(author)
                yield sentence_id, author

    output.tsv(attribution_name, ("sentence_id", "author"), attribution(), (TATOEBA_JA.source_id,),
               sentence_url_template="https://tatoeba.org/en/sentences/show/{sentence_id}")
    if not counts.tokens:
        raise ValueError("The Japanese corpus produced no word tokens")
    coverage = {"sentences": counts.sentences, "tokens": counts.tokens, "matched_tokens": 0,
                "matched_rows": 0, "rows_with_evidence": 0}
    reading_policy = {}
    if share_readings:
        reading_policy["reading_smoothing"] = (
            "For non-inflected entries with multiple readings, share 0.5 × group token count "
            "equally across distinct readings with the same surface, lemma, and four POS fields. "
            "Keep direct counts by reading."
        )
    # Output.tsv writes metadata after consuming the rows, so coverage is complete at that point.
    path = output.tsv(f"ja_word_freq{suffix}.tsv", HEADER, frequency_rows(lexicon, counts, coverage),
                      source_ids, bundle_ok=True, attribution=attribution_name,
                      source_snapshot=sources.lock[TATOEBA_JA.filename],
                      tokenizer=tokenizer, split_mode="C", coverage=coverage,
                      score_scale=SCORE_SCALE, lemma_weight=0.5,
                      fallback="(sudachi_cost if sudachi_cost > 0 else 32768) + 32768",
                      notice_files=["NOTICE.md", "tatoeba-ja-authors.txt",
                                    "apache-2.0.txt", "sudachi-legal.txt"], **reading_policy)
    return path, authors


def build_frequencies(output, fixtures):
    from .fixture_notice import write_notice

    path, authors = write_frequencies(output, output.root / "ja_lexicon.tsv",
                                      load_tokenizer(), TOKENIZER, SOURCE_IDS)
    write_fixture(path, fixtures)
    with atomic_open(fixtures / AUTHORS) as stream:
        stream.writelines(author + "\n" for author in sorted(authors, key=lambda s: (s.casefold(), s)))
    write_notice(fixtures)
