#!/usr/bin/env python3
"""Keep build outputs out of the repo and catch accidental huge files (AGENTS.md section 5).

The user allows the project to be a few hundred MB, so the limits are generous;
their job is to catch mistakes (a stray target/ dir, a 2 GB dump), not to save MBs.

Run from anywhere:  python tools/check_size.py
Exit code 0 = OK, 1 = problems found.
"""
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

MAX_TOTAL = 300 * 1024 * 1024     # whole working tree, excluding .git
MAX_FILE = 100 * 1024 * 1024      # any single file (GitHub's hard per-file limit)
MAX_FIXTURES = 50 * 1024 * 1024   # data/fixtures/ in total

SKIP_DIRS = {".git", "__pycache__"}
FORBIDDEN_DIRS = {"target", "node_modules", ".venv", "venv", "DerivedData"}
FORBIDDEN_EXT = {".dll", ".exe", ".pdb", ".lib", ".obj", ".exp", ".ilk",
                 ".dylib", ".so", ".a", ".o"}
# Repo-relative paths allowed to exceed MAX_FILE. Add an entry only with a reason.
ALLOW_LARGE: dict[str, str] = {}


def mb(n: int) -> str:
    return f"{n / 1024 / 1024:.2f} MB"


def main() -> int:
    total = fixtures = 0
    problems: list[str] = []
    sizes: list[tuple[int, str]] = []

    for dirpath, dirnames, filenames in os.walk(ROOT):
        rel_dir = Path(dirpath).relative_to(ROOT)
        kept = []
        for d in dirnames:
            if d in SKIP_DIRS:
                continue
            if d in FORBIDDEN_DIRS:
                problems.append(f"forbidden directory: {(rel_dir / d).as_posix()}")
                continue
            kept.append(d)
        dirnames[:] = kept

        for name in filenames:
            path = Path(dirpath) / name
            rel = path.relative_to(ROOT).as_posix()
            size = path.stat().st_size
            total += size
            sizes.append((size, rel))
            if path.suffix.lower() in FORBIDDEN_EXT:
                problems.append(f"build output in repo: {rel}")
            if size > MAX_FILE and rel not in ALLOW_LARGE:
                problems.append(f"file over {mb(MAX_FILE)}: {rel} ({mb(size)})")
            if rel.startswith("data/fixtures/"):
                fixtures += size

    if total > MAX_TOTAL:
        problems.append(f"working tree is {mb(total)}, limit {mb(MAX_TOTAL)}")
    if fixtures > MAX_FIXTURES:
        problems.append(f"data/fixtures is {mb(fixtures)}, limit {mb(MAX_FIXTURES)}")

    print(f"working tree (excluding .git): {mb(total)} / {mb(MAX_TOTAL)}")
    print(f"data/fixtures: {mb(fixtures)} / {mb(MAX_FIXTURES)}")
    print("largest files:")
    for size, rel in sorted(sizes, reverse=True)[:5]:
        print(f"  {mb(size):>9}  {rel}")

    if problems:
        print("\nFAILED:")
        for p in problems:
            print(f"  - {p}")
        return 1
    print("\nOK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
