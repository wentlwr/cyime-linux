# 金标语料（tests/corpus）

本目录保存引擎输出的金标准快照，供 `cyime-replay` 回放器和 `xtask parity` 使用。共 8 个文件、44 个 case（由 `tests/golden-gen` 生成）。

## 文件与覆盖范围

| 文件 | case 数 | 覆盖内容 |
|------|--------:|----------|
| `rime-ice-basic.json` | 10 | rime_ice 全拼：输入 nihao、数字键选候选、空格提交、Right 高亮、Down 翻页、退格、Esc 取消、回车原始编码、commit_raw_input 命令 |
| `rime-ice-paging.json` | 4 | 翻页键（Down/Page_Down/Page_Up/Up）、`page` 事件、`select` 事件、page_size=3、长编码整句 woshizhongguoren、digits_select=false |
| `rime-ice-punctuation.json` | 4 | 组合中标点上屏、follow_scheme 全角映射、`punctuation.mode=ascii`、`punctuation.mode=full_width` |
| `rime-ice-editing.json` | 8 | sentence editor（open / sentence_edit / cancel / Ctrl+Return 重新编辑）、forget/undo、Shift+Delete、keymap 自定义（Tab/Shift+Tab/F5）、Shift 切换英文、Deactivate |
| `double-pinyin.json` | 6 | 小鹤双拼 nihc→你好、nij、辅助码面板（反引号打开、过滤、退格、关闭）、自然码双拼 nihk→你好 |
| `wubi86.json` | 7 | 五笔86 wq→你、wqvb→你好、aaaa→工/恭恭敬敬、follow_scheme 半角标点、full_width 覆盖、ToggleMode、Esc 取消 |
| `ascii-mode.json` | 2 | ascii_mode=true 直通、ToggleMode ascii 命令切换 |
| `custom-config.json` | 3 | full_width + simplified_chinese + emoji_enabled、点路径 `candidate.page_size`、`inline_preedit` + `show_comment=false` |

## 文件格式

每个文件是一个 JSON 数组，元素为 `GoldenCase`（字段定义见 `crates/cyime-protocol/src/golden.rs`、加载语义见 `crates/cyime-replay/src/lib.rs`）：

```json
{
  "case_id": "rime-ice-type-nihao",
  "description": "……",
  "schema": "rime_ice",
  "config": {},
  "events": [
    {"op": "key", "code": "n", "mods": [], "release": false, "repeat": false}
  ],
  "expect": {
    "steps": [
      {
        "preedit": "n",
        "candidates": ["你", "那", "年", "..."],
        "comments": ["", "", "", "..."],
        "commit": null,
        "aux": null,
        "sentence": null
      }
    ]
  }
}
```

- `events`：输入序列，可为按键（`op: "key"`）或命令（`op: "command"`，如 `{"op":"command","command":{"type":"page","delta":1}}`）、或 `page`/`select` 等辅助事件。
- `expect.steps`：与 `events` 等长，逐步记录引擎的真实输出；`candidates`/`comments` 是该步快照的完整候选列表（默认 `max_candidates=100`），`commit` 只记该步最后一个 `Commit` 效果，`aux` 为辅助码面板状态，`sentence` 为 sentence editor 当前句子。
- `expect.reply`（可选）、`skip`（可选）：如果存在，回放器跳过该 case 或只校验列出的字段。
- `config`：支持嵌套对象（`{"candidate":{"page_size":3}}`）或点路径（`{"candidate.page_size":3}`），解析入口 `cyime_replay::config_from_case`。

## 录制与编辑规范

1. **不要手改 `expect` 里的输出**。先修改输入（`events`、`config`、`schema`）或引擎行为，再重新录制：
   ```bash
   cd tests/golden-gen
   CARGO_TARGET_DIR=../../target-work/corpus cargo run -- generate
   ```
2. **新增 case**：编辑 `tests/golden-gen/src/cases.rs`，按现有分组调用 `record(id, description, schema, config, events)`。ID 必须为 ASCII kebab-case 且在目录内唯一；描述用中文说明输入意图与断言重点。没有自定义配置时 `config` 传 `{}`。
3. **校验**（只读，不改文件）：
   ```bash
   cd tests/golden-gen
   CARGO_TARGET_DIR=../../target-work/corpus cargo run -- check
   # 或者在仓库根目录
   cargo run -p xtask -- parity --strict
   ```
4. **辅助探测**：`cargo run -- probe` 会驱动真实引擎并打印每一步的 preedit/candidates/commit/aux/sentence，适合查找实际映射（如双拼键位、五笔编码）。
5. 语料改动必须与实现改动一起审阅：如果引擎行为是有意改变，在提交说明里写明受影响的 case；非预期失败应当修复实现，不要靠 `skip` 掩盖。
6. `xtask parity --strict` 会校验每个 case 的 `expect.steps` 与当前引擎输出完全一致（包括候选顺序、注释与空格）。
7. 语料由真实引擎录制，反映当前内置词库的真实行为（例如 `game` 一词未收录导致原名 gmae 被按编码拆分为候选）；如果词库更新，重新录制即可。

## 引擎能力备注（录制时确认）

- **sentence editor 已支持**：`open_sentence_editor`（可带 `index`）、`sentence_edit`（`move_left`/`move_right`/`shrink_left`/`extend_left`/`shrink_right`/`extend_right`/`next_candidate`/`prev_candidate`/`select`/`commit`/`cancel`）、`Ctrl+Return` 重新编辑已上屏句。录制 case：`rime-ice-sentence-editor-open/committed/cancel`。
- **小鹤双拼辅助码**：组合中输入反引号 `` ` `` 打开 `aux` 面板，标签随过滤器变化（`pinyin:辅` → `pinyin:辅 n` 等）；退格在空过滤器时关闭面板，再按反引号可切换。录制 case：`flypy-aux-panel-ni/word`。
- **自定义配置**：`config_from_case` 支持嵌套与点路径。录制 case：`custom-config-*`、`rime-ice-keymap-override`、`rime-ice-paging-commands`、`rime-ice-digit-select-disabled`、`rime-ice-punct-ascii-config`、`wubi86-punct-fullwidth-config`、`rime-ice-long-sentence`。
- **标点规则**：`punctuation.mode` 为 `follow_scheme`（默认）、`ascii`、`full_width`；`rime_ice` 默认全角，`wubi86` 在 `disabled_schemas` 中默认半角，`full_width=true` 或 ToggleMode 可覆盖。
- **辅助键位**：默认 `next_page`=equal/plus/Down/Page_Down、`previous_page`=minus/Up/Page_Up（同时保留方向键/Page 键翻页）；`digits_select=true` 时数字键选择当前页候选；`shift+Delete` 忘记候选、`ctrl+Return` 重新编辑。
- 未单独录制的特性：Emoji 候选（需要 `emoji_enabled` 与输入 `:` 触发，由 `xtask` 与 `cyime-core` 单元测试覆盖）、用户词典学习（状态相关，不适合无状态金标）、Rime 外部后端（可选依赖，不在离线 CI 范围）。
