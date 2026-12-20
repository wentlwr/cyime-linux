#!/usr/bin/env bash
# CyIME 统一安装脚本（与 debian/cyime.install、PKGBUILD、cyime.spec、default.nix 共用布局）。
#
# 用法：
#   packaging/debian/install.sh [--build-dir DIR] [--root DIR]
# 环境变量：
#   DESTDIR       打包暂存根目录（默认空 = 安装到真实系统）
#   CYIME_PREFIX  安装前缀（默认 /usr）
#   CYIME_LIBDIR  多架构库目录，相对前缀或绝对路径：
#                 Debian 默认 lib/x86_64-linux-gnu；Arch=lib；Fedora=lib64；Nix 传绝对路径
#   CYIME_BUILD_DIR  构建产物目录（默认 target/release）
set -euo pipefail

VERSION="1.16.12"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

DESTDIR="${DESTDIR:-}"
CYIME_PREFIX="${CYIME_PREFIX:-/usr}"
CYIME_BUILD_DIR="${CYIME_BUILD_DIR:-${REPO_ROOT}/target/release}"

while [ $# -gt 0 ]; do
    case "$1" in
        --build-dir) CYIME_BUILD_DIR="$2"; shift 2 ;;
        --root) DESTDIR="$2"; shift 2 ;;
        -h|--help)
            sed -n '2,14p' "$0"
            exit 0
            ;;
        *) echo "未知参数: $1" >&2; exit 2 ;;
    esac
done

die() { echo "install.sh: $*" >&2; exit 1; }

# 在构建目录中解析产物；允许 CMake 产物位于 build/、build/bin、build/lib 等常见位置。
resolve_artifact() {
    local name="$1" dir
    for dir in "${CYIME_BUILD_DIR}" "${REPO_ROOT}/build" "${REPO_ROOT}/build/bin" "${REPO_ROOT}/build/lib" "${REPO_ROOT}/target/release" "${REPO_ROOT}/addon/fcitx5-cyime/build" "${REPO_ROOT}/addon/fcitx5-cyime-ui/build" "${REPO_ROOT}/ui/control-center/build"; do
        if [ -f "${dir}/${name}" ]; then
            printf '%s\n' "${dir}/${name}"
            return 0
        fi
    done
    return 1
}

ROOT="${DESTDIR%/}"

# Fcitx5 查找 addon 共享库的目录：发行版可能为 lib/fcitx5（Arch/Fedora）或
# lib/<multiarch>/fcitx5（Debian/Ubuntu）。可通过 CYIME_FCITX_LIBDIR 显式覆盖。
if [ -z "${CYIME_FCITX_LIBDIR:-}" ]; then
    if [ -n "${CYIME_LIBDIR:-}" ]; then
        case "${CYIME_LIBDIR}" in
            /*) CYIME_FCITX_LIBDIR="${CYIME_LIBDIR}/fcitx5" ;;
            *) CYIME_FCITX_LIBDIR="${CYIME_PREFIX}/${CYIME_LIBDIR}/fcitx5" ;;
        esac
    else
        for cand in "lib/fcitx5" "lib64/fcitx5" "lib/x86_64-linux-gnu/fcitx5" "lib/aarch64-linux-gnu/fcitx5"; do
            if [ -d "${ROOT}${CYIME_PREFIX}/${cand}" ] || [ -d "${CYIME_PREFIX}/${cand}" ]; then
                CYIME_FCITX_LIBDIR="${CYIME_PREFIX}/${cand}"
                break
            fi
        done
        : "${CYIME_FCITX_LIBDIR:=${CYIME_PREFIX}/lib/fcitx5}"
    fi
fi
case "${CYIME_FCITX_LIBDIR}" in
    /*) LIBDIR_ABS="${CYIME_FCITX_LIBDIR}" ;;
    *) LIBDIR_ABS="${CYIME_PREFIX}/${CYIME_FCITX_LIBDIR}" ;;
esac

BINDIR="${ROOT}${CYIME_PREFIX}/bin"
LIBDIR="${ROOT}${LIBDIR_ABS}"
DATADIR="${ROOT}${CYIME_PREFIX}/share/cyime"
FCITX_ADDON_DIR="${ROOT}${CYIME_PREFIX}/share/fcitx5/addon"
FCITX_IM_DIR="${ROOT}${CYIME_PREFIX}/share/fcitx5/inputmethod"
APP_DIR="${ROOT}${CYIME_PREFIX}/share/applications"
SYSTEMD_USER_DIR="${ROOT}${CYIME_PREFIX}/lib/systemd/user"

SHERPA_LIBDIR="${ROOT}${CYIME_PREFIX}/lib/cyime"
install -d -m 0755 "$BINDIR" "$LIBDIR" "$DATADIR" "$FCITX_ADDON_DIR" "$FCITX_IM_DIR" "$APP_DIR" "$SYSTEMD_USER_DIR"
install -d -m 0755 "$DATADIR/themes" "$SHERPA_LIBDIR"

# 主程序
CYIME_BIN="$(resolve_artifact cyime)" || die "缺少 cyime（已查找 ${CYIME_BUILD_DIR}、${REPO_ROOT}/build、${REPO_ROOT}/target/release；先执行 cargo build --release）"
install -m 0755 "${CYIME_BIN}" "${BINDIR}/cyime"
# 可选守护进程二进制；默认由 `cyime daemon` 提供。
if CYIMED_BIN="$(resolve_artifact cyimed)"; then
    install -m 0755 "${CYIMED_BIN}" "${BINDIR}/cyimed"
fi
# 控制中心（Qt6/QML）
if CC_BIN="$(resolve_artifact cyime-control-center)"; then
    install -m 0755 "${CC_BIN}" "${BINDIR}/cyime-control-center"
fi

# Fcitx5 addon（库名 cyime / cyime-ui，见 packaging/fcitx5/*.conf）
CYIME_LIB="$(resolve_artifact libcyime.so)" || die "缺少 libcyime.so（已查找 ${CYIME_BUILD_DIR}、${REPO_ROOT}/build、${REPO_ROOT}/target/release）"
CYIME_UI_LIB="$(resolve_artifact libcyime-ui.so)" || die "缺少 libcyime-ui.so（已查找 ${CYIME_BUILD_DIR}、${REPO_ROOT}/build、${REPO_ROOT}/target/release）"
install -m 0755 "${CYIME_LIB}" "${LIBDIR}/libcyime.so"
install -m 0755 "${CYIME_UI_LIB}" "${LIBDIR}/libcyime-ui.so"

# 主题（必需）
for f in index.json aurora.json paper.json midnight.json README.md; do
    [ -f "${REPO_ROOT}/data/themes/${f}" ] || die "缺少 data/themes/${f}"
done
install -m 0644 "${REPO_ROOT}/data/themes/aurora.json" "${DATADIR}/themes/aurora.json"
install -m 0644 "${REPO_ROOT}/data/themes/paper.json" "${DATADIR}/themes/paper.json"
install -m 0644 "${REPO_ROOT}/data/themes/midnight.json" "${DATADIR}/themes/midnight.json"
install -m 0644 "${REPO_ROOT}/data/themes/index.json" "${DATADIR}/themes/index.json"
install -m 0644 "${REPO_ROOT}/data/themes/README.md" "${DATADIR}/themes/README.md"

# 可选数据目录：schemas / models（存在且非空时安装）
for sub in schemas models; do
    if [ -d "${REPO_ROOT}/data/${sub}" ] && [ -n "$(ls -A "${REPO_ROOT}/data/${sub}" 2>/dev/null)" ]; then
        install -d -m 0755 "${DATADIR}/${sub}"
        cp -a "${REPO_ROOT}/data/${sub}/." "${DATADIR}/${sub}/"
    fi
done

# sherpa-onnx 运行时（语音听写）：cyime 通过 $ORIGIN/../lib/cyime rpath 加载
for lib in libsherpa-onnx-c-api.so libonnxruntime.so; do
    src="${REPO_ROOT}/third_party/sherpa-onnx/lib/${lib}"
    if [ -f "${src}" ]; then
        install -m 0755 "${src}" "${SHERPA_LIBDIR}/${lib}"
    fi
done

# Fcitx5 配置
install -m 0644 "${REPO_ROOT}/packaging/fcitx5/cyime.conf" "${FCITX_ADDON_DIR}/cyime.conf"
install -m 0644 "${REPO_ROOT}/packaging/fcitx5/cyime-ui.conf" "${FCITX_ADDON_DIR}/cyime-ui.conf"
# Fcitx5 只在内置库目录搜索 addon，非 /usr 前缀安装需写入绝对路径。
if [ "${CYIME_PREFIX}" != "/usr" ]; then
    sed -i "s|^Library=libcyime$|Library=${LIBDIR_ABS}/libcyime|" "${FCITX_ADDON_DIR}/cyime.conf"
    sed -i "s|^Library=libcyime-ui$|Library=${LIBDIR_ABS}/libcyime-ui|" "${FCITX_ADDON_DIR}/cyime-ui.conf"
fi
# Fcitx5 输入法定义的唯一名取自文件名主干，必须为 cyime.conf
install -m 0644 "${REPO_ROOT}/packaging/fcitx5/cyime.im.conf" "${FCITX_IM_DIR}/cyime.conf"

# 桌面项、systemd 用户单元
install -m 0644 "${REPO_ROOT}/packaging/desktop/cyime-control-center.desktop" "${APP_DIR}/cyime-control-center.desktop"
install -m 0644 "${REPO_ROOT}/packaging/systemd/cyime-daemon.service" "${SYSTEMD_USER_DIR}/cyime-daemon.service"

echo "CyIME ${VERSION} 已安装到 ${ROOT}${CYIME_PREFIX}（库目录 ${LIBDIR_ABS}）"
