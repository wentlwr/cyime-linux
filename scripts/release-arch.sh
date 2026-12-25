#!/usr/bin/env bash
# Build the Arch Linux release package and source archive.
#
# Usage:
#   scripts/release-arch.sh [--pkgrel N] [--out-dir DIR] [--source-only]
#
# Environment:
#   CYIME_PKGREL  same as --pkgrel (default 1)
#   OUT_DIR       same as --out-dir (default <repo>/release)
#
# Requires an Arch Linux build environment with makepkg, cargo/rustc 1.83.0,
# cmake, ninja, clang, pkgconf, fcitx5, qt6-base and qt6-declarative.
# Run as a normal user: makepkg refuses to run as root.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

source_only=0
pkgrel="${CYIME_PKGREL:-1}"
out_dir="${OUT_DIR:-${ROOT_DIR}/release}"

while [ $# -gt 0 ]; do
    case "$1" in
        --source-only) source_only=1; shift ;;
        --pkgrel)
            [ $# -ge 2 ] || { echo "release-arch.sh: --pkgrel needs a value" >&2; exit 2; }
            pkgrel="$2"
            shift 2
            ;;
        --out-dir)
            [ $# -ge 2 ] || { echo "release-arch.sh: --out-dir needs a value" >&2; exit 2; }
            out_dir="$2"
            shift 2
            ;;
        -h|--help)
            sed -n '2,12p' "$0"
            exit 0
            ;;
        *)
            echo "release-arch.sh: unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

die() {
    printf 'release-arch.sh: %s\n' "$*" >&2
    exit 1
}

if (( !source_only )); then
    [ "$(id -u)" -ne 0 ] || die "run as a normal user; makepkg refuses to run as root"
    command -v makepkg >/dev/null || die "missing required tool: makepkg"
fi
[[ "$pkgrel" =~ ^[0-9]+$ ]] || die "pkgrel must be a non-negative integer: $pkgrel"

for tool in git tar gzip awk sort; do
    command -v "$tool" >/dev/null 2>&1 || die "missing required tool: $tool"
done

version="$(awk '
    /^\[workspace\.package\]$/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && /^version[[:space:]]*=/ {
        line = $0
        sub(/^version[[:space:]]*=[[:space:]]*"/, "", line)
        sub(/".*$/, "", line)
        print line
        exit
    }
' "${ROOT_DIR}/Cargo.toml")"
[ -n "$version" ] || die "cannot read [workspace.package].version from Cargo.toml"
[[ "$version" =~ ^[0-9A-Za-z.+~_-]+$ ]] || die "unexpected version string: $version"

mkdir -p "$out_dir"
out_dir="$(cd "$out_dir" && pwd)"

source_tar="${out_dir}/cyime-${version}.tar.gz"
log() { printf '[release-arch] %s\n' "$*"; }

log "packaging CyIME ${version}-${pkgrel}"

# Local source builds include the working tree versions of required inputs.
# Never sweep unrelated untracked files (developer data, reports, secrets).
(
    cd "$ROOT_DIR"
    ./packaging/check-layout.sh --source
    {
        git ls-files -z --cached -- Cargo.toml Cargo.lock rust-toolchain.toml \
            LICENSE NOTICE.md README.md addon crates data docs native packaging \
            protocol scripts third_party ui
        printf '%s\0' \
            addon/fcitx5-cyime-ui/wayland_window_tracker.{cpp,h} \
            addon/fcitx5-cyime-ui/protocols/plasma-window-management.xml \
            crates/cyime-archive/{Cargo.toml,build.rs,src/archive.c,src/lib.rs} \
            crates/cyime-{backup,cli,core}/src/regression.rs \
            crates/cyime-backup/src/transaction.rs \
            crates/cyime-core/{build.rs,src/ngram.rs,src/rescore.rs,src/traditional.c,src/traditional.rs} \
            crates/cyime-protocol/src/timestamp.rs \
            scripts/checks/wayland.cpp scripts/checks/wayland.sh \
            scripts/checks/panels.cpp scripts/checks/panels.sh \
            scripts/checks/desktop.py scripts/checks/fcitx.cpp \
            scripts/checks/settings.py scripts/checks/settings.cpp \
            scripts/checks/daemon.py
    } | LC_ALL=C sort -zu | while IFS= read -r -d '' path; do
        if [[ -f "$path" || -L "$path" ]]; then
            printf '%s\0' "$path"
        fi
    done | tar --no-recursion --null --files-from=- \
        --transform="s,^,cyime-${version}/," -czf "$source_tar"
)
if (( source_only )); then
    log "source archive: $source_tar"
    exit 0
fi

build_dir="$(mktemp -d "${TMPDIR:-/tmp}/cyime-release.XXXXXX")"
cleanup() {
    rm -rf -- "$build_dir"
}
trap cleanup EXIT

escape_sed() { printf '%s' "$1" | sed -e 's/[\\&|]/\\&/g'; }

cp "${ROOT_DIR}/packaging/arch/PKGBUILD" "${build_dir}/PKGBUILD"
sed -i \
    -e "s|^pkgver=.*|pkgver=$(escape_sed "$version")|" \
    -e "s|^pkgrel=.*|pkgrel=$(escape_sed "$pkgrel")|" \
    "${build_dir}/PKGBUILD"
cp "$source_tar" "${build_dir}/cyime-${version}.tar.gz"

log "running makepkg"
(
    cd "$build_dir"
    makepkg --force
)

shopt -s nullglob
packages=("${build_dir}"/cyime-"${version}"-"${pkgrel}"-*.pkg.tar)
shopt -u nullglob
[ "${#packages[@]}" -eq 1 ] || die "expected one .pkg.tar for ${version}-${pkgrel}, found ${#packages[@]}"

package_path="${out_dir}/$(basename "${packages[0]}")"
cp -f "${packages[0]}" "$package_path"

(
    cd "$out_dir"
    sha256sum "$(basename "$package_path")" "cyime-${version}.tar.gz" > SHA256SUMS
)

log "wrote:"
printf '  %s\n  %s\n  %s\n' "$package_path" "$source_tar" "${out_dir}/SHA256SUMS"
