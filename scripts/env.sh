#!/bin/sh
# Usage (macOS / Linux, from repo root):  . scripts/env.sh
# Keeps build outputs and large data OUTSIDE the repo (the repo must stay small).

if [ -z "${FUSION_IME_HOME:-}" ]; then
    case "$(uname -s)" in
        Darwin) FUSION_IME_HOME="$HOME/Library/Caches/fusion-ime" ;;
        *)      FUSION_IME_HOME="${XDG_CACHE_HOME:-$HOME/.cache}/fusion-ime" ;;
    esac
fi
export FUSION_IME_HOME
mkdir -p "$FUSION_IME_HOME"

# Give each task copy and linked worktree its own build and web trial directories.
# Any other copy under FUSION_IME_HOME (for example validation/<name>) also gets its own
# target dir: Cargo hashes workspace members by relative path, so two copies of the repo in
# one target dir overwrite each other's artifacts and fingerprints.
fusion_checkout_suffix=
fusion_home_root=$(cd "$FUSION_IME_HOME" && pwd -P)
fusion_work_root=$fusion_home_root/work
fusion_pwd=$(pwd -P)
case "$fusion_pwd/" in
    "$fusion_work_root"/*)
        fusion_rel=${fusion_pwd#"$fusion_work_root"/}
        fusion_checkout_suffix="-${fusion_rel%%/*}"
        ;;
    "$fusion_home_root"/*)
        fusion_rel=${fusion_pwd#"$fusion_home_root"/}
        fusion_checkout_suffix="-$(printf '%s' "$fusion_rel" | tr '/' '-')"
        ;;
    *)
        # A linked git worktree (for example .claude/worktrees/<name>) has a .git file, not a
        # directory. It must not share the main checkout's target dir either.
        if [ -f "$fusion_pwd/.git" ]; then
            fusion_checkout_suffix="-wt-${fusion_pwd##*/}"
        fi
        ;;
esac
export CARGO_TARGET_DIR="$FUSION_IME_HOME/target$fusion_checkout_suffix"
export FUSION_WEB_TRY_DIR="$FUSION_IME_HOME/web-try$fusion_checkout_suffix"
unset fusion_checkout_suffix fusion_home_root fusion_work_root fusion_pwd fusion_rel
export PYTHONDONTWRITEBYTECODE=1
# Swift / Clang module cache outside the default user cache, which the Codex sandbox cannot write.
export CLANG_MODULE_CACHE_PATH="$FUSION_IME_HOME/clang-module-cache"

mkdir -p "$CARGO_TARGET_DIR" "$FUSION_IME_HOME/raw" "$FUSION_IME_HOME/build" "$CLANG_MODULE_CACHE_PATH"

fusion_path_prepend() {
    if [ -d "$1" ]; then
        case ":$PATH:" in
            *":$1:"*) ;;
            *) PATH="$1:$PATH"; export PATH ;;
        esac
    fi
}
fusion_path_prepend /opt/homebrew/bin
# Homebrew Python 3.12 provides an unversioned "python" here (macOS has no "python" by default).
fusion_path_prepend /opt/homebrew/opt/python@3.12/libexec/bin
fusion_path_prepend "$HOME/.cargo/bin"
unset -f fusion_path_prepend

echo "FUSION_IME_HOME    = $FUSION_IME_HOME"
echo "CARGO_TARGET_DIR   = $CARGO_TARGET_DIR"
echo "FUSION_WEB_TRY_DIR = $FUSION_WEB_TRY_DIR"
