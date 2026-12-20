# CyIME Linux QML 界面

Fcitx5 addon `cyime-ui` 的纯 Qt6/QML 界面层（无 QtQuick.Controls 依赖，仅 `QtQuick`）。
每个 QML 文件都能作为独立组件由 Qt6 QML 引擎加载；addon 通过内嵌资源
`qrc:/cyime/ui/<文件名>` 加载这些文件。本地 Qt 版本 6.12.1（最低要求 Qt 6.2，
用于内联 `component` 与 `required property`）。

## 文件

| 文件 | 作用 |
| --- | --- |
| `Theme.qml` | 主题对象：从主题 JSON（schema 见 `data/themes/README.md`）读取颜色/圆角/度量/字体/透明度/阴影，提供 `applyTheme(data)` / `loadThemeFromUrl(url, cb)` 切换主题。默认值即 `aurora`。 |
| `CandidateList.qml` | 候选列表组件（水平/垂直两种布局），支持 `cursorIndex` 高亮、hover 反馈、翻页指示。 |
| `CandidateBar.qml` | 两行候选条：第一行 preedit（单行或带光标分段；`preeditCursor` 为 UTF-16 偏移）+ 光标、`auxLabel/auxStatus`、`overlayMessage`、`statusText`；第二行候选列表、上/下页按钮、扩展按钮（候选行不显示拼音注释）。 |
| `ExtendedPanel.qml` | 扩展面板：候选详情、全部候选列表、`auxFilter` 过滤码显示、整句候选（sentence）、分段候选（span）。 |
| `DictationOverlay.qml` | 按住说话浮层：录音状态（仅 `recording` 时脉冲）、计时、partial 文本、错误状态。 |
| `qmldir` | 模块 `Cyime.UI` 的组件清单。 |

对象名（`objectName`）为 `candidateBar`、`extendedPanel`、`dictationOverlay` 等，供 C++ 测试与自动化定位。

## 通用接口

每个面板组件都有：

- `property Theme theme`：默认实例，使用 `aurora` 默认值。
- `property var themeData`：宿主注入主题 JSON 对象（`null`/`undefined` 时保持当前主题），变化时自动
  调用 `theme.applyTheme(themeData)`；也可直接调用 `applyTheme(data)`。
- 用户动作以 signal 上报，由 C++ 宿主（`cyime-ui` addon）调用 Fcitx5 API 或 `cyime` CLI。

主题应用不做 XHR，离线可用；`Theme.loadThemeFromUrl()` 仅作为 `qml6` 预览的便利。
颜色支持 `#RRGGBB` 与 `#AARRGGBB`；面板背景色由 `colors.bg` 与 `opacity` 合成
`theme.panelBg`。阴影令牌（`shadowBlur/shadowOffsetY/shadowColor`）已解析，但 QML 未绘制
投影（透明窗口上的投影由合成器决定，见 addon README）。

## CandidateBar

属性：`preedit`（string）、`preeditCursor`（int，UTF-16，`-1` 隐藏光标）、`auxLabel`（string）、
`auxStatus`（string）、`overlayMessage`（string）、`statusText`（string）、
`candidates`（`[{index,label,text,comment}]`，`index` 为该候选在引擎候选列表中的下标，
跳过占位符时可能不等于显示序号）、`cursorIndex`（int，显示序号，`-1` 无高亮）、`hasPrev`、`hasNext`、
`currentPage`（从 0 开始，`-1` 未知）、`totalPages`、`extendedActive`（bool）。
只读：`cursorBefore`、`cursorAfter`、`safeCursor`、`hasPreeditLine`、`hasCandidateLine`。
布局：`preeditRow`（上）与 `candidateRow`（下）纵向排列；候选文本只显示候选词，不附带 `comment` 拼音。

函数：`activateCandidate(displayIndex)`、`requestPage(next)`、`applyTheme(data)`、
`candidateSummary()`。

信号：`candidateClicked(int index)`（候选的 `index` 字段）、
`pageRequested(bool next)`（由宿主根据 `hasPrev/hasNext` 决定是否真的翻页）、`expandClicked()`。

对象名：`preeditRow`、`candidateRow`、`prevPageButton`、`nextPageButton`、`expandButton`、`candidateCellH<n>`。

## CandidateList

属性：`candidates`、`cursorIndex`（显示序号）、`horizontal`（bool）、`hasPrev`、`hasNext`、
`currentPage`、`totalPages`、`showPageIndicator`、`theme`、`themeData`。

信号：`candidateClicked(int index)`（候选的 `index` 字段）、`candidateHovered(int index)`。

函数：`activate(displayIndex)`、`hover(displayIndex)`、`candidateText(displayIndex)`、`pageText()`。

## ExtendedPanel

属性：`allCandidates`（`[{index,label,text,comment}]`；bulk 候选列表下 `index` 为全局序号）、
`detail`（`{index,label,text,comment}|null`）、`auxFilter`（string）、
`sentenceCandidates`、`spanCandidates`（同 `allCandidates` 结构）。
只读：`detailIndex`、`detailLabel`、`detailText`、`detailComment`。

函数：`activateAll(displayIndex)`、`activateSentence(i)`、`activateSpan(i)`、`allCandidateText(displayIndex)`。

信号：`candidateClicked(int index)`、`sentenceCandidateClicked(int)`、
`spanCandidateClicked(int)`、`closeRequested()`。

对象名：`extendedCloseButton`、`allCandidateCell<n>`、`sentenceCandidateCell<n>`、
`spanCandidateCell<n>`。

## DictationOverlay

属性：`pressed`、`partialText`、`errorText`、`elapsedMs`；只读 `state`
（`idle|recording|partial|error`）、`pulsing`。

函数：`start()`、`stop()`、`updatePartial(text)`、`setError(text)`、`cancel()`、`reset()`、
`resetTimer()`、`applyTheme(data)`。

信号：`pressStarted()`、`pressEnded()`、`cancelled()`。

## 独立加载

```bash
QT_QPA_PLATFORM=offscreen qml6 ui/qml/CandidateBar.qml
```

或 `qmlscene`。内置冒烟测试由 `addon/fcitx5-cyime-ui/tests/qml_smoke.cpp` 提供。
