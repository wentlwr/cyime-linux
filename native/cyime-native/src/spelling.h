#ifndef CYIME_NATIVE_SPELLING_H_
#define CYIME_NATIVE_SPELLING_H_

#include <cstddef>
#include <string>

namespace cyime::algo {

enum class SpellingType {
  kNormal = 0,
  kFuzzy = 1,
  kAbbreviation = 2,
  kCompletion = 3,
  kAmbiguous = 4,
  kInvalid = 5,
};

struct SpellingProperties {
  SpellingType type = SpellingType::kNormal;
  size_t end_pos = 0;
  double credibility = 0.0;
  std::string tips;
  bool is_correction = false;

  void Compose(const SpellingProperties& delta);
  void Update(const SpellingProperties& other);
};

struct Spelling {
  std::string str;
  SpellingProperties properties;

  Spelling() = default;
  explicit Spelling(std::string s) : str(std::move(s)) {}

  bool operator==(const Spelling& other) const { return str == other.str; }
  bool operator<(const Spelling& other) const { return str < other.str; }
};

}  // namespace cyime::algo

#endif
