#ifndef CYIME_NATIVE_FULL_PINYIN_TAIL_H_
#define CYIME_NATIVE_FULL_PINYIN_TAIL_H_

#include <array>
#include <cstdint>
#include <map>
#include <string>
#include <vector>

namespace cyime::full_pinyin_tail {

struct TailRow {
  uint64_t key = 0;
  std::array<uint16_t, 4> choices{};
};
static_assert(sizeof(TailRow) == 16, "tail model row layout");

struct Component {
  std::string text;
  std::vector<uint32_t> code;
  double weight = 0.0;
};

struct Sentence {
  std::string text;
  std::vector<Component> components;
  std::vector<uint32_t> code;
  std::vector<size_t> word_lengths;
  size_t start = 0;
  double weight = 0.0;

  size_t length() const;
  void Extend(const Component& entry, size_t end_pos, double new_weight);
};

using DoublePinyinKeys = std::map<std::string, std::vector<uint32_t>>;

// Little-endian "CYTAIL1", followed by sorted (spelling, preceding character) rows.
std::vector<TailRow> LoadTailRows(const std::string& path);

std::vector<Sentence> OfferFullPinyinTails(const std::vector<TailRow>& rows,
                                           const std::string& input,
                                           const std::vector<Sentence>& sentences,
                                           const std::vector<std::string>& readings,
                                           bool double_pinyin,
                                           const DoublePinyinKeys& double_pinyin_keys);

}  // namespace cyime::full_pinyin_tail

#endif
