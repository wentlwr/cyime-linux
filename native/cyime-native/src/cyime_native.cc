#include "cyime_native.h"

#include <cmath>
#include <cstdlib>
#include <cstring>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <unordered_set>
#include <vector>

#include "algebra_by_part.h"
#include "full_pinyin_aux.h"
#include "full_pinyin_tail.h"
#include "json.h"
#include "sentence_score.h"

namespace {

using cyime::json::Value;

cyime_native_buffer ToBuffer(const std::string& text) {
  cyime_native_buffer buffer{nullptr, 0};
  char* data = static_cast<char*>(std::malloc(text.size() + 1));
  if (!data) return buffer;
  std::memcpy(data, text.data(), text.size());
  data[text.size()] = '\0';
  buffer.data = data;
  buffer.len = text.size();
  return buffer;
}

Value MakeError(const std::string& message) {
  Value v = Value::Object();
  v.Set("ok", Value::Bool(false));
  v.Set("error", Value::String(message));
  return v;
}

Value MakeOk() {
  Value v = Value::Object();
  v.Set("ok", Value::Bool(true));
  return v;
}

bool ParseRequest(const char* request, Value* out, std::string* error) {
  if (!request) {
    *error = "null request";
    return false;
  }
  std::string parse_error;
  if (!cyime::json::Parse(request, out, &parse_error)) {
    *error = parse_error;
    return false;
  }
  if (!out->is_object()) {
    *error = "request must be a json object";
    return false;
  }
  return true;
}

bool ReadStringArray(const Value& obj, const char* key, std::vector<std::string>* out,
                     std::string* error) {
  const auto* arr = obj.GetArray(key);
  if (!arr) {
    *error = std::string("missing array '") + key + "'";
    return false;
  }
  out->clear();
  for (const auto& item : *arr) {
    if (!item.is_string()) {
      *error = std::string("array '") + key + "' must hold strings";
      return false;
    }
    out->push_back(item.string);
  }
  return true;
}

bool ReadUint(const Value& value, uint64_t max, uint64_t* out) {
  if (!value.is_number()) return false;
  const double n = value.number;
  if (!(n >= 0) || n != std::floor(n) || n > static_cast<double>(max)) return false;
  *out = static_cast<uint64_t>(n);
  return true;
}

bool ReadUintArray(const Value& obj, const char* key, uint64_t max, std::vector<uint64_t>* out,
                   std::string* error) {
  const auto* arr = obj.GetArray(key);
  if (!arr) {
    *error = std::string("missing array '") + key + "'";
    return false;
  }
  out->clear();
  for (const auto& item : *arr) {
    uint64_t n = 0;
    if (!ReadUint(item, max, &n)) {
      *error = std::string("array '") + key + "' must hold non-negative integers";
      return false;
    }
    out->push_back(n);
  }
  return true;
}

bool ReadU32Array(const Value& obj, const char* key, std::vector<uint32_t>* out,
                  std::string* error) {
  std::vector<uint64_t> raw;
  if (!ReadUintArray(obj, key, 0xFFFFFFFFULL, &raw, error)) return false;
  out->clear();
  for (uint64_t n : raw) out->push_back(static_cast<uint32_t>(n));
  return true;
}

const char* SpellingKindName(cyime::algo::SpellingType type) {
  using cyime::algo::SpellingType;
  switch (type) {
    case SpellingType::kNormal: return "normal";
    case SpellingType::kFuzzy: return "fuzzy";
    case SpellingType::kAbbreviation: return "abbreviation";
    case SpellingType::kCompletion: return "completion";
    case SpellingType::kAmbiguous: return "ambiguous";
    case SpellingType::kInvalid: return "invalid";
  }
  return "invalid";
}

Value HandleAlgebraByPart(const Value& req) {
  std::string error;
  std::vector<std::string> rules;
  std::vector<std::string> syllables;
  if (!ReadStringArray(req, "rules", &rules, &error)) return MakeError(error);
  if (!ReadStringArray(req, "syllables", &syllables, &error)) return MakeError(error);
  const std::string* delimiter_ptr = req.GetString("delimiter");
  const std::string delimiter = delimiter_ptr ? *delimiter_ptr : std::string("'");

  cyime::algo::Projection projection;
  const bool rules_loaded = projection.Load(rules);
  bool applied = false;
  cyime::algo::Script script;
  if (rules_loaded) {
    const std::set<std::string> syllable_set(syllables.begin(), syllables.end());
    applied = cyime::algebra::ApplyAlgebraByPart(projection, syllable_set, delimiter, &script);
  }

  Value resp = MakeOk();
  resp.Set("rules_loaded", Value::Bool(rules_loaded));
  resp.Set("applied", Value::Bool(applied));
  Value entries = Value::Array();
  for (const auto& entry : script) {
    Value item = Value::Object();
    item.Set("key", Value::String(entry.first));
    Value spellings = Value::Array();
    for (const auto& spelling : entry.second) {
      Value sp = Value::Object();
      sp.Set("text", Value::String(spelling.str));
      sp.Set("kind", Value::String(SpellingKindName(spelling.properties.type)));
      sp.Set("end_pos", Value::Number(static_cast<double>(spelling.properties.end_pos)));
      sp.Set("credibility", Value::Number(spelling.properties.credibility));
      sp.Set("tips", Value::String(spelling.properties.tips));
      sp.Set("is_correction", Value::Bool(spelling.properties.is_correction));
      spellings.Push(std::move(sp));
    }
    item.Set("spellings", std::move(spellings));
    entries.Push(std::move(item));
  }
  resp.Set("script", std::move(entries));
  return resp;
}

Value HandleFullPinyinAux(const Value& req) {
  std::string error;
  std::vector<std::string> syllables;
  if (!ReadStringArray(req, "syllables", &syllables, &error)) return MakeError(error);
  const auto* checks = req.GetArray("checks");
  if (!checks) return MakeError("missing array 'checks'");
  const std::unordered_set<std::string> syllable_set(syllables.begin(), syllables.end());

  Value results = Value::Array();
  for (const auto& check : *checks) {
    if (!check.is_object()) return MakeError("check must be an object");
    const std::string* input_ptr = check.GetString("input");
    if (!input_ptr) return MakeError("check missing 'input'");
    const std::string& input = *input_ptr;
    size_t end = input.size();
    if (const auto* end_value = check.Find("end")) {
      if (!end_value->is_null()) {
        uint64_t n = 0;
        if (!ReadUint(*end_value, 1ULL << 30, &n)) return MakeError("bad check 'end'");
        end = static_cast<size_t>(n);
      }
    }
    auto spelling = [&](size_t pos, size_t len) {
      return pos <= input.size() && len <= input.size() - pos &&
             syllable_set.count(input.substr(pos, len)) != 0;
    };
    results.Push(Value::Bool(cyime::full_pinyin_aux::SplitsIntoSyllables(input, end, spelling)));
  }
  Value resp = MakeOk();
  resp.Set("results", std::move(results));
  return resp;
}

Value HandleFullPinyinTail(const Value& req) {
  std::string error;
  std::vector<std::string> syllables;
  std::vector<std::string> inputs;
  if (!ReadStringArray(req, "syllables", &syllables, &error)) return MakeError(error);
  if (!ReadStringArray(req, "inputs", &inputs, &error)) return MakeError(error);
  const std::unordered_set<std::string> syllable_set(syllables.begin(), syllables.end());

  Value shapes = Value::Array();
  for (const std::string& input : inputs) {
    auto spelling = [&](size_t pos, size_t len) {
      return pos <= input.size() && len <= input.size() - pos &&
             syllable_set.count(input.substr(pos, len)) != 0;
    };
    auto starts_syllable = [&](const std::string& code) {
      for (const std::string& s : syllables) {
        if (s.size() >= code.size() && s.compare(0, code.size(), code) == 0) return true;
      }
      return false;
    };
    cyime::full_pinyin_aux::TrailingShape shape;
    Value item = Value::Object();
    if (cyime::full_pinyin_aux::FindTrailingShape(input, spelling, starts_syllable, &shape)) {
      item.Set("matched", Value::Bool(true));
      item.Set("pinyin_length", Value::Number(static_cast<double>(shape.pinyin_length)));
      item.Set("code", Value::String(shape.code));
      Value last = Value::Array();
      for (const auto& span : shape.last_syllables) {
        Value pair = Value::Array();
        pair.Push(Value::Number(static_cast<double>(span.first)));
        pair.Push(Value::Number(static_cast<double>(span.second)));
        last.Push(std::move(pair));
      }
      item.Set("last_syllables", std::move(last));
    } else {
      item.Set("matched", Value::Bool(false));
    }
    shapes.Push(std::move(item));
  }
  Value resp = MakeOk();
  resp.Set("shapes", std::move(shapes));
  return resp;
}

bool ParseSentence(const Value& v, cyime::full_pinyin_tail::Sentence* out, std::string* error) {
  if (!v.is_object()) {
    *error = "sentence must be an object";
    return false;
  }
  const std::string* text = v.GetString("text");
  if (!text) {
    *error = "sentence missing 'text'";
    return false;
  }
  out->text = *text;
  const auto* components = v.GetArray("components");
  if (!components) {
    *error = "sentence missing 'components'";
    return false;
  }
  out->components.clear();
  out->code.clear();
  for (const auto& cv : *components) {
    if (!cv.is_object()) {
      *error = "component must be an object";
      return false;
    }
    cyime::full_pinyin_tail::Component component;
    const std::string* ct = cv.GetString("text");
    if (!ct) {
      *error = "component missing 'text'";
      return false;
    }
    component.text = *ct;
    if (cv.Find("code")) {
      if (!ReadU32Array(cv, "code", &component.code, error)) return false;
    }
    if (const auto* w = cv.Find("weight")) {
      if (w->is_number()) component.weight = w->number;
    }
    out->components.push_back(std::move(component));
  }
  if (v.Find("code")) {
    if (!ReadU32Array(v, "code", &out->code, error)) return false;
  } else {
    for (const auto& component : out->components) {
      out->code.insert(out->code.end(), component.code.begin(), component.code.end());
    }
  }
  std::vector<uint64_t> lengths;
  if (!ReadUintArray(v, "word_lengths", 1ULL << 30, &lengths, error)) return false;
  out->word_lengths.clear();
  for (uint64_t n : lengths) out->word_lengths.push_back(static_cast<size_t>(n));
  out->start = 0;
  if (const auto* sv = v.Find("start")) {
    uint64_t n = 0;
    if (!ReadUint(*sv, 1ULL << 30, &n)) {
      *error = "bad sentence 'start'";
      return false;
    }
    out->start = static_cast<size_t>(n);
  }
  out->weight = v.GetNumber("weight", 0.0);
  return true;
}

Value DumpSentence(const cyime::full_pinyin_tail::Sentence& s) {
  Value v = Value::Object();
  v.Set("text", Value::String(s.text));
  Value components = Value::Array();
  for (const auto& c : s.components) {
    Value cv = Value::Object();
    cv.Set("text", Value::String(c.text));
    Value code = Value::Array();
    for (uint32_t id : c.code) code.Push(Value::Number(static_cast<double>(id)));
    cv.Set("code", std::move(code));
    cv.Set("weight", Value::Number(c.weight));
    components.Push(std::move(cv));
  }
  v.Set("components", std::move(components));
  Value code = Value::Array();
  for (uint32_t id : s.code) code.Push(Value::Number(static_cast<double>(id)));
  v.Set("code", std::move(code));
  Value lengths = Value::Array();
  for (size_t n : s.word_lengths) lengths.Push(Value::Number(static_cast<double>(n)));
  v.Set("word_lengths", std::move(lengths));
  v.Set("start", Value::Number(static_cast<double>(s.start)));
  v.Set("weight", Value::Number(s.weight));
  return v;
}

Value HandleOfferFullPinyinTails(const Value& req) {
  std::string error;
  const std::string* input_ptr = req.GetString("input");
  if (!input_ptr) return MakeError("missing 'input'");
  std::vector<std::string> syllables;
  if (!ReadStringArray(req, "syllables", &syllables, &error)) return MakeError(error);
  std::vector<std::string> readings;
  if (!ReadStringArray(req, "readings", &readings, &error)) return MakeError(error);
  const bool double_pinyin = req.GetBool("double_pinyin", false);

  cyime::full_pinyin_tail::DoublePinyinKeys keys;
  if (const auto* kv = req.Find("double_pinyin_keys")) {
    if (!kv->is_object()) return MakeError("'double_pinyin_keys' must be an object");
    for (const auto& member : kv->object) {
      Value holder = Value::Object();
      holder.Set("ids", member.second);
      std::vector<uint32_t> ids;
      if (!ReadU32Array(holder, "ids", &ids, &error)) return MakeError(error);
      keys[member.first] = std::move(ids);
    }
  }

  const auto* sentences_array = req.GetArray("sentences");
  if (!sentences_array) return MakeError("missing array 'sentences'");
  std::vector<cyime::full_pinyin_tail::Sentence> sentences;
  for (const auto& sv : *sentences_array) {
    cyime::full_pinyin_tail::Sentence sentence;
    if (!ParseSentence(sv, &sentence, &error)) return MakeError(error);
    sentences.push_back(std::move(sentence));
  }

  std::vector<cyime::full_pinyin_tail::TailRow> rows;
  if (const auto* rows_array = req.GetArray("tail_rows")) {
    for (const auto& rv : *rows_array) {
      if (!rv.is_object()) return MakeError("tail row must be an object");
      cyime::full_pinyin_tail::TailRow row;
      const auto* key_value = rv.Find("key");
      if (!key_value || !ReadUint(*key_value, 9007199254740991ULL, &row.key)) {
        return MakeError("tail row missing integer 'key'");
      }
      if (const auto* choices = rv.Find("choices")) {
        if (!choices->is_array()) return MakeError("tail row 'choices' must be an array");
        for (size_t i = 0; i < choices->array.size() && i < 4; ++i) {
          uint64_t ch = 0;
          if (!ReadUint(choices->array[i], 0xFFFF, &ch)) {
            return MakeError("bad tail row choice");
          }
          row.choices[i] = static_cast<uint16_t>(ch);
        }
      }
      rows.push_back(row);
    }
  } else if (const std::string* path = req.GetString("tail_model_path")) {
    rows = cyime::full_pinyin_tail::LoadTailRows(*path);
  }

  const auto result = cyime::full_pinyin_tail::OfferFullPinyinTails(
      rows, *input_ptr, sentences, readings, double_pinyin, keys);
  Value out = Value::Array();
  for (const auto& sentence : result) out.Push(DumpSentence(sentence));
  Value resp = MakeOk();
  resp.Set("sentences", std::move(out));
  return resp;
}

Value HandleSentenceRescoreScores(const Value& req) {
  std::string error;
  const std::string* model_path = req.GetString("model_path");
  if (!model_path) return MakeError("missing 'model_path'");
  std::vector<std::string> texts;
  if (!ReadStringArray(req, "texts", &texts, &error)) return MakeError(error);
  const bool sentence_start = req.GetBool("sentence_start", false);
  const auto model = cyime::sentence_score::NgramModel::Open(*model_path);
  if (!model) return MakeError("model_unavailable");
  Value scores = Value::Array();
  for (const std::string& text : texts) {
    scores.Push(Value::Number(model->TextLogProb(text, sentence_start)));
  }
  Value resp = MakeOk();
  resp.Set("scores", std::move(scores));
  return resp;
}

template <typename Handler>
cyime_native_buffer RunHandler(const char* request_json, Handler handler) {
  try {
    Value req;
    std::string error;
    if (!ParseRequest(request_json, &req, &error)) {
      return ToBuffer(cyime::json::Dump(MakeError(error)));
    }
    return ToBuffer(cyime::json::Dump(handler(req)));
  } catch (const std::exception& e) {
    return ToBuffer(cyime::json::Dump(MakeError(std::string("exception: ") + e.what())));
  } catch (...) {
    return ToBuffer(cyime::json::Dump(MakeError("exception")));
  }
}

}  // namespace

extern "C" {

cyime_native_buffer cyime_algebra_by_part(const char* request_json) {
  return RunHandler(request_json, HandleAlgebraByPart);
}

cyime_native_buffer cyime_full_pinyin_aux(const char* request_json) {
  return RunHandler(request_json, HandleFullPinyinAux);
}

cyime_native_buffer cyime_full_pinyin_tail(const char* request_json) {
  return RunHandler(request_json, HandleFullPinyinTail);
}

cyime_native_buffer cyime_offer_full_pinyin_tails(const char* request_json) {
  return RunHandler(request_json, HandleOfferFullPinyinTails);
}

cyime_native_buffer cyime_sentence_rescore_scores(const char* request_json) {
  return RunHandler(request_json, HandleSentenceRescoreScores);
}

void cyime_native_free(cyime_native_buffer buffer) {
  std::free(buffer.data);
}

void cyime_sentence_forget_models(void) {
  cyime::sentence_score::NgramModel::ForgetOpened();
}

const char* cyime_native_version(void) { return "cyime-native 0.1.0"; }

}  // extern "C"
