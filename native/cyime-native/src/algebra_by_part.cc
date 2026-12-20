#include "algebra_by_part.h"

namespace cyime::algebra {

std::vector<std::string> Split(const std::string& text, const std::string& delimiter) {
  std::vector<std::string> parts;
  if (text.empty()) return parts;
  size_t start = 0;
  while (true) {
    size_t pos = text.find(delimiter, start);
    if (pos == std::string::npos) {
      parts.push_back(text.substr(start));
      break;
    }
    parts.push_back(text.substr(start, pos - start));
    start = pos + delimiter.size();
  }
  return parts;
}

bool ApplyAlgebraByPart(const algo::Projection& projection,
                        const std::set<std::string>& syllables,
                        const std::string& delimiter,
                        algo::Script* script) {
  script->clear();
  if (delimiter.empty()) return false;

  algo::Script parts;
  for (const std::string& syllable : syllables) {
    for (const std::string& part : Split(syllable, delimiter)) {
      if (!part.empty()) parts.AddSyllable(part);
    }
  }
  if (!projection.Apply(&parts)) return false;

  std::map<std::string, std::vector<algo::Spelling>> spellings;
  for (const auto& entry : parts) {
    const std::string& typed = entry.first;
    const std::vector<algo::Spelling>& readinglist = entry.second;
    for (const algo::Spelling& reading : readinglist) {
      algo::Spelling typed_sp(typed);
      typed_sp.properties = reading.properties;
      spellings[reading.str].push_back(typed_sp);
    }
  }

  for (const std::string& syllable : syllables) {
    std::vector<algo::Spelling> joined(1);
    for (const std::string& part : Split(syllable, delimiter)) {
      if (part.empty()) continue;
      std::vector<algo::Spelling> longer;
      for (const algo::Spelling& typed : spellings[part]) {
        for (const algo::Spelling& prefix : joined) {
          longer.push_back(prefix);
          longer.back().str += typed.str;
          longer.back().properties.Compose(typed.properties);
        }
      }
      joined.swap(longer);
    }
    for (const algo::Spelling& typed : joined) {
      if (typed.str.empty()) continue;
      std::vector<algo::Spelling> original{algo::Spelling(syllable)};
      script->Merge(typed.str, typed.properties, original);
    }
  }
  return true;
}

}  // namespace cyime::algebra
