"""Replay the T81b data change on fixed T09, learning, and whole-word probes."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor
from itertools import product
from pathlib import Path

from tools.data.storage import cache_home, write_json, write_tsv
from tools.data.verify_whole_words import measure, readings, sample_requests, write_samples
from tools.data import verify_whole_words
from tools.data.verify_zh_internet import hardlink, run
from tools.data.zh_internet import LEXICON

from .encoding import SCHEMES, pinyin_codes, pinyin_keys


def run_path(log):
    line = log.strip().splitlines()[-1]
    if not line.startswith("Run directory: "):
        raise ValueError("Missing evaluation run directory")
    return Path(line.removeprefix("Run directory: "))


def t09(cli, before, after, output, home, languages):
    sets = home / "eval/sets"
    public = output / "public-inputs"
    for path in sets.glob("*.tsv"):
        if path.name not in {"feedback.tsv", "zh_sentences_tatoeba.tsv"}:
            hardlink(path, public / path.name)

    def compare(job):
        part, scheme, mode = job
        directory = output / part / scheme / mode
        source, suffix = ((public, Path("dict")) if part == "public" else
                          (sets / "zh_sentences_tatoeba.tsv", Path("engine-holdout/dict")))
        paths = []
        for label, root in (("before", before), ("after", after)):
            paths.append(run_path(run(cli, directory / label, "eval", "--set", source,
                                      "--dict", "full", "--dict-dir", root / suffix,
                                      "--scheme", scheme, "--languages", mode,
                                      "--feedback-dict", "selected")) / "run.json")
        diff = run(cli, directory, "eval-diff", *paths)
        (directory / "diff.md").write_text(diff, encoding="utf-8", newline="\n")
        old, new = (json.loads(path.read_text("utf-8")) for path in paths)
        failed = {(record["set"], record["id"]) for record in old["failures"]}
        losses = [(part, scheme, mode, row["set"], row["id"], row["keys"], row["expected"],
                   row["candidates"][0]["text"] if row["candidates"] else "")
                  for row in new["failures"] if (row["set"], row["id"]) not in failed]
        print(*job, len(losses), "new failures", flush=True)
        return (part, scheme, mode, *paths, len(losses)), losses

    with ThreadPoolExecutor(max_workers=3) as pool:
        results = list(pool.map(compare, product(("public", "holdout"), SCHEMES, languages)))
    write_tsv(output / "runs.tsv", ("part", "scheme", "languages", "before", "after", "new_failures"),
              (row for row, _ in results))
    write_tsv(output / "new-failures.tsv", ("part", "scheme", "languages", "set", "id",
                                           "keys", "expected", "first"),
              (row for _, rows in results for row in rows))


def learning(cli, before, after, output, home):
    sets = home / "eval/holdout/t27-sets"

    def replay(label, root, mode):
        return run_path(run(
            cli, output / label / mode, "eval-learning", "--dev", home / "experiments/t28/dev.tsv",
            "--dict-dir", root / "engine-holdout/dict", "--t09-sets", sets, "--words", sets / "zh_words.tsv",
            *(("--phrases",) if mode == "phrases" else ()),
        ))

    paths = {mode: {label: str(replay(label, root, mode)) for label, root in
                    (("before", before), ("after", after))}
             for mode in ("repeat", "phrases")}
    write_json(output / "runs.json", paths)


def whole_words(cli, before, after, output, targets):
    output.mkdir(parents=True, exist_ok=True)
    codes = pinyin_codes()
    groups, words, characters = readings(targets / "build" / LEXICON, codes, 4e-7)
    requests = dict.fromkeys(
        verify_whole_words.Request(scheme, pinyin_keys(group, scheme, codes), "zh", "words")
        for scheme in SCHEMES for group in groups
    )
    requests.update(sample_requests(codes, "sample"))
    old = verify_whole_words.run(cli, output, before / "dict", requests, "before")
    new = verify_whole_words.run(cli, output, after / "dict", requests, "after")
    differences = measure(groups, words, characters, codes, old, new, output)
    write_samples(codes, old, new, output)
    return differences


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("t09", "t28", "t79"))
    parser.add_argument("cli", type=Path, help="Release CLI, or the Release whole_words test for T79")
    parser.add_argument("--before", type=Path, default=home / "rebuild-t81")
    parser.add_argument("--after", type=Path, default=home / "rebuild-t81b")
    parser.add_argument("--languages", nargs="+", choices=("all", "zh-en", "zh"), default=["all"])
    parser.add_argument("--targets", choices=("before", "after"), default="after",
                        help="T79 dictionary used to choose words above the common-word threshold")
    args = parser.parse_args()
    cli, before, after = args.cli.resolve(), args.before.resolve(), args.after.resolve()
    output = after / "verification" / args.mode
    if args.mode == "t09":
        t09(cli, before, after, output, home, args.languages)
    elif args.mode == "t28":
        learning(cli, before, after, output, home)
    else:
        output = output / f"targets-{args.targets}"
        targets = before if args.targets == "before" else after
        return int(whole_words(cli, before, after, output, targets) != 0)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
