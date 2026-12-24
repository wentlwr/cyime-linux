#!/usr/bin/env bash
# Build a local librime prefix for cyime-rime-sys's optional `librime` feature.
#
# Usage:
#   scripts/build-librime.sh                 # clone pinned tag + build + install
#   LIBRIME_REF=1.11.2 PREFIX=/opt/librime scripts/build-librime.sh
#   CYIME_LIBRIME_SOURCE_DIR=/path/to/librime scripts/build-librime.sh
#
# After a successful build:
#   export CYIME_LIBRIME_DIR="$PREFIX"
#   CARGO_TARGET_DIR=target-work/native cargo build -p cyime-rime-sys --features librime
#
# Requirements: git, cmake >= 3.12, a C++17 compiler, ninja (or make), and network
# access to GitHub when cloning. Dependencies (leveldb, marisa-trie, opencc,
# yaml-cpp, ...) are librime's own git submodules and are fetched with
# `--recurse-submodules`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

PREFIX="${PREFIX:-${ROOT_DIR}/target-work/librime}"
BUILD_DIR="${BUILD_DIR:-${ROOT_DIR}/target-work/librime-build}"
SRC_DIR="${CYIME_LIBRIME_SOURCE_DIR:-${ROOT_DIR}/target-work/librime-src}"

# Pinned librime release. The wrapper in native/cyime-native/librime only uses
# the stable RimeApi (schema, key processing, context/candidates, commit,
# candidate list, options), so stock librime works without local patch files.
LIBRIME_REPO="${LIBRIME_REPO:-https://github.com/rime/librime.git}"
LIBRIME_REF="${LIBRIME_REF:-1.11.2}"

# Optional plugins (librime's own plugin mechanism). Set SKIP_PLUGINS=1 to skip.
SKIP_PLUGINS="${SKIP_PLUGINS:-0}"
# Plugin commits are pinned; override *_REF explicitly to test another revision.
LUA_REPO="${LUA_REPO:-https://github.com/hchunhui/librime-lua.git}"
LUA_REF="${LUA_REF:-e4f42df4b6fe12c448926cf6d0a46fe594d92d9f}"
OCTAGRAM_REPO="${OCTAGRAM_REPO:-https://github.com/lotem/librime-octagram.git}"
OCTAGRAM_REF="${OCTAGRAM_REF:-57d18b9f58e5284bd891d559f6bdd16cf60341e9}"
PREDICT_REPO="${PREDICT_REPO:-https://github.com/rime/librime-predict.git}"
PREDICT_REF="${PREDICT_REF:-920bd41ebf6f9bf6855d14fbe80212e54e749791}"

BUILD_TYPE="${BUILD_TYPE:-Release}"
JOBS="${JOBS:-$(nproc 2>/dev/null || echo 4)}"

log() { printf '[build-librime] %s\n' "$*" >&2; }

need() {
  if ! command -v "$1" >/dev/null 2>&1; then
    log "missing required tool: $1"
    exit 1
  fi
}
need git
need cmake

if ! command -v ninja >/dev/null 2>&1 && ! command -v make >/dev/null 2>&1; then
  log "missing build tool: install ninja-build or make"
  exit 1
fi

clone_pinned() {
  local repo="$1" ref="$2" dest="$3"
  if [ -d "$dest/.git" ]; then
    log "updating $dest (ref $ref)"
    if ! git -C "$dest" fetch --depth 1 origin "$ref"; then
      log "failed to fetch pinned ref $ref from $repo"
      exit 1
    fi
    git -C "$dest" checkout --detach FETCH_HEAD
  else
    if [ -e "$dest" ]; then
      if [ -d "$dest" ] && [ -z "$(ls -A "$dest" 2>/dev/null)" ]; then
        rmdir "$dest"
      else
        log "refusing to overwrite non-empty non-git path: $dest"
        exit 1
      fi
    fi
    log "cloning $repo @ $ref -> $dest"
    mkdir -p "$dest"
    git -C "$dest" init
    git -C "$dest" remote add origin "$repo"
    git -C "$dest" fetch --depth 1 origin "$ref"
    git -C "$dest" checkout --detach FETCH_HEAD
  fi
}

if [ -n "${CYIME_LIBRIME_SOURCE_DIR:-}" ]; then
  if [ ! -f "${SRC_DIR}/CMakeLists.txt" ]; then
    log "CYIME_LIBRIME_SOURCE_DIR=${SRC_DIR} has no CMakeLists.txt"
    exit 1
  fi
  log "using existing librime source tree: ${SRC_DIR}"
else
  clone_pinned "$LIBRIME_REPO" "$LIBRIME_REF" "$SRC_DIR"
  log "initializing librime submodules"
  git -C "$SRC_DIR" submodule update --init --recursive --depth 1
fi

if [ "$SKIP_PLUGINS" != "1" ]; then
  mkdir -p "${SRC_DIR}/plugins"
  if [ ! -d "${SRC_DIR}/plugins/librime-lua/.git" ]; then
    clone_pinned "$LUA_REPO" "$LUA_REF" "${SRC_DIR}/plugins/librime-lua"
  fi
  if [ ! -d "${SRC_DIR}/plugins/librime-octagram/.git" ]; then
    clone_pinned "$OCTAGRAM_REPO" "$OCTAGRAM_REF" "${SRC_DIR}/plugins/librime-octagram"
  fi
  if [ ! -d "${SRC_DIR}/plugins/librime-predict/.git" ]; then
    clone_pinned "$PREDICT_REPO" "$PREDICT_REF" "${SRC_DIR}/plugins/librime-predict"
  fi
fi

GENERATOR=()
if command -v ninja >/dev/null 2>&1; then
  GENERATOR=(-G Ninja)
fi

log "configuring librime -> ${BUILD_DIR} (prefix ${PREFIX})"
cmake -S "$SRC_DIR" -B "$BUILD_DIR" "${GENERATOR[@]}" \
  -DCMAKE_BUILD_TYPE="$BUILD_TYPE" \
  -DCMAKE_INSTALL_PREFIX="$PREFIX" \
  -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
  -DENABLE_LOGGING=OFF \
  -DENABLE_ASAN=OFF \
  -DENABLE_THREADING=ON \
  -DENABLE_TIMESTAMP=OFF \
  -DBUILD_TEST=OFF

log "building librime (-j${JOBS})"
cmake --build "$BUILD_DIR" --parallel "$JOBS"

log "installing librime to ${PREFIX}"
cmake --install "$BUILD_DIR"

log "done. Next steps:"
log "  export CYIME_LIBRIME_DIR=\"${PREFIX}\""
