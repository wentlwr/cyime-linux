# Android CyIME → Linux cyime-linux 代码对照（MIGRATION）

- Android 源码：同级目录 `../CyIME`（基线 `main` 分支 `5f4d4b4ef`，内部版本 1.16.12，包名 `com.cyletix.cyime` / `com.kingzcheung.xime`，GPL-3.0）
- Linux 源码：`cyime-linux/`（Rust workspace 版本 `1.16.12`）
- 路径约定：下表 Android 路径相对 `CyIME/`，Linux 路径相对 `cyime-linux/`；“改写”说明为什么不能逐行翻译；“删除”说明为何不做桌面替代。

## 1. 输入法核心与服务

| Android 文件 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `app/src/main/java/com/kingzcheung/xime/service/XimeInputMethodService.kt` | `InputMethodService` 生命周期 + 按键路由 + 提交 | `crates/cyime-core/src/engine.rs`（状态机）、`addon/fcitx5-cyime/`（Fcitx5 `InputMethodEngineV2` 适配层） | **改写**：Android 生命周期在桌面不存在；业务动作迁入 Rust `UiCommand`/`EngineReply`，addon 只做 `KeyEvent` ↔ JSON 与 `EngineEffect` 应用 |
| `service/ImeKeyRouter.kt` | 按键与模式切换路由 | `crates/cyime-core/src/keymap.rs`、`engine.rs` | **改写**：只保留物理键盘分支（ASCII 直通、Shift 切换、数字选词、翻页、Esc/回车/退格、Ctrl+Return），删除 T9/flick/滑行/长按菜单分支 |
| `service/ImeSentenceEditor.kt` | 整句编辑 | `crates/cyime-core/src/sentence.rs` | **改写**：句子编辑状态机独立为 `OpenSentenceEditor`/`SentenceEdit` 命令，输出 `DeleteSurrounding` + `Commit`；金标语料 `rime-ice-sentence-editor-*` |
| `service/AuxCodeController.kt`、`rime/AuxCodeSession.kt`、`rime/AuxCodeTables.kt`、`rime/AuxCodeComments.kt` | 双拼辅助码 | `crates/cyime-core/src/aux.rs` | **改写**：保留辅助码过滤与注释语义；触发为物理反引号键；语料 `flypy-aux-panel-*` |
| `rime/RimeEngine.kt` | ~80 个 JNI 方法：会话、按键、候选、选择、遗忘、整句、辅助码 | `crates/cyime-core`（`Engine`/`BuiltinBackend`）、`crates/cyime-rime-sys`（可选 `RimeBackend`，feature `librime`） | **改写为 Rust API + C ABI**：`Engine::{command, apply, snapshot, get...}`；`cyime-core` feature `ffi` 导出 `cyime_engine_new` 等；JNI 外壳不迁移 |
| `rime/RimePaths.kt` | edit/user/activeSet/candidateSet 路径语义 | `crates/cyime-protocol/src/paths.rs`（`XdgPaths`） | **改写**：系统数据只读 `CYIME_SYSTEM_DATA_DIR`（默认 `/usr/share/cyime`），用户数据写 `$XDG_DATA_HOME/cyime/rime`；`CYIME_HOME` 可整体隔离 |
| `rime/*` 其他（Preparation、自动部署、方案表） | Rime 方案/部署准备 | `crates/cyime-core/src/builtin.rs`（内置确定性词库）；可选外部 librime + `native/librime` | **改写/可选**：轻量版内置词典开箱可用；完整 Rime 方案经 `CYIME_LIBRIME_DIR` + feature `librime` 接入 |
| `service/KeyCodeMapper.kt`、`ImePreeditEditor.kt`、`InlineCompositionEditor.kt`、`EditorSurroundingText.kt` 等 | 编辑框、预编辑、周边文本 | `crates/cyime-core/src/sentence.rs` + `EngineEffect::DeleteSurrounding`；addon 映射到 Fcitx5 | **改写**：周边文本能力依赖 Fcitx5 客户端，采用“有则用、无则组合串内编辑” |

## 2. 原生层（JNI → 便携 C++ / Rust）

| Android 路径 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `app/src/main/jni/cyime_rime/`（`algebra_by_part.cc`、`full_pinyin_aux.cc`、`full_pinyin_tail.cc` 等） | 全拼辅助码/尾码、按部分代数、整句评分 | `native/cyime-native/src/`（C++20，`cyime_native.h` C ABI，CMake）+ `crates/cyime-rime-sys`（`portable`、`ffi`） | **保留算法、去 JNI**：公开符号改用 `cyime_*`；不保留 T9 布局重排/九键 rescorer；Rust `portable` 模块提供等价实现 |
| `app/src/main/jni/cyime_rime/sentence_rescore`、`cylm`、`onnx_*.cc` | 整句重排、CyLM、ONNX | `crates/cyime-rime-sys/src/rescore.rs`（`NativeRescorer`）；`crates/cyime-core` 的 `SentenceRescorer` 钩子 | **可选**：仅 26 键全拼/小鹤双拼启用；模型（`t9_rerank.onnx` 等）不随仓库 |
| `app/src/main/jni/librime-t9/` | T9 解码、数字分段、T9 N-gram、T9 联合解码 | —（仅保留被 26 键方案复用的句法评分/重排部分） | **部分保留、其余删除**：T9 布局重排不移植；旧 `t9_sentence.onnx` 不迁移 |
| `app/src/main/jni/librime_jni/rime_jni.cc` | JNI 导出（候选策略、混合输入、用户库） | `crates/cyime-rime-sys`（feature `librime`，`rime`/`rime_backend` 模块，`CYIME_LIBRIME_DIR`） | **改写**：可选 FFI 封装；轻量版不依赖系统 librime |
| `app/src/main/jni/cyime_azookey/` | 日语 AzooKey | —（日语 romaji 经可选 librime 方案） | **删除/可选**：不移植专用转换器，不做假名 flick |
| `app/src/main/jni/handwriting_jni.cc` | 手写/公式 | — | **删除**：整个 `handwriting` 模块、模型与训练导出不迁移 |
| `app/src/main/jni/librime`、`librime-lua`、`librime-octagram`、`librime-predict`、`snappy` 等子模块 | 第三方 C++ 依赖 | `native/librime`、`native/librime-lua`、`native/librime-octagram`、`native/librime-predict`、`native/snappy` | **保留源码快照**：可选构建；`native/patches` 承接原补丁 |

## 3. 配置与设置

| Android 文件 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `settings/SettingsPreferences.kt` | 169 个 SharedPreferences 键 | `crates/cyime-config`（`ConfigStore`、`SettingsCatalog`、`patch.rs`、`store.rs`）；`crates/cyime-protocol/src/settings.rs`（`Config`）；`docs/settings-map.json` | **改写**：Android 键 → `Config` 点路径；未知旧键保留 `Config::legacy`；损坏文件自动备份重命名；TOML 存储 |
| `settings/PortablePreferences.kt`、`settings/BackupManager.kt`、`BackupRestoreTransaction.kt` | 便携/完整备份 | `crates/cyime-backup`（`portable.rs`、`full.rs`）、`crates/cyime-cli`（`backup` 子命令） | **保持格式契约**：`protocol/portable-backup.schema.json`；`.cyime-keys.json` 只读 |
| `settings/KeysConfigHelper.kt`、`KeySettingsBackup.kt` | 手机键盘几何/手势/按键配置 | `crates/cyime-core/src/keymap.rs`（物理键盘快捷键）；旧键只读保留 | **改写**：桌面快捷键新模型；不迁移键盘几何与手势字段（`tests/interop` 样例给出 `legacy.ignored` 示例） |
| `ui/settings/SettingsSearch.kt` | 设置搜索 | `crates/cyime-config/src/catalog.rs`（`SettingsCatalog::search`） | **改写**：中英文别名索引，`SearchHit` 输出 |
| `settings/*Preferences.kt`（`FrostedGlassPreferences`、`BackgroundMotionPreferences`、`KeyEffectPreferences` 等） | 外观/磨砂/动效/按键效果 | `appearance.*`（主题、字体、透明度、圆角、候选高亮） | **整理**：手机专属项标为 `dropped_mobile_only`；主题控制见 `data/themes/README.md` |
| `settings/LanguagePreferences.kt` 等 | 语言/方案偏好 | `script`/`schema` 配置 + `cyime schema list/set` | **改写**：内置方案 `rime_ice`、`double_pinyin_flypy`、`double_pinyin_ziranma`、`wubi86` 等 |

## 4. 符号与表情面板

| Android 文件 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `data/SymbolData.kt`、`EmojiData.kt`、`KaomojiData.kt`、`service/EmailSuffixes.kt` | 符号、emoji、颜文字与邮箱后缀数据 | `crates/cyime-core/resources/symbols.tsv`（由 `scripts/gen-symbol-data.py` 生成，5234 条、56 个分类）；`crates/cyime-core/src/symbols.rs` | **改写**：合并为 UTF-8 TSV（分类 + 关键词），随 `cyime-core` 内嵌；`toggle_symbol_panel`（默认 ``Ctrl+` ``）打开面板，支持分类浏览与关键词搜索 |
| Android 符号/emoji/颜文字软键盘页面 | 符号输入界面 | 引擎 `SymbolSession`/`SymbolLevel`/`SymbolHit` + 候选栏/扩展面板展示；`CandidateSource::Symbol` 上屏 | **改写**：无软键盘页面，复用候选栏展示分类与条目；`emoji_enabled` 控制 emoji 是否参与检索 |

## 5. 语音、模型与转写

| Android 文件 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `speech/AsrBackend.kt`、`OfflineAsrBackend.kt`、`AsrInferenceService.kt`、`AsrModelManager.kt`、`AsrBackendFactory.kt` 等 | 离线/流式听写 | `crates/cyime-media-speech`（`backend.rs`、`vad.rs`、`worker.rs`、`bin/cyime-speech-worker`、`hold.rs`）；CLI `dictate` | **改写**：`AsrBackend` 抽象 + `FixtureBackend`（默认，确定性）；`SherpaBackend` 需 `sherpa` feature 与 `CYIME_SHERPA_LIB_DIR`；麦克风用 `pw-record`/`parec` |
| `speech/caption/*`、`CaptionInferenceClient.kt`、`CaptionDictationArbiter.kt` | 通话字幕/声纹/说话人 | — | **删除**：无系统音频采集、无字幕/声纹 |
| `transcribe/TranscribeActivity.kt`、`TranscribeEngineService.kt`、`TranscribeMicRecorder.kt`、`TranscribePlugin.kt`、`TranscribeScreen.kt`、`TranscribeStore.kt` | 录音转文字 | `crates/cyime-media-speech`（`worker.rs`、`audio.rs`、`transcribe` 模块）、`cyime speech transcribe <WAV> [--srt]` | **改写**：桌面窗口/CLI 处理用户选择的 WAV；不接系统音频，不做悬浮字幕；支持 SRT 导出 |
| `model/ModelManager.kt`、`BuiltinModelCatalog.kt`、`ModelDownloader.kt`、`ModelInstallation.kt`、`CandidateModelCatalog.kt` 等 | 模型目录、下载、校验、安装 | `crates/cyime-models`（`catalog.rs`、`download.rs`、`manager.rs`）；`data/models/catalog.json`；`cyime models ...` | **改写**：桌面模型类别 speech/association/sentence-rescore/candidate-gloss/translation；本地目录安装、SHA-256 校验、回滚；拒绝移动端模型条目 |

## 6. UI 与系统入口

| Android 文件 | 职责 | Linux 目标 | 处理方式与理由 |
|---|---|---|---|
| `ui/keyboard/CandidateBar.kt` | 候选栏 | `ui/qml/CandidateBar.qml`、`CandidateList.qml`、`ExtendedPanel.qml`、`Theme.qml`；`addon/fcitx5-cyime-ui` | **重写**：Compose → 纯 Qt6/QML，信号/属性契约见 `ui/qml/README.md` |
| `ui/keyboard/KeyboardView.kt`、`KeyboardLayout.kt`、`KeyboardResizeOverlay.kt`、`ui/keyboard/*` 其他键盘文件 | 软键盘、布局、缩放、皮肤 | — | **删除**：桌面只有物理键盘 |
| 设置/主题等 Compose 页面 | 控制中心 | `ui/control-center`（Qt6/QML，`CMakeLists.txt`、`qml/*`、`src/{DaemonClient,SettingsBridge,ThemeBridge,KeySpec}.{cpp,h}`） | **重写**：Qt6 QuickControls2；通过 Unix socket 调 daemon |
| 听写浮层/转写窗口 Compose UI | 语音界面 | `ui/qml/DictationOverlay.qml`（addon `dictation` D-Bus 驱动）+ 控制中心转写页面 | **重写** |
| `ui/theme/*` 主题资源 | 主题/皮肤 | `data/themes/{aurora,paper,midnight}.json`、`index.json` | **改写**：候选栏/面板主题 JSON schema |
| `MainActivity.kt`、`XimeApplication.kt`、`ShortcutManager`、`TileService`、`BOOT_COMPLETED`/`PACKAGE_REPLACED` 接收器、`CaptionLauncher*` 等 | Android 入口/快捷方式/广播 | `.desktop`（`packaging/desktop/cyime-control-center.desktop`）、Fcitx5 addon 配置 | **删除 Android 入口**，由桌面 .desktop/Fcitx5/发行版包替代 |
| `glide/`、`ocr/`、`handwriting/`、`camera/`、`webdav/`、`software keyboard` 相关、`elderEdition`、`GamepadInput.kt`、`VolumeKey*` 等 | 移动端专属 | — | **删除**：清单见 `docs/PARITY.md` §6；`xtask audit-scope` 扫描残留 |
| `app/src/main/assets/*`（Rime 方案、词典、字体、emoji 等） | 数据资产 | `data/rime-system`、`data/rime-system-src`、`data/themes`、`data/settings`、`crates/cyime-core/resources/*.tsv` | **按桌面范围挑选**：只纳入 26 键全拼/双拼/五笔与保留功能所需数据；T9/手写/OCR/字幕模型不迁移 |

## 7. 构建、测试与打包

| Android | Linux | 说明 |
|---|---|---|
| Gradle + JDK17 + NDK（`:app` 等） | Cargo workspace（`Cargo.toml` 11 个 crate）+ 可选 CMake（`native/cyime-native`、`ui/control-center`、`addon/`） | 无 Android SDK/NDK 依赖；Rust 1.83+（`rust-toolchain.toml` 固定 1.83.0） |
| `app/src/test`、`androidTest` JVM 测试 | `crates/*/tests` + `crates/cyime-core/tests/engine.rs`；`tests/corpus` 金标语料（44 case）+ `cyime-replay`；`tests/interop`、`tests/media`；`ui/tests` QML smoke | 等价性由金标回放（`xtask parity --strict`）与差分语料保证，见 `docs/TESTING.md` |
| Gradle 构建 APK、`CyIME-<ver>-arm64-v8a.apk` | `cargo build --release`、`cargo run -p xtask -- dist --edition lite|full|offline`、`packaging/{debian,arch,fedora,nix}` | 无长辈版、无 APK 自更新；发行形态 lite/full/offline |

## 8. 关键差异总结（改写理由一句话版）

1. **平台生命周期**：Android `InputMethodService`/`Intent`/`SharedPreferences`/`Room` → Fcitx5 addon + Rust 状态机 + TOML/JSON 文件。
2. **算法内核**：C++ 保留（便携 C++20 + C ABI），外层由 JNI 改为 Rust FFI 与可选 librime。
3. **UI**：Compose 全部改写为 Qt6/QML 候选栏、面板与控制中心；软键盘/手势整项删除。
4. **符号与表情**：Android 内置数据合并为 `symbols.tsv`（5234 条、56 分类），由引擎符号会话提供分类浏览与关键词搜索，`toggle_symbol_panel`（默认 ``Ctrl+` ``）开关面板，`emoji_enabled` 控制 emoji。
5. **范围收缩**：v3.2 删除的移动端专属能力不再保留任何代码路径，由 `xtask audit-scope` 防止回流。
