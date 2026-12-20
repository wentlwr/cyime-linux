#!/usr/bin/env bash
# cyime daemon 冒烟：在临时 CYIME_HOME 中启动 daemon，ping/status 后停止并清理。
# 若 cyime 二进制尚不可构建则明确跳过（退出码 0）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if ! command -v cargo >/dev/null 2>&1 && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
    export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target-work/smoke}"
BIN_DIR="$CARGO_TARGET_DIR/debug"
CYIME="$BIN_DIR/cyime"

if [ ! -x "$CYIME" ]; then
    if command -v cargo >/dev/null 2>&1; then
        echo "[smoke] building cyime ..."
        if ! (cd "$ROOT" && cargo build -q -p cyime-cli --bin cyime); then
            echo "[smoke] FAIL: could not build cyime-cli" >&2
            exit 1
        fi
    else
        echo "[smoke] SKIP: cargo not available and no prebuilt cyime at $CYIME"
        exit 0
    fi
fi

TMP="$(mktemp -d)"
DAEMON_PID=""
cleanup() {
    if [ -n "$DAEMON_PID" ] && kill -0 "$DAEMON_PID" 2>/dev/null; then
        kill "$DAEMON_PID" 2>/dev/null || true
        for _ in $(seq 1 25); do
            kill -0 "$DAEMON_PID" 2>/dev/null || break
            sleep 0.2
        done
        kill -9 "$DAEMON_PID" 2>/dev/null || true
    fi
    rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

export CYIME_HOME="$TMP/home"
mkdir -p "$CYIME_HOME"

"$CYIME" --offline daemon >"$TMP/daemon.log" 2>&1 &
DAEMON_PID=$!

ready=0
for _ in $(seq 1 50); do
    if "$CYIME" --offline ping >"$TMP/ping.out" 2>/dev/null && grep -q 'pong' "$TMP/ping.out"; then
        ready=1
        break
    fi
    if ! kill -0 "$DAEMON_PID" 2>/dev/null; then
        break
    fi
    sleep 0.2
done

if [ "$ready" != 1 ]; then
    echo "[smoke] FAIL: daemon did not answer ping" >&2
    sed -n '1,40p' "$TMP/daemon.log" >&2 || true
    exit 1
fi

echo "[smoke] ping: $(cat "$TMP/ping.out")"
status_out="$("$CYIME" --offline status)"
echo "[smoke] status: $status_out"
echo "$status_out" | grep -q 'daemon running' || { echo "[smoke] FAIL: status does not report running" >&2; exit 1; }

kill "$DAEMON_PID"
for _ in $(seq 1 25); do
    kill -0 "$DAEMON_PID" 2>/dev/null || break
    sleep 0.2
done
if kill -0 "$DAEMON_PID" 2>/dev/null; then
    echo "[smoke] FAIL: daemon did not exit on SIGTERM" >&2
    exit 1
fi
wait "$DAEMON_PID" 2>/dev/null || true
DAEMON_PID=""

after="$("$CYIME" --offline status 2>&1 || true)"
echo "[smoke] after stop: $after"
echo "$after" | grep -q 'not running' || { echo "[smoke] FAIL: daemon still reports running/unknown" >&2; exit 1; }

echo "[smoke] ok"
