#include "full_pinyin_tail.h"

#include <algorithm>
#include <cstring>
#include <fstream>

namespace cyime::full_pinyin_tail {
namespace {

bool DecodeCjk(const char* p, size_t len, uint32_t* out) {
  if (len != 3) return false;
  const auto* b = reinterpret_cast<const unsigned char*>(p);
  if (b[0] < 0xE0 || b[0] > 0xEF) return false;
  if ((b[1] & 0xC0) != 0x80 || (b[2] & 0xC0) != 0x80) return false;
  const uint32_t cp = ((static_cast<uint32_t>(b[0]) & 0x0Fu) << 12) |
                      ((static_cast<uint32_t>(b[1]) & 0x3Fu) << 6) |
                      (static_cast<uint32_t>(b[2]) & 0x3Fu);
  if (out) *out = cp;
  return true;
}

void AppendUtf8(uint32_t cp, std::string* out) {
  if (cp < 0x80) {
    out->push_back(static_cast<char>(cp));
  } else if (cp < 0x800) {
    out->push_back(static_cast<char>(0xC0 | (cp >> 6)));
    out->push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  } else if (cp < 0x10000) {
    out->push_back(static_cast<char>(0xE0 | (cp >> 12)));
    out->push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
    out->push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  } else {
    out->push_back(static_cast<char>(0xF0 | (cp >> 18)));
    out->push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
    out->push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
    out->push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  }
}

uint16_t ReadLe16(const char* p) {
  const auto* b = reinterpret_cast<const unsigned char*>(p);
  return static_cast<uint16_t>(b[0] | (static_cast<uint16_t>(b[1]) << 8));
}

uint64_t ReadLe64(const char* p) {
  const auto* b = reinterpret_cast<const unsigned char*>(p);
  uint64_t v = 0;
  for (int i = 7; i >= 0; --i) v = (v << 8) | b[i];
  return v;
}

const TailRow* FindTails(const std::vector<TailRow>& rows, uint64_t key) {
  auto it = std::lower_bound(rows.begin(), rows.end(), key,
                             [](const TailRow& row, uint64_t value) { return row.key < value; });
  return it != rows.end() && it->key == key ? &*it : nullptr;
}

}  // namespace

size_t Sentence::length() const {
  size_t total = 0;
  for (size_t len : word_lengths) total += len;
  return total;
}

void Sentence::Extend(const Component& entry, size_t end_pos, double new_weight) {
  const size_t current = length();
  if (end_pos < current) return;
  text += entry.text;
  components.push_back(entry);
  code.insert(code.end(), entry.code.begin(), entry.code.end());
  word_lengths.push_back(end_pos - current);
  weight = new_weight;
}

std::vector<TailRow> LoadTailRows(const std::string& path) {
  std::vector<TailRow> rows;
  std::ifstream in(path, std::ios::binary | std::ios::ate);
  if (!in) return rows;
  const auto size = static_cast<std::streamoff>(in.tellg());
  constexpr std::streamoff kMaxBytes = 8 * 1024 * 1024;
  if (size < 8 || size > kMaxBytes || (size - 8) % static_cast<std::streamoff>(sizeof(TailRow))) {
    return rows;
  }
  char magic[8];
  in.seekg(0);
  if (!in.read(magic, 8) || std::memcmp(magic, "CYTAIL1", 8) != 0) return rows;
  const size_t count = static_cast<size_t>((size - 8) / static_cast<std::streamoff>(sizeof(TailRow)));
  std::vector<char> raw(count * sizeof(TailRow));
  if (!raw.empty() && !in.read(raw.data(), static_cast<std::streamsize>(raw.size()))) return rows;
  rows.resize(count);
  for (size_t i = 0; i < count; ++i) {
    const char* p = raw.data() + i * sizeof(TailRow);
    rows[i].key = ReadLe64(p);
    for (size_t c = 0; c < 4; ++c) rows[i].choices[c] = ReadLe16(p + 8 + c * 2);
  }
  return rows;
}

std::vector<Sentence> OfferFullPinyinTails(const std::vector<TailRow>& rows,
                                           const std::string& input,
                                           const std::vector<Sentence>& sentences,
                                           const std::vector<std::string>& readings,
                                           bool double_pinyin,
                                           const DoublePinyinKeys& double_pinyin_keys) {
  std::vector<Sentence> result(sentences);
  if (result.empty() || result.size() >= 3) return result;
  // Copy: result may reallocate while alternates are appended, and the original kept the
  // lead sentence alive by reference count instead of by container position.
  const Sentence lead = result.front();
  const auto& words = lead.components;
  if (words.size() < 2 || lead.code.size() < 3 || words.back().code.size() != 1 ||
      lead.length() != input.size() || words.back().text.size() != 3 ||
      words.size() > lead.word_lengths.size() || readings.size() != lead.code.size() ||
      readings.empty()) {
    return result;
  }
  const std::string& prefix = words[words.size() - 2].text;
  if (prefix.size() < 3) return result;
  uint32_t previous = 0;
  if (!DecodeCjk(prefix.data() + prefix.size() - 3, 3, &previous)) return result;
  if (previous < 0x4e00 || previous > 0x9fff) return result;

  size_t pos = 0;
  for (size_t i = 0; i < readings.size(); ++i) {
    if (pos && pos < input.size() && input[pos] == '\'') ++pos;
    if (!double_pinyin) {
      if (pos > input.size() || input.compare(pos, readings[i].size(), readings[i]) != 0) {
        return result;
      }
      pos += readings[i].size();
      continue;
    }
    if (pos + 2 > input.size()) return result;
    auto found = double_pinyin_keys.find(input.substr(pos, 2));
    if (found == double_pinyin_keys.end()) return result;
    const uint32_t syllable = lead.code[i];
    if (std::find(found->second.begin(), found->second.end(), syllable) == found->second.end()) {
      return result;
    }
    pos += 2;
  }
  if (pos != input.size() || readings.back().size() > 6) return result;
  uint64_t key = 0;
  for (char c : readings.back()) {
    if (c < 'a' || c > 'z') return result;
    key = key * 27 + static_cast<uint64_t>(c - 'a' + 1);
  }
  key <<= 16;

  const std::string& tail_word = words.back().text;
  if (lead.text.size() < tail_word.size() ||
      lead.text.compare(lead.text.size() - tail_word.size(), tail_word.size(), tail_word) != 0) {
    return result;
  }
  const std::string stem = lead.text.substr(0, lead.text.size() - tail_word.size());
  for (const uint64_t bucket : {key + previous, key}) {
    const TailRow* row = FindTails(rows, bucket);
    if (!row) continue;
    for (uint16_t ch : row->choices) {
      if (ch < 0x4e00 || ch > 0x9fff) continue;
      std::string text;
      AppendUtf8(ch, &text);
      const std::string complete = stem + text;
      if (std::any_of(result.begin(), result.end(),
                      [&](const Sentence& sentence) { return sentence.text == complete; })) {
        continue;
      }
      Sentence alternate;
      size_t stop = 0;
      for (size_t i = 0; i + 1 < words.size(); ++i) {
        stop += lead.word_lengths[i];
        alternate.Extend(words[i], stop, lead.weight);
      }
      Component tail;
      tail.code = words.back().code;
      tail.text = text;
      tail.weight = words.back().weight;
      alternate.Extend(tail, input.size(), lead.weight);
      alternate.start = lead.start;
      result.push_back(std::move(alternate));
      if (result.size() == 3) return result;
    }
  }
  return result;
}

}  // namespace cyime::full_pinyin_tail
