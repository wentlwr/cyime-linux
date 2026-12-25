#!/usr/bin/env bash
# CyIME 安装布局校验脚本（离线，不联网）。
#
# 用法：
#   packaging/check-layout.sh [--source] [--list | --list-data] [--root DIR] [DESTDIR]
#
#   --source       校验源码仓库内应存在的文件（data/themes、packaging/* 等）
#   --list         仅打印期望的文件清单（每行一个）
#   --list-data    仅打印安装资源清单（相对 data/）
#   --root DIR     安装根目录/暂存目录（等价于 DESTDIR；默认 $DESTDIR 或 /）
#   CYIME_PREFIX   安装前缀（默认 /usr）
#   CYIME_LIBDIR   库目录（相对前缀或绝对路径；未设置时自动尝试
#                  lib/x86_64-linux-gnu、lib/aarch64-linux-gnu、lib64、lib）
#
# 退出码：0 全部存在；1 有缺失文件；2 参数错误。
set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

MODE="install"
LIST_ONLY=0
ROOT="${DESTDIR:-}"
while [ $# -gt 0 ]; do
    case "$1" in
        --source) MODE="source" ;;
        --list) LIST_ONLY=1 ;;
        --list-data) MODE="data" ;;
        --root)
            [ $# -ge 2 ] || { echo "check-layout: --root 需要一个目录参数" >&2; exit 2; }
            ROOT="$2"
            shift
            ;;
        -h|--help)
            sed -n '2,17p' "$0"
            exit 0
            ;;
        -*)
            echo "check-layout: 未知参数 $1" >&2
            exit 2
            ;;
        *) ROOT="$1" ;;
    esac
    shift
done

PREFIX="${CYIME_PREFIX:-/usr}"
ROOT="${ROOT%/}"

missing=0
checked=0

report() {
    # report <path> <kind: file|dir>
    local path="$1" kind="$2"
    checked=$((checked + 1))
    if [ "$LIST_ONLY" = 1 ]; then
        printf '%s\n' "$path"
        return
    fi
    if [ "$kind" = "dir" ]; then
        if [ ! -d "$path" ]; then
            echo "MISSING dir : $path" >&2
            missing=$((missing + 1))
        fi
    else
        if [ ! -f "$path" ]; then
            echo "MISSING file: $path" >&2
            missing=$((missing + 1))
        fi
    fi
}

# 统一列出当前版本的内置资源，避免安装本地缓存或旧模型目录。
runtime_data=(
    "models/catalog.json"
    "models/speech-vinput-xasr/v1/bpe.model"
    "models/speech-vinput-xasr/v1/bpe.vocab"
    "models/speech-vinput-xasr/v1/decoder-epoch-99-avg-1.onnx"
    "models/speech-vinput-xasr/v1/encoder-epoch-99-avg-1.int8.onnx"
    "models/speech-vinput-xasr/v1/joiner-epoch-99-avg-1.int8.onnx"
    "models/speech-vinput-xasr/v1/tokens.txt"
    "models/speech-vinput-xasr/v1/vinput-model.json"
    "themes/index.json"
    "themes/aurora.json"
    "themes/paper.json"
    "themes/midnight.json"
)
if [ "$MODE" = data ]; then
    printf '%s\n' "${runtime_data[@]}"
    exit 0
fi

check_source() {
    local files=(
        "Cargo.toml"
        "Cargo.lock"
        "rust-toolchain.toml"
        "LICENSE"
        "NOTICE.md"
        "README.md"
        "docs/settings-map.json"
        "crates/cyime-core/resources/aux_flypy.tsv"
        "crates/cyime-core/resources/english_words.txt"
        "crates/cyime-core/resources/pinyin_dict.tsv"
        "crates/cyime-core/resources/wubi86_dict.tsv"
        "${runtime_data[@]/#/data/}"
        "addon/fcitx5-cyime-ui/wayland_window_tracker.cpp"
        "addon/fcitx5-cyime-ui/wayland_window_tracker.h"
        "addon/fcitx5-cyime-ui/protocols/plasma-window-management.xml"
        "third_party/sherpa-onnx/lib/libsherpa-onnx-c-api.so"
        "third_party/sherpa-onnx/lib/libonnxruntime.so"
        "crates/cyime-core/resources/symbols.tsv"
        "packaging/check-layout.sh"
        "packaging/fcitx5/cyime.conf"
        "packaging/fcitx5/cyime-ui.conf"
        "packaging/fcitx5/cyime.im.conf"
        "packaging/systemd/cyime-daemon.service"
        "packaging/desktop/cyime-control-center.desktop"
        "packaging/debian/control"
        "packaging/debian/install.sh"
        "packaging/debian/postinst"
        "packaging/debian/prerm"
        "packaging/arch/PKGBUILD"
        "packaging/fedora/cyime.spec"
        "packaging/nix/default.nix"
    )
    local f
    for f in "${files[@]}"; do
        report "${REPO_ROOT}/${f}" file
    done
}

resolve_libdir() {
    if [ -n "${CYIME_FCITX_LIBDIR:-}" ]; then
        case "${CYIME_FCITX_LIBDIR}" in
            /*) printf '%s\n' "${CYIME_FCITX_LIBDIR}" ;;
            *) printf '%s\n' "${PREFIX%/}/${CYIME_FCITX_LIBDIR}" ;;
        esac
        return
    fi
    if [ -n "${CYIME_LIBDIR:-}" ]; then
        case "${CYIME_LIBDIR}" in
            /*) printf '%s\n' "${CYIME_LIBDIR%/}/fcitx5" ;;
            *) printf '%s\n' "${PREFIX%/}/${CYIME_LIBDIR%/}/fcitx5" ;;
        esac
        return
    fi
    local cand
    for cand in "lib/fcitx5" "lib64/fcitx5" "lib/x86_64-linux-gnu/fcitx5" "lib/aarch64-linux-gnu/fcitx5"; do
        if [ -f "${ROOT}${PREFIX%/}/${cand}/libcyime.so" ]; then
            printf '%s\n' "${PREFIX%/}/${cand}"
            return
        fi
    done
    for cand in "lib/fcitx5" "lib64/fcitx5" "lib/x86_64-linux-gnu/fcitx5" "lib/aarch64-linux-gnu/fcitx5"; do
        if [ -d "${ROOT}${PREFIX%/}/${cand}" ] || [ -d "${PREFIX%/}/${cand}" ]; then
            printf '%s\n' "${PREFIX%/}/${cand}"
            return
        fi
    done
    printf '%s\n' "${PREFIX%/}/lib/fcitx5"
}

check_install() {
    local libdir_abs rel
    libdir_abs="$(resolve_libdir)"
    case "${libdir_abs}" in
        "${PREFIX%/}"/*) rel="${libdir_abs#"${PREFIX%/}"/}" ;;
        /*) rel="${libdir_abs#/}" ;;
        *) rel="${libdir_abs}" ;;
    esac

    local files=(
        "${PREFIX%/}/bin/cyime"
        "${runtime_data[@]/#/${PREFIX%/}/share/cyime/}"
        "${PREFIX%/}/lib/cyime/libsherpa-onnx-c-api.so"
        "${PREFIX%/}/lib/cyime/libonnxruntime.so"
        "${PREFIX%/}/bin/cyime-control-center"
        "${PREFIX%/}/${rel}/libcyime.so"
        "${PREFIX%/}/${rel}/libcyime-ui.so"
        "${PREFIX%/}/share/fcitx5/addon/cyime.conf"
        "${PREFIX%/}/share/fcitx5/addon/cyime-ui.conf"
        "${PREFIX%/}/share/fcitx5/inputmethod/cyime.conf"
        "${PREFIX%/}/share/applications/cyime-control-center.desktop"
        "${PREFIX%/}/lib/systemd/user/cyime-daemon.service"
    )
    local f
    for f in "${files[@]}"; do
        report "${ROOT}${f}" file
    done
}

if [ "$MODE" = "source" ]; then
    check_source
else
    check_install
fi

if [ "$LIST_ONLY" = 1 ]; then
    exit 0
fi

if [ "$missing" -gt 0 ]; then
    echo "check-layout: ${missing}/${checked} 个路径缺失" >&2
    exit 1
fi
echo "check-layout: OK（${checked} 个文件全部存在，模式=${MODE}）"
exit 0
