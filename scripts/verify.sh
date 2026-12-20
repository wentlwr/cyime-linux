#!/usr/bin/env bash
# 端到端验证：工作区测试、金标 parity、范围审计、语料、portable 备份夹具、打包布局与 daemon 冒烟。
#
# 用法：scripts/verify.sh
# 环境变量：CARGO_TARGET_DIR 可覆盖构建目录（默认 <repo>/target-work/verify）。
# 退出码：任一步失败即非 0；audit-scope 若发现移动端专属特性残留也会失败。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if ! command -v cargo >/dev/null 2>&1 && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
    export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target-work/verify}"
cd "$ROOT"

step() { printf '\n==== %s ====\n' "$*"; }

step "cargo test --workspace"
cargo test --workspace

step "xtask parity --strict"
cargo run -q -p xtask -- parity --strict

step "xtask audit-scope"
cargo run -q -p xtask -- audit-scope

step "golden corpus check"
bash scripts/check-corpus.sh

step "interop portable backup fixture"
bash tests/interop/verify.sh

step "packaging layout (source)"
if [ -f "$ROOT/packaging/check-layout.sh" ]; then
    bash "$ROOT/packaging/check-layout.sh" --source
else
    echo "packaging/check-layout.sh not present; skipped"
fi

step "daemon smoke"
bash scripts/smoke-daemon.sh

printf '\n[verify] all steps passed\n'
