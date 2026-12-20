# CyIME Android → Linux 功能对照矩阵（PARITY）

- 范围基线：`CYIME_LINUX_PORTING_PLAN.md` v3.2（2026-12-18 最终范围）
- 状态图例：
  - **完成**：Linux 侧已有对应实现，并有测试/语料/脚本覆盖；
  - **适配**：能力保留，但入口、运行时或数据格式按桌面平台改写（说明列指出差异）；
  - **可选**：默认不启用，依赖外部库、模型或 feature；
  - **删除**：移动端专属，Linux 端不实现、不提供桌面替代；
- 依据：各 crate 源码、`data/`、`addon/`、`ui/`、`packaging/`、`tests/`、`docs/settings-map.json`、`docs/ARCHITECTURE.md`。

## 1. 输入核心

| 模块 / Android 来源 | Linux 实现 | 状态 | 说明 |
|---|---|---|---|
| Rime 输入方案与词典（`rime/RimeEngine.kt`、`rime/RimePaths.kt`） | `crates/cyime-core`（`BuiltinBackend` + `Engine::with_dicts`）；可选 `crates/cyime-rime-sys`（feature `librime`，`CYIME_LIBRIME_DIR`） | 适配 | 默认用内置确定性词库（由 Android base/ext/8105 与融合规则生成约 86 万条带声调 TSV 词条，完整跑通 26 键全拼/双拼/五笔）；librime 后端为可选 feature，外部提供 `native/librime` 源码与系统库 |
| 26 键全拼（`rime_ice`） | `crates/cyime-core/src/builtin.rs`、`engine.rs`；语料 `tests/corpus/rime-ice-*.json` | 完成 | `rime_ice`/`luna_pinyin` 映射到全拼方案；含候选选择、翻页、退格、Esc、回车原始编码 |
| 双拼：小鹤（`double_pinyin_flypy`）、自然码（`double_pinyin_ziranma`/`double_pinyin`） | `crates/cyime-core/src/builtin.rs`（小鹤/自然码键位表）、辅助码 `aux.rs`；语料 `tests/corpus/double-pinyin.json` | 完成 | 小鹤 `nihc→你好`、自然码 `nihk→你好`；双拼辅助码面板（反引号触发、过滤、退格、关闭） |
| 五笔 86（`wubi86`） | `crates/cyime-core/src/builtin.rs` + `crates/cyime-core/resources/wubi86_dict.tsv`；语料 `tests/corpus/wubi86.json` | 完成 | 基础词库（`wq→你`、`wqvb→你好`、`aaaa→工/恭恭敬敬`）；全码/简码按内置词库行为 |
| 物理键盘按键路由与模式切换（`service/ImeKeyRouter.kt` 的物理键盘分支） | `crates/cyime-core/src/engine.rs`、`keymap.rs`；语料 `rime-ice-*.json`、`ascii-mode.json` | 适配 | 只保留物理键盘路径；`KeyEvent` 的 release/repeat 不改变状态；`ascii_mode` 直通；Shift 切换英文；`ToggleMode` 命令 |
| 候选策略、选择、翻页、数字键选词 | `crates/cyime-core/src/engine.rs`、`keymap.rs`、`punctuation.rs` | 完成 | 默认 `next_page`=equal/plus/Down/Page_Down（横排数字区等号与加号）、`prev_page`=minus/Up/Page_Up（横排数字区减号）；CapsLock 开启时中文/英文模式均直接输出大写字母（Shift+CapsLock 为小写）；`digits_select` 可由 `candidate.digits_select` 配置；支持 `page`/`select` 事件与命令；拼音方案默认每页 3–6（默认 6）个候选、数字键 1–6 选词，拼音输入中横排 7/8/9/0 为一/二/三/四声调键，逐音节过滤候选（如小鹤 `to7xp8`、全拼 `tuo7xie8` 定位「拖鞋」），声调数据见 `crates/cyime-core/resources/pinyin_dict.tsv` 第 4 列 |
| 候选遗忘 / 撤销（`CandidateForget`、`CandidateForgetUndo`） | `crates/cyime-core/src/engine.rs`（`ForgetCandidate`/`UndoForget`）、`builtin.rs` 用户词典 | 完成 | 语料 `rime-ice-forget-and-undo`、`rime-ice-shift-delete-forget` |
| 双拼辅助码（`AuxCodeController.kt`、`AuxCodeSession.kt`、`AuxCodeTables.kt`） | `crates/cyime-core/src/aux.rs`；语料 `double-pinyin.json`（`flypy-aux-panel-*`） | 适配 | 桌面触发键为反引号 `` ` ``；`aux` 面板状态含 `open` 与当前过滤标签 |
| 整句编辑（`ImeSentenceEditor.kt`、`AuxCodeController.kt`） | `crates/cyime-core/src/sentence.rs`；语料 `rime-ice-sentence-editor-open/committed/cancel` | 完成 | 支持 `open_sentence_editor(index)`、`sentence_edit`（move/shrink/extend/next/prev/select/commit/cancel）、`Ctrl+Return` 重新编辑已上屏句 |
| 整句重排 / N-gram / 模型推理（`sentence_rescore`、`t9_rerank`、`t9_ngram`） | `crates/cyime-core` 的 `SentenceRescorer` 钩子；`cyime-rime-sys` 的 `NativeRescorer`；`native/cyime-native/sentence_score.cc` | 可选 | 仅当 `schema_allows_sentence_rescore` 且模型可用时对 26 键全拼/小鹤双拼启用；模型（`t9_rerank.onnx` 等）不随仓库，需从模型包安装；T9 布局重排不实现 |
| 全拼辅助码/尾码、按部分代数、词形评分（`jni/cyime_rime`） | `native/cyime-native/src/{algebra.cc,algebra_by_part.cc,calculus.cc,full_pinyin_aux.cc,full_pinyin_tail.cc,sentence_score.cc,spelling.cc}`；`crates/cyime-rime-sys` 的 `portable`/`ffi` 模块 | 适配 | C++20 便携层经 C ABI 编译（`cc`），Rust `portable` 模块提供等价实现；JNI 外壳删除 |
| 用户词典与学习（`association/*`、`CandidateForget` 学习） | `crates/cyime-core/src/builtin.rs`（内存置顶/遗忘/频次，可选 JSON 持久化） | 适配 | 桌面端持久化文件为 JSON；不迁移 Android 数据库 |
| 联想词 / N-gram 融合（`association/`，21 文件） | 模型目录 `data/models/catalog.json` 含 `sentence-rescore-26key`、`candidate-gloss`；核心侧以句子重排钩子承载 | 可选 | 关联模型未随仓库；`engine.user_dict_predict` 设置项保留（映射自 Android `smart_prediction_enabled`） |
| 注音、日语 romaji、其他 Rime 方案 | 通过可选 librime 后端（`cyime-rime-sys` feature `librime`） | 可选 | 非 26 键方案不做整句重排；轻量版内置词库不包含 |
| 标点：全角/半角、跟随方案、ASCII 模式 | `crates/cyime-core/src/punctuation.rs`；语料 `rime-ice-punctuation.json`、`wubi86.json` 标点 case | 完成 | `punctuation.mode`：`follow_scheme`（rime_ice 全角、wubi86 半角）、`ascii`、`full_width`；组合中标点先上屏首候选再上标点 |
| 繁简转换、全角半角输出选项 | `BackendOptions`（`ascii_mode`/`full_width`/`simplified_chinese`/`emoji_enabled`）；对应配置 `ascii_mode`、`full_width`、`simplified_chinese`、`emoji_enabled` | 完成 | 语料 `custom-config-full-width-simplified-emoji` 验证配置生效 |
| 符号与表情面板（Android `SymbolData.kt`、`EmojiData.kt`、`KaomojiData.kt`） | `crates/cyime-core/src/symbols.rs` + `crates/cyime-core/resources/symbols.tsv`（5234 条、56 分类）；`SymbolSession`/`SymbolLevel`/`SymbolHit`；候选 `CandidateSource::Symbol`，上屏 `CommitSource::Symbol`；`toggle_symbol_panel` 打开/关闭 | 完成 | 内置数据随二进制内嵌，支持分类浏览与关键词搜索；`emoji_enabled` 控制 emoji 是否参与检索；默认快捷键 ``Ctrl+` ``（Backquote），可在 `keymap.toggle_symbol_panel` 配置 |
| 中文输入法状态机与提交（`InputMethodService` 文本提交部分） | `crates/cyime-core/src/engine.rs` 的 `UiCommand`/`EngineReply`/`EngineEffect`（Commit、DeleteSurrounding、ForwardKey、Notify） | 适配 | 状态全部在 Rust 引擎；Fcitx5 addon 只做协议映射 |
| T9 / 九键 / 14/17/18 键合并布局 / flick 虚拟键盘 / 自定义手机布局 | — | 删除 | `T9KeyboardLayout`、`T9InputController`、`T9Glide`、`BuiltinLetterLayouts` 等不移植；`native` 中 T9 专用模块不进入 Linux 构建 |
| 滑动输入（`glide/`） | — | 删除 | 不映射到触控板 |
| 屏幕软键盘、触屏手势、按键音/振动（`ui/keyboard/*` 大部分、`KeyEffectPreferences` 等） | — | 删除 | 输入只来自物理键盘与语音；主题只覆盖候选栏/面板 |

## 2. 语音与媒体

| 模块 / Android 来源 | Linux 实现 | 状态 | 说明 |
|---|---|---|---|
| 麦克风听写（`speech/` 离线/流式识别） | `crates/cyime-media-speech`（`SpeechWorker`、`AsrBackend`、`FixtureBackend`、`SherpaBackend` feature `sherpa`、`vad.rs`、`hold.rs`、`worker.rs`、`bin/cyime-speech-worker`）；CLI `cyime dictate`、`speech transcribe` | 适配 | 默认 `FixtureBackend`（确定性测试后端，不加载真实模型）；`sherpa` feature 需 `CYIME_SHERPA_LIB_DIR` 并链接 `libsherpa-onnx-c-api`；麦克风采集通过外部命令 `pw-record`/`parec` |
| 长按物理键听写（`HoldToTalk`） | `crates/cyime-media-speech/src/hold.rs`（`HoldConfig { threshold_ms: 320, final_timeout_ms: 3000 }`） | 适配 | 短按透传原键；焦点切换取消并丢弃；addon 侧负责按下/松开定时与调用 daemon |
| 录音转文字（`transcribe/`、`TranscribeActivity` 等） | CLI `speech transcribe <WAV> [--srt]`；`crates/cyime-media-speech/src/worker.rs` | 适配 | 支持 WAV 解码（hound）、分段、`Transcript { segments, text }`、SRT；输入限于用户选择的音频文件 |
| 语音模型目录与管理 | `crates/cyime-models`（`ModelCatalog`/`ModelManager`：list/install/install_from_dir/verify/uninstall/rollback，内置模型 `bundled` 只读保护）；`data/models/catalog.json`（`speech-vinput-xasr`、`speech-sensevoice`、`speech-paraformer-zh-en`、`sentence-rescore-26key`、`candidate-gloss`、`translate-zh-en`、`translate-en-zh`）；内置模型随 `data/models` 安装到 `/usr/share/cyime/models`；CLI `cyime models activate/list` | 完成 | `speech-vinput-xasr` 随安装包内置（默认自动选用，不复制到用户目录、不可卸载）；其他模型按需下载/本地安装/校验/回滚；安装、回滚或 `activate` 语音模型会写入 `speech.model_dir` 并通知 daemon 热重载；离线模式禁止联网下载 |
| 热词 / 听写个性化 | `crates/cyime-media-speech/src/speech_tuning.rs`（`$XDG_DATA_HOME/cyime/speech_tuning/speech_tuning.json`，0600） | 适配 | 只保存热词，不含声纹 |
| 语音听写参数设置 | `speech.enabled`、`speech.engine`、`speech.partial_results`、`speech.punctuation` 等（settings-map `kept`/`adapted`） | 适配 | Android 在线语音旧键 → `speech.engine` |
| 通话字幕、系统音频字幕、说话人/声纹、姓名提醒（`Caption*`） | — | 删除 | 不采集系统音频，不做悬浮字幕，不加载声纹模型 |
| 手写 / 公式识别与训练数据导出（`handwriting/`、`handwriting_jni.cc`、`ochwpro`） | — | 删除 | 不收录模型，不提供画布或训练数据入口 |
| OCR 全部入口（`ocr/`、`camera/`、PP-OCRv5 模型） | — | 删除 | 不做截图/文件/拍照 OCR |

## 3. 备份与数据

| 模块 / Android 来源 | Linux 实现 | 状态 | 说明 |
|---|---|---|---|
| 跨端同步、WebDAV 同步、设备配对、远程打字、`cyime-windows-sync` | — | 删除 | 无同步状态、无 `CyIME-Sync` 目录、无配对二维码 |
| 便携备份 JSON（`PortablePreferences.kt`、`protocol/portable-backup.schema.json`） | `crates/cyime-backup/src/portable.rs`；schema `protocol/portable-backup.schema.json`；CLI `cyime backup create/verify/restore`；样例 `tests/interop/portable-backup.sample.json` | 完成 | `kind: cyime-portable`、schema 1；未知字段保留；Android 导出兼容读取；测试夹具已用 CLI 恢复验证 |
| 完整离线备份 ZIP（`settings/BackupManager.kt`、`BackupRestoreTransaction.kt`） | `crates/cyime-backup/src/full.rs`；`BackupManager::{create_full,verify,restore}` | 完成 | ZIP 布局对齐 Android（`manifest.json`、`prefs`、`rime/...`）；条目路径/大小/数量上限、manifest SHA-256 校验 |
| 旧 `.cyime-keys.json` | `crates/cyime-backup`（旧键只读保留）；`tests/interop` 样例 `legacy.cyime_keys` | 适配 | 只读兼容，移动端键盘/手势字段写入 `state/cyime/portable-legacy.json` 的 `ignored`，不应用到桌面 |
| 设置项（`settings/SettingsPreferences.kt` 169 键） | `crates/cyime-config`（`ConfigStore`、`SettingsCatalog`、迁移 v1→v2→v3、点路径 patch）；`docs/settings-map.json`/`data/settings/settings-map.json`（字节一致，测试强制 169 条） | 适配 | 169 键：6 `kept`、14 `adapted`、94 `dropped_mobile_only`、55 `legacy_unknown`；未知旧键保留在 `Config::legacy`；损坏配置重命名为 `config.toml.corrupt-<ts>` |
| 设置搜索（`SettingsSearch.kt`） | `cyime-config` 的 `SettingsCatalog::search`（中英文别名、快捷键显示） | 完成 | 每条 `SearchHit { path, label_zh, label_en, group, value_json, keywords }` |
| 主题（Compose 主题/键盘皮肤） | `data/themes`（`aurora`、`paper`、`midnight` + `index.json`）；`ui/qml/Theme.qml`；`config.appearance.*` | 适配 | 仅候选栏/面板主题，无键盘皮肤；用户主题可放 `$XDG_DATA_HOME/cyime/themes` |
| 打字统计（`TypingStats`） | `crates/cyime-core/src/stats.rs`；`cyime stats` | 保留 | 字符层统计；触屏落点 `TouchStats` 随软键盘删除 |

## 4. 模型

| 模块 / Android 来源 | Linux 实现 | 状态 | 说明 |
|---|---|---|---|
| 模型商店 / 管理器（`model/ModelManager.kt`、`BuiltinModelCatalog.kt`） | `crates/cyime-models`（`ModelManager`、`catalog.rs`、`download.rs`、`manager.rs`）；`cyime models ...`；`data/models/catalog.json`；控制中心模型页 | 适配 | 目录改为 7 个桌面模型（无 T9/OCR/手写/字幕）；Vinput X-ASR 语音模型内置随包分发并默认启用，其他语音模型在模型页/CLI 安装或“设为当前”后自动热切换；支持本地目录安装与回滚；离线构建/`--offline` 禁止下载 |

## 5. 前端、系统集成与分发

| 模块 / Android 来源 | Linux 实现 | 状态 | 说明 |
|---|---|---|---|
| `InputMethodService` 生命周期、Manifest/权限、前台服务、广播接收器、快捷方式 | `addon/fcitx5-cyime`（Fcitx5 `InputMethodEngineV2` 薄适配层，C++20，经 `cyime_engine_ffi.h` C ABI 链接 `cyime-core` 静态库；产物 `libcyime.so`，无头 fcitx5 已加载，ctest `engine_smoke`/`ipc_smoke` 通过） | 适配 | 无 Android 权限模型；无 Activity/Service/BroadcastReceiver/TileService/启动器别名 |
| 候选栏与扩展候选（`CandidateBar.kt`、`KeyboardView.kt`） | `ui/qml/{CandidateBar,CandidateList,ExtendedPanel}.qml`；`addon/fcitx5-cyime-ui`（Qt6/QML UI addon，产物 `libcyime-ui.so`，ctest `qml_smoke` 通过） | 适配 | Compose → 纯 Qt6/QML（`QtQuick` 基础类型）；对象名 `candidateBar`/`extendedPanel` 等；`ui/qml/README.md` 定义属性与信号 |
| 听写浮层 | `ui/qml/DictationOverlay.qml`；`cyime dictate`、`cyime speech transcribe`（worker `cyime-speech-worker`） | 适配 | 录音状态脉冲/计时/partial/错误；触发接口见 `ui/qml/README.md`（`cyime-ui` addon 的 `dictation` 控制函数与 `cyime dictate` CLI；未接入 D-Bus） |
| 控制中心 / 设置界面（Compose 设置页） | `ui/control-center`（Qt6/QML 应用 `cyime-control-center`，CMake，`DaemonClient`/`SettingsBridge`/`ThemeBridge`/`KeySpec`） | 适配 | 通过 Unix socket 与 daemon 通信（`cyime-ipc` 协议）；8 个页面：General/Appearance/Keymap/Speech/Models/Backup/Diagnostics/About；`--smoke` 冒烟通过（8 页 0 QML 警告）；模型/备份/诊断经 `cyime --json` CLI 调用 |
| 悬浮/拖拽/缩放/分屏/单手键盘、`KeyboardResizeOverlay`、键盘皮肤、按键动画 | — | 删除 | 桌面无软键盘窗口 |
| 后端控制面（daemon） | `crates/cyime-cli`（`cyime daemon`、`EngineHost` 实现 `ControlHandler`）；`crates/cyime-ipc`（`ControlServer`/`ControlClient`：Unix socket、SO_PEERCRED、限流、帧长度上限）；`crates/cyime-cli` 子命令 | 完成 | 默认 socket `$XDG_RUNTIME_DIR/cyime/control.sock`（`CYIME_HOME` 时为 `$CYIME_HOME/run/cyime/control.sock`）；0700 目录/0600 socket；退出清理 socket |
| 系统服务（Android 前台服务/电池优化） | `packaging/systemd/cyime-daemon.service`（用户级 systemd，`ExecStart=/usr/bin/cyime daemon`，`Restart=on-failure`，`NoNewPrivileges`/`PrivateTmp`/`ProtectSystem=strict`） | 适配 | 可选启用；Fcitx5 也可按需拉起 `cyime daemon` |
| 桌面入口与安装布局 | `packaging/desktop/cyime-control-center.desktop`；`packaging/check-layout.sh`；`packaging/debian/install.sh`、`packaging/arch/PKGBUILD`、`packaging/fedora/cyime.spec`、`packaging/nix/default.nix`；`packaging/fcitx5/{cyime.conf,cyime-ui.conf,cyime.im.conf}` | 适配 | 统一布局 `/usr/bin/cyime`、`libcyime.so`、`libcyime-ui.so`、`/usr/share/cyime/...`、`/usr/share/fcitx5/...`、systemd user unit；见 `packaging/README.md` |
| 发行形态（轻量/完整/离线/长辈） | `xtask dist --edition lite|full|offline`（`target/dist/cyime-<edition>/`，带 `manifest.json` SHA-256）；CLI feature `offline`、`sherpa` | 适配 | 长辈版 `elderEdition`/`cyime-elder` 删除 |
| Android 分享面板导入（SEND/SEND_MULTIPLE） | 通过控制中心/CLI 的文件与备份导入路径 | 适配 | 不模拟 Android 分享菜单，不在桌面注册全部 MIME 的拖放入口（桌面入口以 `.desktop` 与控制中心为准） |
| 通讯录读取（`ContactsContract`） | — | 删除 | 不申请联系人权限，不读取通讯录 |
| 短信验证码（`SmsReceiver`、`SmsCodeInbox`、`VerificationCodeExtractor`、`VerificationCodeRelay` 等） | — | 删除 | 无短信权限、无验证码提取/候选/通知/中继 |
| Android 更新（APK 自更新、应用商店） | 发行版包管理器 + `cyime models` 模型安装 | 删除（替换） | 无 APK 自更新 |

## 6. 明确删除项清单（桌面端不实现、也不提供替代）

- T9/九键、14/17/18 键合并布局、自定义手机键盘布局、flick 虚拟键盘、数字/符号/假名软键盘页面
- 滑动输入（glide 轨迹解码、轨迹采样、词典）
- 屏幕软键盘、触屏/触控板手势、按键音、振动、`KeyboardResizeOverlay`
- 通话字幕（系统音频字幕、悬浮字幕、说话人/声纹、姓名提醒）
- 短信验证码（接收、提取、候选、通知、跨端中继）
- OCR 全部入口（拍照/扫码/文档/截图/文件）与 `ocr` 模块
- 手写与公式识别、手写模型与训练数据导出
- 跨端同步（WebDAV 同步、设备配对/证书固定、远程打字、`cyime-windows-sync`、同步冲突/墓碑）
- 音量键映射、手柄映射 `GamepadInput`、手机式长按手势、长辈版 `elderEdition`/`cyime-elder`
- Android `InputMethodService` 生命周期、Manifest 权限、前台服务、通知渠道、电池优化、APK 自更新、快捷方式/磁贴/小组件
- Android 专属媒体入口（图片、截图 OCR 源、通话音频采集）

## 7. 核对方式

```bash
cargo run -p xtask -- audit-scope     # 扫描残留的移动端专属 token（tests/、audit-allow 行豁免）
cargo run -p xtask -- parity --strict # 金标语料 44/44
cargo run -p xtask -- settings-map --check
bash scripts/verify.sh                # 全量验证
```

`audit-scope` 会豁免 `tests/corpus`、路径中含 `/tests/` 的文件、`forbid` 命名夹具、`crates/xtask`、`crates/cyime-models`、`native/`、`crates/cyime-config/src/migrate.rs`、`data/models/catalog.json` 以及含 `audit-allow` 的行；其余命中视为遗留引用。
