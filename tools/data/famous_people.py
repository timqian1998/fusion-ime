"""Build public-person lexicons from a bulk Wikidata snapshot."""

import argparse
import json
import re
import unicodedata
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path

from tools.eval.encoding import hiragana, reading_syllables, romaji_codes, romaji_keys

from .chinese import HAN_CHAR, HAN_RUN, character_readings, parse_pinyin_data, toneless
from .fetch_famous_people import RAW, SOURCE, Snapshot, collect, collect_readings, declaration
from .ja_name_readings import KANA, component_index, matched_readings, name_spelling
from .japanese import opencc_pairs
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink

PEOPLE = ROOT / "data/famous_people.tsv"
HEADER = ("language", "name", "reading", "sitelinks", "qid", "reading_source")
LANGUAGES = ("zh", "ja", "en")
ZH_TAGS = ("zh-hans", "zh-cn", "zh")
ZH = "zh_lexicon_merged.tsv"
JA = "ja_lexicon.tsv"
JA_FREQ = "ja_word_freq.tsv"
EN = "en_famous_people.tsv"
POS = "名詞,固有名詞,人名,フルネーム+wikidata-famous-people"
PINYIN_ASSETS = ("mozillazg-kmandarin.txt", "mozillazg-phrase-pinyin.txt")
SURNAMES = {
    "尉迟": "yu chi", "万俟": "mo qi", "单": "shan", "曾": "zeng",
    "解": "xie", "仇": "qiu", "区": "ou", "查": "zha", "朴": "piao",
    "盖": "ge", "乐": "yue", "覃": "qin", "谌": "chen", "长": "chang",
}
# Common readings of polyphonic characters when used to transcribe foreign names.
TRANSCRIPTION = {"什": "shi", "勒": "le", "茜": "xi"}
FALLBACK_SOURCE = "name-parts+romaji:"
LATIN_FOLD = str.maketrans({"æ": "ae", "ð": "d", "đ": "d", "ħ": "h", "ı": "i",
                           "ł": "l", "ø": "o", "œ": "oe", "þ": "th"})


def english_keys(name):
    folded = unicodedata.normalize("NFKD", name.casefold()).translate(LATIN_FOLD)
    return re.sub("[^a-z]", "", folded)


def qa_kana(reading):
    return hiragana("".join(reading.split()).replace("・", ""))


def mandarin(name, chars, phrases):
    segments = name.split("·")
    letters = "".join(segments)
    if len(letters) < 2 or not HAN_RUN.fullmatch(letters):
        return None
    surname = ()
    if len(segments) == 1:
        surname = next((tuple(reading.split()) for prefix, reading in SURNAMES.items()
                        if letters.startswith(prefix) and len(letters) > len(prefix)), ())
    complete = phrases.get(letters, ())
    if len(complete) == 1 and (reading := next(iter(complete)))[:len(surname)] == surname:
        return reading, "phrase-pinyin-data"
    reading = list(surname)
    used_phrase = guessed_polyphone = False
    for part in (segments if not surname else [letters[len(surname):]]):
        while part:
            # Prefer the longest unambiguous phrase that starts at this position.
            for length in range(min(8, len(part)), 1, -1):
                matches = phrases.get(part[:length], ())
                if len(matches) == 1:
                    reading.extend(next(iter(matches)))
                    used_phrase = True
                    break
            else:
                alternatives = chars.get(part[0], ())
                if not alternatives:
                    return None
                transcription = TRANSCRIPTION.get(part[0]) if len(segments) > 1 else None
                reading.append(transcription if transcription in alternatives else alternatives[0])
                guessed_polyphone |= len(alternatives) > 1
                length = 1
            part = part[length:]
    source = "surname+kMandarin" if surname else "kMandarin"
    if used_phrase:
        source += "+phrase-pinyin-data"
    if guessed_polyphone:
        source += "+polyphone-default"
    return tuple(reading), source


def pinyin_tables(pinyin_raw):
    with (pinyin_raw / PINYIN_ASSETS[0]).open(encoding="utf-8") as stream:
        chars = {char: dict.fromkeys(readings) for char, readings in character_readings(stream).items()}
    phrases = defaultdict(set)
    with (pinyin_raw / PINYIN_ASSETS[1]).open(encoding="utf-8") as stream:
        for phrase, spelling in parse_pinyin_data(stream):
            reading = tuple(map(toneless, spelling.split()))
            if len(reading) == len(phrase) and all(reading):
                phrases[phrase].add(reading)
                for char, syllable in zip(phrase, reading, strict=True):
                    chars.setdefault(char, {}).setdefault(syllable, None)
    return {char: tuple(readings) for char, readings in chars.items()}, phrases


def value(row, key):
    return row.get(key, {}).get("value", "")


def facts(row):
    person = value(row, "person")
    return person.rsplit("/", 1)[-1], int(value(row, "count"))


def without_disambiguator(label):
    # Wikidata sometimes includes a page qualifier in an otherwise valid name.
    return re.sub(r"\s*[(（][^()（）]+[)）]$", "", label.strip())


def japanese_surface(label):
    return "".join(without_disambiguator(label).split())


def japanese_rows(direct, components):
    readings = defaultdict(set)
    for row in direct:
        qid, count = facts(row)
        readings[qid, count, japanese_surface(value(row, "label"))].add(
            (qa_kana(value(row, "kana")), "P1814"))
    for row in components:
        qid, count = facts(row)
        name = japanese_surface(value(row, "label"))
        key = qid, count, name
        if any(source == "P1814" for _, source in readings[key]):
            continue
        family, given = (name_spelling(value(row, field)) for field in ("family", "given"))
        family_kana, given_kana = (qa_kana(value(row, field))
                                  for field in ("familyKana", "givenKana"))
        if family and given and family + given == name_spelling(name) and family_kana and given_kana:
            readings[key].add((family_kana + given_kana, "P734/P735:P1814"))
    romaji = romaji_codes()
    for (qid, count, name), alternatives in readings.items():
        valid = [(kana, source) for kana, source in alternatives
                 if KANA.fullmatch(kana) and romaji_keys(kana, romaji)]
        if len(name) >= 2 and HAN_CHAR.search(name) and len(valid) == 1:
            kana, source = valid[0]
            yield "ja", name, kana, count, qid, source


def japanese_fallback_rows(labels, native, transcriptions, english, multilingual, components, excluded):
    primary = {}
    for row in labels:
        qid, _ = facts(row)
        priority = row["label"].get("xml:lang") == "ja"
        if qid not in primary or priority > primary[qid][0]:
            primary[qid] = priority, row

    japanese = defaultdict(dict)
    for row in [*(row for _, row in primary.values()), *native]:
        qid, count = facts(row)
        name = japanese_surface(value(row, "label"))
        compact = name_spelling(name)
        if HAN_CHAR.search(compact) and (qid, compact) not in excluded:
            japanese[qid].setdefault(compact, (count, name))

    names = defaultdict(set)
    for row in english:
        if (qid := facts(row)[0]) in japanese:
            names[qid].add(value(row, "label"))
    english_qids = set(names)
    for row in multilingual:
        if (qid := facts(row)[0]) in japanese and qid not in english_qids:
            names[qid].add(value(row, "label"))
    romanized = defaultdict(set)
    for row in transcriptions:
        qid, _ = facts(row)
        spelling = name_spelling(japanese_surface(value(row, "label")))
        romanized[qid, spelling].add(value(row, "roman"))

    for qid, spellings in japanese.items():
        for compact, (count, name) in spellings.items():
            matches = matched_readings(name, names[qid] | romanized[qid, compact], components)
            if len(matches) == 1:
                kana, sources = next(iter(matches.items()))
                yield "ja", name, kana, count, qid, FALLBACK_SOURCE + "+".join(sorted(sources))


def chinese_rows(labels, aliases, chars, phrases, simplified):
    choices = defaultdict(dict)
    counts = {}
    for row in labels:
        qid, count = facts(row)
        label = row["label"]
        choices[qid][label.get("xml:lang")] = label["value"]
        counts[qid] = count
    names = []
    for qid, variants in choices.items():
        for tag in ZH_TAGS:
            if tag in variants:
                name = variants[tag]
                names.append((qid, counts[qid], name))
                break
    for row in aliases:
        qid, count = facts(row)
        if qid in choices:
            names.append((qid, count, value(row, "alias")))
    for qid, count, name in names:
        name = unicodedata.normalize("NFKC", without_disambiguator(name)).translate(simplified)
        if result := mandarin(name, chars, phrases):
            syllables, source = result
            yield "zh", name, " ".join(syllables), count, qid, source


def english_rows(labels, multilingual, aliases, families):
    full_names = {facts(row)[0]: value(row, "label") for row in labels}
    multilingual = [row for row in multilingual if facts(row)[0] not in full_names]
    full_names.update((facts(row)[0], value(row, "label")) for row in multilingual)
    sources = ((labels, "label", "label"), (multilingual, "label:mul", "label"),
               (aliases, "altLabel:surname", "family"), (families, "P734", "family"))
    for rows, kind, field in sources:
        for row in rows:
            qid, count = facts(row)
            name = value(row, field).strip()
            if field == "family" and not full_names.get(qid, "").endswith(" " + name):
                continue
            if any(not (char in " .-'’" or
                        unicodedata.name(char, "").startswith("LATIN ")) for char in name):
                continue
            if len(keys := english_keys(name)) >= 2:
                yield "en", name, keys, count, qid, kind


def deduplicate(rows):
    winners = {}
    for row in rows:
        identity = row[:3]
        qid = row[4]
        priority = (-row[3], int(qid[1:]), row[5])
        if identity not in winners or priority < winners[identity][0]:
            winners[identity] = priority, row
    return [winners[key][1] for key in sorted(winners)]


def audit_rows(rows, language, seed="6602"):
    """Reproducible uniform sample using a fixed seed and stable row identities."""
    def order(row):
        return sha256("\t".join((seed, *map(str, row[:3]), row[4])).encode()).digest()

    return sorted(sorted((row for row in rows if row[0] == language), key=order)[:200])


def extract(raw, target, stats, thresholds, trial_dir=None, sudachi=None):
    source = declaration()
    batches = defaultdict(list)
    snapshot = Snapshot(raw / RAW, source["url"], offline=True,
                        previous_endpoints=source.get("previous_endpoints", ()))
    sources = {}
    for batch, result in collect(snapshot, source):
        rows = result["rows"]
        batches[batch.rsplit("-", 1)[0]].extend(rows)
        sources[batch] = {"date": result["date"], "endpoint": result["endpoint"], "rows": len(rows)}
    chars, phrases = pinyin_tables(raw)
    mapping = {}
    with (raw / "TSCharacters.txt").open(encoding="utf-8") as stream:
        for traditional, simplified in opencc_pairs(stream):
            mapping.setdefault(traditional, simplified)
    japanese_primary = {facts(row)[0] for row in batches["ja"]}
    japanese_direct = [
        *batches["ja"], *(row for row in batches["ja-mul"] if facts(row)[0] not in japanese_primary)
    ]
    japanese = list(japanese_rows(japanese_direct, batches["ja-components"]))
    supplemental, reading_batches = defaultdict(list), {}
    for batch, result in collect_readings(raw, source, offline=True):
        supplemental[batch] = result["rows"]
        reading_batches[batch] = {
            "date": result["date"], "endpoint": result["endpoint"], "rows": len(result["rows"]),
        }
    wikidata_parts = (
        (role, without_disambiguator(value(row, "label")), value(row, "kana"), value(row, "roman"))
        for role in ("family", "given") for kind in ("kana", "romaji")
        for row in supplemental[f"ja-{role}-{kind}"]
    )
    components = component_index(read_tsv(sudachi or raw.parent / "build" / JA), wikidata_parts)
    fallback = japanese_fallback_rows(
        supplemental["ja-fallback-label"], supplemental["ja-fallback-native"], supplemental["ja-fallback-romaji"],
        batches["en"], batches["en-mul"], components,
        ({(row[4], name_spelling(row[1])) for row in japanese}
         | {(facts(row)[0], name_spelling(japanese_surface(value(row, "label"))))
            for row in japanese_direct}),
    )
    # For existing homographs, keep the original dictionary row and provenance.
    existing_keys = {row[:3] for row in japanese}
    rows = deduplicate([
        *chinese_rows(batches["zh"], batches["zh-alias"], chars, phrases, str.maketrans(mapping)),
        *japanese, *(row for row in fallback if row[:3] not in existing_keys),
        *english_rows(batches["en"], batches["en-mul"], batches["en-family"], batches["en-family-claim"]),
    ])
    minimum = dict(zip(LANGUAGES, thresholds, strict=True))
    selected = [row for row in rows if row[3] >= minimum[row[0]]]
    write_tsv(target, HEADER, selected)
    trials = (5, 10, 20, 40)
    fallback_rows = [row for row in selected if row[5].startswith(FALLBACK_SOURCE)]
    if trial_dir:
        for threshold in trials:
            write_tsv(trial_dir / f"people-{threshold}.tsv", HEADER,
                      (row for row in rows if row[3] >= threshold))
    write_json(stats, {
        "batches": sources,
        "reading_batches": reading_batches,
        "fallback_people": {
            threshold: len({row[4] for row in fallback_rows if row[3] >= threshold})
            for threshold in trials
        },
        "thresholds": minimum,
        "entries": dict(Counter(row[0] for row in selected)),
        "people": dict(Counter(language for language, _ in {(row[0], row[4]) for row in selected})),
        "default_polyphones": sum(row[0] == "zh" and "polyphone-default" in row[5] for row in selected),
        "trial_entries": {
            threshold: dict(Counter(row[0] for row in rows if row[3] >= threshold))
            for threshold in trials
        },
        "trial_people": {
            threshold: dict(Counter(language for language, _ in
                                    {(row[0], row[4]) for row in rows if row[3] >= threshold}))
            for threshold in trials
        },
    })


def stage_chinese(base, people):
    names = {}
    for _, name, reading, count, _, _ in people:
        key = name, reading_syllables(reading)
        names[key] = max(int(count), names.get(key, 0))

    rows = []
    existing = {}
    homophones = defaultdict(dict)
    for row in base:
        word, reading, frequency, source = row
        if source == SOURCE:
            continue
        syllables = reading_syllables(reading)
        key = word, syllables
        weight = float(frequency)
        same_reading = homophones[syllables]
        same_reading[word] = max(weight, same_reading.get(word, 0))
        if key in names:
            if key in existing:
                index = existing[key]
                if weight > float(rows[index][2]):
                    rows[index] = row
                continue
            existing[key] = len(rows)
        rows.append(row)

    for (name, syllables), count in names.items():
        if (index := existing.get((name, syllables))) is not None:
            word, reading, frequency, source = rows[index]
            # The base row also serves phrase decoding and prefix lookups.
            # Any boost for an existing name belongs to its whole-input rank.
            tagged = "+".join(dict.fromkeys([*source.split("+"), SOURCE]))
            rows[index] = (word, reading, frequency, tagged)
        else:
            # Keep increasing past 200 sitelinks, with a smaller slope.
            weight = (50 + min(count, 200) * 5 + max(0, count - 200)) * 1e-6
            ordinary = homophones.get(syllables, {})
            if ordinary:
                # Approach the 80% ceiling with increasing sitelink counts
                # so even names limited by the same ceiling keep their order.
                cap = max(ordinary.values()) * 0.8 * (0.9 + 0.1 * count / (count + 20))
                weight = min(weight, cap)
            rows.append((name, " ".join(syllables), f"{weight:.12g}", SOURCE))
    return rows


def stage_japanese(lexicon, frequency, people):
    seen = {(row[0], row[1]) for row in lexicon}
    ordinary_cost = {}
    for row in frequency:
        if row[6] == POS:
            continue
        reading, cost = row[1], int(row[5])
        ordinary_cost[reading] = min(ordinary_cost.get(reading, cost), cost)
    for _, name, reading, count, _, _ in people:
        if (name, reading) in seen:
            continue
        cost = 128 - min(int(count), 200)
        rank = max(cost, ordinary_cost.get(reading, cost - 1) + 1)
        lexicon.append((name, reading, POS, "*", "*", name, str(cost)))
        frequency.append((name, reading, name, "0", "0", str(rank), POS, "*", "*", str(cost)))


def source_meta(source, count, original=None):
    meta = dict(original or {"bundle_ok": True, "source_ids": [], "license": {}})
    if meta["bundle_ok"] is not True:
        raise ValueError("Famous names require a bundleable base lexicon")
    meta["source_ids"] = list(dict.fromkeys([*meta["source_ids"], SOURCE]))
    meta["license"] = {**meta["license"], SOURCE: source["license"]}
    meta["entry_count"] = count
    return meta


def stage(source, destination, names=PEOPLE, fallback_only=False):
    build = destination / "build"
    if build.resolve() == source.resolve() or build.resolve().is_relative_to(ROOT):
        raise ValueError("The staging directory must be outside the source and repository")
    groups = defaultdict(list)
    for row in read_tsv(names):
        groups[row[0]].append(row)
    manifest = json.loads((ROOT / "data/sources.json").read_text(encoding="utf-8"))
    declaration = next(item for item in manifest if item["id"] == SOURCE)
    ja, freq = (list(read_tsv(source / file)) for file in (JA, JA_FREQ))
    people = groups["ja"]
    if fallback_only:
        base = json.loads((source / JA).with_suffix(".meta.json").read_text("utf-8"))
        if SOURCE not in base["source_ids"] or not (source / EN).is_file():
            raise ValueError("--fallback-only requires a base already staged with famous names")
        people = [row for row in people if row[5].startswith(FALLBACK_SOURCE)]
    stage_japanese(ja, freq, people)
    outputs = {JA: ja, JA_FREQ: freq}
    if not fallback_only:
        outputs[ZH] = stage_chinese(list(read_tsv(source / ZH)), groups["zh"])
        outputs[EN] = [(reading, name, count) for _, name, reading, count, _, _ in groups["en"]]
    for filename, rows in outputs.items():
        original = None
        if filename == EN:
            header = ("keys", "name", "sitelinks")
        else:
            with (source / filename).open(encoding="utf-8") as stream:
                header = stream.readline().rstrip().split("\t")
            original = json.loads((source / filename).with_suffix(".meta.json").read_text("utf-8"))
        count = write_tsv(build / filename, header, rows)
        write_json((build / filename).with_suffix(".meta.json"), source_meta(declaration, count, original))
    for path in sorted(source.glob("*.tsv")):
        metadata = path.with_suffix(".meta.json")
        if path.name not in outputs and metadata.is_file():
            hardlink(path, build / path.name)
            hardlink(metadata, build / metadata.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    extract_args = commands.add_parser("extract")
    extract_args.add_argument("stats", type=Path)
    stage_args = commands.add_parser("stage")
    stage_args.add_argument("source", type=Path, help="Base build directory")
    stage_args.add_argument("destination", type=Path, help="Isolated FUSION_IME_HOME")
    stage_args.add_argument("--names", type=Path, default=PEOPLE)
    stage_args.add_argument("--fallback-only", action="store_true",
                            help="Add recovered Japanese names to an already staged T66b build")
    extract_args.add_argument("--output", type=Path, default=PEOPLE)
    extract_args.add_argument("--thresholds", nargs=3, type=int, metavar=("ZH", "JA", "EN"))
    extract_args.add_argument("--trial-dir", type=Path, help="Write dictionaries for each trial threshold")
    extract_args.add_argument("--audit", type=Path, help="Write the fixed-seed pronunciation sample")
    extract_args.add_argument("--fallback-audit", type=Path, help="Sample only recovered Japanese readings")
    extract_args.add_argument("--sudachi-lexicon", type=Path, help="Override the cached Sudachi lexicon TSV")
    args = parser.parse_args()
    if args.command == "extract":
        raw = cache_home() / "raw"
        thresholds = args.thresholds or [declaration()["thresholds"][lang] for lang in LANGUAGES]
        extract(raw, args.output, args.stats, thresholds, args.trial_dir, args.sudachi_lexicon)
        if args.audit or args.fallback_audit:
            names = list(read_tsv(args.output))
            header = (*HEADER, "verified_reading", "evidence", "status")
        if args.audit:
            sample = [row for lang in ("zh", "ja") for row in audit_rows(names, lang)]
            write_tsv(args.audit, header, ((*row, "", "", "") for row in sample))
        if args.fallback_audit:
            sample = audit_rows((row for row in names if row[5].startswith(FALLBACK_SOURCE)), "ja", "6603")
            write_tsv(args.fallback_audit, header, ((*row, "", "", "") for row in sample))
    else:
        stage(args.source.resolve(), args.destination.resolve(), args.names, args.fallback_only)
