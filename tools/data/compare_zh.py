"""Compare Chinese lexicons on the same FLORES tokens and audit samples."""

from collections import Counter, defaultdict
from pathlib import Path
from random import Random

from .chinese import HAN_RUN, longest_match
from .storage import read_tsv


def lexicon_index(rows):
    index = defaultdict(list)
    for word, reading, _, _ in rows:
        index[word].append(reading)
    return index


def reading_audit(index, reference):
    result = Counter()
    exceptions = []
    for word, accepted in reference:
        readings = index.get(word, [])
        if not readings:
            result["absent"] += 1
            exceptions.append((word, "absent", accepted, ""))
        elif readings[0] in accepted.split("|"):
            result["correct"] += 1
        elif any(reading in accepted.split("|") for reading in readings[1:]):
            result["alternative_only"] += 1
            exceptions.append((word, "alternative_only", accepted, "|".join(readings)))
        else:
            result["incorrect"] += 1
            exceptions.append((word, "incorrect", accepted, "|".join(readings)))
    return result, exceptions


def flores_tokens(root, split, vocabulary):
    maximum = max(map(len, vocabulary))
    return Counter(
        token
        for _, sentence in read_tsv(root / f"eval/zho_Hans.{split}.tsv")
        for run in HAN_RUN.findall(sentence)
        for token in longest_match(run, vocabulary, maximum)
    )


def compare(root):
    dictionaries = {
        name: lexicon_index(read_tsv(root / filename))
        for name, filename in (("AOSP", "zh_lexicon.tsv"), ("jieba", "zh_lexicon_jieba.tsv"),
                               ("merged", "zh_lexicon_merged.tsv"))
    }
    reference = list(read_tsv(Path(__file__).with_name("polyphone_sample.tsv")))
    if len(set(word for word, _ in reference)) != len(reference) or len(reference) < 50:
        raise ValueError("Polyphone sample needs at least 50 unique words")
    vocabulary = set().union(*(dictionary.keys() for dictionary in dictionaries.values()))
    for split in ("dev", "devtest"):
        frequencies = flores_tokens(root, split, vocabulary)
        for name, dictionary in dictionaries.items():
            shared = frequencies.keys() & dictionary.keys()
            coverage = sum(frequencies[word] for word in shared)
            print(f"{split} {name}: tokens {coverage:,}/{frequencies.total():,} "
                  f"({coverage / frequencies.total():.2%}); types {len(shared):,}/{len(frequencies):,} "
                  f"({len(shared) / len(frequencies):.2%})")
    for name, dictionary in dictionaries.items():
        audit, exceptions = reading_audit(dictionary, reference)
        print(f"{name}: {len(dictionary):,} word forms; {len(reference)} audited; {dict(audit)}")
        for word, outcome, expected, actual in exceptions:
            print(f"  {word}: {outcome}, expected {expected}, actual {actual or '—'}")
    merged = dictionaries["merged"]
    added = sorted(merged.keys() - dictionaries["AOSP"].keys())
    print("Random sample of new word forms (seed 505):")
    for word in Random(505).sample(added, min(50, len(added))):
        print(f"  {word}\t{'|'.join(merged[word])}")
