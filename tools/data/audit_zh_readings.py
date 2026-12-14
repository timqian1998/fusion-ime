"""Group Chinese lexicon readings by polyphonic character and flag subword conflicts."""

import argparse
from collections import defaultdict
from pathlib import Path

from .chinese import HAN_RUN
from .storage import cache_home, read_tsv, write_tsv
from .zh_common_frequency import WHOLE_INPUT_ONLY
from .zh_internet import LEXICON
from .zh_reading_fixes import canonical

GROUP_HEADER = ("character", "syllable", "word", "position", "reading", "ppm", "source")
CONFLICT_HEADER = (*GROUP_HEADER, "subword", "subword_start", "substring_reading", "known_readings")


def audit(rows, threshold=0.2e-6):
    index = defaultdict(set)
    reviewed = []
    for word, reading, frequency, source in rows:
        syllables = tuple(canonical(reading).split())
        if not HAN_RUN.fullmatch(word) or len(word) != len(syllables):
            continue
        index[word].add(syllables)
        frequency = float(frequency)
        if (len(word) >= 2 and frequency >= threshold
                and source.removesuffix(WHOLE_INPUT_ONLY) != "aosp-pinyinime"):
            reviewed.append((word, syllables, frequency, source))
    groups, conflicts = [], []
    for word, syllables, frequency, source in reviewed:
        positions = {}
        for position, (char, syllable) in enumerate(zip(word, syllables, strict=True)):
            if len(index[char]) > 1:
                detail = char, syllable, word, position + 1, " ".join(syllables), f"{frequency * 1e6:.6g}", source
                positions[position] = detail
                groups.append(detail)
        for start in range(len(word) - 1):
            for end in range(start + 2, len(word) + 1):
                if start == 0 and end == len(word):
                    continue
                child = word[start:end]
                readings = index.get(child)
                actual = syllables[start:end]
                if not readings or actual in readings:
                    continue
                differences = [tuple(a != b for a, b in zip(actual, known, strict=True))
                               for known in readings]
                closest = min(map(sum, differences))
                closest_masks = [mask for mask in differences if sum(mask) == closest]
                for position, detail in positions.items():
                    if (start <= position < end
                            and any(mask[position - start] for mask in closest_masks)):
                        conflicts.append((*detail, child, start + 1, " ".join(actual),
                                          " / ".join(" ".join(r) for r in sorted(readings))))
    return sorted(set(groups)), sorted(set(conflicts))


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lexicon", type=Path, nargs="?", default=home / "build" / LEXICON)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--minimum-ppm", type=float, default=0.2)
    args = parser.parse_args()
    if args.minimum_ppm < 0:
        parser.error("Minimum frequency cannot be negative")
    groups, conflicts = audit(read_tsv(args.lexicon), args.minimum_ppm * 1e-6)
    write_tsv(args.output / "polyphones.tsv", GROUP_HEADER, groups)
    write_tsv(args.output / "subword-conflicts.tsv", CONFLICT_HEADER, conflicts)
    print(f"{len(groups):,} polyphone positions, {len(conflicts):,} subword conflicts")


if __name__ == "__main__":
    main()
