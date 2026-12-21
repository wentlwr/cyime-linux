# CyIME Linux（cyime-linux）

> **本项目是从 [CyIME](https://github.com/Cyletix/CyIME)（Android 中文输入法，作者 [Cyletix](https://github.com/Cyletix)）移植到 Linux 桌面的版本。**
>
> - **原作者 / 原项目**：[Cyletix](https://github.com/Cyletix) / [CyIME](https://github.com/Cyletix/CyIME)
> - **原项目地址**：<https://github.com/Cyletix/CyIME>
> - **原项目 README**：<https://github.com/Cyletix/CyIME/blob/main/README.md>
> - **移植基线**：原项目 `main` 分支 `5f4d4b4ef`（2026-12-15，内部版本 1.16.12，GPL-3.0）
> - **原项目上游**：CyIME 自 2026-09-21 起基于 [Xime](https://github.com/ximeiorg/Xime)（GPL-3.0）独立开发

本项目以 **Fcitx5 输入法框架 + Qt6/QML 前端 + Rust 核心引擎** 在 Linux 桌面上重建 CyIME：保留 26 键全拼与双拼（小鹤/自然码）、五笔、候选与整句编辑、双拼辅助码、标点与繁简、内置符号与表情面板、离线备份与模型管理；移动端专属能力（T9/九键、滑行、软键盘、通话字幕、短信验证码、OCR、手写/公式、跨端同步、长辈版等）按 v3.2 最终范围**明确删除**，不进入桌面代码路径。

## 项目来源与致谢

**CyIME Linux 移植自 [Cyletix/CyIME](https://github.com/Cyletix/CyIME)。** 原项目是一款功能完整的 Android 中文输入法（基于 Rime），包含九键/十四键/二十六键、双拼、五笔、笔画、仓颉、注音、多语言键盘、离线语音、手写、OCR、实时字幕等能力。本项目承接其中适合桌面物理键盘与语音输入的部分，并在 Linux 上重写了输入法框架接入、界面、配置、系统集成与打包。

- **想了解原版功能、Android 安装方式、截图、模型与插件、更新日志**：请直接阅读原项目 README —— <https://github.com/Cyletix/CyIME/blob/main/README.md>。
- **本文档只描述 Linux 移植版**：它的改动范围、支持功能与使用方法。
- **本仓库**：[wentlwr/cyime-linux](https://github.com/wentlwr/cyime-linux)。

在此衷心感谢原作者 [Cyletix](https://github.com/Cyletix) 以及 CyIME 的所有贡献者：感谢你们以 GPL-3.0 开源这款出色的输入法，并提供了完整的算法、词库、模型目录与数据基础——没有原项目，就没有这个 Linux 移植版。也感谢 [Xime](https://github.com/ximeiorg/Xime) 与 Rime 等上游开源项目打下的基础。

## 移植做了哪些改动

一句话概括：**算法与数据尽量沿用，平台层与界面整体重建**——Android 的 Kotlin/Compose/JNI/Gradle 栈改写为 Fcitx5 addon + Rust 核心 + Qt6/QML + Cargo/CMake。

| 方面       | 原版 CyIME（Android）                                | Linux 移植版（cyime-linux）                                                                                                                         |
| ---------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| 输入法平台 | Android `InputMethodService`、`InputConnection`、JNI | Fcitx5 `InputMethodEngineV2` addon（C++20 薄适配层）+ C ABI 调用 Rust 核心；daemon 经 Unix socket 提供控制面                                        |
| 核心引擎   | Kotlin 状态机 + JNI 调用 Rime/C++/ONNX               | Rust workspace（10 crates，Rust 1.83）：`cyime-core` 状态机、`cyime-rime-sys` 可选 librime、`cyime-cli` daemon/CLI                          |
| 算法内核   | `jni/cyime_rime`（JNI 导出）                         | `native/cyime-native` 便携 C++20（C ABI，保留全拼辅助码/尾码/整句评分等算法，去掉 JNI 与 T9 布局重排）+ Rust `portable` 等价实现                    |
| 界面       | Jetpack Compose 手机界面、屏幕软键盘、主题皮肤       | 重写为 Qt6/QML：`ui/qml` 候选栏/扩展面板/听写浮层、`ui/control-center` 控制中心、`addon/fcitx5-cyime-ui` UI addon                                   |
| 按键与交互 | 触屏 + 物理键盘；T9/九键、软键盘、滑行、手势         | 只保留物理键盘（26 键全拼/双拼/五笔）与语音；删除触屏、手势与软键盘                                                                                 |
| 配置与数据 | SharedPreferences/Room、Android 路径、169 个设置键   | TOML 配置 + 点路径 patch + 中英文设置搜索 + v1→v2→v3 迁移；XDG 目录；169 键映射（6 kept / 14 adapted / 94 dropped_mobile_only / 55 legacy_unknown） |
| 符号与表情 | `SymbolData`/`EmojiData`/`KaomojiData` + 软键盘页面  | 合并为内嵌 `symbols.tsv`（5234 条、56 分类）；候选条「符」按钮打开分类符号大全（左侧分类、右侧分节网格、点击直插），``Ctrl+` `` 打开引擎内符号搜索，`emoji_enabled` 控制 emoji       |
| 备份与模型 | Android 备份与模型下载                               | `cyime backup`（portable JSON/完整 ZIP，旧 `.cyime-keys.json` 只读兼容）、`cyime models`（目录、SHA-256 校验、回滚、离线模式、内置 X-ASR 语音模型） |
| 语音       | 离线/流式听写、通话字幕、声纹、转写 Activity         | 长按可配置物理键听写、WAV→文本/SRT 转写、热词；`sherpa` feature 接真实推理；删除通话字幕、声纹与系统音频采集                                        |
| 系统集成   | Android 生命周期、权限、前台服务、广播、磁贴         | Fcitx5 addon 配置、systemd 用户服务、`.desktop`、XDG；由发行版包管理器升级                                                                          |
| 构建与打包 | Gradle + JDK17 + NDK → APK                           | Cargo workspace + CMake/Ninja；`xtask dist` 产出 `lite`/`full`/`offline` 三形态；提供 Debian/Ubuntu、Arch、Fedora、Nix 打包脚本                     |

## 支持的功能（Linux 桌面版）

- **输入方案**：26 键全拼（`rime_ice`/`luna_pinyin`）、小鹤双拼、自然码双拼、五笔 86；可选 librime 后端接入更多 Rime 方案。
- **输入与编辑**：候选选择、数字键选词、翻页、退格、Esc 取消、回车原始编码、Shift 中英切换、ASCII 直通；双拼辅助码（反引号触发）；整句编辑（含 `Ctrl+Return` 重新编辑）；候选遗忘/撤销；整句重排（仅 26 键全拼/小鹤双拼，可选模型）。
- **标点与输出**：全角/半角、跟随方案、繁简转换、`ascii_mode`。
- **符号与表情**：5234 条符号/emoji/颜文字、56 个分类；点候选条「符」按钮打开符号大全（左侧分类、右侧分节网格，点击符号直接上屏；含希腊/拉丁、平假名/片假名、数字序号、上下标、Emoji、颜文字等），``Ctrl+` `` 或扩展面板可打开引擎内符号搜索。
- **语音**：长按可配置物理键听写、录音转文字（WAV/SRT）、热词、语音模型管理（内置 Vinput X-ASR，可安装/切换其他语音模型并热生效）。
- **备份、设置与模型**：portable JSON/完整 ZIP 备份与冲突处理；169 个原版设置键的映射、中文/英文设置搜索；模型目录、安装、校验、回滚、离线模式。
- **界面**：Fcitx5 候选栏与扩展面板、符号/表情面板、听写浮层、Qt6/QML 控制中心（`aurora`/`paper`/`midnight` 主题）。
- **系统与打包**：Fcitx5 输入法 addon 与 UI addon、Unix socket 控制面 daemon、systemd 用户服务、`.desktop`；`lite`/`full`/`offline` 三形态与各发行版打包。

完整能力与边界见下方[功能总览](#功能总览)；移动端专属能力的删除清单见[明确删除](#明确删除移动端专属桌面不实现也不替代)。

> **English summary**: CyIME Linux is a desktop port of the Android CyIME IME — original project: [Cyletix/CyIME](https://github.com/Cyletix/CyIME), original README: [CyIME/README.md](https://github.com/Cyletix/CyIME/blob/main/README.md) (GPL-3.0, ported from baseline `main@5f4d4b4ef`, version 1.16.12). It keeps the 26-key full pinyin and double pinyin (Xiaohe/natural code) input, wubi86, candidates/paging, sentence editor, aux-code, punctuation, a built-in symbol/emoji panel (5234 symbols/emoji/kaomoji, searchable categories, ``Ctrl+` `` shortcut), offline backup, model manager and settings migration. The core is a Rust workspace (10 crates, `cyime-core` state machine, `cyime-cli` daemon/CLI, optional librime/sherpa), with Fcitx5 addons under `addon/` and a Qt6/QML control center under `ui/`. Mobile-only features (T9, glide typing, soft keyboard, captions, SMS verification codes, OCR, handwriting/formula, cross-device sync, elder edition) are removed by design. GPL-3.0-only. See `docs/ARCHITECTURE.md` and `docs/settings-map.json`.

## 功能总览

| 领域       | 能力                                                                                                                               | Linux 状态 | 边界 / 说明                                                                                                                                                                                                    |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------- | ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 输入方案   | 26 键全拼（`rime_ice`/`luna_pinyin`）、小鹤双拼（`double_pinyin_flypy`）、自然码双拼、五笔 86（`wubi86`）                          | 保留       | 内置确定性词库开箱即用；更多 Rime 方案可选接 librime（feature `librime` + `CYIME_LIBRIME_DIR`）                                                                                                                |
| 输入能力   | 候选选择、数字键选词、翻页（方向键/PageUp/Down 可映射）、退格、Esc 取消、回车原始编码、Shift 切换、`ascii_mode` 直通               | 保留/适配  | 只接受物理键盘事件；`KeyEvent` 的 release/repeat 不改变状态                                                                                                                                                    |
| 进阶       | 双拼辅助码（反引号触发）、sentence editor（含 `Ctrl+Return` 重新编辑）、forget/undo                                                | 保留/适配  | 由核心引擎状态机与内置词库实现                                                                                                                                                                                |
| 整句重排   | `t9_rerank`/`t9_ngram`（历史前缀，仅 26 键全拼/小鹤双拼）                                                                          | 可选       | 模型不随仓库，经模型管理安装；T9 布局重排删除                                                                                                                                                                  |
| 标点与输出 | 全角/半角、跟随方案、ASCII/全角模式、繁简                                                                                          | 保留       | `punctuation.mode` = `follow_scheme` / `ascii` / `full_width`                                                                                                                                                  |
| 符号与表情 | 内置 5234 条符号/emoji/颜文字数据（56 个分类），支持分类浏览与关键词搜索；候选条「符」按钮打开符号大全（点击直插）；``Ctrl+` ``（Backquote，`toggle_symbol_panel`）打开/关闭引擎内符号搜索 | 保留       | 数据 `crates/cyime-core/resources/symbols.tsv`（随二进制内嵌）；`emoji_enabled` 控制 emoji 是否参与检索                                                                                                        |
| 备份       | portable JSON、完整 ZIP、旧 `.cyime-keys.json` 只读兼容                                                                            | 保留       | `protocol/portable-backup.schema.json`；冲突模式 Merge/Replace/SettingsOnly                                                                                                                                    |
| 设置       | 169 个 Android 键映射、TOML 配置、点路径 patch、中文/英文设置搜索、迁移 v1→v2→v3                                                   | 适配       | 6 kept / 14 adapted / 94 dropped_mobile_only / 55 legacy_unknown（`docs/settings-map.json`）                                                                                                                   |
| 模型       | 目录与安装/校验/回滚、离线模式                                                                                                     | 适配       | `data/models/catalog.json` 7 个桌面模型（语音、整句重排、候选释义、翻译）；语音默认内置 Vinput X-ASR（`speech-vinput-xasr`，随安装包分发、只读不可卸载），在模型页安装或切换其他语音模型后自动写入配置并热生效 |
| 语音       | 麦克风听写（长按可配置物理键）、录音转文字（WAV/SRT）、热词                                                                        | 适配/可选  | 内置 X-ASR 中英双语听写模型（int8 zipformer transducer）；真实推理需 `sherpa` feature；无通话字幕/声纹/系统音频采集                                                                                            |
| 界面       | 候选栏、扩展面板、符号/表情面板（经候选栏呈现）、听写浮层（`ui/qml/`）+ 控制中心（`ui/control-center/`，Qt6/QML）                  | 适配       | 主题 `aurora`/`paper`/`midnight`；无软键盘、键盘皮肤、手机手势                                                                                                                                                 |
| 系统集成   | Fcitx5 输入法 addon、UI addon、控制面 daemon（Unix socket）、systemd 用户服务、.desktop                                            | 适配       | 以 Fcitx5、XDG、systemd --user 替换 Android InputMethodService/权限/前台服务                                                                                                                                   |
| 打包       | Debian/Ubuntu、Arch、Fedora、Nix、统一 install.sh 与 check-layout.sh；`xtask dist` 三形态                                          | 适配       | `lite`/`full`/`offline`；无 `elder`                                                                                                                                                                            |

### 明确删除（移动端专属，桌面不实现也不替代）

T9/九键与 14/17/18 键合并布局、flick 虚拟键盘与假名软键盘、滑动输入（glide）、屏幕软键盘与触屏/触控板手势、按键音与振动、通话字幕（含声纹/说话人/姓名提醒）、短信验证码、OCR（全部入口）、手写与公式识别及训练数据、跨设备同步（WebDAV、设备配对、远程打字、Windows 同步）、音量键/手柄映射/手机式长按手势、长辈版、Android 生命周期与权限模型、APK 自更新、快捷方式/磁贴/小组件。
## 目录结构

```
cyime-linux/
├── Cargo.toml / Cargo.lock / rust-toolchain.toml   工作区（10 crate，Rust 1.83）
├── crates/
│   ├── cyime-protocol/      协议 DTO、XdgPaths、UiCommand、IPC 帧
│   ├── cyime-core/          Engine 状态机 + BuiltinBackend（resources/*.tsv）、aux/sentence/keymap/punctuation/stats/symbols、ffi
│   ├── cyime-rime-sys/      可选 librime 后端与便携 C++（native/cyime-native）FFI、NativeRescorer
│   ├── cyime-config/        TOML 配置读写、迁移、patch、SettingsCatalog
│   ├── cyime-ipc/           控制 socket 服务端/客户端、握手、限流
│   ├── cyime-models/        模型目录、安装/校验/回滚
│   ├── cyime-backup/        portable JSON 与完整 ZIP 备份
│   ├── cyime-media-speech/  WAV/采集、HoldToTalk、AsrBackend（fixture/sherpa）、转写、热词、worker
│   ├── cyime-cli/           cyime 二进制：daemon、config/schema/backup/models/speech...
│   └── xtask/               audit-scope / bench / dist / settings-map / sbom / licenses
├── addon/
│   ├── fcitx5-cyime/        Fcitx5 输入法引擎适配层（C++20）
│   └── fcitx5-cyime-ui/     Fcitx5 UI addon（Qt6/QML 候选面板、听写浮层）
├── ui/
│   ├── qml/                 候选栏/扩展/听写浮层/主题 QML 组件
│   └── control-center/      Qt6/QML 控制中心应用（CMake）
├── native/                  cyime-native（C++20 便携内核）、librime 及其插件源码快照、patches
├── data/
│   ├── models/              桌面模型目录（catalog.json 与内置 speech-vinput-xasr 模型）
│   └── themes/              aurora/paper/midnight 主题 JSON
├── packaging/               fcitx5 配置、systemd、.desktop、debian/arch/fedora/nix、check-layout.sh、README.md
├── protocol/                便携备份/模型目录等 JSON Schema
├── scripts/                 build-librime.sh、gen-symbol-data.py
└── docs/                    ARCHITECTURE.md / settings-map.json
```

## 依赖

| 组件                         | 版本/说明                                                                                                       |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Rust                         | 1.83+（`rust-toolchain.toml` 固定 1.83.0；workspace `rust-version = "1.83"`）                                   |
| Fcitx5                       | 5.1+（`fcitx5`、`libfcitx5core7`/开发包、`fcitx5-modules`，候选前端可选 `fcitx5-frontend-*`）                   |
| Qt6                          | 6.5+（Core/Gui/Qml/Quick/QuickControls2；QML 候选组件只用 `QtQuick`）                                           |
| CMake + Ninja + C++20 编译器 | 构建 addon / control-center / native                                                                            |
| librime（可选）              | `librime`（feature `librime`，`CYIME_LIBRIME_DIR`）；`native/` 含源码快照可自建                                 |
| sherpa-onnx（可选）          | feature `sherpa`，`CYIME_SHERPA_LIB_DIR` 指向 `libsherpa-onnx-c-api`                                            |
| Python 3                     | 仅用于 `scripts/gen-symbol-data.py`（从相邻 Android 工程重新生成 `symbols.tsv`） |

Rust 依赖均在 `Cargo.toml` 的 `[workspace.dependencies]`（serde、serde_json、toml、zip、ureq、hound、clap 等），首次构建需联网或预先 `cargo vendor`。

## 构建

```bash
# 1. Rust 工作区（可执行 cyime、库、语音 worker）
cargo build --release
# 产物在 target/release/：cyime、cyime-speech-worker 等

# 2. 范围与映射自检
cargo run -p xtask -- audit-scope
cargo run -p xtask -- settings-map --check
cargo run -p xtask -- dist --edition lite   # 或 full / offline，产出 target/dist/cyime-<edition>/

# 3. Qt6/QML 控制中心
cmake -S ui/control-center -B build/control-center -DCMAKE_BUILD_TYPE=Release
cmake --build build/control-center
# 产物：cyime-control-center

# 4. Fcitx5 addon 与 UI addon
#    addon/fcitx5-cyime/ 是 Fcitx5 输入法引擎适配层（C++20，FFI + IPC 源码，链接 cyime-core 静态库），
#    依赖 Fcitx5Core/Fcitx5Utils 开发包；addon/fcitx5-cyime-ui/ 为 UI addon（Qt6/QML）。
#    构建入口为 addon 目录下的 CMake 工程（以该目录实际提供的 CMakeLists.txt 为准）。

# 5. 打包（统一布局）
CYIME_BUILD_DIR=build ./packaging/debian/install.sh --root /tmp/cyime-stage
bash packaging/check-layout.sh --source
```

说明：`xtask dist` 只暂存数据/配置/服务文件与 `manifest.json`，本机二进制与原生库（cyime、libcyime.so、libcyime-ui.so 等）需先构建后由 `packaging/debian/install.sh` 放入同一构建目录。发行版打包命令见 [`packaging/README.md`](packaging/README.md)。

## 运行与安装

```bash
# 开发/手动：启动控制面 daemon（默认 socket 见下），或让 Fcitx5 按需拉起
cyime daemon
cyime --offline ping
cyime --offline status

# 安装 Fcitx5 配置（各发行版包或 install.sh 已放置到 /usr/share/fcitx5）
# cyime.conf / cyime-ui.conf / cyime.im.conf（packaging/fcitx5/）
fcitx5-remote -r
# 在 Fcitx5 配置工具中添加 CyIME（UniqueName=cyime），或编辑 ~/.config/fcitx5/profile

# 用户级 systemd 守护进程（可选）
systemctl --user enable --now cyime-daemon.service
# 单元文件：packaging/systemd/cyime-daemon.service（ExecStart=/usr/bin/cyime daemon）

# 控制中心
cyime-control-center
```

常用 CLI：`cyime config get/set/search`、`cyime schema list/set`、`cyime backup create/verify/restore`、`cyime models list/install/verify/uninstall/rollback`、`cyime speech transcribe <WAV> [--srt]`、`cyime dictate`、`cyime deploy ...`、`cyime event ...`。离线操作可加 `--offline`。

## 配置路径（XDG）

依据 `cyime_protocol::paths::XdgPaths`；若设置 `CYIME_HOME`，所有路径都落在该根下（`config/`、`data/`、`state/`、`cache/`、`run/`），用于自定义运行目录。

| 内容           | 路径                                                                                                                                                                             |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 配置           | `$XDG_CONFIG_HOME/cyime/config.toml`（默认 `~/.config/cyime/config.toml`）、用户主题 `themes/`                                                                                   |
| 数据           | `$XDG_DATA_HOME/cyime/`：`rime/`、`models/`、`speech_tuning/speech_tuning.json`、`backups/`                                                                                      |
| 状态/日志/诊断 | `$XDG_STATE_HOME/cyime/`：`logs/`、`rime/`、`diagnostics/`、`portable-legacy.json`                                                                                               |
| 缓存           | `$XDG_CACHE_HOME/cyime/`（模型下载）                                                                                                                                             |
| 运行时         | `$XDG_RUNTIME_DIR/cyime/control.sock`（目录 0700，socket 0600）；无 `XDG_RUNTIME_DIR` 时回退 `$XDG_STATE_HOME/cyime/run`；`CYIME_HOME` 时为 `$CYIME_HOME/run/cyime/control.sock` |
| 系统只读       | `/usr/share/cyime`（可用 `CYIME_SYSTEM_DATA_DIR` 覆盖）：themes、models、rime-system                                                                                             |
| 权限           | 目录 0700，私有文件 0600；配置写入为原子写（临时文件 + fsync + rename）；损坏配置重命名为 `config.toml.corrupt-<ts>`                                                             |

## 平台特性与已知限制

- **Wayland 与 X11**：候选窗随光标由 Fcitx5 文本输入协议提供；Wayland 浮层/置顶/焦点行为由合成器决定，KDE Plasma 6 Wayland 与 X11 优先验证，GNOME Wayland / wlroots 以候选栏与标准浮层可用为准。
- **长按听写**：依赖 Fcitx5 收到所配置按键的按下/松开事件；默认在 CyIME 激活时生效，最终文本提交到按下时的输入上下文；焦点切换取消并丢弃。独立修饰键在各合成器的送达情况需实测（addon 侧做定时，daemon 侧执行）。
- **周边文本**：候选删除、整句编辑依赖客户端经 Fcitx5 暴露的上下文；不可用时退回组合串内编辑。
- **语音**：默认 fixture 后端不加载真实模型；`sherpa` feature 需要 `CYIME_SHERPA_LIB_DIR` 与系统库；麦克风采集通过外部命令（`pw-record`/`parec`），不做系统音频/字幕/声纹。
- **Rime 方案**：内置词库按 Android 源词库融合规则生成（base+ext+8105 约 86 万条带拼音/权重/声调词条，并应用 removed 过滤、domain/user/new/spoken floors、resultQuestion 与那/哪修正），支持全拼/小鹤/自然码与五笔 86；完整 Rime 方案仍需可选 `librime` 后端，librime 后端在缺少 `CYIME_LIBRIME_DIR` 时不会启用。
- **整句重排**：仅 26 键全拼/小鹤双拼路径；模型需另行安装；默认模型不可用时不参与排序。
- **符号与表情**：内置 5234 条符号/emoji/颜文字数据（56 个分类）随 `cyime-core` 内嵌，无需外部资源；`emoji_enabled=false` 时检索过滤 emoji；快捷键 `toggle_symbol_panel` 默认 ``Ctrl+` ``。
- **Linux 依赖现状**：`addon/fcitx5-cyime`、`addon/fcitx5-cyime-ui`、`ui/control-center` 均可用 CMake + Ninja 构建（见各自 README）；范围审计以 `cargo run -p xtask -- audit-scope` 零命中为通过标准。
- **许可**：代码 GPL-3.0-only；模型、词典等第三方资产可能有各自许可（见 `packaging/README.md`）；商业分发前需逐项确认。

## 许可

GPL-3.0-only，源于 Android CyIME（[Cyletix/CyIME](https://github.com/Cyletix/CyIME)，GPL-3.0）。见 `LICENSE`（复制自 Android 原工程，GPL-3.0）与 `Cargo.toml` 的 `license` 字段。`cargo run -p xtask -- licenses` / `sbom` 可生成依赖许可与 SBOM 清单（`target/` 下）。模型、词典等第三方资产可能有各自许可，商业分发前需逐项确认。

原项目 CyIME 的作者为 [Cyletix](https://github.com/Cyletix)，原项目 README 见 <https://github.com/Cyletix/CyIME/blob/main/README.md>；再次感谢原作者与所有贡献者。
