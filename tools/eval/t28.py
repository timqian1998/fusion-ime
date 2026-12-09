"""Prepare and audit T28 using the locked T27 snapshots.

Load scripts/env, then run this module with 'prepare' and run
'cargo run --release -p fusion-cli --example t28 -- dev', followed by 'test'.
The 'failures' phase exports baseline mistakes after the test. For 'summarize',
annotations.tsv takes a case ID and one or both of 'proper' and 'quantity' as
tab-separated fields without a header. Leave untagged cases out of that file.
"""

import argparse
import bz2
import csv
import hashlib
import json
import math
import struct
import zlib
from collections import Counter
from itertools import pairwise

from tools.data.build_all import TATOEBA, TS_CHARACTERS
from tools.data.chinese import HAN_RUN, tatoeba_sentences, word_weights
from tools.data.storage import ROOT, Sources, cache_home, read_tsv
from tools.data.zh_modern import PROJECT, make_tokenizer, simplify_characters
from tools.eval.corpus import simplified_forms
from tools.eval.holdout import (LEXICON, authored_sentences, evaluation_fragments, filtered_records,
                                local_source, source_records)

SET_NAMES = ("zh_sentences_flores", "zh_sentences_tatoeba", "zh_words")
SCHEMES = {"quanpin", "xiaohe", "weiruan"}
MINIMA = (1, 3)


def cases(sets):
    groups = {}
    for name in SET_NAMES:
        with (sets / f"{name}.tsv").open(encoding="utf-8", newline="") as stream:
            rows = list(csv.DictReader(stream, delimiter="\t"))
        identities = {}
        for row in rows:
            if (row["set"] != name or row["language"] != "zh" or row["lane"] != "ranked"
                    or row["check"] != "top1" or row["aux"] != "0"
                    or any(row[key] for key in ("context", "force", "fuzzy"))
                    or not HAN_RUN.fullmatch(row["expected"])):
                raise ValueError(f"Unexpected input case {name}/{row['id']}")
            schemes = identities.setdefault(row["id"], set())
            if row["scheme"] not in SCHEMES - schemes:
                raise ValueError(f"Unexpected scheme for {name}/{row['id']}")
            schemes.add(row["scheme"])
        if any(schemes != SCHEMES for schemes in identities.values()):
            raise ValueError(f"Incomplete scheme coverage in {name}")
        groups[name] = rows
    return groups


def development_ids(groups):
    flores, tatoeba, _ = SET_NAMES
    return {
        flores: {row["id"] for row in groups[flores] if row["id"].startswith("flores-200:dev:")},
        tatoeba: set(sorted({row["id"] for row in groups[tatoeba]},
                             key=lambda key: hashlib.sha256(f"T26:{key}".encode()).digest())[:100]),
        "zh_words": set(),
    }


def split_cases(groups, output):
    dev = development_ids(groups)
    if [len(dev[name]) for name in SET_NAMES] != [400, 100, 0]:
        raise ValueError("Expected the T26 development partition")
    for partition in ("dev", "test"):
        counts = Counter()
        with (output / f"{partition}.tsv").open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            for name, rows in groups.items():
                for row in rows:
                    if (row["id"] in dev[name]) == (partition == "dev"):
                        writer.writerow([row[key] for key in ("set", "id", "scheme", "keys", "expected")])
                        counts[(name, row["scheme"])] += 1
        for name, expected in zip(SET_NAMES, (400, 100, 0) if partition == "dev" else (400, 300, 600)):
            if any(counts[name, scheme] != expected for scheme in SCHEMES):
                raise ValueError(f"Wrong {partition} size for {name}: {counts}")


def max_probability(text, scores, longest):
    """Maximum log-probability on the decodable simplified lexicon."""
    best = [0.0] * (len(text) + 1)
    ends = [0] * len(text)
    for start in range(len(text) - 1, -1, -1):
        best[start] = -math.inf
        for end in range(start + 1, min(len(text), start + longest) + 1):
            weight = scores.get(text[start:end])
            if weight is None:
                if end != start + 1:
                    continue
                weight = -100.0  # Out-of-vocabulary character breaks word n-grams.
            score = weight + best[end]
            if score >= best[start]:
                best[start], ends[start] = score, end
    start = 0
    while start < len(text):
        end = ends[start]
        yield text[start:end]
        start = end


def count_ngrams(counts, tokens):
    for size, table in enumerate(counts, 1):
        for gram in zip(*(tokens[offset:] for offset in range(size))):
            if None not in gram:
                table[gram] += 1


def write_table(stream, counts, order, minimum):
    """Sorted context rows (history, child offset, total) and sorted (next, count) rows."""
    contexts, children = bytearray(), bytearray()
    pack_context = struct.Struct("<" + "I" * (order + 1)).pack
    pack_child = struct.Struct("<II").pack
    last, start, total = None, 0, 0
    for gram, count in sorted(counts.items()):
        if count < minimum:
            continue
        history, word = gram[:-1], gram[-1]
        if history != last:
            if last is not None:
                contexts.extend(pack_context(*last, start, total))
            last, start, total = history, len(children) // 8, 0
        total += count
        children.extend(pack_child(word, count))
    if last is not None:
        contexts.extend(pack_context(*last, start, total))
    num_contexts = len(contexts) // ((order + 1) * 4)
    num_children = len(children) // 8
    stream.write(struct.pack("<8sIII", b"T28NGRAM", order, num_contexts, num_children))
    stream.write(contexts)
    stream.write(children)
    return num_children


def store_table(path, counts, order, minimum):
    with path.open("wb") as stream:
        return write_table(stream, counts, order, minimum)


def model_tables(output, label, counts, minima):
    return {
        filename: store_table(output / filename, table, order, minimum)
        for order, table in enumerate(counts, 1)
        for minimum in ((1,) if order == 1 else minima)
        for filename in (f"{label}-{order}-{minimum}.bin",)
    }


def vocabulary_crc(ids):
    crc = 0
    for word in ids:
        utf8 = word.encode("utf-8")
        crc = zlib.crc32(struct.pack("<H", len(utf8)) + utf8, crc)
    return crc


def decodable_scores(rows):
    # Use the same canonical syllables and aliases as the compiled lexicon. The
    # counts for Jieba still use the entire T27 tokenizer vocabulary.
    data = json.loads((ROOT / "data/pinyin_syllables.json").read_text(encoding="utf-8"))
    syllables = {entry["syllable"] for entry in data}
    syllables.update(("lue", "nue"))
    variants = (ROOT / "data/han_variants.rs").read_text(encoding="utf-8")
    traditional = {line.split("'")[1] for line in variants.splitlines() if line.endswith("true),")}
    scores = {}
    for word, reading, weight, _ in rows:
        if (HAN_RUN.fullmatch(word) and traditional.isdisjoint(word)
                and all(syllable in syllables for syllable in reading.split())):
            score = math.log(max(float(weight), 1.17549435e-38)) - 1.5
            scores[word] = max(scores.get(word, -math.inf), score)
    return scores


def prepare(home, output):
    from jieba import __version__ as jieba_version

    if jieba_version != "0.42.1":
        raise ValueError("Use jieba==0.42.1 from tools/requirements.txt")
    holdout = home / "eval/holdout"
    sets = holdout / "t27-sets"
    build = holdout / "build"
    rows = list(read_tsv(build / LEXICON))
    ids = {word: index for index, word in enumerate(sorted({row[0] for row in rows}))}
    vocabulary = word_weights(row for row in rows if HAN_RUN.fullmatch(row[0]))
    scores = decodable_scores(rows)
    longest = max(map(len, scores))
    jieba = make_tokenizer(vocabulary)
    metadata = json.loads((build / "holdout-audit.json").read_text(encoding="utf-8"))
    sources = Sources(home)
    lines = local_source(sources, TS_CHARACTERS).read_text(encoding="utf-8").splitlines()
    _, overlap = simplified_forms(lines)
    conversion = simplify_characters(lines)
    with bz2.open(local_source(sources, TATOEBA["cmn"]), "rt", encoding="utf-8") as stream:
        mandarin = [(identity, text) for identity, text, _ in tatoeba_sentences(stream, "cmn")]
    fragments, split_id = evaluation_fragments(sets, mandarin, overlap)
    if split_id != metadata["evaluation_holdout"]:
        raise ValueError("T27 split differs from the holdout manifest")
    authored = authored_sentences(metadata["corpus"][PROJECT]["original_records"])
    stats = {}
    reconstructed = Counter()
    jieba_counts = [Counter() for _ in range(3)]
    lexicon_counts = [Counter() for _ in range(3)]
    char_counts = [Counter() for _ in range(4)]
    for source, records in source_records(sources, mandarin, authored, conversion):
        stats[source] = dict.fromkeys(metadata["corpus"][source], 0)
        for sentence in filtered_records(records, source, fragments, overlap, {}, stats[source]):
            for run in HAN_RUN.findall(sentence):
                tokens = list(jieba.cut(run, HMM=False))
                reconstructed.update((a, b) for a, b in pairwise(tokens)
                                     if a in vocabulary and b in vocabulary)
                reconstructed.update(tuple(word) for word in tokens if len(word) == 2
                                     and all(ch in vocabulary for ch in word))
                count_ngrams(jieba_counts, [ids[token] if token in vocabulary else None for token in tokens])
                count_ngrams(lexicon_counts, [ids[token] if token in scores else None
                                             for token in max_probability(run, scores, longest)])
                count_ngrams(char_counts, list(map(ord, run)))
        print(f"{source}: {stats[source]}", flush=True)
    t27 = {(previous, next_word): int(count) for previous, next_word, count in read_tsv(build / "zh_bigram.tsv")}
    if stats != metadata["corpus"] or t27 != {pair: n for pair, n in reconstructed.items() if n >= 3}:
        raise ValueError("T28 did not reproduce the T27 training input and bigram counts")
    split_cases(cases(sets), output)
    tables = {
        "t27-2-3.bin": store_table(output / "t27-2-3.bin",
                                  {(ids[a], ids[b]): n for (a, b), n in t27.items()}, 2, 3),
        **model_tables(output, "jieba", jieba_counts, MINIMA),
        **model_tables(output, "lexicon", lexicon_counts, (1,)),
        **model_tables(output, "char", char_counts, (3,)),
    }
    data = {
        "training": stats, "split": split_id, "t27_bigrams": len(t27), "words": len(ids),
        "vocabulary_crc": vocabulary_crc(ids),
        "max_reading": max(len(row[1].split()) for row in rows),
        "lexicon_segmentation_words": len(scores), "tables": tables,
    }
    (output / "prepared.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print(data, flush=True)


def read_predictions(output):
    models = {}
    with (output / "test-predictions.jsonl").open(encoding="utf-8") as stream:
        for line in stream:
            row = json.loads(line)
            if row["scheme"] == "quanpin" and row["set"] != "zh_words":
                models.setdefault(row["model"], {})[row["id"]] = row
    baseline = models["production"]
    if any(rows.keys() != baseline.keys() for rows in models.values()):
        raise ValueError("Incomplete test predictions")
    return models


def failure_rows(models):
    baseline, control = models["production"], models["t27-control"]
    for identity, row in baseline.items():
        if row["rank"] == 1:
            continue
        diagnosis = control[identity]["diagnosis"]
        labels = []
        gold = diagnosis and diagnosis["gold"]
        actual = diagnosis and diagnosis["actual"]
        if not diagnosis:
            labels.append("outside_experiment")
        elif not gold:
            labels.append("unreachable")
        elif not actual:
            labels.append("incomparable")
        else:
            labels.append("search_or_display" if gold["score"] > actual["score"] + 0.0001 else "model")
            if gold["segments"] != actual["segments"]:
                labels.append("segmentation")
        if gold and gold["low_frequency"]:
            labels.append("rare")
        yield identity, row["expected"], row["production_first"], labels


def summarize(output):
    models = read_predictions(output)
    failures = {identity: labels for identity, _, _, labels in failure_rows(models)}
    path = output / "annotations.tsv"
    annotated = set()
    with path.open(encoding="utf-8", newline="") as stream:
        for identity, *labels in csv.reader(stream, delimiter="\t"):
            if (identity not in failures or identity in annotated or not labels
                    or len(set(labels)) != len(labels) or not set(labels) <= {"proper", "quantity"}):
                raise ValueError(f"Unexpected test error annotation: {identity}")
            annotated.add(identity)
            failures[identity].extend(labels)
    baseline = models["production"]
    denominators = Counter(label for labels in failures.values() for label in labels)
    results = {}
    for model, predictions in models.items():
        repairs = {label: [0, 0] for label in sorted(denominators)}
        for identity, labels in failures.items():
            rank = predictions[identity]["rank"]
            for label in labels:
                repairs[label][0] += int(rank == 1)
                repairs[label][1] += int(baseline[identity]["rank"] is None and rank is not None)
        results[model] = {
            "repairs_top1_top5": repairs,
            "top1_gains": sum(baseline[i]["rank"] != 1 and row["rank"] == 1 for i, row in predictions.items()),
            "top1_losses": sum(baseline[i]["rank"] == 1 and row["rank"] != 1 for i, row in predictions.items()),
            "top5_gains": sum(baseline[i]["rank"] is None and row["rank"] is not None for i, row in predictions.items()),
            "top5_losses": sum(baseline[i]["rank"] is not None and row["rank"] is None for i, row in predictions.items()),
        }
    report = {"top1_failure_categories": denominators, "models": results}
    (output / "diagnosis.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("prepare", "failures", "summarize"), nargs="?", default="prepare")
    options = parser.parse_args()
    home = cache_home()
    output = home / "experiments/t28"
    output.mkdir(parents=True, exist_ok=True)
    if options.phase == "failures":
        with (output / "failures.tsv").open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            writer.writerow(("id", "expected", "production_first", "automatic_categories"))
            for identity, expected, first, labels in failure_rows(read_predictions(output)):
                writer.writerow((identity, expected, first, ",".join(labels)))
        return
    if options.phase == "summarize":
        summarize(output)
        return
    # A completed tuning/test run belongs to the files it originally read.
    if (output / "frozen.json").exists():
        raise SystemExit("T28 parameters are frozen. Archive the existing run before preparing again.")
    prepare(home, output)


if __name__ == "__main__":
    main()
