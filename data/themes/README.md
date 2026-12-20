# CyIME 主题数据

本目录随安装包部署到 `/usr/share/cyime/themes/`（用户级覆盖可放
`$XDG_DATA_HOME/cyime/themes/`，同名 `id` 覆盖系统主题）。
QML 前端与 `cyime-clipboard` 同属一个仓库，主题读取由 `cyime-ui` addon 完成；
`config.appearance.theme` 的默认值为 `"aurora"`，与 `AppearanceConfig::default()` 一致。

## 文件

| 文件 | 说明 |
| --- | --- |
| `index.json` | 主题索引：`version`、`default`、`themes[]`（`id`/`name`/`dark`/`file`） |
| `aurora.json` | 默认主题，深色冷色调 |
| `paper.json` | 浅色纸感主题 |
| `midnight.json` | 深色高对比主题 |

## 主题 Schema

所有主题 JSON 使用统一字段，QML 侧按以下结构读取（单位：px / 0–1 浮点）：

```json
{
  "id": "aurora",
  "name": "Aurora",
  "dark": true,
  "colors": {
    "bg": "#12161F",
    "fg": "#E6EDF7",
    "border": "#2B3546",
    "accent": "#5EC8F2",
    "accent_fg": "#06131C",
    "candidate_bg": "#1A2130",
    "candidate_fg": "#D6E0EE",
    "highlight_bg": "#274A63",
    "highlight_fg": "#FFFFFF",
    "comment_fg": "#8A97AB",
    "preedit_fg": "#9FD8F5",
    "panel_shadow": "#99000000",
    "error": "#FF6B7A"
  },
  "radius": { "panel": 14, "candidate": 8 },
  "metrics": {
    "panel_padding": 10,
    "candidate_gap": 6,
    "font_size": 15,
    "candidate_font_size": 15
  },
  "fonts": {
    "family": "Noto Sans CJK SC",
    "fallback": ["Source Han Sans SC", "Microsoft YaHei", "WenQuanYi Micro Hei", "sans-serif"]
  },
  "opacity": 0.96,
  "shadow": { "blur": 24, "offset_y": 6, "color": "#80000000" }
}
```

### 字段说明

- `id`：主题唯一标识，文件名去掉 `.json`，与 `appearance.theme` 对应。
- `name`：控制中心主题列表展示名。
- `dark`：候选主题自身的深色标记（用于主题元数据与候选预览）；控制中心界面的明暗由 `appearance.dark_mode` 单独控制，默认关闭（浅色）。
- `colors`：`#RRGGBB` 或 `#AARRGGBB`。
  - `bg` / `fg`：候选面板背景与主文字。
  - `border`：面板边框。
  - `accent` / `accent_fg`：强调色与其上的文字色（选中拼音、按钮等）。
  - `candidate_bg` / `candidate_fg`：普通候选背景与文字。
  - `highlight_bg` / `highlight_fg`：当前高亮候选背景与文字（对应 `AppearanceConfig` 的候选高亮）。
  - `comment_fg`：候选注释/编码提示颜色。
  - `preedit_fg`：预编辑（拼音提示）文字颜色。
  - `panel_shadow`：面板阴影基色（供不支持独立 shadow 的渲染路径使用）。
  - `error`：错误提示文字色。
- `radius.panel` / `radius.candidate`：面板与候选卡片圆角。
- `metrics.panel_padding`：面板内边距；`metrics.candidate_gap`：候选间距；
  `metrics.font_size`：预编辑/输入区字号；`metrics.candidate_font_size`：候选字号。
  运行时 `appearance.font_size` 非 0 时作为候选字号覆盖。
- `fonts.family`：首选字体族；`fonts.fallback`：回退字体列表。
- `opacity`：面板整体不透明度（0–1），与 `appearance.opacity` 含义一致。
- `shadow.blur` / `shadow.offset_y` / `shadow.color`：面板投影模糊半径、纵向偏移与颜色。

## 与 AppearanceConfig 的对应

| `AppearanceConfig` 字段 | 主题字段 | 备注 |
| --- | --- | --- |
| `theme` | `id` | 默认 `"aurora"` |
| `font_size` | `metrics.candidate_font_size` | 非 0 时覆盖主题值 |
| `opacity` | `opacity` | 用户配置优先 |
| `highlight` 相关色 | `colors.highlight_bg` / `highlight_fg` | 候选高亮 |
| 拼音提示色 | `colors.preedit_fg` | 预编辑文本 |
| 候选注释色 | `colors.comment_fg` | 注释/编码 |
| 圆角 | `radius.panel` / `radius.candidate` | |
| 深色标记 | `dark` | |
| 字体族 | `fonts.family` + `fonts.fallback` | |

新增主题时：复制任意现有 JSON，修改 `id`/`name` 及配色，并在 `index.json`
的 `themes` 数组登记；`id` 与文件名必须一致。字段只增不改名，删除字段会
导致 QML 侧回退到 `aurora` 的值。
