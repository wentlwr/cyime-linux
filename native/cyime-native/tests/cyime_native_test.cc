#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <set>
#include <string>
#include <unordered_set>
#include <vector>

#include "algebra.h"
#include "algebra_by_part.h"
#include "cyime_native.h"
#include "full_pinyin_aux.h"
#include "full_pinyin_tail.h"
#include "json.h"
#include "sentence_score.h"
#include "spelling.h"

#define CHECK(condition)                                                          \
  do {                                                                            \
    if (!(condition)) {                                                           \
      std::fprintf(stderr, "CHECK failed at %s:%d: %s\n", __FILE__, __LINE__,     \
                   #condition);                                                   \
      std::abort();                                                               \
    }                                                                             \
  } while (0)

namespace {

const char* kSyllables =
    "a ai an ang ao ba bai ban bang bao bei ben beng bi bian biao bie bin bing bo bu ca cai can cang cao ce cen "
    "ceng cha chai chan chang chao che chen cheng chi chong chou chu chua chuai chuan chuang chui chun chuo ci "
    "cong cou cu cuan cui cun cuo da dai dan dang dao de dei den deng di dia dian diao die ding diu dong dou du "
    "duan dui dun duo e ei en eng er fa fan fang fei fen feng fo fou fu ga gai gan gang gao ge gei gen geng gong "
    "gou gu gua guai guan guang gui gun guo ha hai han hang hao he hei hen heng hm hng hong hou hu hua huai huan "
    "huang hui hun huo ji jia jian jiang jiao jie jin jing jiong jiu ju juan jue jun ka kai kan kang kao ke kei "
    "ken keng kong kou ku kua kuai kuan kuang kui kun kuo la lai lan lang lao le lei leng li lia lian liang liao "
    "lie lin ling liu lo long lou lu luan lun luo lv lve m ma mai man mang mao me mei men meng mi mian miao mie "
    "min ming miu mo mou mu n na nai nan nang nao ne nei nen neng ng ni nian niang niao nie nin ning niu nong "
    "nou nu nuan nun nuo nv nve o ou pa pai pan pang pao pei pen peng pi pian piao pie pin ping po pou pu qi qia "
    "qian qiang qiao qie qin qing qiong qiu qu quan que qun ran rang rao re ren reng ri rong rou ru rua ruan rui "
    "run ruo sa sai san sang sao se sen seng sha shai shan shang shao she shei shen sheng shi shou shu shua shuai "
    "shuan shuang shui shun shuo si song sou su suan sui sun suo ta tai tan tang tao te tei teng ti tian tiao tie "
    "ting tong tou tu tuan tui tun tuo wa wai wan wang wei wen weng wo wu xi xia xian xiang xiao xie xin xing "
    "xiong xiu xu xuan xue xun ya yan yang yao ye yi yin ying yo yong you yu yuan yue yun za zai zan zang zao ze "
    "zei zen zeng zha zhai zhan zhang zhao zhe zhei zhen zheng zhi zhong zhou zhu zhua zhuai zhuan zhuang zhui "
    "zhun zhuo zi zong zou zu zuan zui zun zuo";

std::vector<std::string> SyllableList() {
  std::vector<std::string> out;
  const char* p = kSyllables;
  while (*p) {
    const char* q = p;
    while (*q && *q != ' ') ++q;
    out.emplace_back(p, q);
    p = *q ? q + 1 : q;
  }
  return out;
}

std::string SyllableJsonArray() {
  std::string out = "[";
  bool first = true;
  for (const auto& s : SyllableList()) {
    if (!first) out += ",";
    first = false;
    out += "\"" + s + "\"";
  }
  out += "]";
  return out;
}

std::unordered_set<std::string> SyllableSet() {
  const auto list = SyllableList();
  return std::unordered_set<std::string>(list.begin(), list.end());
}

cyime::json::Value CallJson(cyime_native_buffer (*fn)(const char*), const std::string& request) {
  cyime_native_buffer buffer = fn(request.c_str());
  CHECK(buffer.data != nullptr);
  cyime::json::Value value;
  std::string error;
  const bool ok = cyime::json::Parse(std::string(buffer.data, buffer.len), &value, &error);
  cyime_native_free(buffer);
  CHECK(ok);
  CHECK(value.is_object());
  return value;
}

bool Types(const cyime::algo::Script& script, const std::string& typed,
           const std::string& syllable) {
  auto found = script.find(typed);
  if (found == script.end()) return false;
  for (const auto& spelling : found->second) {
    if (spelling.str == syllable) return true;
  }
  return false;
}

void TestAlgebraByPart() {
  using cyime::algo::Projection;
  using cyime::algo::Script;
  const std::set<std::string> syllables = {"ri'fei", "ju'zhong'ju", "ju", "e'ri"};
  {
    Projection p;
    CHECK(p.Load({"derive/^([jqxy])u$/$1v/", "xform/^zhong$/vs/", "xform/^fei$/fw/"}));
    Script script;
    CHECK(cyime::algebra::ApplyAlgebraByPart(p, syllables, "'", &script));
    CHECK(Types(script, "rifw", "ri'fei"));
    for (const char* typed : {"juvsju", "jvvsju", "juvsjv", "jvvsjv"}) {
      CHECK(Types(script, typed, "ju'zhong'ju"));
    }
    CHECK(Types(script, "ju", "ju") && Types(script, "jv", "ju"));
    CHECK(Types(script, "eri", "e'ri"));
    CHECK(script.size() == 8);
    for (const auto& entry : script) CHECK(entry.first.find('\'') == std::string::npos);
  }
  {
    Projection p;
    CHECK(p.Load({"erase/^e$/", "xform/^fei$/fw/"}));
    Script script;
    CHECK(cyime::algebra::ApplyAlgebraByPart(p, syllables, "'", &script));
    CHECK(!Types(script, "ri", "e'ri") && !Types(script, "eri", "e'ri"));
  }
  {
    Projection p;
    CHECK(p.Load({"xform/^zzz$/y/"}));
    Script script;
    CHECK(!cyime::algebra::ApplyAlgebraByPart(p, syllables, "'", &script) && script.empty());
  }
  {
    Projection p;
    CHECK(!p.Load({"xlit/ab/c/"}));
  }
  {
    using cyime::algo::SpellingType;
    Projection p;
    CHECK(p.Load({"xform/^zh/z/", "fuzz/^ch/c/", "abbrev/^([a-z]).+$/$1/"}));
    Script script;
    const std::set<std::string> list = {"chong", "zhong"};
    CHECK(cyime::algebra::ApplyAlgebraByPart(p, list, "'", &script));
    CHECK(script.size() == 5);
    auto chong = script.find("chong");
    CHECK(chong != script.end() && chong->second.size() == 1);
    CHECK(chong->second[0].properties.type == SpellingType::kNormal);
    auto cong = script.find("cong");
    CHECK(cong != script.end() && cong->second.size() == 1);
    CHECK(cong->second[0].str == "chong");
    CHECK(cong->second[0].properties.type == SpellingType::kFuzzy);
    CHECK(std::fabs(cong->second[0].properties.credibility + 0.6931471805599453) < 1e-12);
    auto c = script.find("c");
    CHECK(c != script.end() && c->second.size() == 1);
    CHECK(c->second[0].properties.type == SpellingType::kAbbreviation);
    CHECK(std::fabs(c->second[0].properties.credibility + 0.6931471805599453) < 1e-12);
    CHECK(Types(script, "zong", "zhong"));
    CHECK(Types(script, "z", "zhong"));
  }
}

void TestFullPinyinAux() {
  const auto set = SyllableSet();
  const auto list = SyllableList();
  auto spelling = [&](const std::string& input) {
    return [&, input](size_t pos, size_t len) {
      return pos <= input.size() && len <= input.size() - pos &&
             set.count(input.substr(pos, len)) != 0;
    };
  };
  auto starts = [&](const std::string& code) {
    for (const auto& s : list) {
      if (s.size() >= code.size() && s.compare(0, code.size(), code) == 0) return true;
    }
    return false;
  };
  auto expect_shape = [&](const std::string& input, size_t pinyin, const std::string& code) {
    cyime::full_pinyin_aux::TrailingShape shape;
    CHECK(cyime::full_pinyin_aux::FindTrailingShape(input, spelling(input), starts, &shape));
    CHECK(shape.pinyin_length == pinyin);
    CHECK(shape.code == code);
  };
  auto expect_pinyin = [&](const std::string& input) {
    cyime::full_pinyin_aux::TrailingShape shape;
    CHECK(!cyime::full_pinyin_aux::FindTrailingShape(input, spelling(input), starts, &shape));
  };
  expect_shape("xiaold", 4, "ld");
  expect_shape("haonz", 3, "nz");
  expect_shape("wopd", 2, "pd");
  expect_shape("xiaoow", 4, "ow");
  expect_shape("haodk", 3, "dk");
  expect_shape("haokv", 3, "kv");
  expect_shape("woft", 2, "ft");
  expect_shape("woib", 2, "ib");
  expect_shape("nihaonz", 5, "nz");
  expect_shape("xi'anld", 5, "ld");
  {
    cyime::full_pinyin_aux::TrailingShape shape;
    CHECK(cyime::full_pinyin_aux::FindTrailingShape("xianld", spelling("xianld"), starts, &shape));
    CHECK(shape.pinyin_length == 4 && shape.code == "ld");
    bool whole = false, tail = false;
    for (const auto& span : shape.last_syllables) {
      whole |= span.first == 0 && span.second == 4;
      tail |= span.first == 2 && span.second == 2;
    }
    CHECK(whole && tail);
  }
  for (const char* s : {"xian", "xiaoli", "nihao", "zhongguo", "xiaohua", "wode", "haoa", "xi'an", "women",
                        "xiaozh", "xiaoch", "xiaosh", "nihaoan", "xiaoji", "haoba", "woqi", "xiaoen",
                        "xld", "xnld", "zgld", "xiaxld", "ld", "a", "xiao'ld", "xiaoLD", "xiao;ld"}) {
    expect_pinyin(s);
  }

  for (const std::string input : {"xian", "xiaoli", "nihao", "zhongguo", "xiaohua", "wode", "haoa", "xi'an",
                                  "women", "nihaoan"}) {
    CHECK(cyime::full_pinyin_aux::SplitsIntoSyllables(input, input.size(), spelling(input)));
  }
  for (const std::string input : {"ld", "xld", "nih", "xiaozh", "nihaonz"}) {
    CHECK(!cyime::full_pinyin_aux::SplitsIntoSyllables(input, input.size(), spelling(input)));
  }
  const std::string with_sep = "ni'hao";
  auto sep = spelling(with_sep);
  CHECK(cyime::full_pinyin_aux::SplitsIntoSyllables(with_sep, with_sep.size(), sep));
  CHECK(cyime::full_pinyin_aux::SplitsIntoSyllables(with_sep, 3, sep));
  CHECK(!cyime::full_pinyin_aux::SplitsIntoSyllables(with_sep, 0, sep));
  CHECK(!cyime::full_pinyin_aux::SplitsIntoSyllables(with_sep, with_sep.size() + 1, sep));
  CHECK(!cyime::full_pinyin_aux::SplitsIntoSyllables("zh'hao", 2, spelling("zh'hao")));
}

template <typename T>
void Put(std::string* buf, size_t offset, T value) {
  CHECK(offset + sizeof(T) <= buf->size());
  std::memcpy(buf->data() + offset, &value, sizeof(T));
}

std::string BuildV2Model() {
  const uint32_t words = 4, eos = 1, bos = 0;
  const uint64_t bigrams = 4, trigrams = 1, cap = 16;
  std::string buf(552, '\0');
  std::memcpy(buf.data(), "CYT9NGR2", 8);
  Put<uint32_t>(&buf, 8, 2);
  Put<uint32_t>(&buf, 12, words);
  Put<uint32_t>(&buf, 16, eos);
  Put<uint32_t>(&buf, 20, bos);
  Put<uint64_t>(&buf, 24, bigrams);
  Put<uint64_t>(&buf, 32, trigrams);
  Put<uint64_t>(&buf, 40, cap);
  Put<float>(&buf, 48, -5.0f);
  Put<float>(&buf, 52, -6.0f);
  Put<uint64_t>(&buf, 56, 128);
  Put<uint64_t>(&buf, 64, 384);
  Put<uint64_t>(&buf, 72, 448);
  Put<uint64_t>(&buf, 80, 472);
  Put<uint64_t>(&buf, 88, 488);
  Put<uint64_t>(&buf, 96, 504);
  Put<uint64_t>(&buf, 104, 520);
  Put<uint64_t>(&buf, 112, 544);
  Put<uint64_t>(&buf, 120, 548);

  const char* vocab[] = {"的", "你", "好", "世界"};
  for (uint32_t i = 0; i < words; ++i) {
    const uint64_t hash = cyime::sentence_score::HashText(vocab[i], std::strlen(vocab[i]));
    uint64_t slot = hash & (cap - 1);
    while (true) {
      uint64_t existing = 0;
      std::memcpy(&existing, buf.data() + 128 + slot * 16, 8);
      if (!existing) break;
      slot = (slot + 1) & (cap - 1);
    }
    Put<uint64_t>(&buf, 128 + slot * 16, hash);
    Put<uint32_t>(&buf, 128 + slot * 16 + 8, i);
  }
  const float word_entries[4][3] = {
      {-3.0f, -4.0f, -0.2f}, {-2.0f, -3.0f, -0.3f}, {-2.0f, -1.0f, -0.5f}, {-1.0f, -0.5f, -0.1f}};
  for (uint32_t i = 0; i < words; ++i) {
    Put<float>(&buf, 384 + i * 16 + 0, word_entries[i][0]);
    Put<float>(&buf, 384 + i * 16 + 4, word_entries[i][1]);
    Put<float>(&buf, 384 + i * 16 + 8, word_entries[i][2]);
  }
  const uint32_t begin[5] = {0, 2, 3, 4, 4};
  const uint32_t next[4] = {1, 2, 2, 3};
  const float logp[4] = {-1.0f, -2.0f, -1.5f, -0.5f};
  const float backoff[4] = {-0.3f, -0.4f, -0.5f, -0.6f};
  const uint32_t tri_begin[5] = {0, 1, 1, 1, 1};
  for (size_t i = 0; i < 5; ++i) {
    Put<uint32_t>(&buf, 448 + i * 4, begin[i]);
    Put<uint32_t>(&buf, 520 + i * 4, tri_begin[i]);
  }
  for (size_t i = 0; i < 4; ++i) {
    Put<uint32_t>(&buf, 472 + i * 4, next[i]);
    Put<float>(&buf, 488 + i * 4, logp[i]);
    Put<float>(&buf, 504 + i * 4, backoff[i]);
  }
  Put<uint32_t>(&buf, 544, 2);
  Put<float>(&buf, 548, -0.7f);
  return buf;
}

bool Near(double a, double b) { return std::fabs(a - b) < 1e-5; }

void TestSentenceScore() {
  using cyime::sentence_score::NgramModel;
  NgramModel::ForgetOpened();
  const std::string raw = BuildV2Model();
  auto model = NgramModel::FromBytes(std::vector<char>(raw.begin(), raw.end()));
  CHECK(model != nullptr);
  CHECK(model->Version() == 2);
  CHECK(model->Words() == 4);
  CHECK(model->Bos() == 0 && model->Eos() == 1);
  CHECK(model->Id("的") == 0);
  CHECK(model->Id("你") == 1);
  CHECK(model->Id("好") == 2);
  CHECK(model->Id("世界") == 3);
  CHECK(model->Id("不存在") == -1);
  CHECK(Near(model->Start(2, false), -1.0));
  CHECK(Near(model->Start(2, true), -2.0));
  CHECK(Near(model->Start(NgramModel::kUnseen, false), -6.0));
  CHECK(Near(model->LogProb(0, 1), -1.0));
  CHECK(Near(model->LogProb(1, 2), -1.5));
  CHECK(Near(model->LogProb(2, 3), -0.5));
  CHECK(Near(model->LogProb(1, NgramModel::kUnseen), -5.3));
  CHECK(Near(model->LogProb(3, 3), -1.1));
  CHECK(Near(model->LogProb3(0, 1, 2), -0.7));
  CHECK(Near(model->LogProb3(0, 1, 0), -3.6));
  std::vector<int32_t> parts;
  model->Decompose("你好世界", &parts);
  CHECK(parts.size() == 3 && parts[0] == 1 && parts[1] == 2 && parts[2] == 3);
  CHECK(Near(model->TextLogProb("好"), -1.0));
  CHECK(Near(model->TextLogProb("好好"), -3.5));
  CHECK(Near(model->TextLogProb("好", true), -2.0));
  CHECK(Near(model->TextLogProb("好好", true), -4.5));
  CHECK(Near(model->TextLogProb("你好好"), -7.5));
  CHECK(Near(model->TextLogProb("好好"), model->TextLogProb("好好")));

  const std::string path = "cyime_native_test_model.tmp";
  {
    std::ofstream out(path, std::ios::binary);
    out.write(raw.data(), static_cast<std::streamsize>(raw.size()));
  }
  auto opened = NgramModel::Open(path);
  CHECK(opened != nullptr);
  CHECK(Near(opened->TextLogProb("好好"), -3.5));
  CHECK(NgramModel::Open("cyime_native_test_missing_model.tmp") == nullptr);
  std::remove(path.c_str());

  CHECK(NgramModel::FromBytes(std::vector<char>(128, '\0')) == nullptr);
  CHECK(NgramModel::FromBytes(std::vector<char>(raw.begin(), raw.begin() + 64)) == nullptr);
}

void TestNativeCInterface() {
  {
    const std::string request =
        "{\"rules\":[\"derive/^([jqxy])u$/$1v/\",\"xform/^zhong$/vs/\",\"xform/^fei$/fw/\"],"
        "\"syllables\":[\"ri'fei\",\"ju'zhong'ju\",\"ju\",\"e'ri\"],\"delimiter\":\"'\"}";
    const auto response = CallJson(cyime_algebra_by_part, request);
    CHECK(response.GetBool("ok", false));
    CHECK(response.GetBool("rules_loaded", false));
    CHECK(response.GetBool("applied", false));
    const auto* script = response.GetArray("script");
    CHECK(script != nullptr && script->size() == 8);
    bool found_rifw = false;
    for (const auto& entry : *script) {
      const auto* key = entry.GetString("key");
      CHECK(key != nullptr);
      if (*key == "rifw") {
        const auto* spellings = entry.GetArray("spellings");
        CHECK(spellings != nullptr && spellings->size() == 1);
        const auto* text = (*spellings)[0].GetString("text");
        CHECK(text != nullptr && *text == "ri'fei");
        const auto* kind = (*spellings)[0].GetString("kind");
        CHECK(kind != nullptr && *kind == "normal");
        found_rifw = true;
      }
    }
    CHECK(found_rifw);
  }
  {
    const std::string request = std::string("{\"rules\":[\"xlit/ab/c/\"],\"syllables\":[\"a\"]}");
    const auto response = CallJson(cyime_algebra_by_part, request);
    CHECK(response.GetBool("ok", false));
    CHECK(!response.GetBool("rules_loaded", true));
    CHECK(!response.GetBool("applied", true));
    const auto* script = response.GetArray("script");
    CHECK(script != nullptr && script->empty());
  }
  {
    const std::string request =
        "{\"syllables\":" + SyllableJsonArray() +
        ",\"checks\":[{\"input\":\"xiao\"},{\"input\":\"xiao'ld\"},{\"input\":\"xiao'ld\",\"end\":4},"
        "{\"input\":\"nihao\"},{\"input\":\"nih\"}]}";
    const auto response = CallJson(cyime_full_pinyin_aux, request);
    CHECK(response.GetBool("ok", false));
    const auto* results = response.GetArray("results");
    CHECK(results != nullptr && results->size() == 5);
    CHECK((*results)[0].is_bool() && (*results)[0].boolean);
    CHECK((*results)[1].is_bool() && !(*results)[1].boolean);
    CHECK((*results)[2].is_bool() && (*results)[2].boolean);
    CHECK((*results)[3].is_bool() && (*results)[3].boolean);
    CHECK((*results)[4].is_bool() && !(*results)[4].boolean);
  }
  {
    const std::string request =
        "{\"syllables\":" + SyllableJsonArray() +
        ",\"inputs\":[\"xianld\",\"xiao'ld\",\"ld\",\"xiaosh\"]}";
    const auto response = CallJson(cyime_full_pinyin_tail, request);
    CHECK(response.GetBool("ok", false));
    const auto* shapes = response.GetArray("shapes");
    CHECK(shapes != nullptr && shapes->size() == 4);
    CHECK((*shapes)[0].GetBool("matched", false));
    CHECK((*shapes)[0].GetString("code") != nullptr && *(*shapes)[0].GetString("code") == "ld");
    CHECK(!(*shapes)[1].GetBool("matched", true));
    CHECK(!(*shapes)[2].GetBool("matched", true));
    CHECK(!(*shapes)[3].GetBool("matched", true));
  }
  {
    const std::string key_jie = std::to_string(uint64_t{7538} << 16);
    const std::string bucket_one = std::to_string((uint64_t{7538} << 16) + 0x4E16);
    const std::string request =
        "{\"input\":\"nihaoshijie\",\"syllables\":" + SyllableJsonArray() +
        ",\"readings\":[\"ni\",\"hao\",\"shi\",\"jie\"],\"double_pinyin\":false,"
        "\"sentences\":[{\"text\":\"你好世界\",\"components\":["
        "{\"text\":\"你\",\"code\":[0],\"weight\":-2.0},{\"text\":\"好\",\"code\":[1],\"weight\":-2.0},"
        "{\"text\":\"世\",\"code\":[2],\"weight\":-2.0},{\"text\":\"界\",\"code\":[3],\"weight\":-2.0}],"
        "\"word_lengths\":[2,3,3,3],\"start\":5,\"weight\":-8.0}],"
        "\"tail_rows\":[{\"key\":" + key_jie + ",\"choices\":[30028,31034,23448,0]},"
        "{\"key\":" + bucket_one + ",\"choices\":[38754,0,0,0]}]}";
    const auto response = CallJson(cyime_offer_full_pinyin_tails, request);
    CHECK(response.GetBool("ok", false));
    const auto* sentences = response.GetArray("sentences");
    CHECK(sentences != nullptr && sentences->size() == 3);
    const auto* first_text = (*sentences)[0].GetString("text");
    const auto* second_text = (*sentences)[1].GetString("text");
    const auto* third_text = (*sentences)[2].GetString("text");
    CHECK(first_text != nullptr && *first_text == "你好世界");
    CHECK(second_text != nullptr && *second_text == "你好世面");
    CHECK(third_text != nullptr && *third_text == "你好世示");
    const auto* second = (*sentences)[1].GetArray("components");
    CHECK(second != nullptr && second->size() == 4);
    const auto* last_text = (*second)[3].GetString("text");
    CHECK(last_text != nullptr && *last_text == "面");
    const auto* lengths = (*sentences)[1].GetArray("word_lengths");
    CHECK(lengths != nullptr && lengths->size() == 4);
    CHECK((*lengths)[0].number == 2 && (*lengths)[1].number == 3 && (*lengths)[2].number == 3 &&
          (*lengths)[3].number == 3);
    const auto* start = (*sentences)[1].Find("start");
    CHECK(start != nullptr && start->number == 5);
    const auto* weight = (*sentences)[1].Find("weight");
    CHECK(weight != nullptr && Near(weight->number, -8.0));
  }
  {
    const std::string bucket_one = std::to_string((uint64_t{352} << 16) + 0x597D);
    const std::string key_ma = std::to_string(uint64_t{352} << 16);
    const std::string request =
        "{\"input\":\"nihkma\",\"syllables\":" + SyllableJsonArray() +
        ",\"readings\":[\"ni\",\"hao\",\"ma\"],\"double_pinyin\":true,"
        "\"double_pinyin_keys\":{\"ni\":[7],\"hk\":[8],\"ma\":[9]},"
        "\"sentences\":[{\"text\":\"你好吗\",\"components\":["
        "{\"text\":\"你\",\"code\":[7],\"weight\":-1.0},{\"text\":\"好\",\"code\":[8],\"weight\":-1.0},"
        "{\"text\":\"吗\",\"code\":[9],\"weight\":-1.0}],"
        "\"word_lengths\":[2,2,2],\"weight\":-3.0}],"
        "\"tail_rows\":[{\"key\":" + key_ma + ",\"choices\":[21527,22043,0,0]}]}";
    const auto response = CallJson(cyime_offer_full_pinyin_tails, request);
    CHECK(response.GetBool("ok", false));
    const auto* sentences = response.GetArray("sentences");
    CHECK(sentences != nullptr && sentences->size() == 2);
    const auto* alt_text = (*sentences)[1].GetString("text");
    CHECK(alt_text != nullptr && *alt_text == "你好嘛");
    const auto* components = (*sentences)[1].GetArray("components");
    CHECK(components != nullptr && components->size() == 3);
    const auto* last_text = (*components)[2].GetString("text");
    CHECK(last_text != nullptr && *last_text == "嘛");
    CHECK(bucket_one != key_ma);
  }
  {
    const std::string raw = BuildV2Model();
    const std::string path = "cyime_native_test_model_api.tmp";
    {
      std::ofstream out(path, std::ios::binary);
      out.write(raw.data(), static_cast<std::streamsize>(raw.size()));
    }
    const std::string request =
        "{\"model_path\":\"" + path + "\",\"texts\":[\"好好\",\"不存在\"]}";
    const auto response = CallJson(cyime_sentence_rescore_scores, request);
    CHECK(response.GetBool("ok", false));
    const auto* scores = response.GetArray("scores");
    CHECK(scores != nullptr && scores->size() == 2);
    CHECK((*scores)[0].is_number() && Near((*scores)[0].number, -3.5));
    CHECK((*scores)[1].is_number() && Near((*scores)[1].number, -16.0));
    cyime_sentence_forget_models();
    std::remove(path.c_str());
  }
  {
    const std::string request =
        "{\"model_path\":\"cyime_native_test_absent.tmp\",\"texts\":[\"好好\"]}";
    const auto response = CallJson(cyime_sentence_rescore_scores, request);
    CHECK(!response.GetBool("ok", true));
    const auto* error = response.GetString("error");
    CHECK(error != nullptr && *error == "model_unavailable");
  }
  {
    const std::string request = "{\"syllables\":[\"a\"],\"checks\":[{\"input\":\"a\",\"end\":5}]}";
    const auto response = CallJson(cyime_full_pinyin_aux, request);
    CHECK(response.GetBool("ok", false));
    const auto* results = response.GetArray("results");
    CHECK(results != nullptr && results->size() == 1);
    CHECK((*results)[0].is_bool() && !(*results)[0].boolean);
  }
}

}  // namespace

int main() {
  TestAlgebraByPart();
  TestFullPinyinAux();
  TestSentenceScore();
  TestNativeCInterface();
  std::printf("OK cyime_native_test\n");
  return 0;
}
