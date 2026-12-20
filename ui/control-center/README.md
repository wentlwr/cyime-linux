# CyIME 控制中心（ui/control-center）

CyIME 输入法 Linux 移植版的图形配置与诊断前端：**Qt 6 / QML（QtQuick Controls 2 Basic）+ C++20**。

- 目标程序：`cyime-control-center`（可执行文件）
- 控制面协议：`cyime-ipc` v3（Unix 域套接字 + 4 字节大端长度 + UTF-8 JSON）
- 配置来源：守护进程 `ControlRequest`（`get_config` / `set_config` / `get_schemas` / `set_schema` / `get_stats` / `ping`），守护进程不可用时自动降级为本地 CLI（`cyime --json ...`）或内置默认配置
- 主题来源：`$CYIME_DATA_DIR/themes`、`$XDG_DATA_HOME/cyime/themes`、`$XDG_DATA_DIRS/cyime/themes`、源码 `data/themes`
- 约定文档：`docs/ARCHITECTURE.md`（Front ends / cyime-ipc / XDG paths）、`CYIME_LINUX_PORTING_PLAN.md` §5 / §8

## 依赖

实测环境（2026-12，Arch 系）：

| 组件 | 版本 / 位置 |
| --- | --- |
| Qt | 6.12.1，`/usr/lib/cmake/Qt6*` |
| Qt 模块 | Core、Gui、Network、Qml、Quick、QuickControls2（Basic 风格） |
| QML 模块 | `/usr/lib/qt6/qml/QtQuick/{Controls,Layouts}` 等（随 qt6-declarative） |
| 构建 | cmake 4.x、ninja、g++ 16（C++20） |

`quickcontrols2.conf` 固定 `Style=Basic`。应用不依赖 Qt6::Widgets。

## 构建

```bash
cmake -S ui/control-center -B ui/control-center/build -G Ninja
cmake --build ui/control-center/build
```

产物：`ui/control-center/build/cyime-control-center`。安装规则安装可执行文件到 `${CMAKE_INSTALL_BINDIR}`、desktop 文件到 `share/applications`、主题 JSON 到 `share/cyime/themes`（若 `data/themes` 存在）。

## 运行

```bash
./ui/control-center/build/cyime-control-center
```

### 无头冒烟测试（CI 用）

```bash
QT_QPA_PLATFORM=offscreen timeout 10 ./ui/control-center/build/cyime-control-center --smoke
```

`--smoke` 行为：

1. 加载 `Main.qml`（QML 模块 `Cyime.ControlCenter`），遍历切换全部 8 个页面（每页间隔 170 ms）；
2. 打印守护进程模式、CLI 可用性、socket 路径、配置来源/字段数、主题列表、KeySpec 校验样例；
3. 对控制面发一次 `ping`（守护进程不存在时打印降级结果，不崩溃）；
4. 循环切换全部主题；用 `SettingsBridge` 做草稿读写与 `discard()` 验证；校验非法按键名；
5. 约 3 秒后退出：无 QML 警告/错误（`ReferenceError` / `TypeError` / `is not a type` 等）返回 0，否则返回 3。

实测输出关键行：

```
[smoke] 守护进程模式: offline | 离线模式（守护进程未运行）
[smoke] socket: /run/user/1000/cyime/control.sock
[smoke] 主题: 3 当前 aurora 搜索目录: /home/yz/.local/share/cyime/themes | /usr/share/cyime/themes | .../data/themes
[smoke] 控制面 ping: 降级 transport 守护进程未运行（套接字 /run/user/1000/cyime/control.sock）：没有那个文件或目录
[smoke] 完成: 页面数 8 ，QML 错误/警告 0
```

## 页面

左侧导航 + 右侧内容区，8 个页面：

| 页面 | 功能 | 数据来源 |
| --- | --- | --- |
| 通用 GeneralPage | 输入方案切换、外观主题、语言（简体/繁体）、全角/半角标点（`punctuation.mode`）、Emoji（符号输入包含表情）、ASCII 直通、恢复内置默认 | 控制面 `get_schemas` / `set_schema`；草稿经 `set_config` 应用 |
| 外观 AppearancePage | 主题卡片预览（候选条样式按主题 colors/radius/metrics/fonts 渲染），预览/设为候选窗口主题 | `ThemeBridge`（本地 JSON） |
| 快捷键 KeymapPage | 主要快捷键展示；按键捕获（点击后按键）；语音按住说话键与模式（hold/toggle）、翻页、候选选择、清除候选、语句编辑切换、直通键等 | `Config.keymap`（`get`/`set` 草稿，`apply` 整份 `set_config`） |
| 语音 SpeechPage | `Config.speech` 各字段（引擎、语言、模型目录、采样率、声道、最长时长、VAD、标点、partial、trigger）；按住阈值/热词存储说明（只读说明）；模型安装状态 | 配置草稿 + `cyime --json models list`（同步） |
| 模型 ModelsPage | 模型列表与安装/校验/卸载/回滚，异步显示 CLI 输出 | `cyime --json models list|install|verify|uninstall|rollback`（`runCliAsync`） |
| 备份 BackupPage | 创建 portable(JSON)/full(ZIP)（可带 scope）、校验、恢复（merge/replace/settings-only，可 dry-run） | CLI `backup create|verify|restore` |
| 诊断 DiagnosticsPage | 连接状态、模式、socket、版本、错误、各 XDG 路径、`get_stats`（回退 CLI `stats`）、`cyime --json diagnose` 输出、`ping` | 控制面 + CLI |
| 关于 AboutPage | 版本、协议版本、Qt 版本、源码数据目录、组件说明、主题搜索路径 | 静态 + `ThemeBridge` |

所有操作按钮通过共享 `FeedbackBar` 给出成功/失败/进行中提示；长操作（模型、备份、诊断）使用线程池异步 CLI，结果保留在页面输出区。

## 架构与源码

```
ui/control-center/
├── CMakeLists.txt               # Qt6 构建 + qt_add_qml_module 嵌入 QML
├── qtquickcontrols2.conf        # Controls Style=Basic
├── cyime-control-center.desktop
├── src/
│   ├── main.cpp                 # 应用入口、上下文属性、--smoke 驱动
│   ├── DaemonClient.{h,cpp}     # Unix 套接字控制面客户端 + CLI 回退
│   ├── SettingsBridge.{h,cpp}   # Config 草稿（点路径 get/set）、apply/resetDefault
│   ├── ThemeBridge.{h,cpp}      # 主题 JSON 加载与 QML 令牌
│   ├── KeySpec.{h,cpp}          # 按键规格解析/显示/校验（对齐 crates/cyime-core/keymap.rs）
│   └── Paths.h                  # XdgPaths 的 C++ 复刻（对齐 crates/cyime-protocol/paths.rs）
├── qml/
│   ├── Main.qml                 # 左侧导航 + 顶栏（应用/放弃/刷新）+ Loader 页面
│   ├── SettingsCard.qml / FeedbackBar.qml / KeyCapture.qml / CandidatePreview.qml
│   └── <页面>.qml × 8
└── build/                       # 构建目录（不进版本库）
```

### 上下文属性（QML 侧）

- `daemon`（DaemonClient）：`call(type, fields, timeoutMs)`、`callCli(args, timeoutMs)`、`runCliAsync(requestId, args, timeoutMs)`、`ping()`、`paths()`；属性 `connected`、`mode`、`modeLabel`、`socketPath`、`lastError`、`cliAvailable`、`serverVersion`、`serverInfo`；信号 `connectedChanged`、`modeChanged`、`errorOccurred`、`cliFinished(requestId, exitCode, output, result)`。
- `settingsBridge`（SettingsBridge）：`fields`（点路径扁平化 map，如 `keymap.page_down`）、`config`、`dirty`、`source`/`sourceLabel`/`lastError`；`get(path)`、`set(path, value)`、`apply()`、`discard()`、`refresh()`、`resetDefault()`、`setSchema(id)`、`listSchemas()`。
- `themeBridge`（ThemeBridge）：`themes`、`activeTheme`、`activeId`、`searchDirs`、`warnings`、`colors`/`metrics`/`fonts`/`dark`/`radius` 与各颜色令牌（`bg`、`panel`、`card`、`textColor`、`subtext`、`border`、`accent`、`accentText`、`selectedBg`、`selectedText`、`preeditBg`、`preeditText`、`danger`、`warning`、`success`、`muted`）；`setActiveTheme(id)`、`reload()`。
- `keySpec`（KeySpec）：`fromKeyEvent(key, modifiers, nativeVirtualKey, nativeScanCode)`、`displayName(spec)`、`validate(spec)`、`normalize(spec)`。
- `appInfo`：`version`、`qtVersion`、`protocolVersion`、`sourceDataDir`、`mode`、`smoke`。

## 协议对接

### Unix 域套接字路径（`Paths.h` 对齐 `XdgPaths::control_socket()`）

优先级：`$CYIME_HOME/run/cyime/control.sock` → `$XDG_RUNTIME_DIR/cyime/control.sock` → `$XDG_STATE_HOME/run/cyime/control.sock` → `$HOME/.local/state/run/cyime/control.sock`。

### 握手与帧

- 帧格式：4 字节大端无符号长度 + UTF-8 JSON；最大帧 32 MiB。
- 连接后客户端发送 `Hello`：`{"protocol_version":4,"component":"cyime-control-center","version":"1.16.12","capabilities":[],"pid":<pid>}`。
- 读取 `Welcome`：要求 `accepted == true` 且 `protocol_version == 4`，记录 `server_version` 与 `capabilities`。
- 之后请求/响应一对一。请求是 `ControlRequest`（`#[serde(tag="type", rename_all="snake_case")]`）：如 `{"type":"ping"}`、`{"type":"get_config"}`、`{"type":"set_config","config":{...完整 Config...}}`、`{"type":"get_schemas"}`、`{"type":"set_schema","id":"..."}`、`{"type":"get_stats"}`。
- 响应为 `{"type":"ok","payload":{"type":"<variant>",...}}` 或 `{"type":"err","code":"...","message":"..."}`。`ControlSuccess` 变体标签（snake_case）：`pong`、`capabilities`、`config`、`schemas`、`stats`、`snapshot`、`reply`、`backup`、`verify`、`restore`、`dictation_started`、`dictation_events`、`ack`。
- DaemonClient 将响应规整为 `{ok, payload, transport, code?, message?}`；**传输层失败**（socket 不存在、连接断开、超时）带 `transport=true`，页面据此决定是否回退 CLI。

### 连接实现说明（Qt 6.12）

实测 Qt 6.12.1 的 `QLocalSocket::connectToServer(QString)` / `setServerName` 会拒绝含 `/` 的套接字路径（报 `Invalid name`）。因此 `DaemonClient::tryConnect()` 直接以 POSIX `socket(AF_UNIX)+connect()` 建立文件系统套接字，再用 `QLocalSocket::setSocketDescriptor()` 接管读写；握手、帧读写与超时仍由 QLocalSocket + QEventLoop/QDeadlineTimer 完成。

### 配置（Config）读写

- `SettingsBridge` 以平坦点路径维护 `Config` 草稿（`keymap.page_down`、`appearance.theme`、`appearance.dark_mode`、`speech.hold_to_talk` → 实际字段以 `crates/cyime-protocol/src/settings.rs` 为准；没有 `ui` 段）。`appearance.theme` 只控制候选窗口主题；`appearance.dark_mode` 控制控制中心界面明暗，默认 `false`（浅色）。
- `set(path, value)` 只改草稿并置 `dirty`，同时记录到变更集。
- `apply()`：协议为整份 `Config`：`{"type":"set_config","config":<草稿完整 Config>}`（非破坏性：基于 `get_config` 返回的完整对象修改后整份写回；离线草稿模式则写入本地配置文件）。失败返回 `{ok:false,message}`。
- `resetDefault()` 重置为内置默认值草稿；`discard()` 回到最近一次加载的配置；`refresh()` 重新 `get_config`。
- 离线时字段来源为内置默认值（`source`/`sourceLabel` 标示），保证界面无守护进程也可操作和预览。

### 关键字段说明

- `punctuation.mode` 取值：`follow_mode`（跟随方案）/ `full_width` / `ascii`。
- `speech.*`（SpeechConfig）：`enabled`、`model_dir`、`language`、`sample_rate`、`channels`、`max_seconds`、`vad`、`punctuation`、`partial_results`、`trigger`、`engine`。
- 按住说话阈值（`hold_threshold_ms` 默认 320 ms）、`final_timeout_ms`（3000 ms）、`toggle_mode`、`hotwords.json` 存于 `XdgPaths::speech_tuning_dir()`（`$DATA_DIR/speech_tuning/config.json` 与 `hotwords.json`，由 `cyime-media-speech` 的 speech_tuning 模块直接读写），**不在** Config 内，控制面也无对应请求；SpeechPage 仅作展示说明。
- `keymap.voice_trigger_mode`：`hold` / `toggle`。
- 状态栏图标显示由 Fcitx5 面板 / 桌面托盘控制，Config 无对应字段，GeneralPage 中为说明文字。

## CLI 回退

- 查找 `cyime`：环境变量 `CYIME_BIN` 优先，否则在 `PATH` 查找。
- 调用方式：`cyime --json <subcommand> ...`（QProcess 同步或线程池异步）。
- 成功判定与解析：退出码 0 且 stdout 为 JSON → `{ok:true, data:...}`；对象含 `"ok":true` 时取 `data`（缺省取整个对象）；失败（退出码非 0 或 `{"ok":false,"error":"..."}`）→ `{ok:false, code, message, raw, exit_code}`；找不到 CLI → `{ok:false, code:"cli_missing"}`。
- 需要 CLI 的功能：模型管理（`models list|install|verify|uninstall|rollback`）、备份（`backup create|verify|restore`）、诊断（`diagnose`/`stats`）。协议里没有对应模型/备份控制请求，统一走 CLI。

## 限制与未决项

- **控制面与 CLI 差异**：模型、备份没有 `ControlRequest` 变体，只能经 CLI；`cyime` CLI 由并行任务实现，本机当前未安装，页面会显示 `cli_missing` 失败提示（不崩溃）。
- **异步命令**：`runCliAsync` 使用 Qt 线程池 + QProcess，不阻塞 UI；超时（默认按操作 15 s ~ 600 s）自动 `kill` 并报 `cli_timeout`。
- **语音调优 store**：热词与阈值文件无图形编辑入口，仅展示路径与默认值说明；如需修改请直接编辑 `speech_tuning_dir` 下 JSON。
- **备份创建**：输出路径留空时由 CLI 在默认备份目录生成带时间戳的文件；成功后自动回填到校验/恢复输入框。
- **无守护进程时**：`ping`、`get_config` 等全部返回带 `transport=true` 的错误对象；配置退回内置默认值草稿，界面仍可浏览与编辑。
- **状态栏图标、候选窗口几何** 等桌面环境相关行为不在本应用配置范围内。
- 本机实测通过：`cmake -G Ninja` 全量构建成功；`QT_QPA_PLATFORM=offscreen timeout 10 ./build/cyime-control-center --smoke` 退出码 0、QML 错误/警告 0；并用本地 Python mock 守护进程验证了 Hello/Welcome 握手与 `ping` 往返（`控制面 ping: ok pong`）。
