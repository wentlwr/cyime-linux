#!/usr/bin/env bash
# 互操作夹具校验：校验并恢复 portable 备份样例（settings/speech_tuning/user_dict/legacy）。
# 所有状态写入临时 CYIME_HOME，不触碰用户真实配置。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if ! command -v cargo >/dev/null 2>&1 && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
    export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target-work/verify}"

BIN_DIR="$CARGO_TARGET_DIR/debug"
if [ ! -x "$BIN_DIR/cyime" ]; then
    echo "[interop] building cyime ..."
    (cd "$ROOT" && cargo build -q -p cyime-cli --bin cyime)
fi
export PATH="$BIN_DIR:$PATH"

TMP="$(mktemp -d)"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

export CYIME_HOME="$TMP/home"
mkdir -p "$CYIME_HOME"

PORTABLE="$ROOT/tests/interop/portable-backup.sample.json"

echo "[interop] backup verify + restore"
cyime --offline backup verify "$PORTABLE" | grep -q 'ok' || { echo "backup verify failed" >&2; exit 1; }
cyime --offline backup restore "$PORTABLE" --mode merge >/dev/null
test -f "$CYIME_HOME/config/cyime/config.toml"
test -f "$CYIME_HOME/data/cyime/speech_tuning/speech_tuning.json"
test -f "$CYIME_HOME/data/cyime/user_dict.json"
grep -q 'schema = "rime_ice"' "$CYIME_HOME/config/cyime/config.toml"
grep -q 'page_size = 9' "$CYIME_HOME/config/cyime/config.toml"

echo "[interop] ok"
