"""Prepare and score the T83 development set and audit direct homophone ranks."""

import argparse
import json
import re
from collections import defaultdict
from pathlib import Path

from tools.data.chinese import HAN_RUN
from tools.data.storage import ROOT, cache_home, read_tsv, write_tsv
from tools.data.verify_zh_internet import EVAL_HEADER, run
from tools.data.zh_common_frequency import PERSON_SOURCE, WHOLE_INPUT_ONLY, character_bonuses
from tools.data.zh_internet import BIGRAM, LEXICON
from tools.data.zh_phrase_model import DEVELOPMENT, SCENES
from tools.data.zh_web_words import READINGS, best_readings, suggest_reading
from tools.eval.encoding import pinyin_codes, pinyin_keys, reading_syllables

EXAMPLES = {
    "没电了": "mei dian le", "加个蛋": "jia ge dan", "叠衣服": "die yi fu",
    "订酒店": "ding jiu dian", "戒奶茶": "jie nai cha", "称一下": "cheng yi xia",
    "堵死了": "du si le", "挤地铁": "ji di tie",
}
DEV_READINGS = ROOT / "tools/eval/zh_phrase_development_readings.tsv"
SHORT_COMBINATIONS = ROOT / "tools/eval/zh_phrase_short_combinations.tsv"


def prepare(baseline, raw, output):
    codes = pinyin_codes()
    inventory = set.intersection(*(set(mapping) for mapping in codes.values()))
    known = best_readings(read_tsv(baseline / LEXICON), raw, inventory)
    overrides = {word: reading_syllables(reading) for word, reading, _ in read_tsv(READINGS)}
    if DEV_READINGS.exists():
        overrides.update((word, reading_syllables(reading)) for word, reading in read_tsv(DEV_READINGS))
    cases = []
    readings = []
    seen = set()
    for group, rows in (("daily-dialogue", read_tsv(DEVELOPMENT)),
                        ("required-examples", (("T83", text) for text in EXAMPLES))):
        for scene, text in rows:
            for span in HAN_RUN.findall(text):
                if span in seen:
                    continue
                seen.add(span)
                reading = (reading_syllables(EXAMPLES[span]) if span in EXAMPLES
                           else suggest_reading(span, known, overrides))
                if len(reading) != len(span) or not inventory.issuperset(reading):
                    raise ValueError(f"Review the evaluation reading: {span} {reading}")
                subset = ("daily-short" if 4 <= len(span) <= 7 else "daily-long") if group == "daily-dialogue" else group
                cases.append((subset, str(len(cases) + 1), "xiaohe", pinyin_keys(reading, "xiaohe", codes),
                              span, "zh", "top1", "ranked", "", "0", "", "", "", f"T83 自编 / {scene}", ""))
                readings.append((scene, span, " ".join(reading)))
    write_tsv(output / "development.tsv", EVAL_HEADER, cases)
    write_tsv(output / "development-readings.tsv", ("scene", "text", "reading"), readings)


def violations(rows, bonuses, weight):
    """Count readings with a ≥3x frequency inversion in the direct word score."""
    groups = defaultdict(dict)
    for word, raw, value, source in rows:
        if len(word) not in (2, 3) or source == PERSON_SOURCE or source.endswith(WHOLE_INPUT_ONLY):
            continue
        frequency = float(value)
        reading = reading_syllables(raw)
        if frequency > 0:
            groups[reading][word] = max(groups[reading].get(word, 0), frequency)
    for reading, words in sorted(groups.items()):
        ranked = sorted(words, key=lambda word: (-(words[word] * bonuses.get(word, 1) ** weight), word))
        if not ranked:
            continue
        weakest = ranked[0]
        for word in ranked[1:]:
            if words[word] >= 3 * words[weakest]:
                yield " ".join(reading), weakest, word, words[weakest], words[word]
                break
            if words[word] < words[weakest]:
                weakest = word


def score(cli, baseline_cli, output, before, after):
    sets = output / "development.tsv"
    evaluated = []
    for exe, dictionary in ((baseline_cli, before), (cli, after)):
        result = run(exe, output, "eval", "--set", sets, "--scheme", "xiaohe", "--dict", "full",
                     "--dict-dir", dictionary / "dict", "--feedback-dict", "selected")
        folder = Path(result.strip().splitlines()[-1].removeprefix("Run directory: "))
        evaluated.append(json.loads((folder / "run.json").read_text("utf-8")))
        print(result, end="")
    first, second = evaluated
    for group in first["sets"]:
        if first["sets"][group]["fingerprint"] != second["sets"][group]["fingerprint"]:
            raise ValueError(f"Compared different evaluation inputs: {group}")
    required = {row["expected"]: row for row in second["failures"] if row["set"] == "required-examples"}
    for word in EXAMPLES:
        failure = required.get(word)
        print(word, f"rank {failure['rank']}" if failure else "rank 1",
              [row["text"] for row in failure["candidates"][:3]] if failure else "")


def replay_lengths(cli, output, dictionary, readings, short):
    if short:
        vocabulary = {row[0] for row in read_tsv(dictionary / "build" / LEXICON)}
        sources = [row[0] for row in read_tsv(SCENES)] + [row[1] for row in read_tsv(DEVELOPMENT)]
        cases = list(read_tsv(SHORT_COMBINATIONS))
        for text, _ in cases:
            if text in vocabulary or not any(text in row for row in sources):
                raise ValueError(f"Short combination must come from the test sources and be absent: {text}")
    else:
        cases = [(text, reading) for _, text, reading in read_tsv(readings) if len(text) >= 4]
    codes = pinyin_codes()
    results = []
    # Keep the Windows command line below its limit and reset composition between cases.
    for start in range(0, len(cases), 100):
        batch = cases[start:start + 100]
        keys = [pinyin_keys(reading_syllables(reading), "xiaohe", codes) for _, reading in batch]
        stdout = run(cli, dictionary, "session", "--scheme", "xiaohe", "--dict", "full",
                     *(part + "{esc}" for part in keys))
        steps = []
        for line in stdout.splitlines():
            if not line.startswith(" "):
                steps.append([])
            elif match := re.match(r"\s+\d+\. (.*) \[(Chinese|English|Japanese)\] reading=", line):
                steps[-1].append(match[1])
        if len(steps) != sum(len(part) + 1 for part in keys):
            raise ValueError("Session replay lost key events")
        offset = 0
        for (text, reading), sequence in zip(batch, keys, strict=True):
            typed = steps[offset:offset + len(sequence)]
            offset += len(sequence) + 1
            assert len(sequence) == 2 * len(text)
            states = [step[0] if step else "" for step in typed[1::2]]
            flips = [i + 1 for i, (previous, current) in enumerate(zip(states, states[1:]), 1)
                     if previous == text[:i] and not current.startswith(previous)]
            final = typed[-1]
            rank = final.index(text) + 1 if text in final else 0
            results.append((text, reading, sequence, rank, len(flips),
                            " ".join(map(str, flips)), " / ".join(final[:6])))
    write_tsv(output / ("short.tsv" if short else "lengths.tsv"),
              ("text", "reading", "keys", "rank", "flips", "flip_syllables", "first_six"), results)
    for label, group in (
        (("2", [row for row in results if len(row[0]) == 2]),
         ("3", [row for row in results if len(row[0]) == 3])) if short else
        (("4-7", [row for row in results if len(row[0]) <= 7]),
         ("8+", [row for row in results if len(row[0]) >= 8]))
    ):
        print(f"{label}: {len(group)} cases, top1 {sum(row[3] == 1 for row in group)}, "
              f"top6 {sum(1 <= row[3] <= 6 for row in group)}, flips {sum(row[4] for row in group)}")


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=home / "rebuild-t83/evaluation")
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t81c")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("prepare")
    rank = commands.add_parser("homophones")
    rank.add_argument("candidate", type=Path)
    rank.add_argument("--candidate-weight", type=float, default=0)
    scores = commands.add_parser("score")
    scores.add_argument("cli", type=Path)
    scores.add_argument("baseline_cli", type=Path)
    scores.add_argument("candidate", type=Path)
    replay = commands.add_parser("replay-lengths")
    replay.add_argument("cli", type=Path)
    replay.add_argument("dictionary", type=Path)
    replay.add_argument("--readings", type=Path,
                        default=home / "rebuild-t83/evaluation/development-readings.tsv")
    replay.add_argument("--short", action="store_true")
    args = parser.parse_args()
    if args.command == "prepare":
        prepare(args.baseline / "build", home / "raw", args.output)
    elif args.command == "score":
        score(args.cli.resolve(), args.baseline_cli.resolve(), args.output.resolve(),
              args.baseline.resolve(), args.candidate.resolve())
    elif args.command == "replay-lengths":
        replay_lengths(args.cli.resolve(), args.output.resolve(), args.dictionary.resolve(),
                       args.readings.resolve(), args.short)
    else:
        for label, base, weight in (("before", args.baseline, 1.0),
                                    ("after", args.candidate, args.candidate_weight)):
            build = base / "build"
            write_tsv(args.output / f"homophones-{label}.tsv",
                      ("pinyin", "earlier", "later", "earlier_frequency", "later_frequency"),
                      violations(read_tsv(build / LEXICON), character_bonuses(build / BIGRAM), weight))


if __name__ == "__main__":
    main()
