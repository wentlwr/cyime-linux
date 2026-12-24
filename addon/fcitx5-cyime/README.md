# fcitx5-cyime

CyIME 的 Fcitx5 桌面输入法插件（`InputMethodEngineV2`），把 Rust 引擎 `cyime-core`（C ABI 静态库 `libcyime_core.a`）接入 Fcitx5 5.1.x；另带一个面向 CyIME 守护进程（control socket）的轻量 IPC 客户端，用于读取配置和语音听写。

## 文件

| 文件 | 作用 |
| --- | --- |
| `cyime_addon.cpp` | `CyimeIme : fcitx::InputMethodEngineV2`：输入法注册、按键映射、preedit/候选面板、回复效果处理、语音触发键状态机、异步 worker 事件回收。 |
| `cyime_engine.hpp/.cpp` | `cyime::Engine` RAII 封装：`cyime_engine_new/free`、命令/按键/snapshot 调用、json-c 解析成 `Snapshot`/`Reply`/`Effect`。 |
| `cyime_engine_ffi.h` | 与 `crates/cyime-core/src/ffi.rs` 导出的 C ABI 对应的声明。 |
| `cyime_ipc.hpp/.cpp` | 守护进程 Unix socket 客户端：4 字节大端长度 + JSON 帧、Hello/Welcome 握手、`get_config`/`dictation_*` 请求、连接退避。 |
| `cyime.conf` | Fcitx5 addon 描述（`Type=SharedLibrary`、`Library=libcyime`、`Category=InputMethod`、`Version=5.1.25`）。 |

## 依赖

- Fcitx5 5.1.25 开发头文件：`find_package(Fcitx5Core REQUIRED)`（Ubuntu 包名 `libfcitx5core-dev`，`pkg-config` 模块名是 `Fcitx5Core` 而非 `fcitx5`）。
- `json-c`（`pkg-config json-c`）。
- CMake ≥ 3.16、Ninja、g++（C++20）。
- Rust 工具链 + `libcyime_core.a`：
  ```sh
  CARGO_TARGET_DIR=$PWD/target-work/addon \
    cargo build --release -p cyime-core --features ffi
  ```
  产物默认在 `target-work/addon/debug/libcyime_core.a`（或 `release/`）。

## 构建

```sh
cmake -S addon/fcitx5-cyime -B addon/fcitx5-cyime/build -G Ninja
cmake --build addon/fcitx5-cyime/build
```

CMake 会按顺序自动查找 `target-work/addon/{debug,release}/libcyime_core.a`、`target/{release,debug}/libcyime_core.a`；也可用 `-DCYIME_CORE_STATICLIB=/abs/path/libcyime_core.a` 显式指定。插件以 `MODULE` 方式链接该静态库（并链接 `dl`、`m`、`pthread`、`Fcitx5::Core`、`json-c`），使用 `-Wl,--no-undefined` 校验符号完整性，并用 `-Wl,--exclude-libs,ALL` 隐藏 Rust 内部符号。产物为 `build/libcyime.so`。

## 安装与启用

```sh
cmake --install addon/fcitx5-cyime/build --prefix ~/.local   # 或 --prefix /usr
```

- `libcyime.so` 安装到 `${FCITX5_ADDON_DIR}`（默认 `<prefix>/lib/fcitx5`）。
- `cyime.conf` 安装到 `<prefix>/share/fcitx5/addon`（可用 `-DFCITX5_ADDON_CONF_DIR=` 覆盖）。
- 重启 fcitx5 后，在 `fcitx5-configtool` 的输入法列表中添加「CyIME」，或 `fcitx5-remote -s cyime` 切换。

## 运行时行为

- **输入法注册**：`listInputMethods()` 返回唯一 entry `("cyime", "CyIME", "zh_CN", "cyime")`，`setConfigurable(false)`；无独立 Fcitx5 配置界面。
- **引擎实例**：每个 InputContext 惰性创建一个 `cyime::Engine`（以 `ic->uuid()` 的十六进制字符串为 key；失焦清理时惰性移除）。创建顺序：守护进程配置 + 配置里的 schema（默认 `rime_ice`）→ 配置 + 默认 schema → 全默认。若守护进程不可达则直接用 `NULL` 配置启动，输入路径不受阻塞。
- **配置读取**：首次按键/激活时尝试 `get_config`（超时 300ms），失败按 3 秒退避重试；拿到配置后对已有引擎调用 `reload_config` 并更新语音触发键/schema。
- **按键映射**：`keyEvent` 将 Fcitx5 `KeyEvent` 转成 protocol `KeyEvent`（可打印字符用 `Char`（大写字母折叠为小写并保留 Shift 修饰），空格与命名键用 NamedKey 名如 `space`、`Return`、`BackSpace`、`Escape`、`Page_Up`/`Page_Down`、`Up`/`Down`、`KP_Enter`、`Multi_key`、修饰键本身等；修饰键数组取 `KeyStates::toString()` 的 Shift/Control/Alt/Super/CapsLock 名称）。重复事件优先读取 `KeyState::Repeat`，缺失时用 80ms 内同 `rawKey()` 启发式判定；退格长按在组合期间会连续向前删除，组合删空后剩余重复事件被吞掉直到松开。无法映射的键直接返回、不消费。
- **回复处理**：`commit` → `ic->commitString`；`delete_surrounding` → 按字符数调用 `ic->deleteSurroundingText(-before, before+after)`（UTF-8 字节数转换为 Unicode 字符数）；`forward_key` → 交给 Fcitx5 继续分发（`event.forwardKey` 逻辑）；`notify` → `showCustomInputMethodInformation`。
- **面板**：第一行只显示实际按下的按键——`input_code` 非空时 preedit 直接使用 `input_code`（光标置于末尾），否则回退到 `preedit.text`（`preedit.style == "inline"` 同时 `setClientPreedit`）；`auxUp` 仅用于 `aux.label` 或状态消息，不再重复显示 `input_code`；候选面板用 `CommonCandidateList`（`setPageSize(page.page_size)`（3–6）、`setPage(page.page)`、每条 `CandidateWord` 只含文本与 label，不设置 comment 拼音，label 为 1..6，点击回调发 `SelectCandidateGlobal` 并在主线程应用回复）；`ic->updatePreedit()` 在 accept 之前调用。
- **消费策略**：只要 `snapshot.composing` 为真、存在效果（commit/delete/notify 等）、preedit 非空或候选非空，就消费按键；否则不消费，交给应用。选词/翻页候选间高亮索引靠本地在 Left/Right ±1 与翻页归零的启发式维护（`EngineSnapshot` 未暴露 highlight 字段）。

## 守护进程 IPC

- **套接字路径**：与协议 `XdgPaths::from_env()` 一致。`CYIME_HOME` 存在时用 `$CYIME_HOME/run/cyime/control.sock`；否则运行时目录取 `XDG_RUNTIME_DIR`，未设置时取 `XDG_STATE_HOME`（再退 `$HOME/.local/state`）+ `/run`，再拼 `/cyime/control.sock`。
- **帧格式**：4 字节大端长度 + JSON 负载；单帧上限 8 MiB；socket 为非阻塞 + `poll` 超时。
- **握手**：连接后发送 `Hello`：`{"protocol_version":5,"component":"fcitx5-cyime","version":"1.16.13","capabilities":[],"pid":<pid>}`，读取 `Welcome` 并校验 `accepted:true` 与 `protocol_version==5`，否则断开降级。
- **请求/响应**：一一对应，响应为 `{"type":"ok","payload":{...}}` 或 `{"type":"err","code":"...","message":"..."}`。
  - `{"type":"get_config"}` → `payload.type == "config"`（含 `schema`、`keymap.voice_trigger`、`keymap.voice_trigger_mode`、`keys.set/clear.voice_trigger`）
  - `{"type":"dictation_start","mode":"dictation","language":"zh"}` → `payload.type == "dictation_started"`、`session_id`
  - `{"type":"dictation_poll","session_id":N}` → `payload.type == "dictation_events"`，`events` 含 `partial`/`final`/`error`/`session_state`/`level`
  - `{"type":"dictation_stop","session_id":N}`、`{"type":"dictation_cancel","session_id":N}` → `payload.type == "ack"`
- **降级**：连接/握手/请求失败时 `get_config` 返回不可用 → 默认配置 `rime_ice`；听写启动失败或超时 → 在面板提示「语音输入不可用」，不影响普通打字。连接失败后有 3 秒退避，避免每次按键都阻塞。

## 语音触发键（按住说话 / toggle）

- 配置来自 `get_config` 的 `keymap.voice_trigger`（字符串，如 `"ctrl+alt+v"`、`"Ctrl+Space"`、单字符或 `plus`）与 `keymap.voice_trigger_mode`（`"hold"` 默认 / `"toggle"`）；若 `keys.set.voice_trigger` 存在则取首项覆盖，`keys.clear` 包含 `voice_trigger` 时清空。解析支持修饰键 `shift`、`ctrl`/`control`、`alt`/`mod1`、`super`/`meta`/`mod4`/`win`/`cmd`、`lock`/`capslock`/`caps_lock` 与末段按键名/单字符（Shift 修饰的字母按大写 keysym 匹配）。配置为空或无法解析时跳过全部语音逻辑。
- **hold 模式**：
  - 触发键按下立即透传给应用，不消费按键事件；插件只记录 IC UUID 并启动 850ms 定时器。阈值内（850ms 内）该键及其组合键保持正常功能（例如选 Control 作为触发键时 Ctrl+C 仍可复制）。
  - 达到 850ms 时先检查当前仍被按住的键：除触发键本身以及触发键配置中要求的修饰键外，如果还有其他键同时按住，说明这是其他应用的快捷键组合，本次不启动听写，直接放弃这次按住；触发键松开后再次按下才会重新判断。
  - 如果没有其他键按住且目标 IC 仍聚焦：开始听写，在后台 worker 线程连接守护进程并 `dictation_start`，随后每 30ms 轮询 `dictation_poll`；`partial` 文本通过输入法信息气泡预览，收到 `final` 且目标 IC 仍聚焦时 `commitString(text)`；收到 `error` 或最终失败则在面板显示错误。开始听写后触发键的自动重复不再透传。
  - 未达阈值即松开（短按）：只取消定时器；按下与松开事件此前已正常送达应用，无需回放。
  - 达到阈值后松开：松开事件仍透传给应用（避免修饰键卡住），同时发送 `dictation_stop` 并等待最终结果。再次按下会取消前一次听写。
- **toggle 模式**：按一次开始听写，再按一次请求停止；按 Esc 或 `reset`/`deactivate`/失焦时 `dictation_cancel` 并丢弃后续结果。
- **隔离**：每次听写带 epoch/session；取消、失焦或新会话开始后，旧 session 的 `partial`/`final` 结果不会提交到新焦点（提交前校验目标 UUID 仍聚焦且 epoch 未变）。worker 线程只投递事件，所有 Fcitx5 API 调用都在主线程通过 async event 完成；析构时取消并 join 所有 worker。

## 已知限制 / 待办

- `EngineSnapshot` 无候选高亮字段，选中项高亮用本地启发式（编辑/翻页时推断），与引擎内部高亮可能短暂不同步。
- 听写 `partial` 只做预览展示，不替换客户端中的已提交文本（最终 `final` 才提交）。
- 配置仅在插件运行期间按需拉取，守护进程侧的配置热更新需等下一次重试/重载；控制中心修改配置后不会主动推送。
- 无头环境下无法验证键盘注入与候选窗 UI。
