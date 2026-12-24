#!/usr/bin/env bash
# Build the Arch Linux release package and source archive.
#
# Usage:
#   scripts/release-arch.sh [--pkgrel N] [--out-dir DIR]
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

pkgrel="${CYIME_PKGREL:-1}"
out_dir="${OUT_DIR:-${ROOT_DIR}/release}"

while [ $# -gt 0 ]; do
    case "$1" in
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

[ "$(id -u)" -ne 0 ] || die "run as a normal user; makepkg refuses to run as root"
[[ "$pkgrel" =~ ^[0-9]+$ ]] || die "pkgrel must be a non-negative integer: $pkgrel"

for tool in git tar gzip awk makepkg; do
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

# Archive only tracked files; in CI the checkout has real LFS contents.
(
    cd "$ROOT_DIR"
    git ls-files -z | tar --null --files-from=- --ignore-failed-read \
        --transform="s,^,cyime-${version}/," \
        -czf "$source_tar"
)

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
