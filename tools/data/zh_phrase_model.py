"""Train and stage the T83 Chinese phrase dictionaries in an isolated rebuild."""

import argparse
import bz2
import gzip
import json
import subprocess
import zipfile
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from itertools import islice
from pathlib import Path
from time import monotonic, sleep

from tools.eval.encoding import pinyin_codes
from tools.eval.corpus import simplified_forms
from tools.eval.holdout import (SENTENCE_BREAK, TATOEBA, evaluation_fragments, filtered_records,
                                local_source, source_records)

from .chinese import HAN_RUN, tatoeba_sentences
from .storage import ROOT, Sources, atomic_open, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink, run
from .zh_daily import PROTECTED, MODERN_FLOOR
from .zh_debris_words import DAILY, FLOOR, simplified_form
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER, SOURCE as HOT_SOURCE, WORDS as HOT_WORDS
from .zh_japan_life import SOURCE as JAPAN_LIFE_SOURCE, WORDS as JAPAN_LIFE_WORDS
from .zh_japan_places import AUTHORED as JAPAN_PLACE_SOURCE, PLACES as JAPAN_PLACES
from .zh_modern import WIKINEWS, WORD_MODEL, project_examples, simplify_characters
from .zh_modern_words import SOURCE as MODERN_SOURCE, WORDS as MODERN_WORDS
from .zh_reading_fixes import apply as apply_readings, canonical, load as load_readings
from .zh_web_frequency import PREPARED, prepare
from .zh_web_sample import REVISION, SEED, SOURCE
from .zh_web_words import traditional_characters

SCENES = ROOT / "data/zh_phrase_scenes.tsv"
DEVELOPMENT = ROOT / "tools/eval/zh_phrase_development.tsv"
MAX_MODEL_BYTES = 80_000_000
DEFAULT_FREQUENCY_SCALE = 1.6
DEFAULT_CORPUS_WEIGHT = 0.25


def digest(path):
    with path.open("rb") as stream:
        return sha256(stream.read()).hexdigest()


def lexicon_rows(baseline, scenes, fixes, traditional, inventory):
    rows = list(read_tsv(baseline))
    existing = {row[0] for row in rows}
    # The cached T81c baseline already contains its original fixes. Only apply
    # additional changes whose old reading is still present in this baseline.
    present = {(word, canonical(reading)) for word, reading, *_ in rows}
    if missing := {key for key, (new, _) in fixes.items()
                   if key not in present and (key[0], new) not in present}:
        raise ValueError(f"Reading corrections do not match the baseline: {sorted(missing)[:5]}")
    pending = {key: fix for key, fix in fixes.items() if key in present}
    rows = list(apply_readings(rows, pending))
    seen = set()
    for word, reading, kind, origin, scene in read_tsv(scenes):
        if (word in seen or not 2 <= len(word) <= 6 or not HAN_RUN.fullmatch(word)
                or not simplified_form(word, traditional) or len(reading.split()) != len(word)
                or not inventory.issuperset(reading.split()) or (kind, origin) != ("日常", "场景")
                or not scene.strip()):
            raise ValueError(f"Invalid or duplicate scene entry: {word} {reading}")
        seen.add(word)
        if word not in existing:
            rows.append((word, reading, f"{FLOOR:.12g}", DAILY))
    return rows


def conversion(home):
    with (home / "raw/TSCharacters.txt").open(encoding="utf-8") as stream:
        return simplify_characters(stream)


def stage_lexicon(home, baseline, output):
    syllables = set.intersection(*(set(codes) for codes in pinyin_codes().values()))
    traditional = set(traditional_characters(home / "raw/TSCharacters.txt"))
    rows = lexicon_rows(baseline / LEXICON, SCENES, load_readings(), traditional, syllables)
    lexicon = output / "training" / LEXICON
    count = write_tsv(lexicon, LEXICON_HEADER, rows)
    baseline_meta = json.loads((baseline / LEXICON).with_suffix(".meta.json").read_text("utf-8"))
    base_words = {row[0] for row in read_tsv(baseline / LEXICON)}
    scene_words = {row[0] for row in read_tsv(SCENES)}
    write_json(lexicon.with_suffix(".meta.json"), {**baseline_meta, "entry_count": count,
               "scene_entries": len(scene_words), "scene_additions": len(scene_words - base_words)})


def exclusions(output, translation, t09_sets=None):
    fragments = {span for _, text in read_tsv(DEVELOPMENT)
                 for span in HAN_RUN.findall(text.translate(translation))}
    if t09_sets:
        for name in ("flores", "tatoeba"):
            fragments.update(row[4].translate(translation)
                             for row in read_tsv(t09_sets / f"zh_sentences_{name}.tsv"))
    file = output / "training/excluded.txt"
    with atomic_open(file) as stream:
        stream.writelines(f"{span}\n" for span in sorted(fragments))
    return file


def cached_count(counter, lexicon, excluded, source_digest, destination, documents):
    signature = destination.with_suffix(".json")
    if destination.is_file() and signature.is_file():
        if json.loads(signature.read_text("utf-8"))["input"] == source_digest:
            return destination
    plain = destination.with_suffix(".txt")
    with atomic_open(plain) as stream:
        for text in documents:
            stream.write(text + "\n")
    try:
        report = subprocess.check_output(
            [counter, "count", lexicon, plain, excluded, destination],
            encoding="utf-8",
        ).strip()
        write_json(signature, {"input": source_digest, "result": report})
        print(destination.name, report, flush=True)
    finally:
        plain.unlink(missing_ok=True)
    return destination


def cleaned_blocks(paths):
    for path in paths:
        with gzip.open(path, "rt", encoding="utf-8") as stream:
            for line in stream:
                _, text = json.loads(line)
                yield text


def train(home, output, prepared, counter, workers, split, t09_sets):
    training = output / "training"
    training.mkdir(parents=True, exist_ok=True)
    lexicon = training / LEXICON
    translation = conversion(home)
    excluded = exclusions(output, translation, t09_sets)
    common = [digest(counter), digest(lexicon), digest(excluded)]
    manifest = json.loads((prepared / PREPARED).read_text("utf-8"))

    def count_batch(job):
        index, paths = job
        destination = training / f"{split}-{index:03d}.counts"
        return cached_count(counter, lexicon, excluded,
                            [*common, *(digest(path) for path in paths)], destination,
                            cleaned_blocks(paths))

    paths = iter(prepared / name for name in manifest["blocks"][split])
    batches = []
    while batch := list(islice(paths, 24)):
        batches.append(batch)
    with ThreadPoolExecutor(max_workers=workers) as pool:
        sources = list(pool.map(count_batch, enumerate(batches)))
    paths_file = training / f"{split}-counts.txt"
    with atomic_open(paths_file) as stream:
        stream.writelines(f"{path}\n" for path in sources)
    merged = training / f"{split}.counts"
    report = subprocess.check_output([counter, "merge", paths_file, merged],
                                     encoding="utf-8").strip()
    write_json(training / f"{split}.json", {
        "revision": REVISION, "seed": SEED, "cleaned_manifest": digest(prepared / PREPARED),
        "before_development_exclusion": manifest["totals"][split],
        "result": report, "count_sha256": digest(merged),
    })
    print(split, report, flush=True)


def train_legacy(home, output, counter, t09_sets):
    training = output / "training"
    translation = conversion(home)
    sources = Sources(home)
    authored_file = ROOT / "tools/data/zh_modern_sentences.txt"
    authored, _ = project_examples(authored_file.read_text("utf-8").splitlines())
    mandarin_file = local_source(sources, TATOEBA["cmn"])
    lexicon = training / LEXICON
    excluded = exclusions(output, translation, t09_sets)
    signature = [digest(path) for path in (counter, lexicon, excluded, authored_file, mandarin_file,
                    home / "raw/aishell-1-transcript.txt", home / "raw/wikinews.xml.bz2",
                    home / "raw/TSCharacters.txt")]
    totals = {}
    overlap_conversion = translation
    if t09_sets:
        with (home / "raw/TSCharacters.txt").open(encoding="utf-8") as stream:
            _, overlap_conversion = simplified_forms(list(stream))
        signature.extend(digest(t09_sets / f"zh_sentences_{name}.tsv")
                         for name in ("flores", "tatoeba"))

    def documents():
        with bz2.open(mandarin_file, "rt", encoding="utf-8") as stream:
            mandarin = [(key, text) for key, text, _ in tatoeba_sentences(stream, "cmn")]
        fragments = evaluation_fragments(t09_sets, mandarin, overlap_conversion)[0] if t09_sets else None
        for source, records in source_records(sources, mandarin, authored, translation):
            stats = totals[source] = Counter()
            if fragments:
                texts = filtered_records(records, source, fragments, overlap_conversion, {}, stats)
            elif source == WIKINEWS.source_id:
                texts = (line for _, text in records for line in SENTENCE_BREAK.split(text)
                         if HAN_RUN.search(line))
            else:
                texts = (text for _, text in records)
            for text in texts:
                stats["segmented_sentences"] += 1
                yield " ".join(HAN_RUN.findall(text.translate(translation)))

    cached_count(counter, lexicon, excluded, signature, training / "legacy.counts", documents())
    if totals:
        write_json(training / "legacy-sources.json", totals)


def place_names(raw):
    with zipfile.ZipFile(raw / "thuocl.zip") as archive:
        member, = (name for name in archive.namelist() if name.endswith("/THUOCL_diming.txt"))
        with archive.open(member) as stream:
            return {line.decode("utf-8-sig").split("\t", 1)[0].strip() for line in stream}


def calibrated_frequencies(rows, observations, protected=(), minimum_count=100,
                           scale_limit=DEFAULT_FREQUENCY_SCALE):
    """Recalibrate frequent AOSP forms with stable counts, preserving reading ratios."""
    protected = set(protected)
    totals = defaultdict(float)
    for word, _, value, source in rows:
        if source == "aosp-pinyinime":
            totals[word] += float(value)
        elif any(marker in source for marker in ("place", "wikidata", "sudachi")):
            protected.add(word)
    adjustments = {}
    for word, (count, han) in observations.items():
        if (len(word) not in (2, 3) or count < minimum_count or word in protected
                or not (old := totals.get(word))):
            continue
        ratio = count / (han * old)
        if ratio >= 3 or ratio <= 1 / 3:
            scale = min(scale_limit, max(1 / scale_limit, ratio))
            if scale != 1:
                adjustments[word] = scale
    return [
        (word, reading, f"{float(value) * adjustments[word]:.12g}", source)
        if source == "aosp-pinyinime" and word in adjustments else (word, reading, value, source)
        for word, reading, value, source in rows
    ]


def corpus_frequencies(rows, observations, protected, corpus_weight, *, protected_increase=False):
    """Blend each observed surface's frequency and preserve its reading ratios."""
    protected = set(protected)
    peaks = defaultdict(float)
    for word, _, value, source in rows:
        sources = source.split(";", 1)[0].split("+")
        if any(key in sources for key in (
                "wikidata-famous-people", HOT_SOURCE, MODERN_SOURCE, JAPAN_LIFE_SOURCE,
                JAPAN_PLACE_SOURCE, "sudachidict-core")):
            protected.add(word)
        if len(word) >= 2 and HAN_RUN.fullmatch(word):
            peaks[word] = max(peaks[word], float(value))
    multipliers = {}
    for word, (count, han) in observations.items():
        if count and han and peaks.get(word):
            ratio = count / (han * peaks[word])
            if word not in protected or (protected_increase and ratio > 1):
                multipliers[word] = ratio ** corpus_weight
    for word, reading, value, source in rows:
        scale = multipliers.get(word, 1)
        if scale != 1:
            original = float(value)
            calibrated = original * scale
            if "fusion-ime-zh-common-words" in source:
                # Preserve the reviewed T80 floor for rows already above it.
                calibrated = max(calibrated, min(original, FLOOR))
            value = f"{calibrated:.12g}"
        yield word, reading, value, source


def protected_words(home):
    return (place_names(home / "raw") | PROTECTED | MODERN_FLOOR
            | {row[0] for path in (HOT_WORDS, MODERN_WORDS, JAPAN_LIFE_WORDS)
               for row in read_tsv(path)}
            | {row[1] for row in read_tsv(JAPAN_PLACES)})


def restage(home, t83, baseline, output, cli, corpus_weight, without_scenes):
    # The corpus counts are keyed by surface text in these exports. Changes to
    # pronunciations do not change their IDs when the compiler rebuilds both files.
    stage_lexicon(home, baseline, output)
    lexicon = output / "training" / LEXICON
    base_build = t83 / "build"
    inputs = output / "build"
    for path in base_build.iterdir():
        if path.is_file() and path.name not in {LEXICON, lexicon.with_suffix(".meta.json").name,
                                                WORD_MODEL}:
            hardlink(path, inputs / path.name)
    observations = {word: (int(count), int(han))
                    for word, count, han in read_tsv(t83 / "model/unigrams.tsv")}
    protected = protected_words(home)
    rows = list(read_tsv(lexicon))
    if without_scenes:
        scene_words = {word for word, *_ in read_tsv(SCENES)}
        rows = [row for row in rows if row[0] not in scene_words]
        retained = {word for word, *_ in rows}
        removed = scene_words - retained
        model = base_build / WORD_MODEL
        write_tsv(inputs / WORD_MODEL, ("previous", "next", "count"),
                  (row for row in read_tsv(model) if removed.isdisjoint(row[:2])))
    else:
        hardlink(base_build / WORD_MODEL, inputs / WORD_MODEL)
    calibrated = list(corpus_frequencies(rows, observations, protected, corpus_weight))
    count = write_tsv(inputs / LEXICON, LEXICON_HEADER, calibrated)
    changes = [(word, reading, old, new, *observations[word])
               for (word, reading, old, _), (_, _, new, _) in zip(rows, calibrated, strict=True)
               if old != new]
    write_tsv(output / "model/frequency-changes.tsv",
              ("word", "pinyin", "before", "after", "count", "han"), changes)
    meta = json.loads(lexicon.with_suffix(".meta.json").read_text("utf-8"))
    if without_scenes:
        meta.update(scene_entries=0, scene_additions=0)
    write_json((inputs / LEXICON).with_suffix(".meta.json"), {**meta, "entry_count": count,
               "frequency_calibration": {"corrected_rows": len(changes), "source": SOURCE,
                                         "corpus_weight": corpus_weight}})
    print(run(cli, output, "build-dict"), end="")


def assemble(home, baseline, output, training, cli, counter, weight, cutoff, pair_limit,
             frequency_scale):
    lexicon = training / LEXICON
    inputs = output / "build"
    inputs.mkdir(parents=True, exist_ok=True)
    for path in baseline.iterdir():
        if path.is_file() and path.name not in {
            LEXICON, WORD_MODEL, Path(LEXICON).with_suffix(".meta.json").name,
            Path(WORD_MODEL).with_suffix(".meta.json").name,
        }:
            hardlink(path, inputs / path.name)
    scratch = output / "model"
    scratch.mkdir(parents=True, exist_ok=True)
    model, frequencies = scratch / WORD_MODEL, scratch / "unigrams.tsv"
    subprocess.run([counter, "export", lexicon, training / "train.counts",
                    training / "legacy.counts", str(weight), str(cutoff), str(pair_limit),
                    model, frequencies], check=True)
    observations = {word: (int(count), int(han)) for word, count, han in read_tsv(frequencies)}
    old_rows = list(read_tsv(lexicon))
    new_rows = calibrated_frequencies(old_rows, observations, place_names(home / "raw"),
                                      scale_limit=frequency_scale)
    differences = [(word, reading, old, new, *observations[word])
                   for (word, reading, old, _), (_, _, new, _) in zip(old_rows, new_rows, strict=True)
                   if old != new]
    write_tsv(scratch / "frequency-changes.tsv",
              ("word", "pinyin", "before", "after", "count", "han"), differences)
    write_tsv(inputs / LEXICON, LEXICON_HEADER, new_rows)
    meta = json.loads(lexicon.with_suffix(".meta.json").read_text("utf-8"))
    write_json((inputs / LEXICON).with_suffix(".meta.json"), {**meta,
               "frequency_calibration": {"corrected_rows": len(differences), "source": SOURCE}})
    hardlink(model, inputs / WORD_MODEL)
    meta = json.loads((baseline / WORD_MODEL).with_suffix(".meta.json").read_text("utf-8"))
    source = next(row for row in json.loads((ROOT / "data/sources.json").read_text("utf-8"))
                  if row["id"] == SOURCE)
    for stale in ("unigram_rows", "bigram_rows", "entry_count", "corpus", "corpus_records"):
        meta.pop(stale, None)
    write_json((inputs / WORD_MODEL).with_suffix(".meta.json"), {
        **meta, "source_ids": list(dict.fromkeys([*meta["source_ids"], SOURCE])),
        "license": {**meta["license"], SOURCE: source["license"]},
        "minimum_count": cutoff, "pair_limit": pair_limit, "legacy_weight": weight,
        "tokenizer": "T81c maximum-probability segmentation over T83 lexicon",
        "corpus": {SOURCE: json.loads((training / "train.json").read_text("utf-8")),
                   "legacy": json.loads((training / "legacy-sources.json").read_text("utf-8"))},
    })
    print(run(cli, output, "build-dict"), end="")
    model_bytes = (output / "dict/zh_bigram.dict").stat().st_size
    print(f"Chinese bigram model: {model_bytes:,} bytes")
    if model_bytes > MAX_MODEL_BYTES:
        raise ValueError(f"Chinese bigram model exceeds {MAX_MODEL_BYTES:,} bytes")


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t81c/build")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("lexicon")
    prepare_args = commands.add_parser("prepare")
    prepare_args.add_argument("corpus", nargs="+", type=Path)
    prepare_args.add_argument("--sample-cache", action="append", default=[], type=Path)
    prepare_args.add_argument("--wait-for-samples", type=int, default=0, metavar="SECONDS")
    train_args = commands.add_parser("train")
    train_args.add_argument("counter", type=Path)
    train_args.add_argument("--prepared", type=Path)
    train_args.add_argument("--workers", type=int, default=6)
    train_args.add_argument("--split", choices=("train", "holdout", "legacy"), default="train")
    train_args.add_argument("--t09-sets", type=Path)
    build_args = commands.add_parser("build")
    build_args.add_argument("cli", type=Path)
    build_args.add_argument("counter", type=Path)
    build_args.add_argument("--legacy-weight", type=int, default=32)
    build_args.add_argument("--cutoff", type=int, default=12)
    build_args.add_argument("--pair-limit", type=int, default=8_200_000)
    build_args.add_argument("--frequency-scale", type=float, default=DEFAULT_FREQUENCY_SCALE)
    build_args.add_argument("--training", type=Path)
    restage_args = commands.add_parser("restage")
    restage_args.add_argument("cli", type=Path)
    restage_args.add_argument("--t83", type=Path, default=home / "rebuild-t83")
    restage_args.add_argument("--corpus-weight", type=float, default=DEFAULT_CORPUS_WEIGHT)
    restage_args.add_argument("--without-scenes", action="store_true")
    args = parser.parse_args()
    rebuild = "rebuild-t83b" if args.command == "restage" else "rebuild-t83"
    output, baseline = (args.output or home / rebuild).resolve(), args.baseline.resolve()
    if not output.is_relative_to((home / rebuild).resolve()) or baseline.is_relative_to(output):
        parser.error(f"Output must be isolated under {rebuild}")
    if args.command == "lexicon":
        stage_lexicon(home, baseline, output)
    elif args.command == "prepare":
        for path in args.corpus:
            metadata = json.loads((path / "manifest.json").read_text("utf-8"))
            if metadata["revision"] != REVISION or metadata["seed"] != SEED:
                parser.error(f"Unexpected corpus pin: {path}")
        def locate_sample(path):
            deadline = monotonic() + args.wait_for_samples
            candidates = (path, *(cache / path.name for cache in args.sample_cache))
            while True:
                for candidate in candidates:
                    if candidate.is_file():
                        return candidate
                if monotonic() >= deadline:
                    raise FileNotFoundError(f"Missing pinned sample: {path}")
                sleep(5)

        prepare(args.corpus[0], output / "prepared", conversion(home), args.corpus[1:], locate_sample)
    elif args.command == "train":
        if args.workers < 1:
            parser.error("Worker count must be at least 1")
        if args.split == "legacy":
            train_legacy(home, output, args.counter.resolve(), args.t09_sets)
        else:
            train(home, output, args.prepared or output / "prepared", args.counter.resolve(),
                  args.workers, args.split, args.t09_sets)
    elif args.command == "restage":
        if not 0 <= args.corpus_weight <= 1:
            parser.error("Corpus weight must be between 0 and 1")
        restage(home, args.t83.resolve(), baseline, output, args.cli.resolve(),
                args.corpus_weight, args.without_scenes)
    else:
        if min(args.legacy_weight, args.cutoff, args.pair_limit, args.frequency_scale) < 1:
            parser.error("Build parameters must be at least 1")
        training = args.training.resolve() if args.training else output / "training"
        if not training.is_relative_to((home / "rebuild-t83").resolve()):
            parser.error("Training directory must be under rebuild-t83")
        assemble(home, baseline, output, training, args.cli.resolve(), args.counter.resolve(),
                 args.legacy_weight, args.cutoff, args.pair_limit, args.frequency_scale)


if __name__ == "__main__":
    main()
