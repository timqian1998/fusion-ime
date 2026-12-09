"""Rebuild the T27 evaluation dictionary from the current local production inputs."""

import argparse
import bz2
import hashlib
import json
import os
import random
import re
import shutil
import subprocess
from collections import Counter, defaultdict
from pathlib import Path
from uuid import uuid4

from tools.data.build_all import TATOEBA, TS_CHARACTERS
from tools.data.chinese import HAN_RUN, sorted_counts, tatoeba_sentences, word_weights
from tools.data.storage import (ROOT, Sources, cache_home, fingerprint, lock_writer,
                                read_tsv, write_json, write_tsv)
from tools.data.zh_modern import (AISHELL, LEGACY_BIGRAM_MINIMUM, NGRAM_HEADER, PROJECT, WIKINEWS,
                                  WORD_MODEL, WORD_MODEL_MINIMUM, WordModelCounts, aishell_utterances,
                                  make_tokenizer, project_examples, simplify_characters, tally_bigrams,
                                  wikinews_articles)
from tools.eval.corpus import (FRAGMENTS_PER_SOURCE, fragment_matches, han_runs, simplified_forms,
                               tatoeba_split_id)

LEXICON = "zh_lexicon_merged.tsv"
REQUIRED_INPUTS = (LEXICON, "ja_lexicon.tsv", "ja_kanji_mandarin.tsv", "en_words.tsv", "radical_aux.tsv")
OPTIONAL_INPUTS = ("ja_word_freq.tsv", "ja_kanji_mandarin_rare.tsv", "loanwords.tsv",
                   "loanwords_unidic.tsv", "en_bigram.tsv", "ja_bigram.tsv")
SENTENCE_BREAK = re.compile(r"[。！？.!?…\r\n]+")
SET_PREFIXES = ("tatoeba-cmn", "flores-200:dev", "flores-200:devtest")
SAMPLE_SEED = 27
T05D_AUTHORED_SHA256 = "f3b8b5fcc8598e8f389ce2c8b9fdf21b565817e95a98afff4f900fb97a80ce94"
POST_T05D_SENTENCES = frozenset((
    "这张照片拍得真好，我给你点赞了。",
    "觉得讲解有帮助，可以点个点赞按钮。",
    "大家纷纷为志愿者点赞。",
))


def local_source(sources, asset):
    """Use the same verified bytes as the data builder, with read-only cache access."""
    _, expected = sources.source_record(asset)
    if expected is None:
        raise ValueError(f"Missing source lock for {asset.filename}")
    path = sources.raw / asset.filename
    if asset.rolling:
        snapshot = sources.snapshot_path(asset.filename, expected["sha256"])
        if snapshot.is_file():
            path = snapshot
    if not path.is_file():
        path = sources.raw / "t01" / asset.filename
    with path.open("rb") as stream:
        if fingerprint(stream) != {key: expected[key] for key in ("size", "sha256")}:
            raise ValueError(f"Restore the locked input for {asset.filename}")
    return path


def evaluation_fragments(sets, mandarin, conversion):
    fragments = {prefix: {} for prefix in SET_PREFIXES}
    splits = set()
    for name, prefix in (("tatoeba", "tatoeba-cmn"), ("flores", "flores-200")):
        dataset = f"zh_sentences_{name}"
        for row in read_tsv(sets / f"{dataset}.tsv"):
            source, separator, split = row[13].partition("@")
            group, _, identity = source.rpartition(":")
            text = row[4]
            if row[0] != dataset or group not in fragments or not identity.isdecimal() or not HAN_RUN.fullmatch(text):
                raise ValueError(f"Invalid fragment row in {dataset}: {row[13]}")
            if group == "tatoeba-cmn" and prefix == group and separator:
                splits.add(split)
            elif not (group.startswith(prefix + ":") and not separator):
                raise ValueError(f"Invalid holdout source: {row[13]}")
            if fragments[group].setdefault(identity, text) != text:
                raise ValueError(f"Conflicting texts for {source}")
    if any(len(group) != FRAGMENTS_PER_SOURCE for group in fragments.values()):
        raise ValueError(f"Expected {FRAGMENTS_PER_SOURCE} fragments per Tatoeba/FLORES partition")
    held = fragments["tatoeba-cmn"]
    split_id = tatoeba_split_id(mandarin, held.items(), conversion)
    if splits != {split_id}:
        raise ValueError("Tatoeba cases do not match the stable split for the locked corpus")
    return fragments, split_id


def authored_sentences(expected):
    with (ROOT / "tools/data/zh_modern_sentences.txt").open(encoding="utf-8") as stream:
        authored, _ = project_examples(stream)
    if expected == 79:
        # The installed T05d bigram predates three later examples inserted in this file.
        authored = [text for text in authored if text not in POST_T05D_SENTENCES]
        digest = hashlib.sha256("\n".join(authored).encode("utf-8")).hexdigest()
        if digest != T05D_AUTHORED_SHA256:
            raise ValueError("The 79 project sentences no longer match the T05d snapshot")
    if len(authored) != expected:
        raise ValueError("Project sentence count differs from the production bigram manifest")
    return authored


def source_records(sources, mandarin, authored, conversion):
    yield PROJECT, enumerate(authored, 1)
    with local_source(sources, AISHELL).open(encoding="utf-8") as stream:
        yield AISHELL.source_id, enumerate(aishell_utterances(stream), 1)
    yield TATOEBA["cmn"].source_id, ((identity, text.translate(conversion)) for identity, text in mandarin)
    with bz2.open(local_source(sources, WIKINEWS), "rb") as stream:
        yield WIKINEWS.source_id, ((revision, text) for revision, _, text in wikinews_articles(stream, conversion))


def filtered_records(records, source, fragments, conversion, sample, stats):
    """Remove matching sentences and independently check the audit sample in retained text."""
    by_length = defaultdict(set)
    for group in fragments.values():
        for text in group.values():
            by_length[len(text)].add(text)
    audit = re.compile("|".join(map(re.escape, sample)))
    held = fragments["tatoeba-cmn"] if source == TATOEBA["cmn"].source_id else ()
    for identity, text in records:
        stats["original_records"] += 1
        excluded = False
        sentences = (text,)
        if source == WIKINEWS.source_id:
            sentences = [sentence for sentence in SENTENCE_BREAK.split(text) if HAN_RUN.search(sentence)]
        for sentence in sentences:
            runs = han_runs(sentence.translate(conversion))
            matches = set(fragment_matches(runs, by_length))
            for match in matches & sample.keys():
                sample[match]["production"][source] += 1
            if identity in held or matches:
                excluded = True
                stats["excluded_sentences"] += 1
            else:
                if sample:
                    for run in runs:
                        if match := audit.search(run):
                            raise ValueError(f"Retained a sampled fragment in {source}: {match[0]}")
                stats["training_sentences"] += 1
                yield sentence
        stats["records_with_exclusions"] += excluded


def build_bigram(home, stage, sets=None):
    production = json.loads((home / "build/zh_bigram.meta.json").read_text(encoding="utf-8"))
    authored = authored_sentences(production["corpus_records"][PROJECT])
    sources = Sources(home)
    with local_source(sources, TS_CHARACTERS).open(encoding="utf-8") as stream:
        lines = list(stream)
    _, overlap_conversion = simplified_forms(lines)
    production_conversion = simplify_characters(lines)
    with bz2.open(local_source(sources, TATOEBA["cmn"]), "rt", encoding="utf-8") as stream:
        mandarin = [(identity, text) for identity, text, _ in tatoeba_sentences(stream, "cmn")]
    if sets is None:
        fragments, split_id, sample = {}, None, {}
    else:
        fragments, split_id = evaluation_fragments(sets, mandarin, overlap_conversion)
        rng = random.Random(SAMPLE_SEED)
        sample = {
            text: {"set": prefix, "source_id": identity, "production": Counter()}
            for prefix, group in fragments.items()
            for identity, text in rng.sample(sorted(group.items()), 10 if prefix == "tatoeba-cmn" else 5)
        }
    rows = list(read_tsv(stage / LEXICON))
    evaluation_texts = {text for group in fragments.values() for text in group.values()}
    exact_matches = [(word, reading, source) for word, reading, _, source in rows if word in evaluation_texts]
    vocabulary = word_weights(row for row in rows if HAN_RUN.fullmatch(row[0]))
    tokenizer = make_tokenizer(vocabulary)

    def tokenize(run):
        return tokenizer.cut(run, HMM=False)

    corpus = {}
    counts = Counter()
    word_model = WordModelCounts()
    for source, records in source_records(sources, mandarin, authored, production_conversion):
        stats = dict.fromkeys(("original_records", "records_with_exclusions",
                               "excluded_sentences", "training_sentences"), 0)
        if sets is None:
            for _, text in records:
                stats["original_records"] += 1
                for run in HAN_RUN.findall(text):
                    word_model.update(list(tokenize(run)), vocabulary)
                stats["training_sentences"] += 1
        else:
            for sentence in filtered_records(records, source, fragments, overlap_conversion, sample, stats):
                tally_bigrams(counts, sentence, tokenize, vocabulary, word_model)
        corpus[source] = stats
        print(f"{source}: {stats}", flush=True)

    if ({source: counts["original_records"] for source, counts in corpus.items()} != production["corpus_records"]
            or production["tokenizer"] != "jieba==0.42.1, HMM=False"):
        raise ValueError("Cached corpus or parameters differ from the production bigram manifest")
    lexicon_metadata = json.loads((stage / LEXICON).with_suffix(".meta.json").read_text(encoding="utf-8"))
    metadata = {
        "tokenizer": production["tokenizer"],
        "source_ids": list(dict.fromkeys(production["source_ids"] + lexicon_metadata["source_ids"])),
        "license": production["license"] | lexicon_metadata["license"],
        "bundle_ok": True,
        "lexicon": LEXICON,
        "corpus": corpus,
    }
    if split_id is not None:
        metadata["evaluation_holdout"] = split_id
    model_path = stage / WORD_MODEL
    model_rows = write_tsv(model_path, NGRAM_HEADER, word_model.rows())
    write_json(model_path.with_suffix(".meta.json"), {
        **metadata, "entry_count": model_rows, "minimum_count": WORD_MODEL_MINIMUM,
        "unigram_rows": len(word_model.unigrams), "bigram_rows": len(word_model.bigrams),
        **({"attribution": production["attribution"]} if sets is None else {}),
    })
    if sets is None:
        return
    path = stage / "zh_bigram.tsv"
    entry_count = write_tsv(path, NGRAM_HEADER, (
        (*pair, count) for pair, count in sorted_counts(counts, LEGACY_BIGRAM_MINIMUM)
    ))
    metadata.update({
        "entry_count": entry_count,
        "minimum_count": LEGACY_BIGRAM_MINIMUM,
        "single_character_backoff": production["single_character_backoff"],
    })
    write_json(path.with_suffix(".meta.json"), metadata)
    write_json(stage / "holdout-audit.json", {
        **metadata,
        "fragments": {prefix: len(group) for prefix, group in fragments.items()},
        "exact_lexicon_matches": exact_matches,
        "sample_seed": SAMPLE_SEED,
        "sample_retained_matches": 0,
        "sample": sample,
    })


def stage_inputs(build, stage):
    stage.mkdir()
    for name in REQUIRED_INPUTS + OPTIONAL_INPUTS:
        tsv = build / name
        if name in OPTIONAL_INPUTS and not tsv.is_file():
            continue
        for source in (tsv, tsv.with_suffix(".meta.json")):
            shutil.copyfile(source, stage / source.name)


def publish(staged, holdout):
    paths = ("build", "dict")
    backups = []
    published = []
    try:
        for name in paths:
            destination = holdout / name
            if destination.exists():
                backup = staged / f"previous-{name}"
                destination.rename(backup)
                backups.append((backup, destination))
            (staged / name).rename(destination)
            published.append(name)
    except OSError:
        for name in reversed(published):
            (holdout / name).rename(staged / name)
        for backup, destination in reversed(backups):
            backup.rename(destination)
        raise


def check_jieba():
    from jieba import __version__ as jieba_version

    if jieba_version != "0.42.1":
        raise ValueError("Install jieba==0.42.1 as pinned in tools/requirements.txt")


def rebuild(home, sets, cli):
    check_jieba()
    holdout = home / "eval/holdout"
    if holdout.resolve() != holdout:
        raise ValueError("The holdout output must be under FUSION_IME_HOME/eval/holdout")
    with lock_writer(holdout):
        staged = holdout / f".t27-{uuid4().hex}"
        staged.mkdir()
        completed = False
        try:
            stage_inputs(home / "build", staged / "build")
            build_bigram(home, staged / "build", sets)
            subprocess.run([cli, "build-dict"], env={**os.environ, "FUSION_IME_HOME": str(staged)}, check=True)
            publish(staged, holdout)
            completed = True
        finally:
            if staged.resolve().parent == holdout and (completed or not any(staged.glob("previous-*"))):
                shutil.rmtree(staged)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--sets", type=Path, help="case directory (default: FUSION_IME_HOME/eval/sets)")
    mode.add_argument("--production-stage", type=Path,
                      help="write only the unheld-out word model into a separate staged build directory")
    parser.add_argument("--cli", type=Path, help="fusion-cli executable (default: CARGO_TARGET_DIR/release)")
    options = parser.parse_args()
    home = cache_home().resolve()
    if options.production_stage is not None:
        stage = options.production_stage.resolve()
        if not stage.is_relative_to(home) or stage == home or stage.is_relative_to(home / "build"):
            parser.error("--production-stage must be a separate build directory under FUSION_IME_HOME")
        try:
            check_jieba()
            build_bigram(home, stage)
        except (OSError, ValueError, ImportError) as error:
            parser.exit(1, f"{error}\n")
        return
    cli = options.cli
    if cli is None:
        if "CARGO_TARGET_DIR" not in os.environ:
            parser.error("load scripts/env first or pass --cli")
        executable = "fusion-cli.exe" if os.name == "nt" else "fusion-cli"
        cli = Path(os.environ["CARGO_TARGET_DIR"]) / "release" / executable
    if not cli.is_file():
        parser.error(f"build the Release fusion-cli or pass --cli: {cli}")
    try:
        rebuild(home, options.sets or home / "eval/sets", cli.resolve())
    except (OSError, ValueError, ImportError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
