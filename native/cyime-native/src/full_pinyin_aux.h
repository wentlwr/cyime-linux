#ifndef CYIME_NATIVE_FULL_PINYIN_AUX_H_
#define CYIME_NATIVE_FULL_PINYIN_AUX_H_

#include <cstddef>
#include <functional>
#include <string>
#include <utility>
#include <vector>

namespace cyime::full_pinyin_aux {

using SpellingCheck = std::function<bool(size_t, size_t)>;
using PrefixCheck = std::function<bool(const std::string&)>;

constexpr size_t kMaxSyllableLength = 6;
constexpr size_t kShapeLength = 2;

struct TrailingShape {
  size_t pinyin_length = 0;
  std::string code;
  std::vector<std::pair<size_t, size_t>> last_syllables;
};

bool SplitsIntoSyllables(const std::string& input, size_t end, const SpellingCheck& spelling);

bool FindTrailingShape(const std::string& input,
                       const SpellingCheck& spelling,
                       const PrefixCheck& starts_syllable,
                       TrailingShape* out);

}  // namespace cyime::full_pinyin_aux

#endif
