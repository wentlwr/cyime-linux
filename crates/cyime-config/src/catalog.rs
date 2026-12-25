//! Settings metadata catalog built from the static protocol model.

use cyime_protocol::Config;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingMeta {
    pub path: String,
    pub label_zh: String,
    pub label_en: String,
    pub group: String,
    pub keywords: Vec<String>,
    pub kind: String,
    pub options: Vec<String>,
    pub default_json: Value,
    pub value_json: Value,
    pub description_zh: String,
    pub description_en: String,
    pub ui: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub label_zh: String,
    pub label_en: String,
    pub group: String,
    pub value_json: Value,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsCatalog {
    entries: Vec<SettingMeta>,
}

struct RawSpec {
    path: &'static str,
    label_zh: &'static str,
    label_en: &'static str,
    group: &'static str,
    keywords: &'static str,
    kind: &'static str,
    options: &'static str,
    desc_zh: &'static str,
    desc_en: &'static str,
    ui: bool,
}

macro_rules! spec {
    ($path:literal, $zh:literal, $en:literal, $group:literal, $kw:literal, $kind:literal, $opt:expr, $dzh:literal, $den:literal, $ui:literal) => {
        RawSpec {
            path: $path,
            label_zh: $zh,
            label_en: $en,
            group: $group,
            keywords: $kw,
            kind: $kind,
            options: $opt,
            desc_zh: $dzh,
            desc_en: $den,
            ui: $ui,
        }
    };
}

const BOOL_OPTS: &str = "true,false";
const NO_OPTS: &str = "";

static SPECS: &[RawSpec] = &[
    spec!(
        "version",
        "配置版本",
        "Config version",
        "advanced",
        "version,版本",
        "int",
        NO_OPTS,
        "配置文件格式版本",
        "Configuration schema version",
        false
    ),
    spec!(
        "schema",
        "当前方案",
        "Input schema",
        "general",
        "schema,方案,输入方案,rime",
        "string",
        NO_OPTS,
        "当前使用的 Rime 输入方案",
        "Active Rime input schema",
        true
    ),
    spec!(
        "ascii_mode",
        "英文状态",
        "ASCII mode",
        "general",
        "ascii,english,英文,英文模式",
        "bool",
        BOOL_OPTS,
        "以英文直通模式启动",
        "Start in ASCII pass-through mode",
        true
    ),
    spec!(
        "full_width",
        "全角字符",
        "Full width",
        "general",
        "fullwidth,全角,全角字符",
        "bool",
        BOOL_OPTS,
        "输出全角字符",
        "Emit full-width characters",
        true
    ),
    spec!(
        "simplified_chinese",
        "简体中文",
        "Simplified Chinese",
        "general",
        "simplified,简体,简体中文,繁体",
        "bool",
        BOOL_OPTS,
        "使用简体中文输出",
        "Use Simplified Chinese output",
        true
    ),
    spec!(
        "emoji_enabled",
        "符号输入包含表情",
        "Include emoji in symbol input",
        "general",
        "emoji,symbol,表情,符号,符号输入,表情符号",
        "bool",
        BOOL_OPTS,
        "符号输入面板中包含表情符号",
        "Include emoji in the symbol input panel",
        true
    ),
    spec!(
        "page_size",
        "每页候选数",
        "Candidates per page",
        "candidate",
        "page,page size,候选数,每页,翻页",
        "int",
        "3-6",
        "候选栏每页显示的候选数量（3-6）",
        "Number of candidates per page (3-6)",
        true
    ),
    spec!(
        "inline_preedit",
        "行内预编辑",
        "Inline preedit",
        "general",
        "preedit,inline,预编辑,行内,内嵌",
        "bool",
        BOOL_OPTS,
        "在输入位置内显示预编辑串",
        "Show preedit inline in the text field",
        true
    ),
    spec!(
        "show_code_in_bar",
        "候选栏显示编码",
        "Show code in candidate bar",
        "candidate",
        "code,编码,候选栏",
        "bool",
        BOOL_OPTS,
        "在候选栏显示输入编码",
        "Show input code in the candidate bar",
        true
    ),
    spec!(
        "keymap.voice_trigger",
        "语音触发键",
        "Voice trigger key",
        "keymap",
        "voice,语音,触发键,快捷键",
        "string",
        NO_OPTS,
        "可选的语音触发按键（如 Alt_R）",
        "Optional voice trigger key (e.g. Alt_R)",
        true
    ),
    spec!(
        "keymap.voice_trigger_mode",
        "语音触发模式",
        "Voice trigger mode",
        "keymap",
        "voice,语音,按住,切换,hold,toggle",
        "string",
        "hold,toggle",
        "语音键按住说话或切换状态",
        "Hold-to-talk or toggle mode for voice",
        true
    ),
    spec!(
        "keymap.previous_page",
        "上一页键",
        "Previous page keys",
        "keymap",
        "previous,page,上一页,翻页",
        "string_list",
        NO_OPTS,
        "候选栏上一页的按键组合",
        "Key bindings for previous candidate page",
        true
    ),
    spec!(
        "keymap.next_page",
        "下一页键",
        "Next page keys",
        "keymap",
        "next,page,下一页,翻页",
        "string_list",
        NO_OPTS,
        "候选栏下一页的按键组合",
        "Key bindings for next candidate page",
        true
    ),
    spec!(
        "keymap.select_candidate",
        "选择候选键",
        "Select candidate keys",
        "keymap",
        "select,选择,候选,数字键",
        "string_list",
        NO_OPTS,
        "选择候选词的按键组合",
        "Key bindings for selecting candidates",
        true
    ),
    spec!(
        "keymap.forget_candidate",
        "忘记候选键",
        "Forget candidate keys",
        "keymap",
        "forget,删除,忘记,候选",
        "string_list",
        NO_OPTS,
        "从用户词库遗忘候选的按键组合",
        "Key bindings for forgetting a candidate",
        true
    ),
    spec!(
        "keymap.toggle_sentence_editor",
        "句子编辑键",
        "Sentence editor keys",
        "keymap",
        "sentence,editor,造句,句子编辑",
        "string_list",
        NO_OPTS,
        "切换句子编辑模式的按键组合",
        "Key bindings toggling the sentence editor",
        true
    ),
    spec!(
        "keymap.passthrough",
        "直通键",
        "Passthrough keys",
        "keymap",
        "passthrough,直通,透传",
        "string_list",
        NO_OPTS,
        "直接交给应用的按键组合",
        "Key bindings passed straight to the app",
        true
    ),
    spec!(
        "punctuation.mode",
        "标点模式",
        "Punctuation mode",
        "punctuation",
        "punctuation,标点,符号,全角,半角",
        "string",
        "follow_scheme,full_width,ascii",
        "标点输出模式：跟随方案/全角/半角",
        "Punctuation mode: follow scheme, full width, or ASCII",
        true
    ),
    spec!(
        "punctuation.full_width_map",
        "全角标点映射",
        "Full width punctuation map",
        "punctuation",
        "punctuation,map,标点映射,全角",
        "string_map",
        NO_OPTS,
        "ASCII 标点到全角标点的映射表",
        "Mapping from ASCII punctuation to full-width forms",
        true
    ),
    spec!(
        "punctuation.disabled_schemas",
        "禁用标点的方案",
        "Schemas without punctuation",
        "punctuation",
        "punctuation,schema,标点,方案,禁用",
        "string_list",
        NO_OPTS,
        "不进行标点转换的输入方案列表",
        "Schemas excluded from punctuation conversion",
        true
    ),
    spec!(
        "candidate.page_size",
        "候选每页数量",
        "Candidate page size",
        "candidate",
        "page,page size,候选数,每页,翻页",
        "int",
        "3-6",
        "候选栏每页显示数量（与 page_size 同步）",
        "Candidates per page (mirrors page_size)",
        true
    ),
    spec!(
        "candidate.show_comment",
        "显示候选注释",
        "Show candidate comments",
        "candidate",
        "comment,注释,提示,拼音",
        "bool",
        BOOL_OPTS,
        "在候选词旁显示注释",
        "Show comments beside candidates",
        true
    ),
    spec!(
        "candidate.show_source_badge",
        "显示来源标记",
        "Show source badge",
        "candidate",
        "badge,source,来源,标记,词库",
        "bool",
        BOOL_OPTS,
        "在候选词旁显示来源标记",
        "Show source badges beside candidates",
        true
    ),
    spec!(
        "candidate.digits_select",
        "数字键选词",
        "Digit selection",
        "candidate",
        "digit,数字,选词,候选",
        "bool",
        BOOL_OPTS,
        "使用数字键选择候选",
        "Select candidates with digit keys",
        true
    ),
    spec!(
        "candidate.max_visible_rows",
        "候选最大行数",
        "Max visible rows",
        "candidate",
        "rows,行数,候选栏,布局",
        "int",
        NO_OPTS,
        "候选栏最多显示的行数",
        "Maximum number of candidate rows",
        true
    ),
    spec!(
        "appearance.theme",
        "主题",
        "Theme",
        "appearance",
        "theme,主题,皮肤,外观,配色",
        "string",
        NO_OPTS,
        "候选窗口主题",
        "Candidate window theme",
        true
    ),
    spec!(
        "appearance.dark_mode",
        "深色模式",
        "Dark mode",
        "appearance",
        "dark,mode,theme,深色,浅色,暗色,亮色,外观,模式",
        "bool",
        BOOL_OPTS,
        "控制中心使用深色界面；默认关闭（浅色模式）",
        "Use the dark control-center UI; off by default (light mode)",
        true
    ),
    spec!(
        "appearance.font_family",
        "字体",
        "Font family",
        "appearance",
        "font,字体,字族",
        "string",
        NO_OPTS,
        "界面字体族",
        "UI font family",
        true
    ),
    spec!(
        "appearance.font_size",
        "字号",
        "Font size",
        "appearance",
        "font,字号,大小",
        "float",
        NO_OPTS,
        "界面字号",
        "UI font size",
        true
    ),
    spec!(
        "appearance.candidate_font_size",
        "候选字号",
        "Candidate font size",
        "appearance",
        "candidate,font,候选字号,字体大小",
        "float",
        NO_OPTS,
        "候选词字号",
        "Candidate text size",
        true
    ),
    spec!(
        "appearance.layout",
        "候选布局",
        "Candidate layout",
        "appearance",
        "layout,布局,横向,纵向,候选",
        "string",
        "horizontal,vertical",
        "候选栏横向或纵向排列",
        "Horizontal or vertical candidate layout",
        true
    ),
    spec!(
        "appearance.opacity",
        "不透明度",
        "Opacity",
        "appearance",
        "opacity,透明,不透明度,透明度",
        "float",
        "0.0-1.0",
        "窗口整体不透明度",
        "Overall window opacity",
        true
    ),
    spec!(
        "appearance.corner_radius",
        "圆角半径",
        "Corner radius",
        "appearance",
        "corner,radius,圆角,圆角半径",
        "int",
        NO_OPTS,
        "窗口圆角半径（像素）",
        "Window corner radius in pixels",
        true
    ),
    spec!(
        "appearance.show_vertical_candidates",
        "纵向候选栏",
        "Vertical candidates",
        "appearance",
        "vertical,纵向,竖排,候选栏",
        "bool",
        BOOL_OPTS,
        "以纵向列表显示候选",
        "Show candidates in a vertical list",
        true
    ),
    spec!(
        "engine.rime_user_dir",
        "Rime 用户目录",
        "Rime user directory",
        "engine",
        "rime,user,用户目录,词库,路径",
        "string",
        NO_OPTS,
        "Rime 用户数据目录",
        "Rime user data directory",
        true
    ),
    spec!(
        "engine.rime_shared_dir",
        "Rime 共享目录",
        "Rime shared directory",
        "engine",
        "rime,shared,共享目录,方案,路径",
        "string",
        NO_OPTS,
        "Rime 共享数据目录",
        "Rime shared data directory",
        false
    ),
    spec!(
        "engine.rime_log_dir",
        "Rime 日志目录",
        "Rime log directory",
        "engine",
        "rime,log,日志目录",
        "string",
        NO_OPTS,
        "Rime 日志目录",
        "Rime log directory",
        false
    ),
    spec!(
        "engine.max_throughput_cps",
        "吞吐上限",
        "Max throughput",
        "engine",
        "throughput,吞吐,限速,性能",
        "int",
        NO_OPTS,
        "每秒最大处理键数，0 表示不限",
        "Max key events per second, 0 = unlimited",
        false
    ),
    spec!(
        "engine.max_candidates",
        "最大候选数",
        "Max candidates",
        "engine",
        "candidates,最大候选,候选上限",
        "int",
        NO_OPTS,
        "单次组字最多候选数",
        "Maximum candidates per composition",
        true
    ),
    spec!(
        "engine.max_sentence_length",
        "最长句子",
        "Max sentence length",
        "engine",
        "sentence,句子长度,长句",
        "int",
        NO_OPTS,
        "句子模式下最长长度",
        "Maximum sentence mode length",
        true
    ),
    spec!(
        "engine.sentence_rescore",
        "整句重排",
        "Sentence rescore",
        "engine",
        "sentence,rescore,整句,重排",
        "bool",
        BOOL_OPTS,
        "对整句候选重新打分排序",
        "Rescore whole-sentence candidates",
        true
    ),
    spec!(
        "engine.user_dict_predict",
        "用户词库预测",
        "User dictionary prediction",
        "engine",
        "predict,预测,联想,用户词库,词频",
        "bool",
        BOOL_OPTS,
        "基于用户词库进行预测",
        "Predict from the user dictionary",
        true
    ),
    spec!(
        "engine.learn_punctuation",
        "标点自学习",
        "Learn punctuation",
        "engine",
        "learn,punctuation,学习,标点",
        "bool",
        BOOL_OPTS,
        "自动学习标点使用习惯",
        "Learn punctuation usage automatically",
        true
    ),
    spec!(
        "engine.locale",
        "区域设置",
        "Locale",
        "engine",
        "locale,语言,区域,地区",
        "string",
        NO_OPTS,
        "引擎区域设置",
        "Engine locale",
        true
    ),
    spec!(
        "speech.enabled",
        "语音输入",
        "Speech input",
        "speech",
        "speech,voice,stt,语音,语音输入,听写",
        "bool",
        BOOL_OPTS,
        "启用语音识别输入",
        "Enable speech recognition input",
        true
    ),
    spec!(
        "speech.model_dir",
        "语音模型目录",
        "Speech model directory",
        "speech",
        "speech,model,语音模型,目录,路径",
        "string",
        NO_OPTS,
        "语音识别模型目录",
        "Speech recognition model directory",
        true
    ),
    spec!(
        "speech.language",
        "识别语言",
        "Recognition language",
        "speech",
        "speech,language,语音,语言,识别语言",
        "string",
        NO_OPTS,
        "语音识别语言代码",
        "Speech recognition language code",
        true
    ),
    spec!(
        "speech.sample_rate",
        "采样率",
        "Sample rate",
        "speech",
        "speech,sample,采样率,音频",
        "int",
        NO_OPTS,
        "音频采样率（Hz）",
        "Audio sample rate in Hz",
        false
    ),
    spec!(
        "speech.channels",
        "声道数",
        "Channels",
        "speech",
        "speech,channel,声道,音频",
        "int",
        NO_OPTS,
        "音频声道数",
        "Audio channel count",
        false
    ),
    spec!(
        "speech.max_seconds",
        "最长录音",
        "Max recording seconds",
        "speech",
        "speech,record,录音,时长,最长",
        "int",
        NO_OPTS,
        "单次语音输入最长秒数",
        "Maximum seconds per speech input",
        true
    ),
    spec!(
        "speech.vad",
        "静音检测",
        "Voice activity detection",
        "speech",
        "vad,语音,静音检测,断句",
        "bool",
        BOOL_OPTS,
        "启用语音活动检测",
        "Enable voice activity detection",
        true
    ),
    spec!(
        "speech.punctuation",
        "语音标点",
        "Speech punctuation",
        "speech",
        "speech,punctuation,语音,标点,自动标点",
        "bool",
        BOOL_OPTS,
        "自动为识别结果添加标点",
        "Add punctuation to recognition results",
        true
    ),
    spec!(
        "speech.partial_results",
        "流式识别结果",
        "Partial results",
        "speech",
        "speech,partial,流式,实时,识别结果",
        "bool",
        BOOL_OPTS,
        "返回实时的部分识别结果",
        "Emit partial recognition results",
        true
    ),
    spec!(
        "speech.trigger",
        "语音触发方式",
        "Speech trigger",
        "speech",
        "speech,trigger,语音,触发,按键",
        "string",
        "hold_to_talk,toggle",
        "语音输入触发方式",
        "How speech input is triggered",
        true
    ),
    spec!(
        "speech.engine",
        "语音引擎",
        "Speech engine",
        "speech",
        "speech,engine,语音,引擎,模型",
        "string",
        NO_OPTS,
        "语音识别引擎标识",
        "Speech recognition engine id",
        true
    ),
    spec!(
        "assistant.enabled",
        "AI 助手",
        "Assistant",
        "assistant",
        "assistant,ai,助手,智能",
        "bool",
        BOOL_OPTS,
        "启用 AI 助手功能",
        "Enable the AI assistant",
        true
    ),
    spec!(
        "assistant.provider",
        "助手提供方",
        "Assistant provider",
        "assistant",
        "assistant,provider,助手,提供方,接口",
        "string",
        NO_OPTS,
        "AI 助手接口类型",
        "AI assistant provider type",
        true
    ),
    spec!(
        "assistant.base_url",
        "助手接口地址",
        "Assistant base URL",
        "assistant",
        "assistant,url,地址,接口,端点",
        "string",
        NO_OPTS,
        "AI 助手接口基础地址",
        "AI assistant API base URL",
        true
    ),
    spec!(
        "assistant.model",
        "助手模型",
        "Assistant model",
        "assistant",
        "assistant,model,模型,助手",
        "string",
        NO_OPTS,
        "AI 助手模型名称",
        "AI assistant model name",
        true
    ),
    spec!(
        "assistant.api_key_env",
        "密钥环境变量",
        "API key env var",
        "assistant",
        "assistant,key,密钥,环境变量,api",
        "string",
        NO_OPTS,
        "存放 API 密钥的环境变量名",
        "Environment variable holding the API key",
        true
    ),
    spec!(
        "assistant.timeout_ms",
        "助手超时",
        "Assistant timeout",
        "assistant",
        "assistant,timeout,超时,助手",
        "int",
        NO_OPTS,
        "AI 助手请求超时（毫秒）",
        "AI assistant request timeout in milliseconds",
        true
    ),
    spec!(
        "assistant.max_tokens",
        "最大输出长度",
        "Max tokens",
        "assistant",
        "assistant,tokens,长度,输出",
        "int",
        NO_OPTS,
        "AI 回复最大 token 数",
        "Maximum tokens in assistant replies",
        true
    ),
    spec!(
        "assistant.temperature_milli",
        "温度",
        "Temperature",
        "assistant",
        "assistant,temperature,温度,随机",
        "int",
        NO_OPTS,
        "采样温度（千分比）",
        "Sampling temperature in milli-units",
        true
    ),
    spec!(
        "assistant.reply_language",
        "回复语言",
        "Reply language",
        "assistant",
        "assistant,language,回复语言,语言",
        "string",
        NO_OPTS,
        "AI 助手回复语言",
        "Assistant reply language",
        true
    ),
    spec!(
        "assistant.rewrite_styles",
        "润色风格",
        "Rewrite styles",
        "assistant",
        "rewrite,style,润色,改写,风格",
        "string_list",
        NO_OPTS,
        "可用的文本润色风格",
        "Available text rewrite styles",
        true
    ),
    spec!(
        "assistant.translate_targets",
        "翻译目标语言",
        "Translation targets",
        "assistant",
        "translate,翻译,目标语言,语言",
        "string_list",
        NO_OPTS,
        "可选的翻译目标语言",
        "Available translation target languages",
        true
    ),
    spec!(
        "assistant.stream",
        "流式回复",
        "Stream replies",
        "assistant",
        "stream,流式,助手,回复",
        "bool",
        BOOL_OPTS,
        "流式显示 AI 回复",
        "Stream assistant replies",
        true
    ),
    spec!(
        "backup.dir",
        "备份目录",
        "Backup directory",
        "backup",
        "backup,dir,备份,目录,路径",
        "string",
        NO_OPTS,
        "配置与数据备份目录",
        "Directory for configuration and data backups",
        true
    ),
    spec!(
        "backup.include_rime_user",
        "备份 Rime 用户数据",
        "Include Rime user data",
        "backup",
        "backup,rime,备份,用户词库",
        "bool",
        BOOL_OPTS,
        "备份时包含 Rime 用户目录",
        "Include Rime user data in backups",
        true
    ),
    spec!(
        "backup.include_settings",
        "备份设置",
        "Include settings",
        "backup",
        "backup,settings,备份,设置,配置",
        "bool",
        BOOL_OPTS,
        "备份时包含配置设置",
        "Include settings in backups",
        true
    ),
    spec!(
        "backup.include_speech_config",
        "备份语音配置",
        "Include speech config",
        "backup",
        "backup,speech,备份,语音配置",
        "bool",
        BOOL_OPTS,
        "备份时包含语音配置",
        "Include speech configuration in backups",
        true
    ),
    spec!(
        "keys.set",
        "键位覆盖",
        "Keymap overrides",
        "keymap",
        "keys,keymap,patch,键位,覆盖,按键",
        "keymap_patch",
        NO_OPTS,
        "在 keymap 之上应用的键位覆盖补丁",
        "Keymap override patch applied on top of keymap",
        false
    ),
    spec!(
        "keys.clear",
        "清除键位",
        "Cleared keymap entries",
        "keymap",
        "keys,keymap,clear,键位,清除,重置",
        "string_list",
        NO_OPTS,
        "要清除回默认的键位名",
        "Keymap entries reset to defaults",
        false
    ),
];

static META: OnceLock<Vec<SettingMeta>> = OnceLock::new();

fn meta_list() -> &'static Vec<SettingMeta> {
    META.get_or_init(|| {
        let defaults = serde_json::to_value(Config::default()).expect("Config serializes");
        SPECS
            .iter()
            .map(|s| {
                let default_json = json_path(&defaults, s.path).cloned().unwrap_or(Value::Null);
                SettingMeta {
                    path: s.path.into(),
                    label_zh: s.label_zh.into(),
                    label_en: s.label_en.into(),
                    group: s.group.into(),
                    keywords: split_csv(s.keywords),
                    kind: s.kind.into(),
                    options: split_csv(s.options),
                    default_json: default_json.clone(),
                    value_json: default_json,
                    description_zh: s.desc_zh.into(),
                    description_en: s.desc_en.into(),
                    ui: s.ui,
                }
            })
            .collect()
    })
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .filter(|x| !x.is_empty())
        .map(|x| x.to_string())
        .collect()
}

pub fn json_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = value;
    for seg in path.split('.') {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

pub fn metadata() -> &'static [SettingMeta] {
    meta_list()
}

pub fn metadata_for(path: &str) -> Option<&'static SettingMeta> {
    meta_list().iter().find(|m| m.path == path)
}

pub fn is_leaf(path: &str) -> bool {
    metadata_for(path).is_some()
}

pub fn is_container(path: &str) -> bool {
    if path.is_empty() || is_leaf(path) {
        return false;
    }
    let prefix = format!("{path}.");
    meta_list().iter().any(|m| m.path.starts_with(&prefix))
}

impl SettingsCatalog {
    pub fn new() -> Self {
        Self {
            entries: meta_list().clone(),
        }
    }

    pub fn from_config(config: &Config) -> Self {
        let root = serde_json::to_value(config).unwrap_or(Value::Null);
        let mut cat = Self::new();
        for e in &mut cat.entries {
            e.value_json = json_path(&root, &e.path).cloned().unwrap_or(Value::Null);
        }
        cat
    }

    pub fn entries(&self) -> &[SettingMeta] {
        &self.entries
    }

    pub fn get(&self, path: &str) -> Option<&SettingMeta> {
        self.entries.iter().find(|e| e.path == path)
    }

    pub fn paths(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.path.as_str()).collect()
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(i32, &SettingMeta)> = Vec::new();
        for entry in &self.entries {
            let mut total = 0i32;
            let mut all = true;
            for tok in &tokens {
                let score = token_score(entry, tok);
                if score == 0 {
                    all = false;
                    break;
                }
                total += score;
            }
            if !all {
                continue;
            }
            let zh = entry.label_zh.to_lowercase();
            let en = entry.label_en.to_lowercase();
            if zh == q || en == q {
                total += 80;
            }
            let full = total;
            scored.push((full, entry));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        scored
            .into_iter()
            .map(|(_, e)| SearchHit {
                path: e.path.clone(),
                label_zh: e.label_zh.clone(),
                label_en: e.label_en.clone(),
                group: e.group.clone(),
                value_json: e.value_json.clone(),
                keywords: e.keywords.clone(),
            })
            .collect()
    }
}

fn token_score(e: &SettingMeta, tok: &str) -> i32 {
    let zh = e.label_zh.to_lowercase();
    let en = e.label_en.to_lowercase();
    if zh.contains(tok) || en.contains(tok) {
        return 100;
    }
    if e.keywords.iter().any(|k| k.to_lowercase().contains(tok)) {
        return 60;
    }
    if e.path.to_lowercase().contains(tok) {
        return 30;
    }
    if e.group.to_lowercase().contains(tok) {
        return 10;
    }
    if e.description_zh.to_lowercase().contains(tok)
        || e.description_en.to_lowercase().contains(tok)
    {
        return 5;
    }
    0
}
