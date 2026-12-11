"""Stage Chinese lexical coverage and conservative homophone calibration."""

import argparse
import gzip
import json
import zipfile
from collections import Counter, defaultdict
from functools import cache
from math import exp, log
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables, romaji_codes

from .build_all import CHARACTERS, JIEBA, PHRASES, TS_CHARACTERS, UNIHAN, ZH_HEADER
from .chinese import HAN_RUN, character_readings, fit_zh_frequency, parse_pinyin_data
from .famous_people import SOURCE as PERSON_SOURCE
from .japanese import mandarin_index, unihan_properties
from .storage import ROOT, Asset, Sources, cache_home, read_tsv, write_json, write_tsv
from .verify_common_words import PROBE_COUNT, common_readings
from .verify_zh_internet import EVAL_HEADER, hardlink, run
from .zh_modern import HAN_NUMERALS, simplify_characters

LEXICON = "zh_lexicon_merged.tsv"
GOOGLE = Asset("googlebooks-chi-sim-unigrams", "googlebooks-chi-sim-20200217-1gram.gz")
EDITORIAL = "fusion-ime-zh-common-words"
EDITORIAL_PATH = ROOT / "data/zh_common_words.tsv"
# A row annotation consumed by build-dict. It is separate from source IDs.
WHOLE_INPUT_ONLY = ";whole-input-only"
FIRST_YEAR = 1990
LAST_YEAR = 2019
WEAK_WEIGHT_CEILING = 6e-7
SPARSE_WEIGHT_CEILING = 2e-7
SPARSE_GRAMMATICAL_CEILING = 8e-8
SPARSE_EXTENSION_CEILING = 1e-9
WEAK_HOMOPHONE_RATIO = 0.25


def short_word(word):
    return len(word) <= 4 and lexical_form(word)


def lexical_form(word):
    return len(word) >= 2 and HAN_RUN.fullmatch(word) is not None and not HAN_NUMERALS.issuperset(word)


def jieba_words(lines, *, include_long=False):
    return {word: (int(count), pos) for word, count, pos in map(str.split, filter(str.strip, lines))
            if (include_long or len(word) <= 4) and lexical_form(word) and int(count) > 0}


def is_lexical_pos(pos):
    # nr and its subtypes are personal names. Keep ns (places) and nt
    # (organizations) out of automatic additions as well.
    return not pos.startswith(("nr", "ns", "nt")) and pos not in ("x", "m", "q", "zg", "eng")


def valid_reading(word, reading, inventory):
    return len(reading) == len(word) and inventory.issuperset(reading)


def phrase_readings(lines, inventory):
    readings = defaultdict(set)
    for word, raw in parse_pinyin_data(lines):
        if short_word(word) and valid_reading(word, reading := reading_syllables(raw), inventory):
            readings[word].add(reading)
    return readings


def google_counts(lines, words):
    """Keep untagged tokens only. Counts over volumes measure dispersion, not unique books."""
    for line in lines:
        word, _, years = line.rstrip("\n").partition("\t")
        if word not in words:
            continue
        matches = volumes = 0
        for item in years.split("\t"):
            year, count, volume_count = map(int, item.split(","))
            if FIRST_YEAR <= year <= LAST_YEAR:
                matches += count
                volumes += volume_count
        if matches:
            yield word, (matches, volumes)


def lexical_inputs(sources, *, include_long=False):
    inventory = set.intersection(*(set(codes) for codes in pinyin_codes().values()))
    with sources.get(JIEBA).open(encoding="utf-8") as stream:
        jieba = jieba_words(stream, include_long=include_long)
    with sources.get(PHRASES).open(encoding="utf-8") as stream:
        phrases = phrase_readings(stream, inventory)
    with sources.get(CHARACTERS).open(encoding="utf-8") as stream:
        chars = character_readings(stream)
    return inventory, jieba, phrases, chars


def all_character_readings(sources):
    with zipfile.ZipFile(sources.get(UNIHAN)) as archive, archive.open("Unihan_Readings.txt") as stream:
        readings, _ = mandarin_index(unihan_properties(line.decode("utf-8") for line in stream))
    return readings


def read_editorial(path, inventory):
    result = {}
    for word, raw, action, reason in read_tsv(path):
        reading = reading_syllables(raw)
        if (not short_word(word) or not valid_reading(word, reading, inventory) or not reason.strip()
                or action not in ("add", "surface", "reinforce", "alias", "prefer") or (word, reading) in result):
            raise ValueError(f"Invalid or duplicate common-word review: {word} {raw}")
        result[word, reading] = action
    return result


def character_bonuses(path):
    # Read only the legacy character-pair counts already used for exact 2-character
    # matches. They are never rewritten by this stage.
    return {left + right: 1 + int(count) for left, right, count in read_tsv(path)
            if len(left) == len(right) == 1}


def direct_weight(row, bonuses):
    word, _, frequency, source = row
    return float(frequency) * (1 if source == PERSON_SOURCE else bonuses.get(word, 1))


def spelling_guard(codes, english):
    morae = set(romaji_codes().values())

    @cache
    def kana(keys):
        return keys == "" or any(keys[:length] in morae and kana(keys[length:])
                                for length in range(1, min(len(keys), 4) + 1))

    @cache
    def overlaps(reading):
        keys = [tuple(mapping[syl] for syl in reading) for mapping in codes.values()]
        return (any("".join(parts) in english for parts in keys)
                or len(reading) == 2 and any(kana(parts[-1]) for parts in keys))

    return overlaps


def foreign_page_readings(cli, dictionary, output, readings, codes):
    """Keep an established foreign candidate's space on the first page."""
    blocked = set()
    source_types = {"ja": {"Dictionary", "MixedReading", "PinyinOnly", "Loanword"},
                    "en": {"Dictionary", "Loanword"}}
    for scheme in SCHEMES:
        pending = sorted(readings - blocked)
        if not pending:
            break
        # The sentinel cannot match: the eval failure record includes the candidates.
        path = output / f"{scheme}.tsv"
        write_tsv(path, EVAL_HEADER, (
            ("t72_language_overlap", str(index), scheme, pinyin_keys(reading, scheme, codes),
             "<T72 probe>", "", "top1", "ranked", "", "0", "", "", "", "T72", "")
            for index, reading in enumerate(pending)
        ))
        log = run(cli, output, "eval", "--set", path, "--scheme", scheme,
                  "--dict", "full", "--dict-dir", dictionary)
        record = Path(log.strip().splitlines()[-1].removeprefix("Run directory: ")) / "run.json"
        failures = json.loads(record.read_text(encoding="utf-8"))["failures"]
        if {int(failure["id"]) for failure in failures} != set(range(len(pending))):
            raise ValueError("The language overlap probe did not return every requested reading")
        blocked.update(pending[int(case["id"])] for case in failures if any(
            candidate["source"] in source_types.get(candidate["language"], ())
            for candidate in case["candidates"]
        ))
    return blocked


def calibrate(base, inventory, jieba, phrases, chars, all_chars, books, reviewed, conversion, anchors, bonuses,
              possible_overlap, confirm_overlap):
    grouped = defaultdict(list)
    for index, row in enumerate(base):
        word, raw, _, _ = row
        if lexical_form(word) and valid_reading(word, reading := reading_syllables(raw), inventory):
            grouped[reading].append(index)
    established = {(word, reading_syllables(raw)) for word, raw, _, _ in base}
    established_words = {word for word, _ in established}
    aosp = Counter()
    for word, _, frequency, source in base:
        if short_word(word) and source.split("+")[0] == "aosp-pinyinime":
            aosp[word] += float(frequency)
    dispersed = {word: count for word, (count, volumes) in books.items() if volumes >= 20}
    book_fit = fit_zh_frequency(aosp, dispersed)
    jieba_fit = fit_zh_frequency(aosp, {word: count for word, (count, _) in jieba.items()})

    def fitted(fit, count):
        return exp(fit["intercept"] + fit["slope"] * log(count))

    stats = Counter()
    proposed = {}
    for word in jieba:
        count, pos = jieba[word]
        volumes = books.get(word, (0, 0))[1]
        if not is_lexical_pos(pos) or word.translate(conversion) != word:
            continue
        single_reading = all(len(all_chars.get(ch, ())) == 1 for ch in word)
        if word in established_words and not single_reading:
            continue
        readings = phrases.get(word)
        if single_reading:
            reading = tuple(next(iter(all_chars[ch])) for ch in word)
            if not valid_reading(word, reading, inventory):
                continue
            readings = {reading}
        elif len(word) > 4 or (count < 3 and volumes < 20):
            continue
        elif not readings:
            # Retain T72's short lexical fallback when the default spelling
            # is attested, without treating a main reading as the only reading.
            short_lexical = len(word) <= 3 and pos in ("a", "n", "v", "vn")
            if count < 8 and volumes < 5 and not short_lexical:
                continue
            reading = tuple(chars.get(ch, ("",))[0] for ch in word)
            if not valid_reading(word, reading, inventory) or not all(
                syllable in all_chars.get(ch, ()) for ch, syllable in zip(word, reading, strict=True)
            ):
                continue
            readings = {reading}
        estimate = fitted(jieba_fit, count)
        if word in dispersed:
            estimate = (estimate * fitted(book_fit, dispersed[word])) ** 0.5
        for reading in readings:
            if (word, reading) in established:
                continue
            explicit = reading in phrases.get(word, ())
            pinyin_source = (PHRASES.source_id if explicit else
                             UNIHAN.source_id if single_reading else CHARACTERS.source_id)
            weak = not explicit or count < 100 or volumes < 20
            proposed[word, reading] = (estimate / len(readings), f"{JIEBA.source_id}+{pinyin_source}",
                                       weak, single_reading)

    # Reviewed rows are independent spellings whose provenance is recorded in
    # the editorial input. They can also protect an ordinary word from a name.
    for key, action in reviewed.items():
        if action == "add":
            word, _ = key
            estimate = fitted(jieba_fit, jieba.get(word, (20, ""))[0])
            if word in dispersed:
                estimate = (estimate * fitted(book_fit, dispersed[word])) ** 0.5
            proposed[key] = estimate, EDITORIAL, False, False

    result = list(base)
    leaders, breadth = {}, {}
    for reading, peers in grouped.items():
        ordinary = [i for i in peers if base[i][3] != PERSON_SOURCE]
        if ordinary:
            leaders[reading] = max(ordinary, key=lambda i: direct_weight(base[i], bonuses))
            breadth[reading] = len({base[i][0] for i in ordinary})
    ambiguous = {reading for (_, reading), (_, source, _, _) in proposed.items()
                 if source != EDITORIAL and breadth.get(reading, 0) < 3 and possible_overlap(reading)}
    blocked = confirm_overlap(ambiguous)
    for (word, reading), (estimate, source, weak, single_reading) in sorted(proposed.items()):
        peers = grouped[reading]
        if (word, reading) in established:
            continue
        if source != EDITORIAL:
            if reading in blocked:
                stats["deferred_ambiguous_rows"] += 1
                if single_reading:
                    stats["deferred_single_reading_rows"] += 1
                continue
            if weak:
                count, pos = jieba[word]
                volumes = books.get(word, (0, 0))[1]
                ceiling = WEAK_WEIGHT_CEILING if count >= 20 and volumes >= 200 else SPARSE_WEIGHT_CEILING
                if ceiling == SPARSE_WEIGHT_CEILING:
                    # Weak directional and grammatical terms often collide
                    # with an established cut through the same syllables.
                    if pos in ("f", "d", "r", "p", "c", "u"):
                        ceiling = SPARSE_GRAMMATICAL_CEILING
                    if any((word[:end], reading[:end]) in established for end in range(2, len(word))):
                        ceiling = SPARSE_EXTENSION_CEILING
                estimate = min(estimate, ceiling)
                if reading in leaders:
                    incumbent = base[leaders[reading]]
                    ceiling = min(float(incumbent[2]), direct_weight(incumbent, bonuses) / bonuses.get(word, 1))
                    estimate = min(estimate, WEAK_HOMOPHONE_RATIO * ceiling)
                stats["conservative_added_rows"] += 1
                # Only character-derived spellings with weak evidence in both
                # corpora are restricted. Reviewed and attested phrases keep
                # their ordinary entry even if their fitted weight is small.
                if reading not in phrases.get(word, ()) and count < 20 and volumes < 20:
                    source += WHOLE_INPUT_ONLY
                    stats["whole_input_only_rows"] += 1
            if reading in leaders and (possible_overlap(reading) or anchors.get(reading) == base[leaders[reading]][0]):
                ceiling = direct_weight(base[leaders[reading]], bonuses) * 0.55
                estimate = min(estimate, ceiling / bonuses.get(word, 1))
        peers.append(len(result))
        result.append((word, " ".join(reading), f"{estimate:.12g}", source))
        stats["added_rows"] += 1
        if single_reading:
            stats["single_reading_added_rows"] += 1

    # Use relative evidence on the same reading. Absolute fitted corpus
    # weights often underestimate colloquial AOSP words across an entire group.
    # Compare with the effective two-character prior, which includes the
    # engine's existing internal pair count.
    for reading, leader in leaders.items():
        if len(reading) > 4:
            continue
        word, _, _, _ = base[leader]
        strength = direct_weight(base[leader], bonuses)
        supported = []
        for index in grouped[reading]:
            challenger, _, _, source = result[index]
            if (index == leader or index >= len(base) or PERSON_SOURCE in source.split("+")
                    or challenger not in dispersed or challenger not in jieba
                    or jieba[challenger][0] < 100):
                continue
            if word not in dispersed and word not in jieba and anchors.get(reading) == challenger:
                # Both sources attest the base lexicon's word, but neither
                # recognizes the current homophone as an independent token.
                supported.append((1.0, index, 5))
                continue
            if word not in dispersed or word not in jieba:
                continue
            written = dispersed[challenger] / dispersed[word]
            lexical = jieba[challenger][0] / jieba[word][0]
            combined = (written * lexical) ** 0.5
            preferred = reviewed.get((challenger, reading)) == "prefer"
            if (anchors.get(reading) != word and min(written, lexical) >= 3 and combined >= 6
                    or preferred and written >= 20 and lexical >= 1.25):
                supported.append((combined, index, 3))
        if supported:
            _, index, max_factor = max(supported)
            challenger, raw, weight, source = result[index]
            prior = float(weight)
            target = strength * 1.001 / bonuses.get(challenger, 1)
            adjusted = min(prior * max_factor, target)
            if adjusted > prior:
                result[index] = challenger, raw, f"{adjusted:.12g}", source
                stats["adjusted_rows"] += 1

    aliases = set()
    for (word, reading), action in reviewed.items():
        peers = grouped[reading]
        if action == "alias":
            aliases.add((word, " ".join(reading)))
            continue
        ordinary = [i for i in peers if result[i][0] == word]
        if not ordinary or action == "prefer":
            continue
        if action == "reinforce":
            if word not in dispersed or jieba.get(word, (0, ""))[0] < 100:
                raise ValueError(f"Missing corpus support for {word}")
            for i in ordinary:
                _, raw, frequency, source = result[i]
                result[i] = word, raw, f"{float(frequency) * 2:.12g}", source
                stats["adjusted_rows"] += 1
            continue
        if action in ("surface", "add"):
            # Keep reviewed terms within reach in a crowded group without
            # replacing its established first candidate.
            weights = sorted((direct_weight(result[i], bonuses) for i in peers
                              if result[i][0] != word and result[i][3] != PERSON_SOURCE), reverse=True)
            if weights:
                threshold = weights[min(2, len(weights) - 1)] * 1.01 / bonuses.get(word, 1)
                for i in ordinary:
                    _, raw, frequency, source = result[i]
                    if float(frequency) < threshold:
                        result[i] = word, raw, f"{threshold:.12g}", source
                        stats["adjusted_rows"] += 1
        floor = max(float(result[i][2]) for i in ordinary)
        for i in peers:
            name, raw, frequency, source = result[i]
            if source == PERSON_SOURCE and float(frequency) > floor * 0.5:
                result[i] = name, raw, f"{floor * 0.5:.12g}", source
                stats["capped_name_rows"] += 1
    filtered = [row for row in result if row[:2] not in aliases or row[3] != PERSON_SOURCE]
    stats["removed_standalone_aliases"] = len(result) - len(filtered)
    return filtered, {"google_books_fit": book_fit, "jieba_fit": jieba_fit,
                    "google_books_words": len(dispersed), **stats}


def stage(source, destination, sources, cli, dictionary):
    source, destination = source.resolve(), destination.resolve()
    home = cache_home()
    if (destination == home or destination.is_relative_to(home / "dict")
            or destination.is_relative_to(home / "rebuild-t72")
            or destination.is_relative_to(home / "rebuild-t72b") or destination == source
            or destination.is_relative_to(ROOT) or source.is_relative_to(destination)):
        raise ValueError("Use a separate cache directory for the staged build")
    inventory, jieba, phrases, chars = lexical_inputs(sources, include_long=True)
    baseline = list(map(tuple, read_tsv(source / LEXICON)))
    with sources.get(TS_CHARACTERS).open(encoding="utf-8") as stream:
        conversion = simplify_characters(stream)
    codes = pinyin_codes()
    anchors = {reading: word for word, reading in common_readings(
        read_tsv(source / "zh_lexicon.tsv"), codes, count=PROBE_COUNT
    )}
    words = jieba.keys() | phrases.keys() | {row[0] for row in baseline if short_word(row[0])}
    with gzip.open(sources.get(GOOGLE), "rt", encoding="utf-8") as stream:
        books = dict(google_counts(stream, words))
    english = {row[0] for row in read_tsv(source / "en_words.tsv")}

    def confirm_overlap(readings):
        return foreign_page_readings(cli, dictionary, destination / "language-overlap", readings, codes)

    rows, details = calibrate(baseline, inventory, jieba, phrases, chars, all_character_readings(sources), books,
                              read_editorial(EDITORIAL_PATH, inventory), conversion, anchors,
                              character_bonuses(source / "zh_bigram.tsv"), spelling_guard(codes, english),
                              confirm_overlap)
    build = destination / "build"
    meta_name = Path(LEXICON).with_suffix(".meta.json").name
    for path in source.iterdir():
        if path.is_file() and path.name not in (LEXICON, meta_name):
            hardlink(path, build / path.name)
    count = write_tsv(build / LEXICON, ZH_HEADER, rows)
    meta = json.loads((source / meta_name).read_text(encoding="utf-8"))
    for source_id in (GOOGLE.source_id, EDITORIAL, JIEBA.source_id, CHARACTERS.source_id, UNIHAN.source_id,
                      PHRASES.source_id, TS_CHARACTERS.source_id):
        if source_id not in meta["source_ids"]:
            meta["source_ids"].append(source_id)
        meta["license"][source_id] = sources.manifest[source_id]["license"]
    write_json(build / meta_name, {**meta, "entry_count": count, "common_word_calibration": details})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="baseline build/ paired with the before dictionary")
    parser.add_argument("destination", type=Path, help="isolated cache root")
    parser.add_argument("--cli", type=Path, required=True, help="Release fusion-cli")
    parser.add_argument("--dict-dir", type=Path, help="baseline dictionaries, defaults to the sibling dict/")
    args = parser.parse_args()
    dictionary = args.dict_dir or args.source.parent / "dict"
    stage(args.source, args.destination, Sources(cache_home()), args.cli.resolve(), dictionary.resolve())


if __name__ == "__main__":
    main()
