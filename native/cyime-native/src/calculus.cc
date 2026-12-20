#include "calculus.h"

#include <cstring>

namespace cyime::algo {

namespace {

std::vector<std::string> SplitOn(const std::string& text, char separator) {
  std::vector<std::string> parts;
  size_t start = 0;
  while (true) {
    size_t pos = text.find(separator, start);
    if (pos == std::string::npos) {
      parts.push_back(text.substr(start));
      break;
    }
    parts.push_back(text.substr(start, pos - start));
    start = pos + 1;
  }
  return parts;
}

std::vector<uint32_t> DecodeCodepoints(const std::string& text) {
  std::vector<uint32_t> out;
  const char* p = text.c_str();
  while (true) {
    uint32_t c = utf8_next_unchecked(p);
    if (c == 0) break;
    out.push_back(c);
  }
  return out;
}

}  // namespace

uint32_t utf8_next_unchecked(const char*& p) {
  const auto* bytes = reinterpret_cast<const unsigned char*>(p);
  unsigned char first = bytes[0];
  if (first == 0) return 0;
  if (first < 0x80) {
    p += 1;
    return first;
  }
  const auto continuation = [](unsigned char b) { return (b & 0xC0u) == 0x80u; };
  if ((first & 0xE0) == 0xC0) {
    if (!continuation(bytes[1])) {
      p += 1;
      return first;
    }
    uint32_t cp = (first & 0x1Fu) << 6;
    cp |= bytes[1] & 0x3Fu;
    p += 2;
    return cp;
  }
  if ((first & 0xF0) == 0xE0) {
    if (!continuation(bytes[1])) {
      p += 1;
      return first;
    }
    if (!continuation(bytes[2])) {
      p += 1;
      return first;
    }
    uint32_t cp = (first & 0x0Fu) << 12;
    cp |= static_cast<uint32_t>(bytes[1] & 0x3Fu) << 6;
    cp |= bytes[2] & 0x3Fu;
    p += 3;
    return cp;
  }
  if ((first & 0xF8) == 0xF0) {
    if (!continuation(bytes[1])) {
      p += 1;
      return first;
    }
    if (!continuation(bytes[2])) {
      p += 1;
      return first;
    }
    if (!continuation(bytes[3])) {
      p += 1;
      return first;
    }
    uint32_t cp = (first & 0x07u) << 18;
    cp |= static_cast<uint32_t>(bytes[1] & 0x3Fu) << 12;
    cp |= static_cast<uint32_t>(bytes[2] & 0x3Fu) << 6;
    cp |= bytes[3] & 0x3Fu;
    p += 4;
    return cp;
  }
  p += 1;
  return first;
}

char* utf8_append_unchecked(char* out, uint32_t cp) {
  if (cp < 0x80) {
    *out++ = static_cast<char>(cp);
  } else if (cp < 0x800) {
    *out++ = static_cast<char>(0xC0 | (cp >> 6));
    *out++ = static_cast<char>(0x80 | (cp & 0x3F));
  } else if (cp < 0x10000) {
    *out++ = static_cast<char>(0xE0 | (cp >> 12));
    *out++ = static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
    *out++ = static_cast<char>(0x80 | (cp & 0x3F));
  } else {
    *out++ = static_cast<char>(0xF0 | (cp >> 18));
    *out++ = static_cast<char>(0x80 | ((cp >> 12) & 0x3F));
    *out++ = static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
    *out++ = static_cast<char>(0x80 | (cp & 0x3F));
  }
  return out;
}

std::unique_ptr<Calculation> Calculus::Parse(const std::string& definition) const {
  size_t separator = definition.find_first_not_of("zyxwvutsrqponmlkjihgfedcba");
  if (separator == std::string::npos) return nullptr;
  std::vector<std::string> args = SplitOn(definition, definition[separator]);
  if (args.empty()) return nullptr;
  try {
    if (args[0] == "xlit") return Transliteration::Parse(args);
    if (args[0] == "xform") return Transformation::Parse(args);
    if (args[0] == "erase") return Erasion::Parse(args);
    if (args[0] == "derive") return Derivation::Parse(args);
    if (args[0] == "fuzz") return Fuzzing::Parse(args);
    if (args[0] == "abbrev") return Abbreviation::Parse(args);
  } catch (const std::regex_error&) {
    return nullptr;
  }
  return nullptr;
}

std::unique_ptr<Calculation> Transliteration::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3) return nullptr;
  std::vector<uint32_t> left = DecodeCodepoints(args[1]);
  std::vector<uint32_t> right = DecodeCodepoints(args[2]);
  if (left.size() != right.size()) return nullptr;
  std::unique_ptr<Transliteration> x(new Transliteration);
  for (size_t i = 0; i < left.size(); ++i) x->char_map_[left[i]] = right[i];
  return x;
}

bool Transliteration::Apply(Spelling* spelling) {
  if (!spelling || spelling->str.empty()) return false;
  bool modified = false;
  const char* p = spelling->str.c_str();
  constexpr int buffer_len = 256;
  char buffer[buffer_len] = "";
  char* q = buffer;
  uint32_t c;
  while ((c = utf8_next_unchecked(p)) != 0) {
    if (q - buffer > buffer_len - 7) {
      modified = false;
      break;
    }
    auto found = char_map_.find(c);
    if (found != char_map_.end()) {
      c = found->second;
      modified = true;
    }
    q = utf8_append_unchecked(q, c);
  }
  if (modified) {
    *q = '\0';
    spelling->str.assign(buffer);
  }
  return modified;
}

std::unique_ptr<Calculation> Transformation::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3 || args[1].empty()) return nullptr;
  return std::unique_ptr<Calculation>(new Transformation(args[1], args[2]));
}

bool Transformation::Apply(Spelling* spelling) {
  if (!spelling || spelling->str.empty()) return false;
  std::string result = std::regex_replace(spelling->str, pattern_, replacement_);
  if (result == spelling->str) return false;
  spelling->str.swap(result);
  return true;
}

std::unique_ptr<Calculation> Erasion::Parse(const std::vector<std::string>& args) {
  if (args.size() < 2 || args[1].empty()) return nullptr;
  return std::unique_ptr<Calculation>(new Erasion(args[1]));
}

bool Erasion::Apply(Spelling* spelling) {
  if (!spelling || spelling->str.empty()) return false;
  if (!std::regex_match(spelling->str, pattern_)) return false;
  spelling->str.clear();
  return true;
}

std::unique_ptr<Calculation> Derivation::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3 || args[1].empty()) return nullptr;
  if (args.size() > 3) {
    const std::string& tag = args[3];
    if (tag == "correction") {
      std::unique_ptr<Correction> x(new Correction(args[1], args[2]));
      return std::unique_ptr<Calculation>(x.release());
    }
    if (tag == "abbrev") {
      std::unique_ptr<Abbreviation> x(new Abbreviation(args[1], args[2]));
      return std::unique_ptr<Calculation>(x.release());
    }
    if (tag == "fuzz") {
      std::unique_ptr<Fuzzing> x(new Fuzzing(args[1], args[2]));
      return std::unique_ptr<Calculation>(x.release());
    }
  }
  std::unique_ptr<Derivation> x(new Derivation(args[1], args[2]));
  return std::unique_ptr<Calculation>(x.release());
}

std::unique_ptr<Calculation> Fuzzing::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3 || args[1].empty()) return nullptr;
  return std::unique_ptr<Calculation>(new Fuzzing(args[1], args[2]));
}

bool Fuzzing::Apply(Spelling* spelling) {
  bool result = Transformation::Apply(spelling);
  if (result) {
    spelling->properties.type = SpellingType::kFuzzy;
    spelling->properties.credibility += kFuzzySpellingPenalty;
  }
  return result;
}

std::unique_ptr<Calculation> Abbreviation::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3 || args[1].empty()) return nullptr;
  return std::unique_ptr<Calculation>(new Abbreviation(args[1], args[2]));
}

bool Abbreviation::Apply(Spelling* spelling) {
  bool result = Transformation::Apply(spelling);
  if (result) {
    spelling->properties.type = SpellingType::kAbbreviation;
    spelling->properties.credibility += kAbbreviationPenalty;
  }
  return result;
}

std::unique_ptr<Calculation> Correction::Parse(const std::vector<std::string>& args) {
  if (args.size() < 3 || args[1].empty()) return nullptr;
  return std::unique_ptr<Calculation>(new Correction(args[1], args[2]));
}

bool Correction::Apply(Spelling* spelling) {
  bool result = Transformation::Apply(spelling);
  if (result) {
    spelling->properties.is_correction = true;
    spelling->properties.credibility += kCorrectionPenalty;
  }
  return result;
}

}  // namespace cyime::algo
