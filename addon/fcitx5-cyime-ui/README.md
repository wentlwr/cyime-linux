# fcitx5-cyime-ui

CyIME 输入法的 Fcitx5 界面组件（addon）：用 Qt6/QML 显示候选条、扩展面板和听写浮层。
C++20，构建产物是 fcitx5 addon 模块 `libcyime-ui.so`（`Type=SharedLibrary`、`Category=UI`），
QML 源码位于仓库的 `ui/qml/`，编译时通过 Qt 资源系统内嵌为 `qrc:/cyime/ui/<文件>`。

## 依赖

在 Debian/Ubuntu 系本机探测结果：

- Fcitx5 5.1.25 头文件与 pkg-config（`/usr/include/Fcitx5/Core/fcitx`、`Fcitx5Core`）
- Qt 6.12.1：`Core Gui Qml Quick QuickControls2 Widgets` 均齐全（`qmake6 -v` / `pkg-config --modversion Qt6Quick`）
- 工具：`cmake`、`ninja`、`pkg-config`；`qml6`、`qmllint` 可用于独立预览/静态检查
- CMake ≥ 3.16；Qt 最低 6.2（使用内联 `component` 与 `required property`）
- 运行时依赖 Qt6 的 Quick/Qml/QuickControls2/Widgets 共享库（`Qt6::QuickControls2`、`Qt6::Widgets`
  当前代码未直接使用，链接用于兼容宿主加载顺序，可按需精简）

Qt6 的 `QT_QPA_PLATFORM=offscreen` 可用，冒烟测试用它无显示运行 QML 引擎。

## 构建

```bash
cmake -S addon/fcitx5-cyime-ui -B addon/fcitx5-cyime-ui/build -G Ninja
cmake --build addon/fcitx5-cyime-ui/build
```

配置阶段会打印 `cyime-ui: Fcitx5Core 5.1.25, Qt6 6.12.1`（版本号取自 `pkg-config Fcitx5Core`
与 Qt6 包）。构建产出：

- `build/libcyime-ui.so`：fcitx5 模块，导出 `fcitx_addon_factory_instance` 等 addon 符号
- `build/cyime-ui.conf`：addon 注册配置（`Library=libcyime-ui`，`Category=UI`，`OnDemand=True`，
      `[Addon/Dependencies] core:<检测到的 Fcitx5Core 版本>`）
- `build/qml_smoke`：QML 冒烟测试可执行文件

### CMake 选项

| 选项 | 默认值 | 说明 |
| --- | --- | --- |
| `CYIME_UI_BUILD_TESTS` | `ON` | 构建 `qml_smoke` 并注册 ctest |
| `CYIME_UI_INSTALL_ADDON` | `ON` | 安装 `libcyime-ui.so` 与 `cyime-ui.conf` |
| `FCITX5_ADDON_DIR` | `${CMAKE_INSTALL_LIBDIR}/fcitx5` | fcitx5 addon 模块安装目录 |
| `FCITX5_ADDON_CONF_DIR` | `${CMAKE_INSTALL_DATADIR}/fcitx5/addon` | addon 配置安装目录 |

## 安装

本机（探测结果）的 fcitx5 addon 目录是 `/usr/lib/fcitx5`（`/usr/lib64/fcitx5` 是指向它的符号链接），
**没有** `/usr/lib/x86_64-linux-gnu/fcitx5`。addon 配置目录是 `/usr/share/fcitx5/addon`。
安装到系统位置：

```bash
cmake -S addon/fcitx5-cyime-ui -B addon/fcitx5-cyime-ui/build -G Ninja \
    -DCMAKE_INSTALL_PREFIX=/usr
cmake --build addon/fcitx5-cyime-ui/build
sudo cmake --install addon/fcitx5-cyime-ui/build
```

或显式指定目录：

```bash
cmake -S addon/fcitx5-cyime-ui -B addon/fcitx5-cyime-ui/build -G Ninja \
    -DFCITX5_ADDON_DIR=/usr/lib/fcitx5 \
    -DFCITX5_ADDON_CONF_DIR=/usr/share/fcitx5/addon
sudo cmake --install addon/fcitx5-cyime-ui/build
```

安装后重启 fcitx5（例如 `fcitx5 -d -r`），addon 在首次需要显示候选时按需加载。
`Library=libcyime-ui` 由 fcitx5 的 addon 加载器解析为 `libcyime-ui.so`（与 `/usr/lib/fcitx5`
中 `libclassicui.so` 的命名一致）。

## 测试

```bash
cd addon/fcitx5-cyime-ui/build
QT_QPA_PLATFORM=offscreen ./qml_smoke
# 或
ctest --output-on-failure
```

`tests/qml_smoke.cpp` 用 `QGuiApplication`（offscreen）创建 `QQmlEngine`，从 `qrc:/cyime/ui/`
加载 `Theme.qml`、`CandidateBar.qml`、`CandidateList.qml`、`ExtendedPanel.qml`、
`DictationOverlay.qml`，加载 `data/themes/aurora.json` 验证主题解析，
并断言：无 QML 警告/引用错误、候选模型呈现、点击候选/翻页/扩展/听写信号按预期发出，以及光标弹窗几何（下方/上方翻转、屏幕夹紧、无光标回退与多屏坐标）。
通过时输出 `qml_smoke: PASS` 并以 0 退出；ctest 以 `PASS_REGULAR_EXPRESSION` 匹配该行。

## 与 fcitx5-cyime 的关系

- 本 addon 只做 **界面**：实现 `fcitx::UserInterface`，监听焦点输入上下文（`InputContextManager`
  的 IC 创建/焦点/销毁事件与 `EventType::InputContextUpdate` 等事件），读取
  `ic->inputPanel()` 的 preedit、`auxUp/auxDown`、`candidateList()`（`label`、`candidate().text()`、
  `comment`、`cursorIndex`、分页状态、bulk 列表），然后更新 QML 属性。
- 候选列表点击：QML 发出候选下标信号（`CandidateBar.candidateClicked(index)` /
  `ExtendedPanel.candidateClicked(index)`），C++ 取对应的 `fcitx::CandidateWord` 并调用
  `CandidateWord::select(ic)`（`select` 通过 `CandidateWord` 的回调让输入法引擎处理选择，
  不手工 `commitString` + `reset()`，不破坏引擎状态）；bulk 列表用 `candidateFromAll(index)`。
  翻页调用分页候选列表的 `next()`/`prev()`，扩展面板用 expand 按钮或 `showExtendedPanel`。
- `ic->inputPanel().set` 之外的引擎/候选生成由 `fcitx5-cyime`（Rust core + 引擎 addon）负责；
  本 addon 不直接调用 Rust core，只使用 Fcitx5 的标准 `InputPanel`/`CandidateList` 接口。
- 听写浮层：`DictationOverlay` 的录音状态、partial 文本、错误由同进程代码通过 addon 函数控制
  （见下），或直接操作 QML 对象；本 addon 尚未接入外部 daemon 轮询/事件推送。
- 同进程控制接口（`FCITX_ADDON_DECLARE_FUNCTION`，调用方通过
  `instance->addon("cyime-ui")->call<fcitx::ICyimeUI::showDictation>(...)` 调用）：
  `showDictation()`、`setDictationError(text)`、
  `showExtendedPanel()`、`hideExtendedPanel()`、`hideAllPanels()`。它们只在 fcitx5 进程内可用，
  暂无 D-Bus 转发/外部 CLI 触发。

## 主题加载

- 主题 ID 来源优先级：环境变量 `CYIME_UI_THEME`，其次 `CYIME_THEME`，否则读取
  `config.toml` 的 `[appearance]` 段 `theme`（`$CYIME_HOME/config/cyime/config.toml`，或
  `$XDG_CONFIG_HOME/cyime/config.toml`，缺省 `~/.config/cyime/config.toml`），再默认
  `aurora`；含 `/`、`\\`、`.`、`..` 的 ID 回退为 `aurora`。
- 使用环境变量覆盖时不做配置热更新；使用配置文件时，UI addon 每 0.5 秒检查一次
  `config.toml` 的修改时间/大小（并在刷新输入面板时检查），主题 ID 变化后重新加载主题并
  立即同步到候选条、扩展面板与听写浮层，无需重启 fcitx5。
- 按顺序查找 `<id>.json`：
  1. `CYIME_THEME_DIR`（若设置，直接是主题目录）
  2. `CYIME_DATA_DIR/themes`（若设置）
  3. `$XDG_DATA_HOME/cyime/themes`（未设置时 `~/.local/share/cyime/themes`）
  4. `CYIME_HOME` 下的 `data/cyime/themes`、`usr-share-cyime/themes`（若设置
     `CYIME_HOME`）；否则 `CYIME_SYSTEM_DATA_DIR/themes`（缺省 `/usr/share/cyime/themes`）
  5. `$XDG_DATA_DIRS` 各目录下的 `cyime/themes`（默认 `/usr/local/share:/usr/share`）
  6. 编译时记录的源码树 `data/themes`（`CYIME_UI_SOURCE_THEME_DIR` 宏）
- 找到后把 JSON 对象注入 QML `themeData` 属性，由 `Theme.applyTheme(data)` 解析颜色、圆角、
  度量、字体、透明度和阴影令牌；找不到时使用 `Theme.qml` 内置的 `aurora` 默认值，并在日志
  （`cyime-ui` 日志分类）打印警告。
- 用户级/系统级主题文件的安装位置由主题数据包负责（如 `/usr/share/cyime/themes/`，与
  `data/themes/README.md` 的路径约定一致）；本 CMake 不安装主题 JSON。
- Wayland 下 fcitx5-qt / fcitx5-gtk 默认会置位 `ClientSideInputPanel` 并用 fcitx5 的 classicui
  主题自绘候选窗，从而绕过这里的主题。addon 会在输入上下文置位该能力时将其清除（包括启动时
  已存在的上下文），让所有应用的候选面板都交给本 addon 渲染并使用 CyIME 当前主题。

## 已知限制

- 窗口为无边框、不抢焦点的 `Qt::Tool` 窗口（`WA_ShowWithoutActivating`）。候选条、扩展面板与听写浮层都以当前输入上下文的 `ic->cursorRect()` 为锚点：候选条优先位于光标下方、扩展面板优先位于光标上方、听写浮层优先位于光标下方；空间不足时自动翻转到另一侧，并夹紧到光标所在屏幕的可用区域（多屏按最近屏幕选择）。首次显示在 `show()` 之后定位，光标位置变化或窗口尺寸变化时实时重定位。没有可用光标矩形时（或 Wayland 客户端只提供相对坐标 `RelativeRect`、无法换算为全局坐标时）回退到主屏底部居中；Wayland 下合成器可能禁止客户端设置全局窗口坐标，此时窗口位置由合成器决定（X11/XWayland 客户端提供绝对坐标时定位正常）。
- QML 未绘制主题里的阴影（`shadowBlur/shadowOffsetY/shadowColor` 仅解析为属性）；透明浮窗
  的投影依赖合成器。
- 听写浮层的脉冲/计时由 QML `Timer` 驱动，而 fcitx5 进程的 Qt 事件循环仅在至少有一个面板
  可见时由 addon 的 `EventSourceTime` 泵驱动；面板隐藏后计时暂停属预期。
- 扩展面板的 `sentenceCandidates`/`spanCandidates`/`detail` 数据模型已在 QML 中实现并有
  测试覆盖，但 C++ 侧目前只映射 bulk 候选、aux 过滤码（来自 `auxUp` 文本）；整句/分段候选
  尚未接线，未注入数据时对应区域隐藏。
- 未实现 Wlroots 输入弹出层协议（`zwp_input_popup_surface_v2`）、未编译 QtQuick.Controls 控件，
  界面全部为 `QtQuick` 基础元素与内联组件。
- 主题通过控制中心的“应用配置”写入 `config.toml` 后面的候选窗口自动生效；当前没有独立于
  配置保存的运行时主题切换接口。
