# CyIME Nix 构建（非 flake 入口；flake 用户可 `packages.default = import ./packaging/nix/default.nix { inherit pkgs; };`）
#
# 用法示例：
#   nix-build packaging/nix/default.nix -A cyime
# 注意：cargo 依赖需要离线/crates.io 访问；如需纯离线构建，请用
#   rustPlatform.importCargoLock 或 `cargo vendor` 配合 CARGO_HOME，
#   本项目 Nix 包默认允许 cargo 访问 crates.io（可用 importCargoLock 替换）。
{ pkgs ? import <nixpkgs> { } }:
let
  inherit (pkgs) lib stdenv cargo rustc cmake ninja pkg-config clang fcitx5 qt6 librime;
in
stdenv.mkDerivation rec {
  pname = "cyime";
  version = "1.16.13";

  # 仓库根目录（packaging/nix/default.nix 的上两级）
  src = lib.cleanSource ../..;

  nativeBuildInputs = [
    cargo
    rustc
    cmake
    ninja
    pkg-config
    clang
  ];

  buildInputs = [
    fcitx5
    qt6.qtbase
    qt6.qtdeclarative
  ] ++ lib.optional (librime != null) librime;

  # 与 packaging/debian/install.sh 完全一致的安装布局：
  #   $out/bin/cyime, $out/bin/cyime-control-center
  #   $out/lib/libcyime.so, $out/lib/libcyime-ui.so
  #   $out/share/cyime/{themes,...}
  #   $out/share/fcitx5/addon/cyime.conf, cyime-ui.conf
  #   $out/share/fcitx5/inputmethod/cyime.conf
  #   $out/share/applications/cyime-control-center.desktop
  #   $out/lib/systemd/user/cyime-daemon.service
  buildPhase = ''
    runHook preBuild
    export CARGO_TARGET_DIR="$TMPDIR/cyime-target"
    cargo build --release --locked --workspace --exclude xtask
    cargo build --release -p cyime-core --features ffi
    cmake -S addon/fcitx5-cyime -B build-addon -G Ninja -DCMAKE_BUILD_TYPE=Release
    cmake --build build-addon
    cmake -S addon/fcitx5-cyime-ui -B build-ui-addon -G Ninja -DCMAKE_BUILD_TYPE=Release
    cmake --build build-ui-addon
    cmake -S ui/control-center -B build-control-center -G Ninja -DCMAKE_BUILD_TYPE=Release
    cmake --build build-control-center
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    export CYIME_PREFIX="$out"
    export CYIME_LIBDIR="$out/lib"
    install -d "$TMPDIR/cyime-artifacts"
    cp "$TMPDIR/cyime-target/release/cyime" "$TMPDIR/cyime-artifacts/"
    cp build-addon/libcyime.so build-ui-addon/libcyime-ui.so "$TMPDIR/cyime-artifacts/"
    cp build-control-center/cyime-control-center "$TMPDIR/cyime-artifacts/"
    export CYIME_BUILD_DIR="$TMPDIR/cyime-artifacts"
    DESTDIR= ./packaging/debian/install.sh
    runHook postInstall
  '';

  # 可选的 dist 校验（构建机需保留仓库目录；仅校验 $out 布局）
  doCheck = false;

  meta = with lib; {
    description = "CyIME input method for Linux (Fcitx5 + Qt6/QML + Rust core)";
    homepage = "https://github.com//";
    license = licenses.gpl3Only;
    platforms = platforms.linux;
    mainProgram = "cyime";
  };
}
