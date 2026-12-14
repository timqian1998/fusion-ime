"""Replay the fixed T81 texts against specified dictionaries using one engine."""

import argparse
import re
from collections import defaultdict
from pathlib import Path

from tools.data.chinese import HAN_CHAR, HAN_RUN, character_readings, parse_pinyin_data
from tools.data.storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from tools.data.verify_common_words import evaluate
from tools.data.verify_zh_internet import EVAL_HEADER
from tools.data.zh_internet import WORDS, read_words

from .encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

EVAL = ROOT / "tools/eval"
PAGE_SIZE = 9
PUNCTUATION = re.compile(r"[，。！？；：、…—（）《》“”‘’,.!?;:()]+")
LATIN = re.compile(r"([A-Za-z0-9]+)")
READINGS = {
    "那种": "na zhong", "这种": "zhe zhong", "降重": "jiang chong",
    "查重": "cha chong", "查重率": "cha chong lv", "重修": "chong xiu",
    "重启": "chong qi", "重新": "chong xin", "还": "hai", "还要": "hai yao",
    "还能": "hai neng", "还在": "hai zai", "得": "de", "着": "zhe", "了": "le",
    "没": "mei", "没电": "mei dian", "便宜": "pian yi", "得物": "de wu",
    "得房率": "de fang lv", "看着": "kan zhe", "挂着": "gua zhe", "行": "xing",
    "长": "chang", "重": "zhong", "差": "cha", "下载": "xia zai", "血": "xue",
    "露营": "lu ying", "落地": "luo di", "软便": "ruan bian", "折叠屏": "zhe die ping",
    "调休": "tiao xiu", "调剂": "tiao ji", "调仓": "tiao cang",
    "内卷": "nei juan", "卷王": "juan wang", "省得": "sheng de",
    "曾": "ceng", "哪儿": "na er", "嘿": "hei", "嗯": "en",
    "煲仔饭": "bao zai fan", "弹窗": "tan chuang", "溏心蛋": "tang xin dan",
    "重庆小面": "chong qing xiao mian", "背调": "bei diao", "双重标准": "shuang chong biao zhun",
    "番茄炒蛋": "fan qie chao dan", "家长群": "jia zhang qun", "见家长": "jian jia zhang",
}
CONTEXT_READINGS = {("得", "请假"): "dei", ("得", "去"): "dei"}


def reading_lookup(lexicon, raw, codes):
    inventory = set(codes["quanpin"])
    best = {}
    for word, raw_reading, value, source in read_tsv(lexicon):
        reading = reading_syllables(raw_reading)
        if len(reading) == len(word) and inventory.issuperset(reading):
            ranked = (source == "aosp-pinyinime", float(value), reading)
            if word not in best or ranked > best[word]:
                best[word] = ranked
    with (raw / "mozillazg-phrase-pinyin.txt").open(encoding="utf-8") as stream:
        phrases = {}
        for word, value in parse_pinyin_data(stream):
            reading = reading_syllables(value)
            if len(reading) == len(word) and inventory.issuperset(reading):
                phrases.setdefault(word, reading)
    with (raw / "mozillazg-kmandarin.txt").open(encoding="utf-8") as stream:
        characters = character_readings(stream)

    def lookup(word, following=""):
        override = CONTEXT_READINGS.get((word, following), READINGS.get(word))
        if override:
            return tuple(override.split())
        if word in phrases and len(word) > 1:
            return phrases[word]
        if word in best:
            return best[word][2]
        try:
            return tuple(best[char][2][0] if char in best else
                         next(syl for syl in characters[char] if syl in inventory) for char in word)
        except (KeyError, StopIteration) as error:
            raise ValueError(f"Add an explicit test reading for {word!r}") from error

    return lookup


def tokens_to_keys(tokens, lookup, scheme, codes):
    parts = []
    reading = []
    for index, token in enumerate(tokens):
        following = tokens[index + 1] if index + 1 < len(tokens) else ""
        for part in filter(None, LATIN.split(token)):
            if LATIN.fullmatch(part):
                parts.append(pinyin_keys(reading, scheme, codes) + part)
                reading.clear()
            else:
                if not HAN_RUN.fullmatch(part):
                    raise ValueError(f"Unrecognized test token: {token!r}")
                reading.extend(lookup(part, following))
    return "".join(parts) + pinyin_keys(reading, scheme, codes)


def clauses(line):
    return [part.split() for part in PUNCTUATION.split(line) if part.strip()]


def test_inputs(words, texts):
    for number, line in enumerate(words, 1):
        if not line.startswith("#"):
            for index, token in enumerate(line.split(), 1):
                yield "word_list", f"{number}.{index}", (token,)
    for number, line in enumerate(texts, 1):
        if line.startswith("#"):
            continue
        for index, tokens in enumerate(clauses(line), 1):
            yield "clauses", f"{number}.{index}", tokens
            for position, token in enumerate(tokens, 1):
                if len(token) > 1:
                    yield "text_words", f"{number}.{index}.{position}", (token,)


def probes(scheme, codes, lookup, directory, include_hot):
    words = (directory / "daily_words.txt").read_text("utf-8").splitlines()
    texts = (directory / "daily_texts.txt").read_text("utf-8").splitlines()
    for group, identity, tokens in test_inputs(words, texts):
        text = "".join(tokens)
        language = "zh" if HAN_CHAR.search(text) else "en"
        yield (group, identity, scheme, tokens_to_keys(tokens, lookup, scheme, codes),
               text, language, "top1", "ranked", "", "0", "", "", "", "T81", "")
    if include_hot:
        for term in read_words(WORDS):
            if term.kind == "pinyin" and term.tier in ("常用", "一般"):
                group = "hot_common_zh" if term.tier == "常用" else "hot_general"
                lane = "zh" if term.tier == "常用" else "ranked"
                yield (group, term.word, scheme, pinyin_keys(reading_syllables(term.reading), scheme, codes),
                       term.word, "zh", "top1", lane, "", "0", "", "", "", "T81", "")


def measure(cli, dictionaries, lexicon, raw, output, directory=EVAL, include_hot=False):
    codes = pinyin_codes()
    lookup = reading_lookup(lexicon, raw, codes)
    summary = {}
    header = ("scheme", "set", "id", "keys", "expected", "first", "rank")
    for label, dictionary in dictionaries:
        groups = summary[label] = {}
        results = []
        for scheme in SCHEMES:
            rows = list(probes(scheme, codes, lookup, directory, include_hot))
            path = output / f"{scheme}-probes.tsv"
            write_tsv(path, EVAL_HEADER, rows)
            counts = defaultdict(lambda: [0] * 4)
            for row, (first, rank) in zip(rows, evaluate(cli, dictionary, output / label, scheme, path, rows),
                                          strict=True):
                group, identity, _, keys, expected = row[:5]
                results.append((scheme, group, identity, keys, expected, first, rank or ""))
                count = counts[group]
                count[0] += 1
                for index, cutoff in enumerate((1, 3, PAGE_SIZE), 1):
                    count[index] += rank is not None and rank <= cutoff
            groups[scheme] = {name: dict(zip(("total", "top1", "top3", "page1"), count, strict=True))
                              for name, count in counts.items()}
            print(label, scheme, {name: [f"{n}/{c[0]} ({n / c[0]:.2%})" for n in c[1:]]
                                  for name, c in counts.items()}, flush=True)
        write_tsv(output / f"{label}-ranks.tsv", header, results)
        write_tsv(output / f"{label}-missing-page1.tsv", header,
                  (row for row in results if not row[-1] or row[-1] > PAGE_SIZE))
        if include_hot:
            write_tsv(output / f"{label}-hot-misses.tsv", header,
                      (row for row in results
                       if row[1].startswith("hot_") and
                       (not row[-1] or row[-1] > (3 if row[1] == "hot_common_zh" else PAGE_SIZE))))
    write_json(output / "summary.json", summary)


if __name__ == "__main__":
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--before", type=Path, default=home / "dict")
    parser.add_argument("--after", type=Path)
    parser.add_argument("--lexicon", type=Path, default=home / "rebuild-t80/build/zh_lexicon_merged.tsv")
    parser.add_argument("--raw", type=Path, default=home / "raw")
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81/daily-eval")
    parser.add_argument("--include-hot", action="store_true")
    args = parser.parse_args()
    dictionaries = [("before", args.before.resolve())]
    if args.after:
        dictionaries.append(("after", args.after.resolve()))
    measure(args.cli.resolve(), dictionaries, args.lexicon, args.raw, args.output.resolve(),
            include_hot=args.include_hot)
