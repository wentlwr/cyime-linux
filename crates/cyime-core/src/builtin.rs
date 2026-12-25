use crate::backend::{Backend, BackendOptions, BackendReply};
use cyime_protocol::{
    atomic_write, schema_allows_sentence_rescore, Candidate, CandidateSource, KeyCode, KeyEvent,
    NamedKey, SchemaInfo, SchemaKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::OnceLock;

const PINYIN_TSV: &str = include_str!("../resources/pinyin_dict.tsv");
const WUBI_TSV: &str = include_str!("../resources/wubi86_dict.tsv");
const ENGLISH_WORDS_TXT: &str = include_str!("../resources/english_words.txt");
const ENGLISH_SUGGESTION_LIMIT: usize = 20;
const ENGLISH_SUGGESTION_MIN_LEN: usize = 2;

fn english_words() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut seen = HashSet::new();
        ENGLISH_WORDS_TXT
            .lines()
            .map(str::trim)
            .filter(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()))
            .filter(|w| seen.insert(*w))
            .collect()
    })
}

const SYLLABLES: &[&str] = &[
    "de", "shi", "yi", "ji", "wo", "ta", "you", "zai", "zhi", "ren", "li", "zhe", "ge", "zi",
    "zhei", "qi", "xiang", "wei", "di", "da", "dao", "lai", "jiu", "zhong", "shang", "qing",
    "shen", "jian", "ye", "xiao", "ma", "huo", "guo", "na", "hui", "shuo", "mei", "jing", "xi",
    "he", "er", "wu", "sheng", "dan", "yao", "yu", "hai", "fang", "jin", "xia", "en", "si", "shou",
    "hou", "qu", "eng", "jie", "hao", "ba", "yan", "xing", "fu", "kan", "jia", "zuo", "hua", "dui",
    "ran", "tian", "yuan", "dei", "bu", "zhang", "xie", "chang", "cheng", "xian", "fa", "qian",
    "bei", "zhu", "zheng", "ming", "a", "lian", "jiao", "gong", "bian", "an", "liang", "chu",
    "dian", "yin", "ru", "ci", "wen", "xin", "wang", "dong", "tou", "shu", "bi", "zhen", "tong",
    "gan", "duo", "ying", "hu", "wan", "mian", "fan", "ju", "hen", "ke", "guan", "yang", "jiang",
    "kai", "ban", "xue", "yong", "jue", "bao", "cai", "le", "feng", "ting", "ling", "fen", "bai",
    "lao", "suo", "dang", "dai", "fei", "nan", "xu", "bing", "gao", "nian", "gu", "o", "mo", "la",
    "shan", "zhao", "mu", "liu", "ding", "shai", "zui", "tai", "cong", "shui", "lu", "ti", "que",
    "chi", "quan", "nv", "san", "ya", "zhan", "zou", "rang", "sui", "ben", "gei", "hang", "du",
    "tu", "deng", "huan", "yue", "shao", "man", "guang", "su", "ai", "kou", "zen", "han", "kong",
    "luo", "chen", "qiang", "gen", "chuan", "zu", "yun", "kuai", "qin", "gai", "wai", "tiao",
    "lin", "lei", "tan", "ping", "mi", "huang", "gui", "zao", "qie", "se", "ni", "e", "bie",
    "zhou", "chao", "duan", "cha", "hong", "zong", "gang", "qiu", "long", "ri", "xiu", "zhuan",
    "geng", "bo", "ku", "zhuang", "sha", "biao", "che", "meng", "chong", "pai", "tao", "dou",
    "xiong", "she", "hei", "xuan", "song", "ze", "po", "gou", "pa", "rong", "pi", "nei", "men",
    "diao", "pian", "bang", "suan", "mao", "tuo", "mang", "te", "tui", "kuang", "hun", "leng",
    "xun", "wa", "pao", "qiao", "jun", "mai", "lan", "guai", "shuang", "lun", "nao", "lv", "min",
    "can", "chan", "ruo", "lang", "shei", "chuang", "ceng", "cao", "pu", "cuo", "chou", "lou",
    "pin", "pang", "cun", "pei", "ha", "chun", "dun", "nu", "liao", "nai", "zhuo", "zhun", "pan",
    "piao", "nong", "tang", "peng", "re", "luan", "tie", "miao", "tuan", "lie", "shun", "zan",
    "heng", "cang", "ce", "zha", "juan", "mou", "niang", "kao", "zhui", "ning", "qun", "sun",
    "niu", "ken", "ao", "kang", "reng", "gua", "rou", "sai", "nin", "ka", "huai", "cui", "kui",
    "shuai", "fo", "ou", "die", "fou", "chui", "lve", "teng", "kun", "rao", "sao", "cu", "rui",
    "kuo", "sang", "mie", "zun", "kuan", "bin", "gun", "nuo", "zhai", "zeng", "ruan", "sa", "sou",
    "sen", "niao", "kua", "zang", "qiong", "chai", "diu", "ne", "ca", "za", "nie", "pen", "tun",
    "beng", "shua", "zei", "zhua", "nuan", "ga", "zuan", "jiong", "run", "ang", "cou", "weng",
    "keng", "cuan", "pie", "seng", "nang", "nen", "neng", "yo", "chuai", "zhuai", "chuo", "nve",
    "miu", "shuan", "cen", "pou", "qia", "tei", "me", "lo", "cei", "dia", "ei", "nou", "kei",
    "lia", "den", "chua", "biang", "fiao", "rua",
];

fn syllables_by_len() -> &'static Vec<&'static str> {
    static SORTED: OnceLock<Vec<&'static str>> = OnceLock::new();
    SORTED.get_or_init(|| {
        let mut list = SYLLABLES.to_vec();
        list.sort_by(|a, b| b.len().cmp(&a.len()));
        list
    })
}

pub(crate) fn segment_pinyin(input: &str) -> Option<Vec<String>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < input.len() {
        let rest = &input[pos..];
        let matched = syllables_by_len()
            .iter()
            .find(|syl| rest.starts_with(**syl));
        let Some(syl) = matched else {
            return None;
        };
        out.push((*syl).to_string());
        pos += syl.len();
    }
    Some(out)
}

fn segment_pinyin_prefix(input: &str) -> (Vec<String>, String) {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let sorted = syllables_by_len();
    while pos < input.len() {
        let rest = &input[pos..];
        let Some(syl) = sorted.iter().find(|syl| rest.starts_with(**syl)) else {
            break;
        };
        out.push((*syl).to_string());
        pos += syl.len();
    }
    (out, input[pos..].to_string())
}

// ── Double pinyin schemes ─────────────────────────────────────────────��─────────

static FLYPY_INITIALS: &[(&str, char)] = &[("zh", 'v'), ("ch", 'i'), ("sh", 'u')];
static FLYPY_FINALS: &[(&str, char)] = &[
    ("a", 'a'),
    ("o", 'o'),
    ("e", 'e'),
    ("i", 'i'),
    ("u", 'u'),
    ("v", 'v'),
    ("ai", 'd'),
    ("ei", 'w'),
    ("ui", 'v'),
    ("ao", 'c'),
    ("ou", 'z'),
    ("iu", 'q'),
    ("ie", 'p'),
    ("ue", 't'),
    ("ve", 't'),
    ("an", 'j'),
    ("en", 'f'),
    ("in", 'b'),
    ("un", 'y'),
    ("ang", 'h'),
    ("eng", 'g'),
    ("ing", 'k'),
    ("ong", 's'),
    ("ia", 'x'),
    ("ua", 'x'),
    ("uo", 'o'),
    ("iao", 'n'),
    ("ian", 'm'),
    ("uan", 'r'),
    ("iang", 'l'),
    ("uang", 'l'),
    ("iong", 's'),
    ("uai", 'k'),
];
static FLYPY_ZERO: &[(&str, &str)] = &[
    ("a", "aa"),
    ("o", "oo"),
    ("e", "ee"),
    ("ai", "ai"),
    ("ei", "ei"),
    ("ao", "ao"),
    ("ou", "ou"),
    ("an", "an"),
    ("en", "en"),
    ("ang", "ah"),
    ("eng", "eg"),
    ("er", "er"),
];

static ZIRANMA_INITIALS: &[(&str, char)] = &[("zh", 'v'), ("ch", 'i'), ("sh", 'u')];
static ZIRANMA_FINALS: &[(&str, char)] = &[
    ("a", 'a'),
    ("o", 'o'),
    ("e", 'e'),
    ("i", 'i'),
    ("u", 'u'),
    ("v", 'v'),
    ("ai", 'l'),
    ("ei", 'z'),
    ("ui", 'v'),
    ("ao", 'k'),
    ("ou", 'b'),
    ("iu", 'q'),
    ("ie", 'x'),
    ("ue", 't'),
    ("ve", 't'),
    ("an", 'j'),
    ("en", 'f'),
    ("in", 'n'),
    ("un", 'p'),
    ("ang", 'h'),
    ("eng", 'g'),
    ("ing", 'y'),
    ("ong", 's'),
    ("ia", 'w'),
    ("ua", 'w'),
    ("uo", 'o'),
    ("iao", 'c'),
    ("ian", 'm'),
    ("uan", 'r'),
    ("iang", 'd'),
    ("uang", 'd'),
    ("iong", 's'),
    ("uai", 'y'),
];
static ZIRANMA_ZERO: &[(&str, &str)] = &[
    ("a", "aa"),
    ("o", "oo"),
    ("e", "ee"),
    ("ai", "ai"),
    ("ei", "ei"),
    ("ao", "ao"),
    ("ou", "ou"),
    ("an", "an"),
    ("en", "en"),
    ("ang", "ah"),
    ("eng", "eg"),
    ("er", "er"),
];

static ABC_INITIALS: &[(&str, char)] = &[("zh", 'a'), ("ch", 'e'), ("sh", 'v')];
static ABC_FINALS: &[(&str, char)] = &[
    ("a", 'a'),
    ("o", 'o'),
    ("e", 'e'),
    ("i", 'i'),
    ("u", 'u'),
    ("v", 'v'),
    ("ai", 'l'),
    ("ei", 'q'),
    ("ui", 'm'),
    ("ao", 'k'),
    ("ou", 'b'),
    ("iu", 'r'),
    ("ie", 'x'),
    ("ue", 'm'),
    ("ve", 'm'),
    ("an", 'j'),
    ("en", 'f'),
    ("in", 'c'),
    ("un", 'n'),
    ("ang", 'h'),
    ("eng", 'g'),
    ("ing", 'y'),
    ("ong", 's'),
    ("ia", 'd'),
    ("ua", 'd'),
    ("uo", 'o'),
    ("iao", 'z'),
    ("ian", 'w'),
    ("uan", 'p'),
    ("iang", 't'),
    ("uang", 't'),
    ("iong", 's'),
    ("uai", 'c'),
];
static ABC_ZERO: &[(&str, &str)] = &[
    ("a", "oa"),
    ("o", "oo"),
    ("e", "oe"),
    ("ai", "ol"),
    ("ei", "oq"),
    ("ao", "ok"),
    ("ou", "ob"),
    ("an", "oj"),
    ("en", "of"),
    ("ang", "oh"),
    ("eng", "og"),
    ("er", "or"),
];

static MS_INITIALS: &[(&str, char)] = &[("zh", 'v'), ("ch", 'i'), ("sh", 'u')];
static MS_FINALS: &[(&str, char)] = &[
    ("a", 'a'),
    ("o", 'o'),
    ("e", 'e'),
    ("i", 'i'),
    ("u", 'u'),
    ("v", 'y'),
    ("ai", 'l'),
    ("ei", 'z'),
    ("ui", 'v'),
    ("ao", 'k'),
    ("ou", 'b'),
    ("iu", 'q'),
    ("ie", 'x'),
    ("ue", 't'),
    ("ve", 't'),
    ("an", 'j'),
    ("en", 'f'),
    ("in", 'n'),
    ("un", 'p'),
    ("ang", 'h'),
    ("eng", 'g'),
    ("ing", ';'),
    ("ong", 's'),
    ("ia", 'w'),
    ("ua", 'w'),
    ("uo", 'o'),
    ("iao", 'c'),
    ("ian", 'm'),
    ("uan", 'r'),
    ("iang", 'd'),
    ("uang", 'd'),
    ("iong", 's'),
    ("uai", 'y'),
];
static MS_ZERO: &[(&str, &str)] = &[
    ("a", "oa"),
    ("o", "oo"),
    ("e", "oe"),
    ("ai", "ol"),
    ("ei", "oz"),
    ("ao", "ok"),
    ("ou", "ob"),
    ("an", "oj"),
    ("en", "of"),
    ("ang", "oh"),
    ("eng", "og"),
    ("er", "or"),
];

static ZIGUANG_INITIALS: &[(&str, char)] = &[("zh", 'u'), ("ch", 'a'), ("sh", 'i')];
static ZIGUANG_FINALS: &[(&str, char)] = &[
    ("a", 'a'),
    ("o", 'o'),
    ("e", 'e'),
    ("i", 'i'),
    ("u", 'u'),
    ("v", 'v'),
    ("ai", 'p'),
    ("ei", 'k'),
    ("ui", 'n'),
    ("ao", 'q'),
    ("ou", 'z'),
    ("iu", 'j'),
    ("ie", 'd'),
    ("ue", 'n'),
    ("ve", 'n'),
    ("an", 'r'),
    ("en", 'w'),
    ("in", 'y'),
    ("un", 'm'),
    ("ang", 's'),
    ("eng", 't'),
    ("ing", ';'),
    ("ong", 'h'),
    ("ia", 'x'),
    ("ua", 'x'),
    ("uo", 'o'),
    ("iao", 'b'),
    ("ian", 'f'),
    ("uan", 'l'),
    ("iang", 'g'),
    ("uang", 'g'),
    ("iong", 'h'),
    ("uai", 'y'),
    ("er", 'j'),
];
static ZIGUANG_ZERO: &[(&str, &str)] = &[
    ("a", "oa"),
    ("o", "oo"),
    ("e", "oe"),
    ("ai", "op"),
    ("ei", "ok"),
    ("ao", "oq"),
    ("ou", "oz"),
    ("an", "or"),
    ("en", "ow"),
    ("ang", "os"),
    ("eng", "ot"),
    ("er", "oj"),
];

#[derive(Debug)]
pub(crate) struct Scheme {
    pub id: &'static str,
    pub name: &'static str,
    initials: &'static [(&'static str, char)],
    finals: &'static [(&'static str, char)],
    zero: &'static [(&'static str, &'static str)],
    decode: HashMap<String, String>,
    uses_semicolon: bool,
}

fn is_plain_initial(c: char) -> bool {
    "bpmfdtnlgkhjqxrzcsyw".contains(c)
}

impl Scheme {
    fn new(
        id: &'static str,
        name: &'static str,
        initials: &'static [(&'static str, char)],
        finals: &'static [(&'static str, char)],
        zero: &'static [(&'static str, &'static str)],
    ) -> Self {
        let uses_semicolon = finals.iter().any(|(_, c)| *c == ';');
        let mut scheme = Scheme {
            id,
            name,
            initials,
            finals,
            zero,
            decode: HashMap::new(),
            uses_semicolon,
        };
        for syl in SYLLABLES {
            if let Some(code) = scheme.code(syl) {
                scheme
                    .decode
                    .entry(code)
                    .or_insert_with(|| (*syl).to_string());
            }
        }
        scheme
    }

    fn code(&self, syl: &str) -> Option<String> {
        if let Some((_, zero)) = self.zero.iter().find(|(s, _)| *s == syl) {
            return Some((*zero).to_string());
        }
        let (initial, rest) =
            if let Some(sp) = ["zh", "ch", "sh"].iter().find(|sp| syl.starts_with(**sp)) {
                (*sp, &syl[sp.len()..])
            } else {
                let first = syl.chars().next()?;
                if !is_plain_initial(first) {
                    return None;
                }
                let len = first.len_utf8();
                (&syl[..len], &syl[len..])
            };
        let final_key = self
            .finals
            .iter()
            .find(|(f, _)| *f == rest)
            .map(|(_, c)| *c)?;
        let first_key = if initial.len() == 2 {
            self.initials
                .iter()
                .find(|(i, _)| *i == initial)
                .map(|(_, c)| *c)?
        } else {
            initial.chars().next()?
        };
        Some(format!("{first_key}{final_key}"))
    }
}

fn schemes() -> &'static Vec<Scheme> {
    static SCHEMES: OnceLock<Vec<Scheme>> = OnceLock::new();
    SCHEMES.get_or_init(|| {
        vec![
            Scheme::new(
                "double_pinyin_flypy",
                "小鹤双拼",
                FLYPY_INITIALS,
                FLYPY_FINALS,
                FLYPY_ZERO,
            ),
            Scheme::new(
                "double_pinyin_ziranma",
                "自然码",
                ZIRANMA_INITIALS,
                ZIRANMA_FINALS,
                ZIRANMA_ZERO,
            ),
            Scheme::new(
                "double_pinyin_microsoft",
                "微软双拼",
                MS_INITIALS,
                MS_FINALS,
                MS_ZERO,
            ),
            Scheme::new(
                "double_pinyin_ziguang",
                "紫光双拼",
                ZIGUANG_INITIALS,
                ZIGUANG_FINALS,
                ZIGUANG_ZERO,
            ),
            Scheme::new(
                "double_pinyin_abc",
                "智能ABC双拼",
                ABC_INITIALS,
                ABC_FINALS,
                ABC_ZERO,
            ),
        ]
    })
}

fn find_scheme(id: &str) -> Option<&'static Scheme> {
    schemes().iter().find(|s| s.id == id)
}

fn double_schema(id: &str) -> Option<(SchemaKind, String, Option<&'static Scheme>)> {
    let scheme = find_scheme(id)?;
    Some((
        SchemaKind::DoublePinyin,
        scheme.name.to_string(),
        Some(scheme),
    ))
}

fn resolve_schema(schema_id: &str) -> Option<(SchemaKind, String, Option<&'static Scheme>)> {
    match cyime_protocol::canonical_schema(schema_id)? {
        "rime_ice" => Some((SchemaKind::FullPinyin, "朙月拼音".to_string(), None)),
        "double_pinyin" => double_schema("double_pinyin_ziranma"),
        "double_pinyin_ms" => double_schema("double_pinyin_microsoft"),
        "double_pinyin_flypy" => double_schema("double_pinyin_flypy"),
        "double_pinyin_ziguang" => double_schema("double_pinyin_ziguang"),
        "double_pinyin_abc" => double_schema("double_pinyin_abc"),
        "wubi86" => Some((SchemaKind::Wubi, "五笔86".to_string(), None)),
        _ => None,
    }
}

pub fn builtin_schemas() -> Vec<SchemaInfo> {
    let entries: &[(&str, &str, SchemaKind, Option<&str>, &str)] = &[
        (
            "rime_ice",
            "朙月拼音",
            SchemaKind::FullPinyin,
            None,
            "全拼 · 内置 rime_ice 词库与整句候选",
        ),
        (
            "double_pinyin_flypy",
            "小鹤双拼",
            SchemaKind::DoublePinyin,
            Some("flypy"),
            "双拼 · 小鹤键位，转全拼查词",
        ),
        (
            "double_pinyin",
            "自然码",
            SchemaKind::DoublePinyin,
            Some("ziranma"),
            "双拼 · 自然码键位，转全拼查词",
        ),
        (
            "double_pinyin_ms",
            "微软双拼",
            SchemaKind::DoublePinyin,
            Some("microsoft"),
            "双拼 · 微软键位（ing 在分号键）",
        ),
        (
            "double_pinyin_ziguang",
            "紫光双拼",
            SchemaKind::DoublePinyin,
            Some("ziguang"),
            "双拼 · 紫光键位（ing 在分号键）",
        ),
        (
            "double_pinyin_abc",
            "智能ABC双拼",
            SchemaKind::DoublePinyin,
            Some("abc"),
            "双拼 · 智能ABC键位",
        ),
        (
            "wubi86",
            "五笔86",
            SchemaKind::Wubi,
            None,
            "形码 · 五笔86 基础词库",
        ),
    ];
    entries
        .iter()
        .map(|(id, name, kind, scheme, desc)| SchemaInfo {
            id: (*id).to_string(),
            name: (*name).to_string(),
            kind: *kind,
            enabled: true,
            builtin: true,
            sentence_rescore: schema_allows_sentence_rescore(id, *kind),
            double_pinyin: scheme.map(ToString::to_string),
            description: (*desc).to_string(),
        })
        .collect()
}

fn decode_double_prefix(scheme: &Scheme, raw: &str) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i + 1 < chars.len() {
        let key: String = [chars[i], chars[i + 1]].iter().collect();
        let syl = scheme.decode.get(&key)?;
        out.push_str(syl);
        i += 2;
    }
    if i < chars.len() {
        out.push(chars[i]);
    }
    Some(out)
}

#[derive(Clone, Debug)]
struct TypedSyllable {
    text: String,
    tone: Option<u8>,
}

#[derive(Clone, Debug)]
struct ToneInput {
    syllables: Vec<TypedSyllable>,
    partial: Option<String>,
    query: String,
    has_tone: bool,
    ends_with_tone: bool,
    complete: bool,
}

fn tone_digit(tone: u8) -> char {
    match tone {
        1 => '7',
        2 => '8',
        3 => '9',
        4 => '0',
        _ => '5',
    }
}

fn tone_digit_of(c: char) -> Option<u8> {
    match c {
        '7' => Some(1),
        '8' => Some(2),
        '9' => Some(3),
        '0' => Some(4),
        _ => None,
    }
}

fn tone_query(syllables: &[TypedSyllable], partial: &Option<String>) -> String {
    let mut q = String::new();
    for s in syllables {
        q.push_str(&s.text);
    }
    if let Some(p) = partial {
        q.push_str(p);
    }
    q
}

fn tone_marked_vowel(c: char, tone: u8) -> Option<char> {
    let marks: [[char; 4]; 6] = [
        ['ā', 'á', 'ǎ', 'à'],
        ['ē', 'é', 'ě', 'è'],
        ['ī', 'í', 'ǐ', 'ì'],
        ['ō', 'ó', 'ǒ', 'ò'],
        ['ū', 'ú', 'ǔ', 'ù'],
        ['ǖ', 'ǘ', 'ǚ', 'ǜ'],
    ];
    let row = match c {
        'a' => 0,
        'e' => 1,
        'i' => 2,
        'o' => 3,
        'u' => 4,
        'v' | 'ü' => 5,
        _ => return None,
    };
    if (1..=4).contains(&tone) {
        Some(marks[row][(tone - 1) as usize])
    } else {
        None
    }
}

fn tone_mark_syllable(text: &str, tone: Option<u8>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let target = if let Some(i) = chars.iter().position(|c| *c == 'a') {
        Some(i)
    } else if let Some(i) = chars.iter().position(|c| *c == 'e') {
        Some(i)
    } else if let Some(i) = chars.windows(2).position(|w| w[0] == 'o' && w[1] == 'u') {
        Some(i)
    } else {
        chars
            .iter()
            .rposition(|c| matches!(c, 'i' | 'o' | 'u' | 'v' | 'ü'))
    };
    let mut out = String::with_capacity(text.len() + 2);
    for (i, ch) in chars.iter().enumerate() {
        if Some(i) == target {
            if let Some(marked) = tone.and_then(|t| tone_marked_vowel(*ch, t)) {
                out.push(marked);
                continue;
            }
        }
        if *ch == 'v' {
            out.push('ü');
        } else {
            out.push(*ch);
        }
    }
    out
}

fn tone_preedit_text(parsed: &ToneInput) -> String {
    let mut parts: Vec<String> = parsed
        .syllables
        .iter()
        .map(|s| tone_mark_syllable(&s.text, s.tone))
        .collect();
    if let Some(p) = &parsed.partial {
        parts.push(p.replace('v', "ü"));
    }
    parts.join(" ")
}

fn parse_full_tone_input(input: &str) -> Option<ToneInput> {
    let mut syllables: Vec<TypedSyllable> = Vec::new();
    let mut buffer = String::new();
    let mut has_tone = false;
    let mut last_was_tone = false;
    for c in input.chars() {
        if let Some(t) = tone_digit_of(c) {
            has_tone = true;
            if !buffer.is_empty() {
                let mut parts = segment_pinyin(&buffer)?;
                let last = parts.pop()?;
                for p in parts {
                    syllables.push(TypedSyllable {
                        text: p,
                        tone: None,
                    });
                }
                syllables.push(TypedSyllable {
                    text: last,
                    tone: Some(t),
                });
                buffer.clear();
            } else if let Some(last) = syllables.last_mut() {
                last.tone = Some(t);
            } else {
                return None;
            }
            last_was_tone = true;
        } else {
            buffer.push(c);
            last_was_tone = false;
        }
    }
    let mut partial = None;
    if !buffer.is_empty() {
        let (mut complete, rem) = segment_pinyin_prefix(&buffer);
        for p in complete.drain(..) {
            syllables.push(TypedSyllable {
                text: p,
                tone: None,
            });
        }
        if !rem.is_empty() {
            partial = Some(rem);
        }
    }
    if syllables.is_empty() && partial.is_none() {
        return None;
    }
    let ends_with_tone = has_tone && last_was_tone;
    let query = tone_query(&syllables, &partial);
    let complete = partial.is_none();
    Some(ToneInput {
        syllables,
        partial,
        query,
        has_tone,
        ends_with_tone,
        complete,
    })
}

fn decode_partial_double(scheme: &Scheme, key: char) -> String {
    for (initial, code) in scheme.initials {
        if *code == key {
            return (*initial).to_string();
        }
    }
    key.to_string()
}

fn parse_double_tone_input(scheme: &Scheme, input: &str) -> Option<ToneInput> {
    let mut syllables: Vec<TypedSyllable> = Vec::new();
    let mut buffer: Vec<char> = Vec::new();
    let mut has_tone = false;
    let mut last_was_tone = false;
    for c in input.chars() {
        if c == ';' && !scheme.uses_semicolon {
            return None;
        }
        if let Some(t) = tone_digit_of(c) {
            has_tone = true;
            if !buffer.is_empty() {
                if buffer.len() % 2 != 0 {
                    return None;
                }
                let mut decoded = Vec::new();
                let mut i = 0;
                while i < buffer.len() {
                    let key: String = [buffer[i], buffer[i + 1]].iter().collect();
                    let syl = scheme.decode.get(&key)?;
                    decoded.push(syl.clone());
                    i += 2;
                }
                let last = decoded.pop()?;
                for p in decoded {
                    syllables.push(TypedSyllable {
                        text: p,
                        tone: None,
                    });
                }
                syllables.push(TypedSyllable {
                    text: last,
                    tone: Some(t),
                });
                buffer.clear();
            } else if let Some(last) = syllables.last_mut() {
                last.tone = Some(t);
            } else {
                return None;
            }
            last_was_tone = true;
        } else {
            buffer.push(c);
            last_was_tone = false;
        }
    }
    let pairs = buffer.len() / 2;
    for i in 0..pairs {
        let key: String = [buffer[i * 2], buffer[i * 2 + 1]].iter().collect();
        let syl = scheme.decode.get(&key)?;
        syllables.push(TypedSyllable {
            text: syl.clone(),
            tone: None,
        });
    }
    let partial = if buffer.len() % 2 == 1 {
        Some(decode_partial_double(scheme, buffer[buffer.len() - 1]))
    } else {
        None
    };
    if syllables.is_empty() && partial.is_none() {
        return None;
    }
    let ends_with_tone = has_tone && last_was_tone;
    let query = tone_query(&syllables, &partial);
    let complete = partial.is_none();
    Some(ToneInput {
        syllables,
        partial,
        query,
        has_tone,
        ends_with_tone,
        complete,
    })
}

// ── Dictionaries ───────────────────────────────────────────────────────────────

struct PinyinEntry {
    word: &'static str,
    concat: &'static str,
    spaced: &'static str,
    weight: u64,
    tones: u64,
    syllables: u8,
}

impl PinyinEntry {
    fn syllable_count(&self) -> usize {
        self.syllables as usize
    }

    fn tone_at(&self, i: usize) -> u8 {
        if i >= self.syllable_count() || i >= 21 {
            0
        } else {
            ((self.tones >> (3 * i)) & 0b111) as u8
        }
    }

    fn matches_typed(&self, typed: &ToneInput) -> bool {
        let m = typed.syllables.len();
        let count = self.syllable_count();
        if typed.partial.is_some() {
            if count != m + 1 {
                return false;
            }
        } else if m > count {
            return false;
        }
        let mut syls = self.spaced.split_whitespace();
        for (i, ts) in typed.syllables.iter().enumerate() {
            let Some(syl) = syls.next() else {
                return false;
            };
            if syl != ts.text.as_str() {
                return false;
            }
            if let Some(t) = ts.tone {
                if self.tone_at(i) != t {
                    return false;
                }
            }
        }
        if let Some(p) = &typed.partial {
            let Some(next) = syls.next() else {
                return false;
            };
            if !next.starts_with(p.as_str()) {
                return false;
            }
        }
        true
    }
}

struct PinyinDict {
    entries: Vec<PinyinEntry>,
    by_code: Vec<u32>,
    by_first_syllable: HashMap<&'static str, Vec<u32>>,
}

impl PinyinDict {
    fn load() -> Self {
        struct RawEntry {
            word: &'static str,
            spaced: &'static str,
            concat_start: u32,
            concat_end: u32,
            weight: u64,
            tones: u64,
            syllables: u8,
        }
        let mut raw: Vec<RawEntry> = Vec::with_capacity(1_660_000);
        let mut concat_bytes: Vec<u8> = Vec::with_capacity(24 * 1024 * 1024);
        for line in PINYIN_TSV.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split('\t');
            let (Some(word), Some(pinyin), Some(weight), tone_col) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let word = word.trim();
            let spaced = pinyin.trim();
            let concat_start = concat_bytes.len() as u32;
            let mut syllables = 0usize;
            let mut in_syllable = false;
            let mut valid = true;
            for &b in spaced.as_bytes() {
                if b.is_ascii_lowercase() {
                    in_syllable = true;
                    concat_bytes.push(b);
                } else if b.is_ascii_whitespace() {
                    if in_syllable {
                        syllables += 1;
                        in_syllable = false;
                    }
                } else {
                    valid = false;
                    break;
                }
            }
            if in_syllable {
                syllables += 1;
            }
            if !valid || word.is_empty() || syllables == 0 || syllables > 32 {
                concat_bytes.truncate(concat_start as usize);
                continue;
            }
            let concat_end = concat_bytes.len() as u32;
            let weight = weight.trim().parse::<u64>().unwrap_or(0);
            let mut packed = 0u64;
            let mut tone_count = 0usize;
            let mut tones_ok = tone_col.is_some();
            if let Some(col) = tone_col {
                for (i, token) in col.split_whitespace().enumerate() {
                    if i >= 21 {
                        tones_ok = false;
                        break;
                    }
                    let token_bytes = token.as_bytes();
                    let parsed = if token_bytes.len() == 1 && token_bytes[0].is_ascii_digit() {
                        Some(token_bytes[0] - b'0')
                    } else {
                        token.parse::<u8>().ok()
                    };
                    match parsed {
                        Some(t) if t <= 7 => {
                            packed |= (t as u64) << (3 * i);
                            tone_count += 1;
                        }
                        _ => {
                            tones_ok = false;
                            break;
                        }
                    }
                }
            }
            if !tones_ok || tone_count != syllables {
                packed = 0;
            }
            raw.push(RawEntry {
                word,
                spaced,
                concat_start,
                concat_end,
                weight,
                tones: packed,
                syllables: syllables as u8,
            });
        }
        let arena: &'static str = Box::leak(
            String::from_utf8(concat_bytes)
                .expect("pinyin concat must be ascii")
                .into_boxed_str(),
        );
        let mut entries: Vec<PinyinEntry> = Vec::with_capacity(raw.len());
        for r in raw {
            entries.push(PinyinEntry {
                word: r.word,
                concat: &arena[r.concat_start as usize..r.concat_end as usize],
                spaced: r.spaced,
                weight: r.weight,
                tones: r.tones,
                syllables: r.syllables,
            });
        }
        let mut keyed: Vec<(u64, u32)> = Vec::with_capacity(entries.len());
        for (idx, e) in entries.iter().enumerate() {
            let mut key = [0u8; 8];
            let bytes = e.concat.as_bytes();
            let n = bytes.len().min(8);
            key[..n].copy_from_slice(&bytes[..n]);
            keyed.push((u64::from_be_bytes(key), idx as u32));
        }
        keyed.sort_unstable_by_key(|&(key, _)| key);
        let mut by_code: Vec<u32> = Vec::with_capacity(entries.len());
        let mut run_start = 0usize;
        while run_start < keyed.len() {
            let mut run_end = run_start + 1;
            let key = keyed[run_start].0;
            while run_end < keyed.len() && keyed[run_end].0 == key {
                run_end += 1;
            }
            if run_end - run_start > 1 {
                keyed[run_start..run_end].sort_unstable_by(|&(_, a), &(_, b)| {
                    entries[a as usize]
                        .concat
                        .cmp(entries[b as usize].concat)
                        .then_with(|| a.cmp(&b))
                });
            }
            by_code.extend(keyed[run_start..run_end].iter().map(|&(_, idx)| idx));
            run_start = run_end;
        }
        let mut by_first_syllable: HashMap<&'static str, Vec<u32>> = HashMap::new();
        for (idx, e) in entries.iter().enumerate() {
            if let Some(first) = e.spaced.split_whitespace().next() {
                by_first_syllable.entry(first).or_default().push(idx as u32);
            }
        }
        PinyinDict {
            entries,
            by_code,
            by_first_syllable,
        }
    }

    fn lower_bound_code(&self, code: &str) -> usize {
        let mut lo = 0usize;
        let mut hi = self.by_code.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.entries[self.by_code[mid] as usize].concat < code {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn upper_bound_code(&self, code: &str) -> usize {
        let mut lo = 0usize;
        let mut hi = self.by_code.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.entries[self.by_code[mid] as usize].concat <= code {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn exact_indices(&self, code: &str) -> &[u32] {
        if code.is_empty() {
            return &[];
        }
        let start = self.lower_bound_code(code);
        if start >= self.by_code.len() {
            return &[];
        }
        if self.entries[self.by_code[start] as usize].concat != code {
            return &[];
        }
        let end = self.upper_bound_code(code);
        &self.by_code[start..end]
    }

    fn prefix_indices(&self, prefix: &str, limit: usize) -> Vec<usize> {
        if prefix.is_empty() || limit == 0 {
            return Vec::new();
        }
        let start = self.lower_bound_code(prefix);
        // Entry order is weight-descending, so the smallest indices are the most frequent.
        let mut heap: BinaryHeap<usize> = BinaryHeap::with_capacity(limit.min(4096));
        let mut scanned = 0usize;
        for &idx in &self.by_code[start..] {
            if !self.entries[idx as usize].concat.starts_with(prefix) {
                break;
            }
            let idx = idx as usize;
            if heap.len() < limit {
                heap.push(idx);
            } else if let Some(&largest) = heap.peek() {
                if idx < largest {
                    heap.pop();
                    heap.push(idx);
                }
            }
            scanned += 1;
            if scanned > 50_000 {
                break;
            }
        }
        let mut hits = heap.into_vec();
        hits.sort_unstable();
        hits
    }

    fn sentence_paths(&self, query: &str, limit: usize) -> Vec<Vec<usize>> {
        const MAX_WORD_BYTES: usize = 24;
        const LN_TOTAL: f64 = 22.0;
        const BEAM: usize = 48;
        const WORDS_PER_CODE: usize = 4;
        let n = query.len();
        if n == 0 || limit == 0 {
            return Vec::new();
        }
        let mut dp: Vec<Vec<(f64, Vec<usize>)>> = vec![Vec::new(); n + 1];
        dp[0].push((0.0, Vec::new()));
        for pos in 0..n {
            let mut states = std::mem::take(&mut dp[pos]);
            if states.is_empty() {
                continue;
            }
            states.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            states.truncate(BEAM);
            let end_max = (pos + MAX_WORD_BYTES).min(n);
            let exact_lists: Vec<&[u32]> = ((pos + 1)..=end_max)
                .map(|end| self.exact_indices(&query[pos..end]))
                .collect();
            for (score, path) in states {
                for (offset, list) in exact_lists.iter().enumerate() {
                    let end = pos + 1 + offset;
                    for &idx in list.iter().take(WORDS_PER_CODE) {
                        let idx = idx as usize;
                        let weight = self.entries[idx].weight.max(1) as f64;
                        let mut new_path = path.clone();
                        new_path.push(idx);
                        dp[end].push((score + weight.ln() - LN_TOTAL, new_path));
                    }
                }
            }
            for end in (pos + 1)..=end_max {
                let bucket = &mut dp[end];
                if bucket.len() > BEAM * 4 {
                    bucket
                        .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                    bucket.truncate(BEAM);
                }
            }
        }
        let mut final_states = std::mem::take(&mut dp[n]);
        final_states.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, path) in final_states {
            let text: String = path.iter().map(|&i| self.entries[i].word).collect();
            if text.is_empty() || !seen.insert(text) {
                continue;
            }
            out.push(path);
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    fn sentence_paths_typed(&self, typed: &[TypedSyllable], limit: usize) -> Vec<Vec<usize>> {
        const LN_TOTAL: f64 = 22.0;
        const BEAM: usize = 48;
        const WORDS_PER_LEN: usize = 4;
        const MAX_WORD_LEN: usize = 24;
        let n = typed.len();
        if n < 2 || limit == 0 {
            return Vec::new();
        }
        let mut dp: Vec<Vec<(f64, Vec<usize>)>> = vec![Vec::new(); n + 1];
        dp[0].push((0.0, Vec::new()));
        for pos in 0..n {
            let mut states = std::mem::take(&mut dp[pos]);
            if states.is_empty() {
                continue;
            }
            states.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            states.truncate(BEAM);
            let Some(candidates) = self.by_first_syllable.get(typed[pos].text.as_str()) else {
                continue;
            };
            // The matches for this position do not depend on the incoming path, so scan
            // the candidate bucket once and reuse the result for every beam state.
            let mut per_len = [0usize; MAX_WORD_LEN + 1];
            let mut selected: Vec<(usize, usize)> = Vec::new();
            let mut inspected = 0usize;
            for &idx in candidates {
                inspected += 1;
                if inspected > 3000 {
                    break;
                }
                let idx = idx as usize;
                let e = &self.entries[idx];
                let k = e.syllable_count();
                if k == 0 || pos + k > n || k > MAX_WORD_LEN || per_len[k] >= WORDS_PER_LEN {
                    continue;
                }
                let mut ok = true;
                let mut syls = e.spaced.split_whitespace();
                for (j, ts) in typed[pos..pos + k].iter().enumerate() {
                    let Some(syl) = syls.next() else {
                        ok = false;
                        break;
                    };
                    if syl != ts.text.as_str() {
                        ok = false;
                        break;
                    }
                    if let Some(t) = ts.tone {
                        if e.tone_at(j) != t {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    continue;
                }
                per_len[k] += 1;
                selected.push((k, idx));
                if selected.len() >= MAX_WORD_LEN * WORDS_PER_LEN {
                    break;
                }
            }
            for (score, path) in states {
                for &(k, idx) in &selected {
                    let weight = self.entries[idx].weight.max(1) as f64;
                    let mut new_path = path.clone();
                    new_path.push(idx);
                    dp[pos + k].push((score + weight.ln() - LN_TOTAL, new_path));
                }
            }
            let end_max = (pos + MAX_WORD_LEN).min(n);
            for end in (pos + 1)..=end_max {
                let bucket = &mut dp[end];
                if bucket.len() > BEAM * 4 {
                    bucket
                        .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                    bucket.truncate(BEAM);
                }
            }
        }
        let mut final_states = std::mem::take(&mut dp[n]);
        final_states.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, path) in final_states {
            let text: String = path.iter().map(|&i| self.entries[i].word).collect();
            if text.is_empty() || !seen.insert(text) {
                continue;
            }
            out.push(path);
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

fn pinyin_dict() -> &'static PinyinDict {
    static DICT: OnceLock<PinyinDict> = OnceLock::new();
    DICT.get_or_init(PinyinDict::load)
}

/// Eagerly load built-in dictionaries so the first key press does not pay the
/// one-time parsing cost on the UI thread.
pub fn preload_builtin_dicts() {
    let _ = pinyin_dict();
    let _ = builtin_schemas();
}

struct WubiEntry {
    word: String,
    code: String,
}

struct WubiDict {
    entries: Vec<WubiEntry>,
    sorted: Vec<(String, usize)>,
}

impl WubiDict {
    fn load() -> Self {
        let mut entries = Vec::new();
        for line in WUBI_TSV.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split('\t');
            let (Some(word), Some(code)) = (parts.next(), parts.next()) else {
                continue;
            };
            if word.is_empty() || code.is_empty() {
                continue;
            }
            entries.push(WubiEntry {
                word: word.to_string(),
                code: code.trim().to_string(),
            });
        }
        let mut sorted: Vec<(String, usize)> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.code.clone(), i))
            .collect();
        sorted.sort();
        WubiDict { entries, sorted }
    }

    fn prefix_indices(&self, query: &str, limit: usize) -> Vec<usize> {
        if query.is_empty() {
            return Vec::new();
        }
        let start = self
            .sorted
            .partition_point(|(code, _)| code.as_str() < query);
        let mut hits = Vec::new();
        for (code, idx) in &self.sorted[start..] {
            if !code.starts_with(query) {
                break;
            }
            hits.push(*idx);
            if hits.len() > 10_000 {
                break;
            }
        }
        // Exact codes first, then prefix matches; within each class keep dictionary order.
        let mut with_exact: Vec<(bool, usize)> = hits
            .into_iter()
            .map(|idx| (self.entries[idx].code != query, idx))
            .collect();
        with_exact.sort_unstable();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (_, idx) in with_exact {
            if seen.insert(idx) {
                out.push(idx);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

fn wubi_dict() -> &'static WubiDict {
    static DICT: OnceLock<WubiDict> = OnceLock::new();
    DICT.get_or_init(WubiDict::load)
}

// ── User dictionary ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UserDict {
    #[serde(default)]
    learned: BTreeMap<String, u64>,
    #[serde(default)]
    forgotten: BTreeSet<String>,
    #[serde(default)]
    pinned: BTreeMap<String, i64>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug)]
struct ForgetRecord {
    word: String,
    learned: Option<u64>,
    pinned: Option<i64>,
}

// ── Builtin backend ────────────────────────────────────────────────────────────

pub struct BuiltinBackend {
    schema_id: String,
    schema_name: String,
    schema_kind: SchemaKind,
    scheme: Option<&'static Scheme>,
    options: BackendOptions,
    input: String,
    candidates: Vec<Candidate>,
    candidate_consumption: Vec<usize>,
    english_suggestions: bool,
    user: UserDict,
    user_dict_path: Option<PathBuf>,
    last_forget: Option<ForgetRecord>,
    user_version: Option<(u64, i64, i64)>,
}

impl BuiltinBackend {
    pub fn with_builtin_dicts() -> Self {
        BuiltinBackend {
            schema_id: "rime_ice".to_string(),
            schema_name: "朙月拼音".to_string(),
            schema_kind: SchemaKind::FullPinyin,
            scheme: None,
            options: BackendOptions::default(),
            input: String::new(),
            candidates: Vec::new(),
            candidate_consumption: Vec::new(),
            english_suggestions: false,
            user: UserDict::default(),
            user_dict_path: None,
            last_forget: None,
            user_version: None,
        }
    }

    /// Point the backend at a JSON user dictionary; an existing file is loaded, and later
    /// learning/forget changes are saved back to it.
    pub fn set_user_dict_path(&mut self, path: impl Into<PathBuf>) {
        self.user_dict_path = Some(path.into());
        self.user = UserDict::default();
        self.user_version = None;
        self.last_forget = None;
        self.rebuild();
    }

    pub fn with_user_dict_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.set_user_dict_path(path);
        self
    }

    fn sync_user_dict(&mut self) -> Result<(), String> {
        let Some(path) = &self.user_dict_path else {
            return Ok(());
        };
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Err("用户词库不是普通文件".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.user = UserDict::default();
                self.user_version = None;
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        let version = (metadata.ino(), metadata.ctime(), metadata.ctime_nsec());
        if self.user_version != Some(version) {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            self.user = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            self.user_version = Some(version);
        }
        Ok(())
    }

    // Serialize writers across contexts and processes. Always merge into the latest
    // on-disk generation. Never flush a stale whole dictionary from Drop.
    fn update_user_dict<T>(
        &mut self,
        update: impl FnOnce(&mut UserDict) -> T,
    ) -> Result<T, String> {
        let path = self.user_dict_path.clone().ok_or("未设置用户词库路径")?;
        let _lock = cyime_protocol::lock_user_dict(&path).map_err(|e| e.to_string())?;
        self.sync_user_dict()?;
        let mut next = self.user.clone();
        let result = update(&mut next);
        let json = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        atomic_write(&path, &json, 0o600).map_err(|e| e.to_string())?;
        self.user = next;
        self.user_version = None;
        Ok(result)
    }

    pub fn save_user_dict(&mut self) -> Result<(), String> {
        self.update_user_dict(|_| ())
    }

    pub fn pin_word(&mut self, word: &str) -> Result<(), String> {
        self.update_user_dict(|user| {
            let next = user
                .pinned
                .values()
                .copied()
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            user.pinned.insert(word.to_string(), next);
            user.forgotten.remove(word);
        })?;
        self.rebuild();
        Ok(())
    }

    pub fn unpin_word(&mut self, word: &str) -> Result<(), String> {
        self.update_user_dict(|user| {
            user.pinned.remove(word);
        })?;
        self.rebuild();
        Ok(())
    }

    fn display_word(&self, word: &str) -> String {
        if self.options.simplified_chinese {
            word.to_owned()
        } else {
            crate::traditional::convert(word)
        }
    }

    fn accept_char(&self, c: char) -> bool {
        match self.schema_kind {
            SchemaKind::FullPinyin => c.is_ascii_lowercase(),
            SchemaKind::DoublePinyin => {
                c.is_ascii_lowercase()
                    || (self.scheme.map(|s| s.uses_semicolon).unwrap_or(false) && c == ';')
            }
            SchemaKind::Wubi => c.is_ascii_lowercase(),
            _ => false,
        }
    }

    fn pinyin_query(&self) -> Option<String> {
        match self.schema_kind {
            SchemaKind::FullPinyin => Some(
                self.input
                    .chars()
                    .filter(|c| c.is_ascii_lowercase())
                    .collect(),
            ),
            SchemaKind::DoublePinyin => {
                let scheme = self.scheme?;
                decode_double_prefix(scheme, &self.input)
            }
            _ => None,
        }
    }

    fn parse_tone_input(&self) -> Option<ToneInput> {
        match self.schema_kind {
            SchemaKind::FullPinyin => parse_full_tone_input(&self.input),
            SchemaKind::DoublePinyin => parse_double_tone_input(self.scheme?, &self.input),
            _ => None,
        }
    }

    fn input_tone_internal(&mut self, tone: u8) -> BackendReply {
        if !matches!(
            self.schema_kind,
            SchemaKind::FullPinyin | SchemaKind::DoublePinyin
        ) || self.input.is_empty()
        {
            return BackendReply::default();
        }
        let unchanged = BackendReply {
            consumed: true,
            changed: false,
            ..Default::default()
        };
        let Some(parsed) = self.parse_tone_input() else {
            return unchanged;
        };
        let digit = tone_digit(tone);
        if parsed.ends_with_tone {
            let mut chars: Vec<char> = self.input.chars().collect();
            if let Some(last) = chars.last_mut() {
                *last = digit;
            }
            self.input = chars.into_iter().collect();
            self.rebuild();
            return BackendReply {
                consumed: true,
                changed: true,
                ..Default::default()
            };
        }
        if !parsed.complete || parsed.syllables.is_empty() {
            return unchanged;
        }
        if self.input.chars().count() >= 64 {
            return unchanged;
        }
        self.input.push(digit);
        self.rebuild();
        BackendReply {
            consumed: true,
            changed: true,
            ..Default::default()
        }
    }

    fn learn(&mut self, word: &str) -> Result<(), String> {
        if word.is_empty() {
            return Ok(());
        }
        let increment = |user: &mut UserDict| {
            if !user.forgotten.contains(word) {
                let count = user.learned.entry(word.to_string()).or_default();
                *count = count.saturating_add(1);
            }
        };
        if self.user_dict_path.is_none() {
            increment(&mut self.user);
            Ok(())
        } else {
            self.update_user_dict(increment)
        }
    }

    fn rank_key(
        &self,
        text: &str,
        weight: u64,
        tier: u8,
        level: usize,
        order: usize,
    ) -> (u8, i64, i64, i64, i64, usize) {
        if let Some(pos) = self.user.pinned.get(text) {
            return (0, *pos, 0, 0, 0, order);
        }
        let learned = self.user.learned.get(text).copied().unwrap_or(0) as i64;
        let len = text.chars().count() as i64;
        let neg_weight = -(weight.min(i64::MAX as u64) as i64);
        match tier {
            TIER_SENTENCE_TOP => (1, 0, -learned, 0, 0, order),
            TIER_DICTIONARY => (2, -len, -learned, neg_weight, 0, order),
            TIER_WUBI => (2, -learned, neg_weight, 0, 0, order),
            TIER_PREFIX_FALLBACK => (3, -(level as i64), -learned, neg_weight, 0, order),
            TIER_PREDICTION => (4, -len, -learned, neg_weight, 0, order),
            TIER_PARTIAL_PREDICTION => (4, len, -learned, neg_weight, 0, order),
            _ => (tier + 2, -len, -learned, neg_weight, 0, order),
        }
    }

    fn finalize(&mut self, mut scored: Vec<Scored>) -> Vec<Candidate> {
        self.candidate_consumption.clear();
        let mut keyed: Vec<_> = scored
            .drain(..)
            .enumerate()
            .map(|(i, s)| {
                let key = self.rank_key(&s.cand.text, s.weight, s.tier, s.level, s.order.max(i));
                (key, s.cand, s.consume)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out: Vec<Candidate> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, mut cand, consume) in keyed {
            if !seen.insert(cand.text.clone()) {
                continue;
            }
            let learned = self.user.learned.get(&cand.text).copied().unwrap_or(0) > 0;
            let pinned = self.user.pinned.contains_key(&cand.text);
            cand.learned = learned || pinned;
            cand.source = CandidateSource::Engine;
            cand.engine_index = Some(out.len() as i32);
            out.push(cand);
            self.candidate_consumption.push(consume);
            if out.len() >= 200 {
                break;
            }
        }
        out
    }

    fn raw_prefix_len(&self, parsed: &ToneInput, syllable_count: usize) -> usize {
        let count = syllable_count.min(parsed.syllables.len());
        match self.schema_kind {
            SchemaKind::FullPinyin => parsed.syllables[..count]
                .iter()
                .map(|s| s.text.chars().count() + usize::from(s.tone.is_some()))
                .sum(),
            SchemaKind::DoublePinyin => {
                count * 2
                    + parsed.syllables[..count]
                        .iter()
                        .filter(|s| s.tone.is_some())
                        .count()
            }
            _ => self.input.chars().count(),
        }
    }

    fn build_pinyin_candidates(&mut self) -> Vec<Candidate> {
        let parsed = self.parse_tone_input();
        let tone_active = parsed.as_ref().map(|p| p.has_tone).unwrap_or(false);
        let query = match &parsed {
            Some(p) if !p.query.is_empty() => p.query.clone(),
            _ => match self.pinyin_query() {
                Some(q) => q,
                None => return Vec::new(),
            },
        };
        if query.is_empty() {
            return Vec::new();
        }
        let dict = pinyin_dict();
        let mut scored: Vec<Scored> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        const SENTENCE_CANDIDATE_LIMIT: usize = 4;
        let typed_partial = parsed.as_ref().is_some_and(|p| p.partial.is_some());
        let sentence_paths = if typed_partial {
            Vec::new()
        } else if tone_active {
            let typed = parsed.as_ref().expect("tone_active requires parsed input");
            dict.sentence_paths_typed(&typed.syllables, SENTENCE_CANDIDATE_LIMIT)
        } else {
            dict.sentence_paths(&query, SENTENCE_CANDIDATE_LIMIT)
        };
        let sentence_path = sentence_paths.iter().find(|path| {
            if tone_active || self.schema_kind != SchemaKind::DoublePinyin {
                return true;
            }
            let Some(typed) = parsed.as_ref() else {
                return false;
            };
            let mut syls = path
                .iter()
                .flat_map(|&idx| dict.entries[idx as usize].spaced.split_whitespace());
            if !typed
                .syllables
                .iter()
                .all(|ts| syls.next() == Some(ts.text.as_str()))
            {
                return false;
            }
            match &typed.partial {
                Some(partial) => syls.next().is_some_and(|s| s.starts_with(partial.as_str())),
                None => syls.next().is_none(),
            }
        });
        if let Some(path) = sentence_path {
            if path.len() >= 2 {
                let text: String = path.iter().map(|&i| dict.entries[i].word).collect();
                let comment: String = path
                    .iter()
                    .map(|&i| dict.entries[i].spaced)
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.is_empty()
                    && !self.user.forgotten.contains(&text)
                    && seen.insert(text.clone())
                {
                    scored.push(Scored {
                        cand: Candidate::new(text).with_comment(comment),
                        weight: 0,
                        tier: TIER_SENTENCE_TOP,
                        level: 0,
                        consume: 0,
                        order: scored.len(),
                    });
                }
            }
        }

        let partial_syllable_count = parsed
            .as_ref()
            .filter(|p| p.partial.is_some())
            .map(|p| p.syllables.len() + 1);
        let matches_typed = |e: &PinyinEntry| -> bool {
            if tone_active || self.schema_kind == SchemaKind::DoublePinyin {
                parsed.as_ref().map(|p| e.matches_typed(p)).unwrap_or(true)
            } else if let Some(count) = partial_syllable_count {
                e.syllable_count() == count
            } else {
                true
            }
        };

        let exact_list = dict.exact_indices(&query);
        for &raw_idx in exact_list {
            let idx = raw_idx as usize;
            let e = &dict.entries[idx];
            if !matches_typed(e) {
                continue;
            }
            if self.user.forgotten.contains(e.word) || !seen.insert(e.word.to_string()) {
                continue;
            }
            scored.push(Scored {
                cand: Candidate::new(e.word.to_string()).with_comment(e.spaced.to_string()),
                weight: e.weight,
                tier: TIER_DICTIONARY,
                level: 0,
                consume: 0,
                order: scored.len(),
            });
            if scored.len() >= 80 {
                break;
            }
        }
        if let Some(parsed_input) = parsed.as_ref() {
            let syllable_count = parsed_input.syllables.len();
            if parsed_input.partial.is_none() && syllable_count >= 2 {
                const PREFIX_LEVEL_LIMIT: usize = 16;
                const PREFIX_MULTI_LIMIT: usize = 48;
                const PREFIX_FIRST_LIMIT: usize = 140;
                let mut multi_added = 0usize;
                for k in (1..syllable_count).rev() {
                    let is_first = k == 1;
                    let remaining = if is_first {
                        PREFIX_FIRST_LIMIT
                    } else {
                        PREFIX_MULTI_LIMIT.saturating_sub(multi_added)
                    };
                    let level_limit = if is_first {
                        remaining
                    } else {
                        remaining.min(PREFIX_LEVEL_LIMIT)
                    };
                    if level_limit == 0 {
                        continue;
                    }
                    let prefix: String = parsed_input.syllables[..k]
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect();
                    let list = dict.exact_indices(&prefix);
                    if list.is_empty() {
                        continue;
                    }
                    let typed_prefix = tone_active.then(|| ToneInput {
                        syllables: parsed_input.syllables[..k].to_vec(),
                        partial: None,
                        query: prefix.clone(),
                        has_tone: parsed_input.has_tone,
                        ends_with_tone: false,
                        complete: true,
                    });
                    let mut indices: Vec<usize> = list.iter().map(|&i| i as usize).collect();
                    indices.sort_by(|&a, &b| {
                        dict.entries[b]
                            .weight
                            .cmp(&dict.entries[a].weight)
                            .then_with(|| a.cmp(&b))
                    });
                    let consumed = self.raw_prefix_len(parsed_input, k);
                    let mut added = 0usize;
                    for idx in indices {
                        let e = &dict.entries[idx];
                        if e.syllable_count() != k {
                            continue;
                        }
                        let mut syls = e.spaced.split_whitespace();
                        if parsed_input.syllables[..k]
                            .iter()
                            .any(|b| syls.next() != Some(b.text.as_str()))
                        {
                            continue;
                        }
                        if let Some(tp) = typed_prefix.as_ref() {
                            if !e.matches_typed(tp) {
                                continue;
                            }
                        }
                        if self.user.forgotten.contains(e.word) || !seen.insert(e.word.to_string())
                        {
                            continue;
                        }
                        scored.push(Scored {
                            cand: Candidate::new(e.word.to_string())
                                .with_comment(e.spaced.to_string()),
                            weight: e.weight,
                            tier: TIER_PREFIX_FALLBACK,
                            level: k,
                            consume: consumed,
                            order: scored.len(),
                        });
                        added += 1;
                        if !is_first {
                            multi_added += 1;
                        }
                        if added >= level_limit {
                            break;
                        }
                    }
                }
            }
        }
        let complete_parse = parsed.as_ref().is_some_and(|p| p.partial.is_none());
        let partial_double = self.schema_kind == SchemaKind::DoublePinyin
            && parsed.as_ref().is_some_and(|p| p.partial.is_some());
        if (!complete_parse || scored.is_empty()) && scored.len() < 80 {
            let scan_limit = if tone_active { 4000 } else { 160 };
            for idx in dict.prefix_indices(&query, scan_limit) {
                let e = &dict.entries[idx];
                if !matches_typed(e) {
                    continue;
                }
                if self.user.forgotten.contains(e.word) || !seen.insert(e.word.to_string()) {
                    continue;
                }
                scored.push(Scored {
                    cand: Candidate::new(e.word.to_string()).with_comment(e.spaced.to_string()),
                    weight: e.weight,
                    tier: if partial_double {
                        TIER_PARTIAL_PREDICTION
                    } else {
                        TIER_PREDICTION
                    },
                    level: 0,
                    consume: 0,
                    order: scored.len(),
                });
                if scored.len() >= 160 {
                    break;
                }
            }
        }
        self.finalize(scored)
    }

    fn build_wubi_candidates(&mut self) -> Vec<Candidate> {
        if self.input.is_empty() {
            return Vec::new();
        }
        let dict = wubi_dict();
        let mut scored: Vec<Scored> = Vec::new();
        for idx in dict.prefix_indices(&self.input, 120) {
            let e = &dict.entries[idx];
            if self.user.forgotten.contains(&e.word) {
                continue;
            }
            let weight = 1_000_000u64.saturating_sub(idx as u64).max(1);
            scored.push(Scored {
                cand: Candidate::new(e.word.clone()),
                weight,
                tier: TIER_WUBI,
                level: 0,
                consume: 0,
                order: scored.len(),
            });
        }
        self.finalize(scored)
    }

    fn english_suggestion_input(&self) -> bool {
        matches!(
            self.schema_kind,
            SchemaKind::FullPinyin | SchemaKind::DoublePinyin
        ) && self.input.chars().count() >= ENGLISH_SUGGESTION_MIN_LEN
            && self.input.bytes().all(|b| b.is_ascii_lowercase())
    }

    fn build_english_candidates(&mut self) -> Vec<Candidate> {
        let query = self.input.clone();
        let mut words: Vec<String> = Vec::with_capacity(ENGLISH_SUGGESTION_LIMIT);
        let mut first_rank = None;
        let mut exact_rank = None;
        for (rank, &word) in english_words().iter().enumerate() {
            if !word.starts_with(&query) || self.user.forgotten.contains(word) {
                continue;
            }
            first_rank.get_or_insert(rank);
            if word == query {
                exact_rank = Some(rank);
            }
            if words.len() < ENGLISH_SUGGESTION_LIMIT {
                words.push(word.to_string());
            }
        }

        // A common full word the user already finished (`cat`, `win`) belongs
        // first; fragments and abbreviations (`th`, `com`) that are dwarfed by
        // their completions stay in frequency order.
        if let (Some(rank), Some(first)) = (exact_rank, first_rank) {
            if query.chars().count() >= 3 && rank <= first * 4 + 100 {
                words.retain(|w| w != &query);
                words.insert(0, query.clone());
                words.truncate(ENGLISH_SUGGESTION_LIMIT);
            }
        }

        let consume = query.chars().count();
        self.candidate_consumption.clear();
        let mut out = Vec::with_capacity(words.len());
        for (i, word) in words.into_iter().enumerate() {
            let learned =
                self.user.learned.contains_key(&word) || self.user.pinned.contains_key(&word);
            let mut cand = Candidate::new(word);
            cand.learned = learned;
            cand.source = CandidateSource::Engine;
            cand.engine_index = Some(i as i32);
            out.push(cand);
            self.candidate_consumption.push(consume);
        }
        out
    }

    fn rebuild(&mut self) {
        let _ = self.sync_user_dict();
        self.english_suggestions = false;
        self.candidate_consumption.clear();
        let mut next = match self.schema_kind {
            SchemaKind::FullPinyin | SchemaKind::DoublePinyin => self.build_pinyin_candidates(),
            SchemaKind::Wubi => self.build_wubi_candidates(),
            _ => Vec::new(),
        };
        if next.is_empty() && self.english_suggestion_input() {
            next = self.build_english_candidates();
            self.english_suggestions = !next.is_empty();
        }
        self.candidates = next;
    }
}

const TIER_SENTENCE_TOP: u8 = 2;
const TIER_DICTIONARY: u8 = 3;
const TIER_PREFIX_FALLBACK: u8 = 4;
const TIER_PREDICTION: u8 = 5;
const TIER_WUBI: u8 = 6;
const TIER_PARTIAL_PREDICTION: u8 = 7;

struct Scored {
    cand: Candidate,
    weight: u64,
    tier: u8,
    level: usize,
    consume: usize,
    order: usize,
}

impl Backend for BuiltinBackend {
    fn set_schema(&mut self, schema_id: &str) -> Result<(), String> {
        let Some((kind, name, scheme)) = resolve_schema(schema_id) else {
            return Err(format!("unknown schema: {schema_id}"));
        };
        self.schema_id = schema_id.to_string();
        self.schema_name = name;
        self.schema_kind = kind;
        self.scheme = scheme;
        self.input.clear();
        self.candidates.clear();
        self.candidate_consumption.clear();
        self.english_suggestions = false;
        Ok(())
    }

    fn schema_id(&self) -> &str {
        &self.schema_id
    }

    fn schema_name(&self) -> String {
        self.schema_name.clone()
    }

    fn schema_kind(&self) -> SchemaKind {
        self.schema_kind
    }

    fn semicolon_is_code(&self) -> bool {
        self.schema_kind == SchemaKind::DoublePinyin
            && self.scheme.map(|s| s.uses_semicolon).unwrap_or(false)
    }

    fn set_options(&mut self, opts: &BackendOptions) {
        self.options = opts.clone();
    }

    fn options(&self) -> BackendOptions {
        self.options.clone()
    }

    fn process_key(&mut self, key: &KeyEvent) -> BackendReply {
        if key.release || (key.repeat && key.code != KeyCode::Named(NamedKey::BackSpace)) {
            return BackendReply::default();
        }
        match key.code {
            KeyCode::Named(NamedKey::BackSpace) => {
                if self.input.is_empty() {
                    return BackendReply {
                        consumed: true,
                        changed: false,
                        ..Default::default()
                    };
                }
                self.input.pop();
                self.rebuild();
                BackendReply {
                    consumed: true,
                    changed: true,
                    ..Default::default()
                }
            }
            KeyCode::Char(raw) => {
                let c = raw.to_ascii_lowercase();
                if !self.accept_char(c) {
                    return BackendReply::default();
                }
                if self.schema_kind == SchemaKind::Wubi
                    && self.input.chars().count() >= 4
                    && !self.candidates.is_empty()
                {
                    let text = self.candidates[0].effective_commit().to_string();
                    let notify = self
                        .learn(&text)
                        .err()
                        .map(|e| format!("词库保存失败：{e}"));
                    let text = self.display_word(&text);
                    self.input.clear();
                    self.input.push(c);
                    self.candidates.clear();
                    self.rebuild();
                    return BackendReply {
                        consumed: true,
                        commit: Some(text),
                        notify,
                        changed: true,
                    };
                }
                if self.input.chars().count() >= 64 {
                    return BackendReply {
                        consumed: true,
                        changed: false,
                        ..Default::default()
                    };
                }
                self.input.push(c);
                self.rebuild();
                BackendReply {
                    consumed: true,
                    changed: true,
                    ..Default::default()
                }
            }
            _ => BackendReply::default(),
        }
    }

    fn input_tone(&mut self, tone: u8) -> BackendReply {
        self.input_tone_internal(tone)
    }

    fn select_candidate(&mut self, global_index: usize) -> BackendReply {
        let Some(cand) = self.candidates.get(global_index).cloned() else {
            return BackendReply::default();
        };
        let text = self.display_word(cand.effective_commit());
        let consume = self
            .candidate_consumption
            .get(global_index)
            .copied()
            .unwrap_or(0);
        let notify = self
            .learn(&cand.text)
            .err()
            .map(|e| format!("词库保存失败：{e}"));
        let total = self.input.chars().count();
        if consume > 0 && consume < total {
            self.input = self.input.chars().skip(consume).collect();
            self.rebuild();
        } else {
            self.input.clear();
            self.candidates.clear();
            self.candidate_consumption.clear();
            self.english_suggestions = false;
        }
        BackendReply {
            consumed: true,
            commit: Some(text),
            notify,
            changed: true,
        }
    }

    fn forget_candidate(&mut self, global_index: usize) -> Result<(), String> {
        let Some(cand) = self.candidates.get(global_index).cloned() else {
            return Err(format!("candidate index out of range: {global_index}"));
        };
        let word = cand.text;
        let record = self.update_user_dict(|user| {
            let learned = user.learned.remove(&word);
            let pinned = user.pinned.remove(&word);
            user.forgotten.insert(word.clone());
            ForgetRecord {
                word,
                learned,
                pinned,
            }
        })?;
        self.last_forget = Some(record);
        self.rebuild();
        Ok(())
    }

    fn undo_forget(&mut self) -> bool {
        let Some(rec) = self.last_forget.clone() else {
            return false;
        };
        let result = self.update_user_dict(|user| {
            if !user.forgotten.remove(&rec.word) {
                return false;
            }
            if let Some(count) = rec.learned {
                user.learned.insert(rec.word.clone(), count);
            }
            if let Some(pos) = rec.pinned {
                user.pinned.insert(rec.word, pos);
            }
            true
        });
        if result.is_err() {
            return false;
        }
        self.last_forget = None;
        self.rebuild();
        result.unwrap_or(false)
    }

    fn clear(&mut self) {
        self.input.clear();
        self.candidates.clear();
        self.candidate_consumption.clear();
        self.english_suggestions = false;
    }

    fn input(&self) -> String {
        self.input.clone()
    }

    fn preedit(&self) -> String {
        if let Some(parsed) = self.parse_tone_input() {
            if parsed.has_tone {
                return tone_preedit_text(&parsed);
            }
        }
        match self.schema_kind {
            SchemaKind::FullPinyin => match segment_pinyin(&self.input) {
                Some(parts) if !parts.is_empty() => parts.join(" "),
                _ => self.input.clone(),
            },
            SchemaKind::DoublePinyin => {
                let Some(scheme) = self.scheme else {
                    return self.input.clone();
                };
                let chars: Vec<char> = self.input.chars().collect();
                let mut parts = Vec::new();
                let mut i = 0;
                while i + 1 < chars.len() {
                    let key: String = [chars[i], chars[i + 1]].iter().collect();
                    match scheme.decode.get(&key) {
                        Some(syl) => parts.push(syl.clone()),
                        None => return self.input.clone(),
                    }
                    i += 2;
                }
                if i < chars.len() {
                    parts.push(chars[i].to_string());
                }
                parts.join(" ")
            }
            _ => self.input.clone(),
        }
    }

    fn candidates(&self) -> Vec<Candidate> {
        let mut candidates = self.candidates.clone();
        if !self.options.simplified_chinese {
            for c in &mut candidates {
                c.text = self.display_word(&c.text);
                c.correction = c.correction.as_deref().map(|word| self.display_word(word));
            }
        }
        candidates
    }

    fn is_composing(&self) -> bool {
        !self.input.is_empty()
    }

    fn commit_raw(&mut self) -> Option<String> {
        if self.input.is_empty() {
            return None;
        }
        let raw = std::mem::take(&mut self.input);
        self.candidates.clear();
        self.candidate_consumption.clear();
        self.english_suggestions = false;
        Some(raw)
    }

    fn is_english_suggestion(&self) -> bool {
        self.english_suggestions
    }

    fn sentence_candidates(&self, readings: &[String], span_len: usize) -> Vec<String> {
        if self.schema_kind == SchemaKind::Wubi || readings.is_empty() || span_len == 0 {
            return Vec::new();
        }
        let mut query = String::new();
        for r in readings {
            if r.is_empty() || !r.chars().all(|c| c.is_ascii_lowercase()) {
                return Vec::new();
            }
            query.push_str(r);
        }
        let dict = pinyin_dict();
        let list = dict.exact_indices(&query);
        if list.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for &raw_idx in list {
            let idx = raw_idx as usize;
            let e = &dict.entries[idx];
            if e.word.chars().count() != span_len {
                continue;
            }
            if self.user.forgotten.contains(e.word) || !seen.insert(e.word) {
                continue;
            }
            out.push(self.display_word(e.word));
            if out.len() >= 20 {
                break;
            }
        }
        out
    }

    fn pin_candidate(&mut self, global_index: usize, pin: bool) -> bool {
        let Some(cand) = self.candidates.get(global_index).cloned() else {
            return false;
        };
        if pin {
            self.pin_word(&cand.text).is_ok()
        } else {
            self.unpin_word(&cand.text).is_ok()
        }
    }

    fn set_user_dict_path(&mut self, path: PathBuf) {
        BuiltinBackend::set_user_dict_path(self, path);
    }
}
