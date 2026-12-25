#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
export XDG_RUNTIME_DIR=$work WAYLAND_DISPLAY=cyime-check
unset WAYLAND_SOCKET
ui=addon/fcitx5-cyime-ui
xml=$ui/protocols/plasma-window-management.xml
wayland-scanner server-header "$xml" "$work/server.h"
wayland-scanner client-header "$xml" "$work/plasma-window-management-client-protocol.h"
wayland-scanner private-code "$xml" "$work/protocol.c"
cc -c "$work/protocol.c" -o "$work/protocol.o"
c++ -std=c++20 -g -fsanitize=address -fno-omit-frame-pointer -DCYIME_UI_HAVE_WAYLAND \
    -I"$work" -I"$ui" "$ui/wayland_window_tracker.cpp" scripts/checks/wayland.cpp "$work/protocol.o" \
    $(pkg-config --cflags --libs wayland-client wayland-server Fcitx5Utils) -o "$work/check"
ASAN_OPTIONS=detect_leaks=1 timeout 6 "$work/check"
