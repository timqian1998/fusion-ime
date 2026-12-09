"""Run from the repository root: python -m tools.eval.generate."""

import argparse
import json
import re
from collections import Counter
from dataclasses import astuple, dataclass
from itertools import islice

from tools.data.chinese import HAN_CHAR, HAN_RUN
from tools.data.storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from tools.eval import corpus
from tools.eval.encoding import (
    SCHEMES, hiragana, mixed_keys, mixed_parts, pinyin_codes, pinyin_keys,
    reading_syllables, romaji_codes, romaji_keys,
)

HEADER = (
    "set", "id", "scheme", "keys", "expected", "language", "check", "lane",
    "fuzzy", "aux", "context", "force", "feedback_dict", "source", "snapshot",
)
FEEDBACK_HEADER = (*HEADER, "autocorrect")
KEYS = re.compile(r"[A-Za-z';\[\-]{1,128}")
ENGLISH = re.compile(r"[A-Za-z]+")
JAPANESE = re.compile(HAN_CHAR.pattern[:-1] + r"ぁ-ゖァ-ヺー々]+")
DATA = ROOT / "tools/eval"


def escape(text):
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


@dataclass(frozen=True)
class Case:
    dataset: str
    id: str
    scheme: str
    keys: str
    expected: str
    language: str
    check: str = "top1"
    lane: str = "ranked"
    fuzzy: str = ""
    aux: str = "0"
    context: str = ""
    force: str = ""
    feedback_dict: str = ""
    source: str = ""
    snapshot: str = "[]"

    def row(self):
        return tuple(map(escape, astuple(self)))


def pinyin_cases(dataset, identity, expected, reading, codes, source):
    return [
        Case(dataset, identity, scheme, pinyin_keys(reading, scheme, codes), expected, "zh", source=source)
        for scheme in SCHEMES
    ]


def chinese_words(rows, readings, codes):
    seen = set()
    for word, _, _, source in rows:
        if word not in seen and readings.get(word):
            seen.add(word)
            yield from pinyin_cases("zh_words", str(len(seen)), word, readings[word], codes, source)
            if len(seen) == 600:
                break


def japanese(build, codes, kana_codes, stats):
    mandarin = {}
    for character, pinyin, _ in read_tsv(build / "ja_kanji_mandarin.tsv"):
        readings = set(reading_syllables(pinyin))
        if len(readings) == 1:
            syllable = next(iter(readings))
            if syllable in codes["quanpin"]:
                mandarin[character] = syllable
    rows = (
        row for row in read_tsv(build / "ja_word_freq.tsv")
        if int(row[5]) < 0 and JAPANESE.fullmatch(row[0])
    )
    ranked = sorted(rows, key=lambda row: (int(row[5]), row[0], row[1], row[7], row[8]))
    words = {}
    mixed = {}
    for surface, reading, lemma, _, _, _, pos, _, form, _ in ranked:
        has_inflection = form != "*" and lemma != surface
        bucket = "inflected" if has_inflection else "common"
        group = words.setdefault(bucket, {})
        if len(group) < 300 and surface not in group:
            keys = romaji_keys(reading, kana_codes)
            if keys:
                group[surface] = Case("ja_words", f"{bucket}-{len(group) + 1}", "*", keys,
                                      surface, "ja", source="ja_word_freq")
        if len(mixed) >= 300 or not pos.startswith(("動詞,", "形容詞,")) or surface in mixed:
            continue
        if not HAN_CHAR.search(surface) or HAN_RUN.fullmatch(surface):
            continue
        parts = mixed_parts(surface, mandarin, kana_codes)
        if not parts:
            stats["mixed_ambiguous_or_unsupported_rows"] += 1
            continue
        mixed[surface] = [
            Case("ja_mixed", str(len(mixed) + 1), scheme, mixed_keys(parts, scheme, codes),
                 surface, "ja", source="ja_word_freq+ja_kanji_mandarin")
            for scheme in SCHEMES
        ]
    return [case for group in words.values() for case in group.values()], [
        case for cases in mixed.values() for case in cases
    ]


def english(lexicon, *, include_single_letters=False):
    words = (word for word in lexicon if ENGLISH.fullmatch(word))
    return [Case("en_words", str(index), "*", word, word, "en", source="en_words")
            for index, word in enumerate(islice(words, 600), 1)
            if include_single_letters or len(word) > 1]


def loanwords(build, kana_codes):
    cases = {}
    for katakana, language, original, _, source in read_tsv(build / "loanwords.tsv"):
        keys = romaji_keys(katakana, kana_codes)
        if keys:
            cases.setdefault((keys, katakana, "romaji"), source)
        if language == "English" and ENGLISH.fullmatch(original):
            cases.setdefault((original.lower(), katakana, "english"), source)
    return [
        Case(f"loanwords_{direction}", str(index), "*", keys, expected, "ja", source=source)
        for index, ((keys, expected, direction), source) in enumerate(cases.items(), 1)
    ]


def loanword_checks(loans, lexicon):
    english_words = {word for word in lexicon if len(word) > 1}
    checked_english = set()
    for case in loans:
        if case.dataset == "loanwords_romaji":
            yield case
            continue
        if case.keys in english_words and case.keys not in checked_english:
            checked_english.add(case.keys)
            yield Case(case.dataset, f"english-{case.id}", case.scheme, case.keys, case.keys, "en",
                       source=case.source)
        yield Case(case.dataset, case.id, case.scheme, case.keys, case.expected, "ja",
                   check="top3", source=case.source)


def hard_cases(seeds, en, ja, mandarin_readings, mixed, loans, codes):
    rows = list(seeds)
    en_by_key = {case.keys: case for case in en}
    en_keys = set(en_by_key)
    ja_by_key = {}
    for case in ja:
        ja_by_key.setdefault(case.keys, case)
    zh_by_key = {}
    for word, reading in mandarin_readings.items():
        if len(word) == 1 and reading:
            zh_by_key.setdefault(pinyin_keys(reading, "quanpin", codes), word)
    ids = {(row[0], row[3], row[4]) for row in rows}

    def add(category, cases, check="top1", context=""):
        for index, case in enumerate(islice(cases, 12), 1):
            dataset = f"hard_{category}"
            if case.language == "en" and len(case.keys) == 1:
                continue
            if (dataset, case.keys, case.expected) not in ids:
                rows.append(Case(dataset, f"auto-{index}-{case.scheme}", case.scheme, case.keys,
                                 case.expected, case.language, check=check, context=context,
                                 source=case.source).row())

    add("b", (en_by_key[key] for key in sorted((en_keys & ja_by_key.keys()) - zh_by_key.keys())),
        context="Please ")
    add("c", (en_by_key[key] for key in sorted((en_keys & zh_by_key.keys()) - ja_by_key.keys())),
        check="top3")
    add("d", (ja_by_key[key] for key in sorted(ja_by_key.keys() & zh_by_key.keys() - en_keys)
              if len(key) <= 3), check="top3")
    add("e", iter(mixed), check="top3")
    add("f", (ja_by_key[key] for key in sorted(en_keys & ja_by_key.keys() & zh_by_key.keys())),
        context="日本語")
    add("h", iter(loans), check="top3")
    # Automatic G cases preserve case and derive the English output from the word list.
    add("g", (Case("", "", "*", key.title(), key.title(), "en", source="en_words")
              for key in ("tom", "mary", "john") if key in en_keys))
    return rows


def feedback_language(expected, snapshot):
    matches = {item.get("language") for item in snapshot
               if isinstance(item, dict) and item.get("text") == expected}
    if len(matches) == 1:
        language = next(iter(matches))
        if language in ("zh", "ja", "en", "other"):
            return language
    if any("ぁ" <= char <= "ヺ" for char in expected):
        return "ja"
    if ENGLISH.fullmatch(expected):
        return "en"
    return ""


def feedback_cases(path, scheme_ids):
    rows = []
    invalid = 0
    if not path.exists():
        return rows, invalid
    # Read only complete records. A foreground save may still be appending a line.
    with path.open("rb") as stream:
        for index, line in enumerate(stream, 1):
            try:
                if not line.endswith(b"\n"):
                    raise ValueError("incomplete record")
                record = json.loads(line)
                settings = record["settings"]
                keys, expected, context = (record[key] for key in ("keys", "expected", "context"))
                scheme, fuzzy, aux = (settings[key] for key in ("scheme", "fuzzy", "aux"))
                autocorrect = settings.get("autocorrect", True)
                force = settings.get("force") or ""
                mode = settings.get("effective_dict", settings.get("dict"))
                snapshot = record["candidates"]
                if (record["version"] != 1 or not KEYS.fullmatch(keys) or not expected.strip()
                        or len(context) > 256 or not isinstance(aux, bool) or not isinstance(autocorrect, bool)
                        or scheme not in scheme_ids or force not in ("", "zh", "ja", "en")
                        or mode not in ("full", "fixtures", "none")
                        or not isinstance(snapshot, list) or not isinstance(fuzzy, list)
                        or not all(isinstance(pair, str) and re.fullmatch("[a-z]+-[a-z]+", pair)
                                   for pair in fuzzy)
                        or len(set(fuzzy)) != len(fuzzy)
                        or not all(isinstance(value, str) and "\0" not in value
                                   for value in (expected, context))):
                    raise ValueError("invalid feedback")
                case = Case("feedback", str(index), scheme, keys, expected,
                            feedback_language(expected, snapshot), fuzzy=",".join(sorted(fuzzy)),
                            aux=str(int(aux)), context=context, force=force, feedback_dict=mode,
                            source=f"feedback:{index}", snapshot=json.dumps(snapshot, ensure_ascii=False))
                # Audit in the original JSONL if an older record has unpaired surrogates.
                "\t".join(case.row()).encode("utf-8")
                rows.append((*case.row(), str(int(autocorrect))))
            except (AttributeError, KeyError, TypeError, ValueError, UnicodeError):
                invalid += 1
    return rows, invalid


def generate(home, include_feedback):
    build = home / "build"
    sets = home / "eval/sets"
    if include_feedback and sets.resolve().is_relative_to(ROOT):
        raise ValueError("feedback sets must be outside the repository")
    codes, kana_codes = pinyin_codes(), romaji_codes()
    zh_rows, ambiguous = corpus.selection_lexicon(home)
    with (home / "raw/TSCharacters.txt").open(encoding="utf-8") as stream:
        traditional_only, conversion = corpus.simplified_forms(stream)
    readings = corpus.lexicon(zh_rows, codes["quanpin"], ambiguous)
    stats = Counter(chinese_ambiguous_or_unsupported_terms=sum(value is None for value in readings.values()))
    flores, tatoeba, sentence_stats = corpus.sentences(home, readings, traditional_only, conversion)
    stats.update(sentence_stats)
    ja, mixed = japanese(build, codes, kana_codes, stats)
    english_lexicon = [word for word, _ in read_tsv(build / "en_words.tsv")]
    en, loans = english(english_lexicon), loanwords(build, kana_codes)
    for name, cases in (
        ("zh_words", list(chinese_words(
            (row for row in zh_rows if traditional_only.isdisjoint(row[0])), readings, codes,
        ))),
        ("zh_sentences_flores", [case for source, text, pinyin in flores for case in
                                 pinyin_cases("zh_sentences_flores", source, text, pinyin, codes, source)]),
        ("zh_sentences_tatoeba", [
            case for source, text, pinyin in tatoeba for case in
            pinyin_cases("zh_sentences_tatoeba", source.split("@")[0], text, pinyin, codes, source)
        ]),
        ("ja_words", ja), ("ja_mixed", mixed), ("en_words", en),
        ("loanwords", list(loanword_checks(loans, english_lexicon))),
    ):
        if not cases:
            raise ValueError(f"empty generated set: {name}")
        write_tsv(sets / f"{name}.tsv", HEADER, (case.row() for case in cases))
    write_tsv(sets / "hard.tsv", HEADER, hard_cases(
        read_tsv(DATA / "hard.tsv"), english(english_lexicon, include_single_letters=True),
        ja, readings, mixed, loans, codes,
    ))
    write_tsv(sets / "regression.tsv", HEADER, read_tsv(DATA / "regression.tsv"))
    if include_feedback:
        schemes = json.loads((ROOT / "data/shuangpin_schemes.json").read_text(encoding="utf-8"))
        feedback, skipped = feedback_cases(home / "feedback/feedback.jsonl",
                                          {"quanpin", *(row["id"] for row in schemes["schemes"])})
        write_tsv(sets / "feedback.tsv", FEEDBACK_HEADER, feedback)
        stats.update({"feedback_rows": len(feedback), "invalid_feedback_rows": skipped})
    write_json(sets / "generation.json", dict(sorted(stats.items())))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--include-feedback", action="store_true",
                        help="convert locally saved feedback into eval/sets/feedback.tsv")
    options = parser.parse_args()
    generate(cache_home(), options.include_feedback)


if __name__ == "__main__":
    main()
