# CyIME Nix 构建（非 flake 入口；flake 用户可 `packages.default = import ./packaging/nix/default.nix { inherit pkgs; };`）
#
# 用法示例：
#   nix-build packaging/nix/default.nix
{ pkgs ? import <nixpkgs> { } }:
let
  inherit (pkgs) lib stdenv cargo rustc cmake ninja pkg-config clang fcitx5 qt6 librime wayland json_c icu libzip rustPlatform;
in
stdenv.mkDerivation rec {
  pname = "cyime";
  version = "1.16.13";

  # 仓库根目录（packaging/nix/default.nix 的上两级）
  src = lib.cleanSourceWith {
    src = lib.cleanSource ../..;
    filter = path: type: !(type == "directory" && builtins.elem (baseNameOf path)
      [ "target" "target-work" "build" "release" ".openidea" ".agents" ".codex" ".aws" ]);
  };
  cargoDeps = rustPlatform.importCargoLock { lockFile = ../../Cargo.lock; };
  dontUseCmakeConfigure = true;
  CYIME_PACKAGED = "1";

  nativeBuildInputs = [
    cargo
    rustPlatform.cargoSetupHook
    pkgs.buildPackages.wayland-scanner
    qt6.wrapQtAppsHook
    pkgs.autoPatchelfHook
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
    wayland
    json_c
    icu
    libzip
    stdenv.cc.cc.lib
  ] ++ lib.optional (librime != null) librime;

  # 与 packaging/debian/install.sh 完全一致的安装布局：
  #   $out/bin/cyime, $out/bin/cyime-control-center
  #   $out/lib/fcitx5/libcyime.so, $out/lib/fcitx5/libcyime-ui.so
  #   $out/share/cyime/{themes,...}
  #   $out/share/fcitx5/addon/cyime.conf, cyime-ui.conf
  #   $out/share/fcitx5/inputmethod/cyime.conf
  #   $out/share/applications/cyime-control-center.desktop
  #   $out/lib/systemd/user/cyime-daemon.service
  buildPhase = ''
    runHook preBuild
    export CARGO_TARGET_DIR="$TMPDIR/cyime-target"
    command -v wayland-scanner
    cargo build --offline --release --locked -p cyime-cli -p cyime-core --features cyime-core/ffi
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
    ./packaging/check-layout.sh --root ""
    runHook postInstall
  '';

  # 可选的 dist 校验（构建机需保留仓库目录；仅校验 $out 布局）
  doCheck = false;

  meta = with lib; {
    description = "CyIME input method for Linux (Fcitx5 + Qt6/QML + Rust core)";
    homepage = "https://github.com/wentlwr/cyime-linux";
    license = licenses.gpl3Only;
    platforms = [ "x86_64-linux" ];
    mainProgram = "cyime";
  };
}
