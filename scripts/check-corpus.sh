#!/usr/bin/env bash
# 金标语料重建 / 校验脚本。
#
# 用法：
#   scripts/check-corpus.sh              校验 tests/corpus 与当前引擎输出一致（只读）
#   scripts/check-corpus.sh --generate   用真实引擎重新录制 tests/corpus，再校验
#   scripts/check-corpus.sh --parity     校验后再运行 xtask parity --strict
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if ! command -v cargo >/dev/null 2>&1 && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
    export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target-work/corpus}"

MODE="${1:-check}"
case "$MODE" in
    check|--check|--generate|generate|--parity|parity) ;;
    *)
        echo "usage: scripts/check-corpus.sh [--generate|--parity]" >&2
        exit 2
        ;;
esac

cd "$ROOT/tests/golden-gen"

if [ "$MODE" = "--generate" ] || [ "$MODE" = "generate" ]; then
    echo "[corpus] regenerating tests/corpus from real Engine::with_dicts outputs ..."
    cargo run -q -- generate
fi

echo "[corpus] verifying tests/corpus via cyime-replay ..."
cargo run -q -- check

if [ "$MODE" = "--parity" ] || [ "$MODE" = "parity" ]; then
    echo "[corpus] running xtask parity --strict ..."
    cd "$ROOT"
    cargo run -q -p xtask -- parity --strict
fi
