"""Count corrections above complete Chinese words and Chinese above exact English words."""

import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .storage import cache_home, read_tsv, write_tsv
from .verify_common_words import common_readings
from .verify_verb_objects import CASES, load_cases
from .verify_zh_internet import EVAL_HEADER, run
from .zh_common_frequency import LEXICON, WHOLE_INPUT_ONLY


def chinese_inputs(home, coverage, scheme, codes):
    readings = common_readings(read_tsv(home / "build/zh_lexicon.tsv"), codes)
    for word, reading in readings:
        yield pinyin_keys(reading, scheme, codes), word, "t66d"
    for group, _, _, keys, word, *_ in read_tsv(coverage / f"{scheme}-probes.tsv"):
        yield keys, word, group
    for _, verb, noun, reading in load_cases(CASES, codes):
        yield pinyin_keys(reading, scheme, codes), verb + noun, "verb_object"
    reading = ("e", "hai", "e", "zhou")
    keys = "ehai'ezhou" if scheme == "quanpin" else pinyin_keys(reading, scheme, codes)
    yield keys, "俄亥俄州", "reported"


def english_inputs(home, count):
    for _, _, _, keys, word, *_ in read_tsv(home / "eval/sets/en_words.tsv"):
        if keys == word.lower():
            yield keys, word, "t09_en_words"
    common = sorted((-int(freq), word) for word, freq in read_tsv(home / "build/en_words.tsv")
                    if len(word) >= 3 and word.isascii() and word.isalpha())
    for _, word in common[:count]:
        yield word.lower(), word, "common_english"
    yield "longer", "longer", "reported"


def exact_chinese(lexicon, keys, scheme, codes):
    words = defaultdict(set)
    code = codes[scheme]
    for word, raw, _, source in read_tsv(lexicon):
        if source.endswith(WHOLE_INPUT_ONLY) or source == "wikidata-famous-people":
            continue
        reading = reading_syllables(raw)
        if reading and all(syllable in code for syllable in reading):
            encoded = pinyin_keys(reading, scheme, codes).replace("'", "")
            if encoded in keys:
                words[encoded].add((word, " ".join(reading)))
    return words


def replay(cli, dictionary, output, scheme, name, inputs):
    output.mkdir(parents=True, exist_ok=True)
    path = output / f"{scheme}-{name}.tsv"
    # Force every result into the failure list to inspect the actual merged page.
    rows = [(name, str(i), scheme, keys, "#probe#", "zh" if name == "correction" else "en",
             "top1", "ranked", "", "0", "", "", "", "t74", "")
            for i, keys in enumerate(inputs)]
    write_tsv(path, EVAL_HEADER, rows)
    log = run(cli, output, "eval", "--set", path, "--scheme", scheme, "--dict", "full",
              "--dict-dir", dictionary)
    folder = Path(log.strip().splitlines()[-1].removeprefix("Run directory: "))
    record = json.loads((folder / "run.json").read_text(encoding="utf-8"))
    by_id = {row["id"]: row["candidates"] for row in record["failures"]}
    return {keys: by_id[str(i)] for i, keys in enumerate(inputs)}


def probe(cli, dictionary, lexicon, output, home, coverage, count, mode):
    codes = pinyin_codes()
    details = []
    for scheme in SCHEMES:
        records = (chinese_inputs(home, coverage, scheme, codes) if mode == "correction"
                   else english_inputs(home, count))
        groups = defaultdict(set)
        for keys, word, group in records:
            groups[keys].add((word, group))
        if mode == "correction":
            exact = exact_chinese(lexicon, {keys.replace("'", "") for keys in groups}, scheme, codes)
        pages = replay(cli, dictionary, output, scheme, mode, groups)
        tallies = Counter()
        for keys, page in pages.items():
            if not page:
                continue
            first = page[0]
            if mode == "correction":
                literal_words = exact[keys.replace("'", "")]
                # A literal candidate must cover the keys with its own reading.
                literals = [hit for hit in page if hit["source"] == "Dictionary"
                            and (hit["text"], hit["reading"]) in literal_words]
                # Also cover the card's reported literal reading when the old
                # pack can produce it only through sentence composition.
                reported = {word for word, group in groups[keys] if group == "reported"}
                literals.extend(hit for hit in page if hit["source"] == "Dictionary"
                                and hit["text"] in reported and hit not in literals)
                mismatch = bool(literals) and first["source"] == "Autocorrect"
            else:
                literals = [hit for hit in page if hit["source"] == "Dictionary"
                            and hit["language"] == "en"
                            and hit["text"].lower() == keys]
                if not literals and len(keys) >= 3:
                    # These keys come from the English dictionary. A page full
                    # of other candidates can hide the recognized whole word.
                    literals = [{"text": sorted(groups[keys])[0][0]}]
                mismatch = bool(literals) and first["language"] == "zh"
            if mismatch:
                tallies.update(group for group in {group for _, group in groups[keys]})
                details.append((scheme, keys, ",".join(sorted({g for _, g in groups[keys]})),
                                first["text"], first["source"], first["reading"],
                                " / ".join(sorted({hit["text"] for hit in literals}))))
        print(f"{mode} {scheme}: {len(groups)} inputs, "
              f"{sum(row[0] == scheme for row in details)} violations {dict(sorted(tallies.items()))}",
              flush=True)
    write_tsv(output / f"{mode}-violations.tsv",
              ("scheme", "keys", "groups", "first", "source", "reading", "literal"), details)


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("correction", "english"))
    parser.add_argument("cli", type=Path)
    parser.add_argument("dictionary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--lexicon", type=Path, default=home / "build" / LEXICON)
    parser.add_argument("--coverage", type=Path, default=home / "rebuild-t72b/coverage-final")
    parser.add_argument("--english-count", type=int, default=6000)
    args = parser.parse_args()
    probe(args.cli.resolve(), args.dictionary.resolve(), args.lexicon, args.output.resolve(),
          home, args.coverage, args.english_count, args.mode)


if __name__ == "__main__":
    main()
