#include "full_pinyin_aux.h"

namespace cyime::full_pinyin_aux {
namespace {

bool IsLetter(char c) { return c >= 'a' && c <= 'z'; }

// reach[i]: prefix [0, i) splits into complete syllables.
std::vector<char> Reach(const std::string& input, size_t end, const SpellingCheck& spelling) {
  std::vector<char> reach(end + 1, 0);
  reach[0] = 1;
  for (size_t i = 0; i < end; ++i) {
    if (!reach[i]) continue;
    if (input[i] == '\'') {
      reach[i + 1] = 1;
      continue;
    }
    for (size_t len = 1; len <= kMaxSyllableLength && i + len <= end; ++len) {
      if (!IsLetter(input[i + len - 1])) break;
      if (spelling(i, len)) reach[i + len] = 1;
    }
  }
  return reach;
}

}  // namespace

bool SplitsIntoSyllables(const std::string& input, size_t end, const SpellingCheck& spelling) {
  if (end == 0 || end > input.size()) return false;
  return Reach(input, end, spelling)[end] != 0;
}

bool FindTrailingShape(const std::string& input,
                       const SpellingCheck& spelling,
                       const PrefixCheck& starts_syllable,
                       TrailingShape* out) {
  const size_t n = input.size();
  if (n < kShapeLength + 1) return false;
  for (char c : input) {
    if (!IsLetter(c) && c != '\'') return false;
  }
  const size_t pinyin = n - kShapeLength;
  if (!IsLetter(input[n - 1]) || !IsLetter(input[n - 2]) || input[pinyin - 1] == '\'') return false;
  // The whole input is complete pinyin: the user is typing pinyin, do not claim a shape code.
  if (SplitsIntoSyllables(input, n, spelling)) return false;
  const std::string code = input.substr(pinyin, kShapeLength);
  // The last two letters can start a syllable (xiaozh -> 小张): not a shape code.
  if (starts_syllable(code)) return false;
  const auto reach = Reach(input, pinyin, spelling);
  if (!reach[pinyin]) return false;
  TrailingShape found;
  found.pinyin_length = pinyin;
  found.code = code;
  for (size_t len = 1; len <= kMaxSyllableLength && len <= pinyin; ++len) {
    const size_t start = pinyin - len;
    if (reach[start] && spelling(start, len)) found.last_syllables.emplace_back(start, len);
  }
  if (found.last_syllables.empty()) return false;
  if (out) *out = std::move(found);
  return true;
}

}  // namespace cyime::full_pinyin_aux
