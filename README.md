# CyIME Linux

CyIME Linux 是 [Cyletix/CyIME](https://github.com/Cyletix/CyIME) 的 Linux 桌面移植版，基于 Fcitx5、Qt 6/QML 和 Rust。支持全拼、双拼、五笔 86、整句编辑、繁简转换、符号与表情输入。默认安装包含 Vinput X-ASR 离线听写模型、三款候选窗主题和控制中心。

## 构建与验证

默认发行包面向 Linux x86-64。准备 Git LFS、Rust 1.83.0、Bash、CMake、Ninja、pkg-config、C/C++20 编译器，以及 Fcitx5 5.1、Qt 6、json-c、ICU 和 libzip 开发包。Qt 需要 Core、Gui、Widgets、Network、Qml、Quick、QuickControls2 和运行时 QML 模块。控制中心要求 Qt 6.5 以上并支持 QTP0004 策略，本地构建验证使用 Qt 6.12.1。

在 Git 工作树中先运行 `git lfs pull`，取回拼音词库、ONNX 模型和语音动态库。发行源码包已含这些文件。从仓库根目录执行以下命令，最后两步只安装到临时目录。

```bash
./packaging/check-layout.sh --source
cargo build --release --locked --workspace
for app in addon/fcitx5-cyime addon/fcitx5-cyime-ui ui/control-center
do
    cmake -S "$app" -B "$app/build" -G Ninja -DCMAKE_BUILD_TYPE=Release
    cmake --build "$app/build"
done

stage=$(mktemp -d)
./packaging/debian/install.sh --root "$stage"
./packaging/check-layout.sh --root "$stage"
"$stage/usr/bin/cyime" --version
```

Rust 产物默认在 `target/release/`。自定义输出时，先导出 `CARGO_TARGET_DIR`，安装时传入 `--build-dir "$CARGO_TARGET_DIR/release"`。引擎插件也支持 CMake 参数 `-DCYIME_CORE_STATICLIB=/绝对路径/libcyime_core.a`。

### 打包

| 目标 | 入口 |
| --- | --- |
| Arch Linux | 普通用户运行 `./scripts/release-arch.sh`，在 `release/` 生成源码、安装包及 SHA256SUMS。仅生成源码用 `--source-only` |
| Debian / Ubuntu | 用 `packaging/debian/install.sh` 暂存文件，结合相同目录的 control、postinst 和 prerm 制作包 |
| Fedora | 将源码包放入 RPM 的 SOURCES 目录后，运行 `rpmbuild -ba packaging/fedora/cyime.spec` |
| Nix | `nix-build packaging/nix/default.nix` |
| 本地分发目录 | 构建完上述组件后运行 `cargo run --locked -p xtask -- dist --edition lite`。也支持 `full` 和 `offline`，检查输出目录的 `manifest.json` 中 `missing_optional` 是否为空 |

完整安装默认使用 `/usr` 前缀。使用 `CYIME_LIBDIR` 指定库目录，如 Arch 的 `lib`、Fedora 的 `lib64` 或 Debian 的 `lib/x86_64-linux-gnu`。两个插件统一使用 `packaging/fcitx5/` 中的配置。`./packaging/check-layout.sh --list` 列出运行文件，`--list-data` 列出随包安装的主题和模型资源。GitHub 的 Release 工作流在推送到 main 或手动触发时构建并发布 Arch 包。

## 启用和使用

安装对应发行包后，重新加载 Fcitx5，在输入法配置中添加 **CyIME**。可通过用户服务启动守护进程，也可以在终端运行 `cyime daemon`。

```bash
fcitx5-remote -r
systemctl --user enable --now cyime-daemon.service
cyime ping
cyime-control-center
```

- 使用数字键选词，方向键或 PageUp / PageDown 翻页，Shift 切换中英文。按 Ctrl+Return 重新编辑整句。点击候选条的「符」打开符号面板。
- 在控制中心设置方案、快捷键、候选窗外观和听写。可选 `aurora`、`paper`、`midnight` 主题。自定义主题可参照 [aurora.json](data/themes/aurora.json) 和 [主题索引](data/themes/index.json)，文件名应与主题 ID 一致。
- 听写通过 `pw-record` 或 `parec` 采集声音。默认 CLI 启用 `sherpa`，内置 `speech-vinput-xasr` 可离线工作。可用 `cyime models list` 查看模型，`cyime speech transcribe input.wav --srt output.srt` 转写录音。
- 在 KDE Wayland 下，可选的 `wayland-client` 和 `wayland-scanner` 用于把客户端相对光标坐标转换为全局坐标。开发包在 Debian 系为 `libwayland-dev`，Arch 和 Nix 为 `wayland`，Fedora 为 `wayland-devel`。Plasma 的内部窗口协议从 v18 起提供 `client_geometry`，合成器可能限制绑定。跟踪中断时会尝试重连，缺少绝对坐标时回退到主屏底部居中。在启动 Fcitx5 前设置 `CYIME_WAYLAND_TRACKING=0` 可关闭跟踪。

### 配置和备份

```bash
cyime --offline status
cyime schema list
cyime config search 候选
cyime config get appearance.theme
cyime models verify speech-vinput-xasr
cyime backup create --portable settings.json --scope settings
cyime backup create --full backup.zip
cyime backup verify backup.zip
cyime backup restore backup.zip --dry-run
```

便携 JSON 适合迁移设置等数据，完整 ZIP 包含清单和按所选范围导出的用户数据。模型交由模型管理器维护。恢复前可用 `--dry-run` 预览，确认后使用 `--mode merge`、`replace` 或 `settings-only`。格式见 [便携备份](protocol/portable-backup.schema.json) 和 [模型目录](protocol/model-catalog.schema.json)。用 `cyime --help` 或各子命令的 `--help` 查看选项。

| 内容 | 路径 |
| --- | --- |
| 设置 | `$XDG_CONFIG_HOME/cyime/config.toml` |
| 词库、语音配置、模型、备份 | `$XDG_DATA_HOME/cyime/` 下的 `rime/`、`user_dict.json`、`speech_tuning/`、`models/`、`backups/` |
| 状态和缓存 | `$XDG_STATE_HOME/cyime/` 和 `$XDG_CACHE_HOME/cyime/` |
| 控制套接字 | `$XDG_RUNTIME_DIR/cyime/control.sock`，未设置时使用 `$XDG_STATE_HOME/run/cyime/control.sock` |
| 系统资源 | `/usr/share/cyime/`，可通过 `CYIME_SYSTEM_DATA_DIR` 指定 |

测试时可设置 `CYIME_HOME` 隔离配置、数据、状态、缓存和套接字。控制中心用 `CYIME_BIN` 指定 CLI，模型目录用 `CYIME_MODEL_CATALOG` 指定。路径规则见 [paths.rs](crates/cyime-protocol/src/paths.rs)。

## 开发与检查

- `crates/cyime-core` 提供引擎、词库和 C ABI，`addon/fcitx5-cyime` 接入 Fcitx5。界面插件将 `ui/qml/` 和 `symbols.tsv` 嵌入 `libcyime-ui.so`。从原 Android 数据重新生成符号表的用法见 `python3 scripts/gen-symbol-data.py --help`。
- `cyime-cli` 提供命令行与守护进程，`cyime-ipc` 负责通信。[控制协议](crates/cyime-protocol/src/ipc.rs) 使用版本 5，[配置](crates/cyime-protocol/src/settings.rs) 使用版本 4。配置迁移由 `cyime-config` 处理，[设置映射](docs/settings-map.json) 供自检使用。
- `cyime-archive` 为备份和模型安装提供 ZIP 读写。`cyime-media-speech` 管理识别会话，还可单独构建 `cyime-speech-worker`。
- `cyime-rime-sys` 封装 `native/cyime-native`，可单独启用 librime。运行 `scripts/build-librime.sh` 后，用 `CYIME_LIBRIME_DIR="$PWD/target-work/librime" cargo build --locked -p cyime-rime-sys --features librime` 构建。

```bash
cargo test --locked --workspace
cargo run --locked -p xtask -- audit-scope
cargo run --locked -p xtask -- settings-map --check

# 完成发布构建后，可用 Python 3 和本机开发库运行桌面检查
bash scripts/checks/panels.sh
bash scripts/checks/wayland.sh
python3 scripts/checks/desktop.py addon/fcitx5-cyime/build/libcyime.so
python3 scripts/checks/settings.py
python3 scripts/checks/daemon.py
```

## 来源与许可

本项目移植自 [Cyletix](https://github.com/Cyletix) 的 [CyIME](https://github.com/Cyletix/CyIME)，感谢 CyIME、Xime、Rime 及词库和模型贡献者。代码使用 [GPL-3.0-only](LICENSE)。上游版本、词库和语音运行库来源见 [NOTICE.md](NOTICE.md)。内置 X-ASR 模型未附许可文本，重新分发前请确认上游授权。
