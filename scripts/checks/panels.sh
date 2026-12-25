#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
export XDG_RUNTIME_DIR=$work QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
c++ -fPIC -std=c++20 -Iaddon/fcitx5-cyime-ui scripts/checks/panels.cpp $(pkg-config --cflags --libs Qt6Quick) -o "$work/check"
"$work/check"
