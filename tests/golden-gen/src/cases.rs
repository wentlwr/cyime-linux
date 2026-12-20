//! Case definitions for the golden corpus. Every case lists only its inputs (events) and,
//! for custom configurations, config overrides; `record` fills in `expect.steps` from the
//! real engine output when the corpus is regenerated.

use cyime_protocol::golden::{GoldenCase, GoldenEvent};
use serde_json::{json, Value};

pub struct Group {
    pub file: &'static str,
    pub cases: Vec<GoldenCase>,
}

fn keys(text: &str) -> Vec<GoldenEvent> {
    text.chars()
        .map(|c| crate::key(&c.to_string()))
        .collect::<Vec<_>>()
}

fn with(mut base: Vec<GoldenEvent>, tail: Vec<GoldenEvent>) -> Vec<GoldenEvent> {
    base.extend(tail);
    base
}

fn k(spec: &str) -> GoldenEvent {
    crate::key(spec)
}

fn cmd(value: Value) -> GoldenEvent {
    crate::command(value)
}

pub fn groups<F>(record: F) -> Vec<Group>
where
    F: Fn(&str, &str, &str, Value, Vec<GoldenEvent>) -> GoldenCase,
{
    let mut out: Vec<Group> = Vec::new();

    // ---------------------------------------------------------------- rime_ice basic
    let mut basic = Vec::new();
    basic.push(record(
        "rime-ice-type-nihao",
        "rime_ice 全拼：依次输入 nihao，检查分段预编辑 ni hao 与整句候选",
        "rime_ice",
        json!({}),
        keys("nihao"),
    ));
    basic.push(record(
        "rime-ice-select-digit-first",
        "rime_ice 全拼：输入 nihao 后按数字键 1 选择当前页第一个候选",
        "rime_ice",
        json!({}),
        with(keys("nihao"), vec![k("1")]),
    ));
    basic.push(record(
        "rime-ice-select-digit-second",
        "rime_ice 全拼：输入 ni 后按数字键 2 选择第二个候选",
        "rime_ice",
        json!({}),
        with(keys("ni"), vec![k("2")]),
    ));
    basic.push(record(
        "rime-ice-space-commit",
        "rime_ice 全拼：输入 nihao 后按空格提交首候选",
        "rime_ice",
        json!({}),
        with(keys("nihao"), vec![k("space")]),
    ));
    basic.push(record(
        "rime-ice-highlight-right-space",
        "rime_ice 全拼：输入 ni 后用 Right 移动高亮，再按空格提交高亮候选",
        "rime_ice",
        json!({}),
        with(keys("ni"), vec![k("Right"), k("space")]),
    ));
    basic.push(record(
        "rime-ice-next-page-space",
        "rime_ice 全拼：输入 ni 后按 Down 翻到下一页，再按空格提交该页首候选",
        "rime_ice",
        json!({}),
        with(keys("ni"), vec![k("Down"), k("space")]),
    ));
    basic.push(record(
        "rime-ice-backspace-edit",
        "rime_ice 全拼：输入 nihao 后连续退格两次，检查编码回退",
        "rime_ice",
        json!({}),
        with(
            keys("nihao"),
            vec![k("BackSpace"), k("BackSpace"), k("Escape")],
        ),
    ));
    basic.push(record(
        "rime-ice-escape-cancel",
        "rime_ice 全拼：输入 nihao 后按 Esc 取消组合",
        "rime_ice",
        json!({}),
        with(keys("nihao"), vec![k("Escape")]),
    ));
    basic.push(record(
        "rime-ice-return-raw-input",
        "rime_ice 全拼：输入 nihao 后按回车提交原始编码",
        "rime_ice",
        json!({}),
        with(keys("nihao"), vec![k("Return")]),
    ));
    basic.push(record(
        "rime-ice-commit-raw-command",
        "rime_ice 全拼：输入 ni 后发送 commit_raw_input 命令提交原始编码",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![cmd(json!({"type": "commit_raw_input"}))],
        ),
    ));
    out.push(Group {
        file: "rime-ice-basic",
        cases: basic,
    });

    // ---------------------------------------------------------------- rime_ice paging / long input
    let mut paging = Vec::new();
    paging.push(record(
        "rime-ice-paging-keymap",
        "rime_ice 全拼：输入 shi 后用 Down/Page_Down/Page_Up/Up 翻页，再按数字键选择",
        "rime_ice",
        json!({}),
        with(
            keys("shi"),
            vec![
                k("Down"),
                k("Page_Down"),
                k("Page_Up"),
                k("Up"),
                k("2"),
                k("Escape"),
            ],
        ),
    ));
    paging.push(record(
        "rime-ice-paging-commands",
        "rime_ice 全拼：page_size=3，用 page 事件翻页两页再回退一页，并用 select 选择",
        "rime_ice",
        json!({"candidate": {"page_size": 3}}),
        with(
            keys("ni"),
            vec![
                GoldenEvent::Page { delta: 1 },
                GoldenEvent::Page { delta: 1 },
                GoldenEvent::Page { delta: -1 },
                GoldenEvent::Select { index: 0 },
                k("Escape"),
            ],
        ),
    ));
    paging.push(record(
        "rime-ice-long-sentence",
        "rime_ice 全拼：长编码整句 woshizhongguoren（max_candidates=12 限定候选数），空格提交",
        "rime_ice",
        json!({"engine": {"max_candidates": 12}}),
        with(keys("woshizhongguoren"), vec![k("space")]),
    ));
    paging.push(record(
        "rime-ice-digit-select-disabled",
        "rime_ice 全拼：candidate.digits_select=false 时数字键不选候选，空格仍提交首候选",
        "rime_ice",
        json!({"candidate": {"digits_select": false}}),
        with(keys("ni"), vec![k("2"), k("space")]),
    ));
    out.push(Group {
        file: "rime-ice-paging",
        cases: paging,
    });

    // ---------------------------------------------------------------- rime_ice punctuation
    let mut punct = Vec::new();
    punct.push(record(
        "rime-ice-punct-composing",
        "rime_ice 全拼：组合中按逗号/句号先上屏首候选再提交全角标点",
        "rime_ice",
        json!({}),
        with(keys("ni"), vec![k(","), k(".")]),
    ));
    punct.push(record(
        "rime-ice-punct-follow-scheme",
        "rime_ice 全拼：非组合状态下逐个输入标点，验证 follow_scheme 全角映射",
        "rime_ice",
        json!({}),
        vec![
            k(","),
            k("."),
            k("?"),
            k("!"),
            k(":"),
            k(";"),
            k("("),
            k(")"),
            k("["),
            k("]"),
            k("<"),
            k(">"),
            k("\\"),
        ],
    ));
    punct.push(record(
        "rime-ice-punct-ascii-config",
        "rime_ice 全拼：punctuation.mode=ascii 自定义配置，标点保持半角",
        "rime_ice",
        json!({"punctuation": {"mode": "ascii"}}),
        vec![k(","), k("."), k("?"), k("!"), k(";")],
    ));
    punct.push(record(
        "rime-ice-punct-fullwidth-config",
        "rime_ice 全拼：punctuation.mode=full_width 自定义配置，标点映射为全角",
        "rime_ice",
        json!({"punctuation": {"mode": "full_width"}}),
        vec![k(","), k("."), k("?"), k("!"), k(":"), k("<"), k(">")],
    ));
    out.push(Group {
        file: "rime-ice-punctuation",
        cases: punct,
    });

    // ---------------------------------------------------------------- rime_ice editing / shortcuts
    let mut editing = Vec::new();
    editing.push(record(
        "rime-ice-sentence-editor-open",
        "rime_ice 全拼：输入 nihao 后打开 sentence editor，移动选区并切换候选后提交",
        "rime_ice",
        json!({}),
        with(
            keys("nihao"),
            vec![
                cmd(json!({"type": "open_sentence_editor"})),
                cmd(json!({"type": "sentence_edit", "action": "move_right"})),
                cmd(json!({"type": "sentence_edit", "action": "shrink_right"})),
                cmd(json!({"type": "sentence_edit", "action": "next_candidate"})),
                cmd(json!({"type": "sentence_edit", "action": "prev_candidate"})),
                cmd(json!({"type": "sentence_edit", "action": "select", "index": 1})),
                cmd(json!({"type": "sentence_edit", "action": "commit"})),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-sentence-editor-committed",
        "rime_ice 全拼：nihao 空格提交后按 Ctrl+Return 重新编辑上屏句，再提交",
        "rime_ice",
        json!({}),
        with(
            keys("nihao"),
            vec![
                k("space"),
                k("ctrl+Return"),
                cmd(json!({"type": "sentence_edit", "action": "shrink_right"})),
                cmd(json!({"type": "sentence_edit", "action": "select", "index": 1})),
                cmd(json!({"type": "sentence_edit", "action": "commit"})),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-sentence-editor-cancel",
        "rime_ice 全拼：打开 sentence editor 后 cancel，保持原组合",
        "rime_ice",
        json!({}),
        with(
            keys("nihao"),
            vec![
                cmd(json!({"type": "open_sentence_editor"})),
                cmd(json!({"type": "sentence_edit", "action": "cancel"})),
                k("space"),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-forget-undo-command",
        "rime_ice 全拼：forget_candidate 忘记首候选后 undo_forget 恢复",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![
                cmd(json!({"type": "forget_candidate", "index": 0})),
                cmd(json!({"type": "undo_forget"})),
                k("Escape"),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-shift-delete-forget",
        "rime_ice 全拼：Shift+Delete 忘记当前高亮候选，再 undo_forget 恢复",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![
                k("shift+Delete"),
                cmd(json!({"type": "undo_forget"})),
                k("Escape"),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-keymap-override",
        "rime_ice 全拼：自定义 keymap 翻页为 Tab/Shift+Tab、passthrough 加入 F5",
        "rime_ice",
        json!({
            "candidate": {"page_size": 3},
            "keymap": {
                "next_page": ["Tab"],
                "previous_page": ["shift+Tab"],
                "passthrough": ["F5"]
            }
        }),
        with(
            keys("ni"),
            vec![
                k("Tab"),
                k("Tab"),
                k("shift+Tab"),
                k("F5"),
                k("2"),
                k("Escape"),
            ],
        ),
    ));
    editing.push(record(
        "rime-ice-shift-ascii-toggle",
        "rime_ice 全拼：组合中按左 Shift 切到英文直通，再按一次切回中文输入",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![k("Shift_L"), k("a"), k("Shift_L")],
        )
        .into_iter()
        .chain(keys("ni"))
        .chain(vec![k("Escape")])
        .collect(),
    ));
    editing.push(record(
        "rime-ice-deactivate",
        "rime_ice 全拼：输入 ni 后 Deactivate 清空组合，随后空格直接透传",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![cmd(json!({"type": "deactivate"})), k("space")],
        ),
    ));
    out.push(Group {
        file: "rime-ice-editing",
        cases: editing,
    });

    // ---------------------------------------------------------------- double pinyin (flypy / natural code)
    let mut dpy = Vec::new();
    dpy.push(record(
        "flypy-type-nihc-commit",
        "小鹤双拼：nihc 解码为 ni hao，检查候选与空格提交",
        "double_pinyin_flypy",
        json!({}),
        with(keys("nihc"), vec![k("space")]),
    ));
    dpy.push(record(
        "flypy-select-digit-second",
        "小鹤双拼：nihc 后按数字键 2 选择第二个候选",
        "double_pinyin_flypy",
        json!({}),
        with(keys("nihc"), vec![k("2")]),
    ));
    dpy.push(record(
        "flypy-mapping-nij",
        "小鹤双拼：nij 按小鹤键位解码（j 表示 ji 韵母），观察与全拼的差异",
        "double_pinyin_flypy",
        json!({}),
        with(keys("nij"), vec![k("Escape")]),
    ));
    dpy.push(record(
        "flypy-aux-panel-ni",
        "小鹤双拼：输入 ni 后按反引号打开辅助码面板，输入 n 过滤、退格逐级关闭",
        "double_pinyin_flypy",
        json!({}),
        with(
            keys("ni"),
            vec![
                k("`"),
                k("n"),
                k("BackSpace"),
                k("BackSpace"),
                k("`"),
                k("`"),
                k("Escape"),
            ],
        ),
    ));
    dpy.push(record(
        "flypy-aux-panel-word",
        "小鹤双拼：输入 nihc 后打开辅助码面板并键入 rx 过滤，退格恢复后取消",
        "double_pinyin_flypy",
        json!({}),
        with(
            keys("nihc"),
            vec![
                k("`"),
                k("r"),
                k("x"),
                k("BackSpace"),
                k("BackSpace"),
                k("BackSpace"),
                k("Escape"),
            ],
        ),
    ));
    dpy.push(record(
        "natural-code-nihk-commit",
        "自然码双拼：切换 double_pinyin 后输入 nihk 解码为 ni hao 并空格提交",
        "double_pinyin",
        json!({}),
        with(keys("nihk"), vec![k("space")]),
    ));
    out.push(Group {
        file: "double-pinyin",
        cases: dpy,
    });

    // ---------------------------------------------------------------- wubi86
    let mut wubi = Vec::new();
    wubi.push(record(
        "wubi86-basic-wq",
        "五笔86：输入 wq 得到“你”，空格提交",
        "wubi86",
        json!({}),
        with(keys("wq"), vec![k("space")]),
    ));
    wubi.push(record(
        "wubi86-word-wqvb",
        "五笔86：输入 wqvb 得到“你好/您好”，数字键 1 提交",
        "wubi86",
        json!({}),
        with(keys("wqvb"), vec![k("1")]),
    ));
    wubi.push(record(
        "wubi86-code-aaaa",
        "五笔86：输入 aaaa 得到一级简码“工”与“恭恭敬敬”，数字键 2 提交",
        "wubi86",
        json!({}),
        with(keys("aaaa"), vec![k("2")]),
    ));
    wubi.push(record(
        "wubi86-punct-follow-scheme",
        "五笔86：默认 follow_scheme 下 wubi86 在 disabled_schemas 中，标点保持半角",
        "wubi86",
        json!({}),
        vec![k(","), k("."), k(";")],
    ));
    wubi.push(record(
        "wubi86-punct-fullwidth-config",
        "五笔86：punctuation.mode=full_width 覆盖 schema 排除表，标点变为全角",
        "wubi86",
        json!({"punctuation": {"mode": "full_width"}}),
        vec![k(","), k("."), k("?")],
    ));
    wubi.push(record(
        "wubi86-toggle-fullwidth",
        "五笔86：ToggleMode full_width 打开全角标点后输入逗号，再切回半角验证",
        "wubi86",
        json!({}),
        vec![
            cmd(json!({"type": "toggle_mode", "mode": "full_width"})),
            k(","),
            k("."),
            cmd(json!({"type": "toggle_mode", "mode": "full_width"})),
            k(","),
        ],
    ));
    wubi.push(record(
        "wubi86-escape-cancel",
        "五笔86：输入 wq 后按 Esc 取消组合",
        "wubi86",
        json!({}),
        with(keys("wq"), vec![k("Escape")]),
    ));
    out.push(Group {
        file: "wubi86",
        cases: wubi,
    });

    // ---------------------------------------------------------------- ascii passthrough
    let mut ascii = Vec::new();
    ascii.push(record(
        "ascii-mode-passthrough",
        "ascii_mode=true：字母、空格、标点、数字与退格全部透传，无预编辑无提交",
        "rime_ice",
        json!({"ascii_mode": true}),
        with(keys("nihao"), vec![k("space"), k(","), k("1"), k("BackSpace")]),
    ));
    ascii.push(record(
        "ascii-mode-toggle-command",
        "rime_ice：组合中 ToggleMode ascii 清空组合并进入透传，切回中文后恢复组词",
        "rime_ice",
        json!({}),
        with(
            keys("ni"),
            vec![
                cmd(json!({"type": "toggle_mode", "mode": "ascii"})),
                k("a"),
                k(","),
                cmd(json!({"type": "toggle_mode", "mode": "ascii"})),
            ],
        )
        .into_iter()
        .chain(keys("ni"))
        .chain(vec![k("Escape")])
        .collect(),
    ));
    out.push(Group {
        file: "ascii-mode",
        cases: ascii,
    });

    // ---------------------------------------------------------------- custom config checks
    let mut custom = Vec::new();
    custom.push(record(
        "custom-config-fullwidth-simplified-emoji",
        "自定义配置：wubi86 + full_width=true + simplified_chinese + emoji_enabled，逗号输出全角",
        "wubi86",
        json!({"full_width": true, "simplified_chinese": true, "emoji_enabled": true}),
        with(keys("wq"), vec![k("space"), k(",")]),
    ));
    custom.push(record(
        "custom-config-dotted-page-size",
        "自定义配置：点路径 candidate.page_size=3 生效，翻一页后 select 0",
        "rime_ice",
        json!({"candidate.page_size": 3}),
        with(
            keys("ni"),
            vec![
                GoldenEvent::Page { delta: 1 },
                GoldenEvent::Select { index: 0 },
                k("Escape"),
            ],
        ),
    ));
    custom.push(record(
        "custom-config-inline-preedit",
        "自定义配置：inline_preedit=true 与 show_comment=false，候选列表与注释输出保持稳定",
        "rime_ice",
        json!({"inline_preedit": true, "candidate": {"show_comment": false}}),
        with(keys("ni"), vec![k("Escape")]),
    ));
    out.push(Group {
        file: "custom-config",
        cases: custom,
    });

    out
}
