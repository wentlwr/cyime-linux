//! Parity tests: the pure-Rust `portable` implementation must match the C++20
//! native library behind `ffi` on the same inputs. Vectors are ported from the
//! Android `jni/cyime_rime/test` suite (algebra, full-pinyin aux, tails, ngram).

use std::collections::{BTreeMap, HashMap};

use cyime_protocol::Candidate;
use cyime_rime_sys::portable::ngram::{hash_text, NgramModel, K_UNSEEN};
use cyime_rime_sys::rescore::{parse_vocab, NativeRescorer};
use cyime_rime_sys::types::*;
use cyime_rime_sys::{ffi, portable, NativeError};

const SYLLABLES: &str = "a ai an ang ao ba bai ban bang bao bei ben beng bi bian biao bie bin bing bo bu ca cai can cang cao ce cen \
ceng cha chai chan chang chao che chen cheng chi chong chou chu chua chuai chuan chuang chui chun chuo ci \
cong cou cu cuan cui cun cuo da dai dan dang dao de dei den deng di dia dian diao die ding diu dong dou du \
duan dui dun duo e ei en eng er fa fan fang fei fen feng fo fou fu ga gai gan gang gao ge gei gen geng gong \
gou gu gua guai guan guang gui gun guo ha hai han hang hao he hei hen heng hm hng hong hou hu hua huai huan \
huang hui hun huo ji jia jian jiang jiao jie jin jing jiong jiu ju juan jue jun ka kai kan kang kao ke kei \
ken keng kong kou ku kua kuai kuan kuang kui kun kuo la lai lan lang lao le lei leng li lia lian liang liao \
lie lin ling liu lo long lou lu luan lun luo lv lve m ma mai man mang mao me mei men meng mi mian miao mie \
min ming miu mo mou mu n na nai nan nang nao ne nei nen neng ng ni nian niang niao nie nin ning niu nong \
nou nu nuan nun nuo nv nve o ou pa pai pan pang pao pei pen peng pi pian piao pie pin ping po pou pu qi qia \
qian qiang qiao qie qin qing qiong qiu qu quan que qun ran rang rao re ren reng ri rong rou ru rua ruan rui \
run ruo sa sai san sang sao se sen seng sha shai shan shang shao she shei shen sheng shi shou shu shua shuai \
shuan shuang shui shun shuo si song sou su suan sui sun suo ta tai tan tang tao te tei teng ti tian tiao tie \
ting tong tou tu tuan tui tun tuo wa wai wan wang wei wen weng wo wu xi xia xian xiang xiao xie xin xing \
xiong xiu xu xuan xue xun ya yan yang yao ye yi yin ying yo yong you yu yuan yue yun za zai zan zang zao ze \
zei zen zeng zha zhai zhan zhang zhao zhe zhei zhen zheng zhi zhong zhou zhu zhua zhuai zhuan zhuang zhui \
zhun zhuo zi zong zou zu zuan zui zun zuo";

fn syllable_list() -> Vec<String> {
    SYLLABLES
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn put_f32(buf: &mut [u8], offset: usize, value: f32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// Tricky CYT9NGR2 model mirroring the Android `BuildV2Model` test fixture.
fn build_v2_model() -> Vec<u8> {
    let words: u32 = 4;
    let eos: u32 = 1;
    let bos: u32 = 0;
    let bigrams: u64 = 4;
    let trigrams: u64 = 1;
    let cap: u64 = 16;
    let mut buf = vec![0u8; 552];
    buf[..8].copy_from_slice(b"CYT9NGR2");
    put_u32(&mut buf, 8, 2);
    put_u32(&mut buf, 12, words);
    put_u32(&mut buf, 16, eos);
    put_u32(&mut buf, 20, bos);
    put_u64(&mut buf, 24, bigrams);
    put_u64(&mut buf, 32, trigrams);
    put_u64(&mut buf, 40, cap);
    put_f32(&mut buf, 48, -5.0);
    put_f32(&mut buf, 52, -6.0);
    put_u64(&mut buf, 56, 128);
    put_u64(&mut buf, 64, 384);
    put_u64(&mut buf, 72, 448);
    put_u64(&mut buf, 80, 472);
    put_u64(&mut buf, 88, 488);
    put_u64(&mut buf, 96, 504);
    put_u64(&mut buf, 104, 520);
    put_u64(&mut buf, 112, 544);
    put_u64(&mut buf, 120, 548);

    let vocab = ["的", "你", "好", "世界"];
    for (i, word) in vocab.iter().enumerate() {
        let hash = hash_text(word.as_bytes());
        let mut slot = (hash & (cap - 1)) as usize;
        loop {
            let existing = u64::from_le_bytes(
                buf[128 + slot * 16..128 + slot * 16 + 8]
                    .try_into()
                    .unwrap(),
            );
            if existing == 0 {
                break;
            }
            slot = (slot + 1) & (cap - 1) as usize;
        }
        put_u64(&mut buf, 128 + slot * 16, hash);
        put_u32(&mut buf, 128 + slot * 16 + 8, i as u32);
    }
    let word_entries: [[f32; 3]; 4] = [
        [-3.0, -4.0, -0.2],
        [-2.0, -3.0, -0.3],
        [-2.0, -1.0, -0.5],
        [-1.0, -0.5, -0.1],
    ];
    for (i, entry) in word_entries.iter().enumerate() {
        for (k, value) in entry.iter().enumerate() {
            put_f32(&mut buf, 384 + i * 16 + k * 4, *value);
        }
    }
    let begin: [u32; 5] = [0, 2, 3, 4, 4];
    let next: [u32; 4] = [1, 2, 2, 3];
    let logp: [f32; 4] = [-1.0, -2.0, -1.5, -0.5];
    let backoff: [f32; 4] = [-0.3, -0.4, -0.5, -0.6];
    let tri_begin: [u32; 5] = [0, 1, 1, 1, 1];
    for i in 0..5 {
        put_u32(&mut buf, 448 + i * 4, begin[i]);
        put_u32(&mut buf, 520 + i * 4, tri_begin[i]);
    }
    for i in 0..4 {
        put_u32(&mut buf, 472 + i * 4, next[i]);
        put_f32(&mut buf, 488 + i * 4, logp[i]);
        put_f32(&mut buf, 504 + i * 4, backoff[i]);
    }
    put_u32(&mut buf, 544, 2);
    put_f32(&mut buf, 548, -0.7);
    buf
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} vs {b}");
}

fn both_algebra(request: &AlgebraRequest) -> AlgebraResult {
    let portable_result = portable::algebra_by_part(request);
    let native_result = ffi::algebra_by_part(request).expect("native algebra request");
    assert_eq!(portable_result, native_result, "algebra mismatch for {request:?}");
    portable_result
}

fn both_aux(request: &FullPinyinAuxRequest) -> Result<FullPinyinAuxResponse, NativeError> {
    let portable_result = portable::full_pinyin_aux(request);
    let native_result = ffi::full_pinyin_aux(request);
    assert_eq!(portable_result, native_result, "aux mismatch for {request:?}");
    portable_result
}

fn both_tail(request: &FullPinyinTailRequest) -> FullPinyinTailResponse {
    let portable_result = portable::full_pinyin_tail(request);
    let native_result = ffi::full_pinyin_tail(request).expect("native tail request");
    assert_eq!(portable_result, native_result, "tail mismatch for {request:?}");
    portable_result
}

fn both_offer(
    request: &OfferFullPinyinTailsRequest,
) -> Result<OfferFullPinyinTailsResponse, NativeError> {
    let portable_result = portable::offer_full_pinyin_tails(request);
    let native_result = ffi::offer_full_pinyin_tails(request);
    assert_eq!(portable_result, native_result, "offer mismatch for {request:?}");
    portable_result
}

fn find_types(script: &[ScriptEntry], typed: &str, syllable: &str) -> bool {
    script
        .iter()
        .any(|entry| entry.key == typed && entry.spellings.iter().any(|s| s.text == syllable))
}

#[test]
fn algebra_by_part_matches_native() {
    let request = AlgebraRequest {
        rules: vec![
            "derive/^([jqxy])u$/$1v/".into(),
            "xform/^zhong$/vs/".into(),
            "xform/^fei$/fw/".into(),
        ],
        syllables: ["ri'fei", "ju'zhong'ju", "ju", "e'ri"]
            .iter()
            .map(ToString::to_string)
            .collect(),
        delimiter: Some("'".into()),
    };
    let result = both_algebra(&request);
    assert!(result.rules_loaded && result.applied);
    assert_eq!(result.script.len(), 8);
    for typed in ["juvsju", "jvvsju", "juvsjv", "jvvsjv"] {
        assert!(find_types(&result.script, typed, "ju'zhong'ju"), "{typed}");
    }
    assert!(find_types(&result.script, "rifw", "ri'fei"));
    assert!(find_types(&result.script, "ju", "ju") && find_types(&result.script, "jv", "ju"));
    assert!(find_types(&result.script, "eri", "e'ri"));
    assert!(result.script.iter().all(|entry| !entry.key.contains('\'')));

    let erase = both_algebra(&AlgebraRequest {
        rules: vec!["erase/^e$/".into(), "xform/^fei$/fw/".into()],
        syllables: ["ri'fei", "ju'zhong'ju", "ju", "e'ri"]
            .iter()
            .map(ToString::to_string)
            .collect(),
        delimiter: Some("'".into()),
    });
    assert!(!find_types(&erase.script, "ri", "e'ri"));
    assert!(!find_types(&erase.script, "eri", "e'ri"));

    let none = both_algebra(&AlgebraRequest {
        rules: vec!["xform/^zzz$/y/".into()],
        syllables: ["ri'fei", "ju'zhong'ju", "ju", "e'ri"]
            .iter()
            .map(ToString::to_string)
            .collect(),
        delimiter: Some("'".into()),
    });
    assert!(!none.applied && none.script.is_empty());

    let invalid = both_algebra(&AlgebraRequest {
        rules: vec!["xlit/ab/c/".into()],
        syllables: vec!["a".into()],
        delimiter: None,
    });
    assert!(!invalid.rules_loaded && !invalid.applied && invalid.script.is_empty());
}

#[test]
fn algebra_types_and_credibility_match_native() {
    let request = AlgebraRequest {
        rules: vec![
            "xform/^zh/z/".into(),
            "fuzz/^ch/c/".into(),
            "abbrev/^([a-z]).+$/$1/".into(),
        ],
        syllables: vec!["chong".into(), "zhong".into()],
        delimiter: Some("'".into()),
    };
    let result = both_algebra(&request);
    assert_eq!(result.script.len(), 5);

    let find = |key: &str| -> &ScriptEntry {
        result.script.iter().find(|entry| entry.key == key).unwrap()
    };
    let chong = find("chong");
    assert_eq!(chong.spellings.len(), 1);
    assert_eq!(chong.spellings[0].kind, "normal");
    let cong = find("cong");
    assert_eq!(cong.spellings.len(), 1);
    assert_eq!(cong.spellings[0].text, "chong");
    assert_eq!(cong.spellings[0].kind, "fuzzy");
    near(cong.spellings[0].credibility, -0.6931471805599453);
    let c = find("c");
    assert_eq!(c.spellings.len(), 1);
    assert_eq!(c.spellings[0].kind, "abbreviation");
    near(c.spellings[0].credibility, -0.6931471805599453);
    assert!(find_types(&result.script, "zong", "zhong"));
    assert!(find_types(&result.script, "z", "zhong"));
}

#[test]
fn full_pinyin_aux_matches_native() {
    let syllables = syllable_list();
    let checks: Vec<AuxCheck> = [
        ("xiao", None),
        ("xiao'ld", None),
        ("xiao'ld", Some(4)),
        ("nihao", None),
        ("nih", None),
        ("a", None),
        ("a", Some(5)),
    ]
    .into_iter()
    .map(|(input, end)| AuxCheck {
        input: input.into(),
        end,
    })
    .collect();
    let response = both_aux(&FullPinyinAuxRequest {
        syllables: syllables.clone(),
        checks,
    })
    .unwrap();
    assert_eq!(
        response.results,
        vec![true, false, true, true, false, true, false]
    );
}

#[test]
fn full_pinyin_tail_matches_native() {
    let request = FullPinyinTailRequest {
        syllables: syllable_list(),
        inputs: ["xianld", "xiao'ld", "ld", "xiaosh", "xi'anld", "nihaonz", "haonz", "woib"]
            .into_iter()
            .map(Into::into)
            .collect(),
    };
    let response = both_tail(&request);
    assert_eq!(response.shapes.len(), 8);
    assert!(response.shapes[0].matched);
    assert_eq!(response.shapes[0].pinyin_length, Some(4));
    assert_eq!(response.shapes[0].code.as_deref(), Some("ld"));
    assert!(response
        .shapes[0]
        .last_syllables
        .as_ref()
        .unwrap()
        .contains(&(0, 4)));
    assert!(response
        .shapes[0]
        .last_syllables
        .as_ref()
        .unwrap()
        .contains(&(2, 2)));
    assert!(!response.shapes[1].matched);
    assert!(!response.shapes[2].matched);
    assert!(!response.shapes[3].matched);
    assert!(response.shapes[4].matched);
    assert_eq!(response.shapes[4].pinyin_length, Some(5));
    assert_eq!(response.shapes[4].code.as_deref(), Some("ld"));
    assert!(response.shapes[5].matched);
    assert_eq!(response.shapes[5].code.as_deref(), Some("nz"));
    assert!(response.shapes[6].matched);
    assert_eq!(response.shapes[6].pinyin_length, Some(3));
    assert_eq!(response.shapes[6].code.as_deref(), Some("nz"));
    assert!(response.shapes[7].matched);
    assert_eq!(response.shapes[7].pinyin_length, Some(2));
    assert_eq!(response.shapes[7].code.as_deref(), Some("ib"));
}

#[test]
fn offer_full_pinyin_tails_matches_native() {
    let syllables = syllable_list();
    let key_jie = 7538u64 << 16;
    let bucket_one = (7538u64 << 16) + 0x4E16;

    let mut request = OfferFullPinyinTailsRequest {
        input: "nihaoshijie".into(),
        syllables: syllables.clone(),
        readings: ["ni", "hao", "shi", "jie"]
            .iter()
            .map(ToString::to_string)
            .collect(),
        double_pinyin: false,
        double_pinyin_keys: BTreeMap::new(),
        sentences: vec![Sentence {
            text: "你好世界".into(),
            components: vec![
                Component { text: "你".into(), code: vec![0], weight: -2.0 },
                Component { text: "好".into(), code: vec![1], weight: -2.0 },
                Component { text: "世".into(), code: vec![2], weight: -2.0 },
                Component { text: "界".into(), code: vec![3], weight: -2.0 },
            ],
            code: None,
            word_lengths: vec![2, 3, 3, 3],
            start: 5,
            weight: -8.0,
        }],
        tail_rows: Some(vec![
            TailRow { key: key_jie, choices: vec![30028, 31034, 23448, 0] },
            TailRow { key: bucket_one, choices: vec![38754, 0, 0, 0] },
        ]),
        tail_model_path: None,
    };
    let response = both_offer(&request).unwrap();
    let texts: Vec<&str> = response.sentences.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, vec!["你好世界", "你好世面", "你好世示"]);
    let second = &response.sentences[1];
    assert_eq!(second.components.len(), 4);
    assert_eq!(second.components[3].text, "面");
    assert_eq!(second.word_lengths, vec![2, 3, 3, 3]);
    assert_eq!(second.start, 5);
    near(second.weight, -8.0);
    assert_eq!(second.code.as_deref(), Some(&[0u32, 1, 2, 3][..]));

    let model_path = std::env::temp_dir().join(format!(
        "cyime_tail_model_{}.tmp",
        std::process::id()
    ));
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"CYTAIL1\0");
    for (key, choices) in [
        (key_jie, [30028u16, 31034, 23448, 0]),
        (bucket_one, [38754, 0, 0, 0]),
    ] {
        bytes.extend_from_slice(&key.to_le_bytes());
        for choice in choices {
            bytes.extend_from_slice(&choice.to_le_bytes());
        }
    }
    std::fs::write(&model_path, &bytes).unwrap();
    request.tail_rows = None;
    request.tail_model_path = Some(model_path.to_string_lossy().into_owned());
    let from_file = both_offer(&request).unwrap();
    assert_eq!(from_file, response);
    let _ = std::fs::remove_file(&model_path);

    let dpy = OfferFullPinyinTailsRequest {
        input: "nihkma".into(),
        syllables,
        readings: ["ni", "hao", "ma"].iter().map(ToString::to_string).collect(),
        double_pinyin: true,
        double_pinyin_keys: BTreeMap::from([
            ("ni".to_string(), vec![7]),
            ("hk".to_string(), vec![8]),
            ("ma".to_string(), vec![9]),
        ]),
        sentences: vec![Sentence {
            text: "你好吗".into(),
            components: vec![
                Component { text: "你".into(), code: vec![7], weight: -1.0 },
                Component { text: "好".into(), code: vec![8], weight: -1.0 },
                Component { text: "吗".into(), code: vec![9], weight: -1.0 },
            ],
            code: None,
            word_lengths: vec![2, 2, 2],
            start: 0,
            weight: -3.0,
        }],
        tail_rows: Some(vec![TailRow {
            key: 352u64 << 16,
            choices: vec![21527, 22043, 0, 0],
        }]),
        tail_model_path: None,
    };
    let response = both_offer(&dpy).unwrap();
    let texts: Vec<&str> = response.sentences.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, vec!["你好吗", "你好嘛"]);
    assert_eq!(response.sentences[1].components.len(), 3);
    assert_eq!(response.sentences[1].components[2].text, "嘛");
}

#[test]
fn ngram_model_matches_native_and_expected_scores() {
    let raw = build_v2_model();
    let model = NgramModel::from_bytes(raw.clone()).expect("valid v2 model");
    assert_eq!(model.version(), 2);
    assert_eq!(model.words(), 4);
    assert_eq!(model.bos(), 0);
    assert_eq!(model.eos(), 1);
    assert_eq!(model.id("的".as_bytes()), 0);
    assert_eq!(model.id("你".as_bytes()), 1);
    assert_eq!(model.id("好".as_bytes()), 2);
    assert_eq!(model.id("世界".as_bytes()), 3);
    assert_eq!(model.id("不存在".as_bytes()), -1);
    near(model.start(2, false), -1.0);
    near(model.start(2, true), -2.0);
    near(model.start(K_UNSEEN, false), -6.0);
    near(model.log_prob(0, 1), -1.0);
    near(model.log_prob(1, 2), -1.5);
    near(model.log_prob(2, 3), -0.5);
    near(model.log_prob(1, K_UNSEEN), -5.3);
    near(model.log_prob(3, 3), -1.1);
    near(model.log_prob3(0, 1, 2), -0.7);
    near(model.log_prob3(0, 1, 0), -3.6);
    assert_eq!(model.decompose("你好世界"), vec![1, 2, 3]);
    near(model.text_log_prob("好", false), -1.0);
    near(model.text_log_prob("好好", false), -3.5);
    near(model.text_log_prob("好", true), -2.0);
    near(model.text_log_prob("好好", true), -4.5);
    near(model.text_log_prob("你好好", false), -7.5);
    assert_eq!(model.text_log_prob("好好", false), model.text_log_prob("好好", false));
    assert!(NgramModel::from_bytes(vec![0u8; 128]).is_none());
    assert!(NgramModel::from_bytes(raw[..64].to_vec()).is_none());

    let model_path = std::env::temp_dir().join(format!(
        "cyime_ngram_model_{}.tmp",
        std::process::id()
    ));
    std::fs::write(&model_path, &raw).unwrap();
    let path_string = model_path.to_string_lossy().into_owned();
    for (texts, sentence_start, expected) in [
        (vec!["好好".to_string(), "不存在".to_string()], false, vec![-3.5, -16.0]),
        (vec!["好好".to_string()], true, vec![-4.5]),
    ] {
        let request = SentenceRescoreRequest {
            model_path: path_string.clone(),
            texts,
            sentence_start,
        };
        let portable_result = portable::sentence_rescore_scores(&request).unwrap();
        let native_result = ffi::sentence_rescore_scores(&request).unwrap();
        assert_eq!(portable_result.scores.len(), expected.len());
        for (got, want) in portable_result.scores.iter().zip(&expected) {
            near(got.unwrap(), *want);
        }
        assert_eq!(portable_result.scores, native_result.scores);
    }
    let _ = std::fs::remove_file(&model_path);

    let absent = SentenceRescoreRequest {
        model_path: std::env::temp_dir()
            .join(format!("cyime_absent_model_{}.tmp", std::process::id()))
            .to_string_lossy()
            .into_owned(),
        texts: vec!["好好".into()],
        sentence_start: false,
    };
    assert_eq!(
        portable::sentence_rescore_scores(&absent),
        Err(NativeError::ModelUnavailable)
    );
    assert_eq!(
        ffi::sentence_rescore_scores(&absent),
        Err(NativeError::ModelUnavailable)
    );
}

#[test]
fn request_validation_matches_native() {
    let huge_end = both_aux(&FullPinyinAuxRequest {
        syllables: vec!["a".into()],
        checks: vec![AuxCheck {
            input: "a".into(),
            end: Some(1u64 << 40),
        }],
    });
    assert_eq!(huge_end, Err(NativeError::Request("bad check 'end'".into())));

    let bad_start = both_offer(&OfferFullPinyinTailsRequest {
        input: "ni".into(),
        syllables: vec![],
        readings: vec![],
        double_pinyin: false,
        double_pinyin_keys: BTreeMap::new(),
        sentences: vec![Sentence {
            text: "你".into(),
            components: vec![],
            code: None,
            word_lengths: vec![],
            start: 1u64 << 40,
            weight: 0.0,
        }],
        tail_rows: None,
        tail_model_path: None,
    });
    assert_eq!(bad_start, Err(NativeError::Request("bad sentence 'start'".into())));
}

fn candidate(text: &str, index: i32) -> Candidate {
    Candidate {
        text: text.to_string(),
        engine_index: Some(index),
        ..Candidate::default()
    }
}

#[test]
fn native_rescorer_vocab_reorders_stably() {
    let rescorer = NativeRescorer::default().with_vocab(HashMap::from([
        ("你".to_string(), 10.0),
        ("好".to_string(), 5.0),
    ]));
    assert!(rescorer.is_active() && rescorer.has_vocab() && rescorer.vocab_len() == 2);
    let mut candidates = vec![
        candidate("好", 0),
        candidate("你", 1),
        candidate("世界", 2),
        candidate("你好", 3),
    ];
    // 世界 and 你好 are OOV and share the baseline (min weight - 1 = 4.0).
    near(rescorer.score_text("世界").unwrap(), 4.0);
    rescorer.rescore_candidates("nihao", "luna_pinyin", &mut candidates);
    let texts: Vec<&str> = candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, vec!["你", "好", "世界", "你好"]);
    let engines: Vec<Option<i32>> = candidates.iter().map(|c| c.engine_index).collect();
    assert_eq!(engines, vec![Some(1), Some(0), Some(2), Some(3)]);

    let mut tied = vec![candidate("世界", 0), candidate("你好", 1)];
    rescorer.rescore_candidates("nihao", "luna_pinyin", &mut tied);
    assert_eq!(tied[0].text, "世界");
    assert_eq!(tied[1].text, "你好");
}

#[test]
fn native_rescorer_schema_and_noop_rules() {
    let noop = NativeRescorer::default();
    assert!(!noop.is_active());
    let mut candidates = vec![candidate("好", 0), candidate("你", 1)];
    noop.rescore_candidates("ni", "luna_pinyin", &mut candidates);
    assert_eq!(candidates[0].text, "好");

    let rescorer = NativeRescorer::default().with_vocab(HashMap::from([("你".to_string(), 9.0)]));
    for schema in ["t9_pinyin", "t9_pinyin", "bopomofo"] {
        let mut list = vec![candidate("好", 0), candidate("你", 1)];
        rescorer.rescore_candidates("ni", schema, &mut list);
        assert_eq!(list[0].text, "好", "schema {schema} should be untouched");
    }
    let mut english = vec![candidate("好", 0), candidate("你", 1)];
    rescorer.rescore_candidates("ni", "double_pinyin_flypy", &mut english);
    assert_eq!(english[0].text, "你");

    let mut single = vec![candidate("好", 0)];
    rescorer.rescore_candidates("ni", "double_pinyin_flypy", &mut single);
    assert_eq!(single[0].text, "好");
}

#[test]
fn native_rescorer_ngram_and_vocab_combine() {
    let model = NgramModel::from_bytes(build_v2_model()).unwrap();
    let rescorer = NativeRescorer::with_ngram_model(model).with_vocab(HashMap::from([(
        "好".to_string(),
        100.0,
    )]));
    assert!(rescorer.has_ngram_model() && rescorer.has_vocab());
    near(rescorer.score_text("好").unwrap(), 99.0);
    near(rescorer.score_text("好好").unwrap(), -3.5 + 99.0);
    near(rescorer.score_text("不存在").unwrap(), -16.0 + 99.0);
    let mut candidates = vec![
        candidate("不存在", 0),
        candidate("好好", 1),
        candidate("好", 2),
    ];
    rescorer.rescore_candidates("nihao", "luna_pinyin", &mut candidates);
    let texts: Vec<&str> = candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, vec!["好", "好好", "不存在"]);
}

#[test]
fn native_rescorer_loads_files_from_models_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("t9_rerank.vocab"), "# comment\n你 3\n好\n世界 -1.5\n").unwrap();
    let parsed = parse_vocab("# comment\n你 3\n好\n世界 -1.5\n");
    assert_eq!(parsed.get("你"), Some(&3.0));
    assert_eq!(parsed.get("好"), Some(&-1.0));
    assert_eq!(parsed.get("世界"), Some(&-1.5));

    let vocab_only = NativeRescorer::new(dir.path());
    assert!(vocab_only.has_vocab() && !vocab_only.has_ngram_model());

    std::fs::write(dir.path().join("t9_ngram.lm"), build_v2_model()).unwrap();
    let both = NativeRescorer::new(dir.path());
    assert!(both.has_vocab() && both.has_ngram_model());
    near(both.score_text("好").unwrap(), -1.0 + -1.0);

    let missing = NativeRescorer::new(dir.path().join("does-not-exist"));
    assert!(!missing.is_active());
    let mut candidates = vec![candidate("b", 0), candidate("a", 1)];
    missing.rescore_candidates("x", "luna_pinyin", &mut candidates);
    assert_eq!(candidates[0].text, "b");

    let parsed_empty = parse_vocab("\n# only comments\n");
    assert!(parsed_empty.is_empty());
}
