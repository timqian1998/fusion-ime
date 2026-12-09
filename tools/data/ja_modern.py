"""Build the staged SudachiDict Core tables with the matching tokenizer."""

import shutil
from zipfile import ZipFile

from .build_all import SUDACHI
from .cleanup_data import kanji_groups, write_kanji_groups
from .ja_frequency import TATOEBA_JA, TOKENIZER, load_tokenizer, write_frequencies
from .prediction import build_japanese_prediction
from .storage import Asset, atomic_open

CORE = Asset("sudachidict-core", "sudachi-core.zip")
CORE_BINARY = Asset("sudachidict-core-python", "sudachidict_core-20260723-py3-none-any.whl")
CORE_TOKENIZER = {"SudachiPy": TOKENIZER["SudachiPy"], "SudachiDict-core": "20260723"}
SUFFIX = ".next"


def core_tokenizer(sources):
    wheel = sources.get(CORE_BINARY)
    # The pinned wheel is a data source. Extract only its dictionary, with the
    # wheel checksum verified by Sources before opening the archive.
    path = sources.raw / "sudachi-core-20260723" / "system.dic"
    with ZipFile(wheel) as archive, archive.open("sudachidict_core/resources/system.dic") as source, \
            atomic_open(path, binary=True) as destination:
        shutil.copyfileobj(source, destination)
    return load_tokenizer(path)


def build_modern_japanese(build):
    tokenize = core_tokenizer(build.sources)
    inputs = ((SUDACHI, "small_lex.csv"), (CORE, "core_lex.csv"))
    lexicon_ids = tuple(asset.source_id for asset, _ in inputs)
    ids = (TATOEBA_JA.source_id, *lexicon_ids, CORE_BINARY.source_id)
    lexicon = build.ja_lexicon(f"ja_lexicon{SUFFIX}.tsv", inputs, edition="core",
                               notice_files=["apache-2.0.txt", "sudachi-legal.txt"])
    groups, _ = kanji_groups(build, lexicon)
    write_kanji_groups(build, groups, lexicon_ids, suffix=SUFFIX)
    write_frequencies(build.output, lexicon, tokenize, CORE_TOKENIZER, ids,
                      suffix=SUFFIX, share_readings=True)
    build_japanese_prediction(build.output, lexicon, tokenize, CORE_TOKENIZER, ids, suffix=SUFFIX)
