"""Apply reviewed whole-word reading corrections to the merged Chinese lexicon."""

from .storage import ROOT, read_tsv

FIXES = ROOT / "data/zh_reading_fixes.tsv"
REPLACE, ADD = "替换", "补充"


def canonical(reading):
    return reading.replace("lue", "lve").replace("nue", "nve")


def load(path=FIXES):
    fixes = {}
    for word, old, new, action, reason in read_tsv(path):
        if (action not in {REPLACE, ADD} or not reason or old == new or (word, old) in fixes
                or not len(word) == len(old.split()) == len(new.split())):
            raise ValueError(f"Invalid or duplicate reading correction: {word} {old}")
        fixes[word, old] = new, action
    return fixes


def apply(rows, fixes):
    """Replace a wrong reading, or add a second accepted one at the same frequency."""
    rows = list(rows)
    pending = dict(fixes)
    while pending:
        present = {(word, canonical(reading)) for word, reading, *_ in rows}
        matched = pending.keys() & present
        if not matched:
            raise ValueError(f"Reading corrections match no lexicon entry: {sorted(pending)[:5]}")
        updated = []
        for word, reading, *rest in rows:
            new, action = pending.get((word, canonical(reading)), (None, None))
            if action != REPLACE:
                updated.append((word, reading, *rest))
            if new and (word, new) not in present:
                present.add((word, new))
                updated.append((word, new, *rest))
        rows = updated
        for key in matched:
            del pending[key]
    yield from rows
