"""Cargo environment for distributable binaries, without paths from this machine."""

import argparse
import os
from pathlib import Path


def release_environment(root):
    """Remap local paths, because panic locations in dependencies embed them."""
    env = os.environ.copy()
    encoded = env.get("CARGO_ENCODED_RUSTFLAGS")
    flags = encoded.split("\x1f") if encoded else []
    if encoded is None:
        flags = env.get("RUSTFLAGS", "").split()
    cargo_home = Path(env.get("CARGO_HOME") or Path.home() / ".cargo").resolve()
    for path, replacement in ((Path.home(), "/build-home"), (cargo_home, "/cargo"), (root, "/workspace")):
        for spelling in dict.fromkeys((str(path), path.as_posix())):
            flags.append(f"--remap-path-prefix={spelling}={replacement}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return env


def require_no_local_paths(path):
    data = path.read_bytes().lower()
    for spelling in {str(Path.home()), Path.home().as_posix()}:
        if any(spelling.lower().encode(encoding) in data for encoding in ("utf-8", "utf-16-le")):
            raise ValueError(f"{path.name} contains a path from this machine")


def main():
    """Shell scripts read the flags from stdout and check the linked files afterwards."""
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("rustflags", help="print the value for CARGO_ENCODED_RUSTFLAGS")
    commands.add_parser("check", help="fail if a file contains a local path").add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    if args.command == "rustflags":
        print(release_environment(Path(__file__).resolve().parents[1])["CARGO_ENCODED_RUSTFLAGS"])
        return
    try:
        for path in args.files:
            require_no_local_paths(path)
    except (OSError, ValueError) as exc:
        parser.exit(1, f"build_environment: {exc}\n")


if __name__ == "__main__":
    main()
