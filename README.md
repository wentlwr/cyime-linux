# CyIME Linux（cyime-linux）

Android 输入法 CyIME（GPL-3.0，内部版本 1.16.12）面向 Linux 桌面的 **1:1 功能移植**：保留 26 键全拼与双拼（小鹤/自然码）、五笔、候选与整句编辑、双拼辅助码、标点与繁简、内置符号与表情面板、离线备份与模型管理；以 **Fcitx5 输入法框架 + Qt6/QML 前端 + Rust 核心引擎** 实现。移动端专属能力（T9/九键、滑行、软键盘、通话字幕、短信验证码、OCR、手写/公式、跨端同步、长辈版等）按 v3.2 最终范围**明确删除**，不进入桌面代码路径。

> **English summary**: CyIME Linux is a desktop port of the Android CyIME IME. It keeps the 26-key full pinyin and double pinyin (Xiaohe/natural code) input, wubi86, candidates/paging, sentence editor, aux-code, punctuation, a built-in symbol/emoji panel (5234 symbols/emoji/kaomoji, searchable categories, ``Ctrl+` `` shortcut), offline backup, model manager and settings migration. The core is a Rust workspace (11 crates, `cyime-core` state machine, `cyime-cli` daemon/CLI, `cyime-replay` golden corpus, optional librime/sherpa), with Fcitx5 addons under `addon/` and a Qt6/QML control center under `ui/`. Mobile-only features (T9, glide typing, soft keyboard, captions, SMS verification codes, OCR, handwriting/formula, cross-device sync, elder edition) are removed by design. GPL-3.0-only. See `docs/PARITY.md`, `docs/MIGRATION.md`, `docs/TESTING.md`, `docs/settings-map.json`.

## 功能总览

| 领域 | 能力 | Linux 状态 | 边界 / 说明 |
|---|---|---|---|
| 输入方案 | 26 键全拼（`rime_ice`/`luna_pinyin`）、小鹤双拼（`double_pinyin_flypy`）、自然码双拼、五笔 86（`wubi86`） | 保留 | 内置确定性词库开箱即用；更多 Rime 方案可选接 librime（feature `librime` + `CYIME_LIBRIME_DIR`） |
| 输入能力 | 候选选择、数字键选词、翻页（方向键/PageUp/Down 可映射）、退格、Esc 取消、回车原始编码、Shift 切换、`ascii_mode` 直通 | 保留/适配 | 只接受物理键盘事件；`KeyEvent` 的 release/repeat 不改变状态 |
| 进阶 | 双拼辅助码（反引号触发）、sentence editor（含 `Ctrl+Return` 重新编辑）、forget/undo | 保留/适配 | 语料与单测覆盖，见 `tests/corpus/README.md` |
| 整句重排 | `t9_rerank`/`t9_ngram`（历史前缀，仅 26 键全拼/小鹤双拼） | 可选 | 模型不随仓库，经模型管理安装；T9 布局重排删除 |
| 标点与输出 | 全角/半角、跟随方案、ASCII/全角模式、繁简 | 保留 | `punctuation.mode` = `follow_scheme` / `ascii` / `full_width` |
| 符号与表情 | 内置 5234 条符号/emoji/颜文字数据（56 个分类），支持分类浏览与关键词搜索；``Ctrl+` ``（Backquote，`toggle_symbol_panel`）打开/关闭 | 保留 | 数据 `crates/cyime-core/resources/symbols.tsv`（随二进制内嵌）；`emoji_enabled` 控制 emoji 是否参与检索 |
| 备份 | portable JSON、完整 ZIP、旧 `.cyime-keys.json` 只读兼容 | 保留 | `protocol/portable-backup.schema.json`；冲突模式 Merge/Replace/SettingsOnly |
| 设置 | 169 个 Android 键映射、TOML 配置、点路径 patch、中文/英文设置搜索、迁移 v1→v2→v3 | 适配 | 6 kept / 14 adapted / 94 dropped_mobile_only / 55 legacy_unknown（`docs/settings-map.json`） |
| 模型 | 目录与安装/校验/回滚、离线模式 | 适配 | `data/models/catalog.json` 7 个桌面模型（语音、整句重排、候选释义、翻译）；语音默认内置 Vinput X-ASR（`speech-vinput-xasr`，随安装包分发、只读不可卸载），在模型页安装或切换其他语音模型后自动写入配置并热生效 |
| 语音 | 麦克风听写（长按可配置物理键）、录音转文字（WAV/SRT）、热词 | 适配/可选 | 内置 Vinput X-ASR 中英双语听写模型（int8 zipformer transducer）；真实推理需 `sherpa` feature；无通话字幕/声纹/系统音频采集 |
| 界面 | 候选栏、扩展面板、符号/表情面板（经候选栏呈现）、听写浮层（`ui/qml/`）+ 控制中心（`ui/control-center/`，Qt6/QML） | 适配 | 主题 `aurora`/`paper`/`midnight`；无软键盘、键盘皮肤、手机手势 |
| 系统集成 | Fcitx5 输入法 addon、UI addon、控制面 daemon（Unix socket）、systemd 用户服务、.desktop | 适配 | 以 Fcitx5、XDG、systemd --user 替换 Android InputMethodService/权限/前台服务 |
| 打包 | Debian/Ubuntu、Arch、Fedora、Nix、统一 install.sh 与 check-layout.sh；`xtask dist` 三形态 | 适配 | `lite`/`full`/`offline`；无 `elder` |

### 明确删除（移动端专属，桌面不实现也不替代）

T9/九键与 14/17/18 键合并布局、flick 虚拟键盘与假名软键盘、滑动输入（glide）、屏幕软键盘与触屏/触控板手势、按键音与振动、通话字幕（含声纹/说话人/姓名提醒）、短信验证码、OCR（全部入口）、手写与公式识别及训练数据、跨设备同步（WebDAV、设备配对、远程打字、Windows 同步）、音量键/手柄映射/手机式长按手势、长辈版、Android 生命周期与权限模型、APK 自更新、快捷方式/磁贴/小组件。完整矩阵见 [`docs/PARITY.md`](docs/PARITY.md)。

## 架构

```
┌──────────────────────────────────────────────────────────────────────┐
│ 应用 / 桌面输入法框架                                                │
│  Fcitx5 ──► addon/fcitx5-cyime（InputMethodEngineV2，C++20 薄适配层）  │
│              │  C ABI（cyime_engine_*.h，cyime-core feature ffi）      │
│              ▼                                                       │
│         ┌──────────────────────────────┐   Unix socket (cyime-ipc)   │
│         │ crates/cyime-core            │◄───────────────┐           │
│         │  Engine / UiCommand 状态机    │                │           │
│         │  BuiltinBackend（全拼/双拼/   │        cyime daemon        │
│         │  五笔/辅助码/句子/标点/统计）  │   (crates/cyime-cli host)  │
│         │  内置符号/表情面板（symbols）  │                │           │
│         └──────┬───────────────┬───────┘                │           │
│                │重排钩子        │词库/符号资源            │           │
│   cyime-rime-sys（可选 librime / native/cyime-native / NativeRescorer）│
│                                                          │           │
│  cyime-config  cyime-backup  cyime-models  cyime-media-speech       │
│  cyime-protocol  cyime-replay  xtask                                 │
│                          ▲                               │           │
│                          │ 控制面/配置/备份/模型/语音     │           │
│              ui/control-center（Qt6/QML）    ui/qml + addon/fcitx5-cyime-ui（候选栏/面板）
└──────────────────────────────────────────────────────────────────────┘
```

- 数据流：按键 → Fcitx5 addon → `cyime-core`（Rust 状态机）→ `EngineEffect`（Commit / DeleteSurrounding / ForwardKey / Notify）→ addon 回写 Fcitx5。控制中心、备份、模型、语音、符号/表情检索通过 `cyime` CLI 或控制 socket 操作 daemon。
- 契约细节（结构体、trait、路径、socket 安全）见 [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)。

## 目录结构

```
cyime-linux/
├── Cargo.toml / Cargo.lock / rust-toolchain.toml   工作区（11 crate，Rust 1.83）
├── crates/
│   ├── cyime-protocol/      协议 DTO、XdgPaths、UiCommand、金标格式、IPC 帧
│   ├── cyime-core/          Engine 状态机 + BuiltinBackend（resources/*.tsv）、aux/sentence/keymap/punctuation/stats/symbols、ffi
│   ├── cyime-rime-sys/      可选 librime 后端与便携 C++（native/cyime-native）FFI、NativeRescorer
│   ├── cyime-config/        TOML 配置读写、迁移、patch、SettingsCatalog
│   ├── cyime-ipc/           控制 socket 服务端/客户端、握手、限流
│   ├── cyime-models/        模型目录、安装/校验/回滚
│   ├── cyime-backup/        portable JSON 与完整 ZIP 备份
│   ├── cyime-media-speech/  WAV/采集、HoldToTalk、AsrBackend（fixture/sherpa）、转写、热词、worker
│   ├── cyime-replay/        金标回放器
│   ├── cyime-cli/           cyime 二进制：daemon、config/schema/backup/models/speech...
│   └── xtask/               parity / audit-scope / bench / dist / settings-map / sbom / licenses
├── addon/
│   ├── fcitx5-cyime/        Fcitx5 输入法引擎适配层（C++20）
│   └── fcitx5-cyime-ui/     Fcitx5 UI addon（Qt6/QML 候选面板、听写浮层）
├── ui/
│   ├── qml/                 候选栏/扩展/听写浮层/主题 QML 组件
│   └── control-center/      Qt6/QML 控制中心应用（CMake）
├── native/                  cyime-native（C++20 便携内核）、librime 及其插件源码快照、patches
├── data/
│   ├── models/              桌面模型目录（catalog.json 与内置 speech-vinput-xasr 模型）
│   ├── themes/              aurora/paper/midnight 主题 JSON
│   ├── settings/            settings-map.json（与 docs/ 下字节一致）
│   ├── rime-system/         系统级 Rime 数据（运行时只读来源）
│   └── licenses/            第三方许可/模型许可说明（预留目录）
├── packaging/               fcitx5 配置、systemd、.desktop、debian/arch/fedora/nix、check-layout.sh、README.md
├── protocol/                便携备份/模型目录等 JSON Schema
├── tests/
│   ├── corpus/              金标语料 44 case（8 文件）+ README
│   ├── golden-gen/          独立录制工具（真实引擎驱动）
│   ├── interop/             便携备份夹具 + 校验脚本
│   └── media/               合成 WAV 夹具 + 生成脚本
├── scripts/                 verify.sh / check-corpus.sh / smoke-daemon.sh / gen-symbol-data.py
└── docs/                    ARCHITECTURE.md / PARITY.md / MIGRATION.md / TESTING.md / settings-map.json
```

## 依赖

| 组件 | 版本/说明 |
|---|---|
| Rust | 1.83+（`rust-toolchain.toml` 固定 1.83.0；workspace `rust-version = "1.83"`） |
| Fcitx5 | 5.1+（`fcitx5`、`libfcitx5core7`/开发包、`fcitx5-modules`，候选前端可选 `fcitx5-frontend-*`） |
| Qt6 | 6.5+（Core/Gui/Qml/Quick/QuickControls2；QML 候选组件只用 `QtQuick`） |
| CMake + Ninja + C++20 编译器 | 构建 addon / control-center / native |
| librime（可选） | `librime`（feature `librime`，`CYIME_LIBRIME_DIR`）；`native/` 含源码快照可自建 |
| sherpa-onnx（可选） | feature `sherpa`，`CYIME_SHERPA_LIB_DIR` 指向 `libsherpa-onnx-c-api` |
| Python 3 | 仅用于 `tests/media/generate_wav.py`、`scripts/gen-symbol-data.py`（从相邻 Android 工程重新生成 `symbols.tsv`） |

Rust 依赖均在 `Cargo.toml` 的 `[workspace.dependencies]`（serde、serde_json、toml、zip、ureq、hound、clap 等），首次构建需联网或预先 `cargo vendor`。

## 构建

```bash
# 1. Rust 工作区（可执行 cyime、库、语音 worker）
cargo build --release
# 产物在 target/release/：cyime、cyime-speech-worker 等

# 2. 范围/语料/映射自检
cargo run -p xtask -- parity --strict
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

常用 CLI：`cyime config get/set/search`、`cyime schema list/set`、`cyime backup create/verify/restore`、`cyime models list/install/verify/uninstall/rollback`、`cyime speech transcribe <WAV> [--srt]`、`cyime dictate`、`cyime golden run`、`cyime deploy ...`、`cyime event ...`。测试与自动化统一使用 `--offline`。

## 配置路径（XDG）

依据 `cyime_protocol::paths::XdgPaths`；若设置 `CYIME_HOME`，所有路径都落在该根下（`config/`、`data/`、`state/`、`cache/`、`run/`），用于测试隔离。

| 内容 | 路径 |
|---|---|
| 配置 | `$XDG_CONFIG_HOME/cyime/config.toml`（默认 `~/.config/cyime/config.toml`）、用户主题 `themes/` |
| 数据 | `$XDG_DATA_HOME/cyime/`：`rime/`、`models/`、`speech_tuning/speech_tuning.json`、`backups/` |
| 状态/日志/诊断 | `$XDG_STATE_HOME/cyime/`：`logs/`、`rime/`、`diagnostics/`、`portable-legacy.json` |
| 缓存 | `$XDG_CACHE_HOME/cyime/`（模型下载） |
| 运行时 | `$XDG_RUNTIME_DIR/cyime/control.sock`（目录 0700，socket 0600）；无 `XDG_RUNTIME_DIR` 时回退 `$XDG_STATE_HOME/cyime/run`；`CYIME_HOME` 时为 `$CYIME_HOME/run/cyime/control.sock` |
| 系统只读 | `/usr/share/cyime`（可用 `CYIME_SYSTEM_DATA_DIR` 覆盖）：themes、models、rime-system |
| 权限 | 目录 0700，私有文件 0600；配置写入为原子写（临时文件 + fsync + rename）；损坏配置重命名为 `config.toml.corrupt-<ts>` |

## 测试

```bash
cargo test --workspace                       # 11 crate 单元/集成测试
cargo run -p xtask -- parity --strict        # 金标语料 44/44
cargo run -p xtask -- audit-scope            # 移动端专属残留扫描
bash scripts/check-corpus.sh                 # 独立 goldengen 校验（或 --generate 重录）
bash tests/interop/verify.sh                 # portable 备份校验/恢复
bash scripts/smoke-daemon.sh                 # 临时 CYIME_HOME daemon 启停
bash scripts/verify.sh                       # 上述一键串联
```

详见 [`docs/TESTING.md`](docs/TESTING.md)、[`tests/corpus/README.md`](tests/corpus/README.md)、[`tests/interop/README.md`](tests/interop/README.md)、[`tests/media/README.md`](tests/media/README.md)。

## 平台特性与已知限制

- **Wayland 与 X11**：候选窗随光标由 Fcitx5 文本输入协议提供；Wayland 浮层/置顶/焦点行为由合成器决定，KDE Plasma 6 Wayland 与 X11 优先验证，GNOME Wayland / wlroots 以候选栏与标准浮层可用为准。
- **长按听写**：依赖 Fcitx5 收到所配置按键的按下/松开事件；默认在 CyIME 激活时生效，最终文本提交到按下时的输入上下文；焦点切换取消并丢弃。独立修饰键在各合成器的送达情况需实测（addon 侧做定时，daemon 侧执行）。
- **周边文本**：候选删除、整句编辑依赖客户端经 Fcitx5 暴露的上下文；不可用时退回组合串内编辑。
- **语音**：默认 fixture 后端不加载真实模型；`sherpa` feature 需要 `CYIME_SHERPA_LIB_DIR` 与系统库；麦克风采集通过外部命令（`pw-record`/`parec`），不做系统音频/字幕/声纹。
- **Rime 方案**：内置词库按 Android 源词库融合规则生成（base+ext+8105 约 86 万条带拼音/权重/声调词条，并应用 removed 过滤、domain/user/new/spoken floors、resultQuestion 与那/哪修正），支持全拼/小鹤/自然码与五笔 86；完整 Rime 方案仍需可选 `librime` 后端，librime 后端在缺少 `CYIME_LIBRIME_DIR` 时不会启用。
- **整句重排**：仅 26 键全拼/小鹤双拼路径；模型需另行安装；默认模型不可用时不参与排序。
- **符号与表情**：内置 5234 条符号/emoji/颜文字数据（56 个分类）随 `cyime-core` 内嵌，无需外部资源；`emoji_enabled=false` 时检索过滤 emoji；快捷键 `toggle_symbol_panel` 默认 ``Ctrl+` ``。
- **Linux 依赖现状**：`addon/fcitx5-cyime`、`addon/fcitx5-cyime-ui`、`ui/control-center` 均可用 CMake + Ninja 构建（见各自 README）；完整验证用 `scripts/verify.sh`，范围审计以 `cargo run -p xtask -- audit-scope` 零命中为通过标准。
- **许可**：代码 GPL-3.0-only；模型、词典等第三方资产可能有各自许可（部分含非商业条款，见 `data/licenses/`（仓库预留目录）与 `packaging/README.md`）；商业分发前需逐项确认。

## 许可

GPL-3.0-only，源于 Android CyIME（GPL-3.0）。见 `LICENSE`（复制自 Android 原工程，GPL-3.0）与 `Cargo.toml` 的 `license` 字段。`cargo run -p xtask -- licenses` / `sbom` 可生成依赖许可与 SBOM 清单（`target/` 下）。模型、词典等第三方资产可能有各自许可，商业分发前需逐项确认。
