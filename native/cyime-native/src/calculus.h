#ifndef CYIME_NATIVE_CALCULUS_H_
#define CYIME_NATIVE_CALCULUS_H_

#include <cstdint>
#include <map>
#include <memory>
#include <regex>
#include <string>
#include <vector>

#include "spelling.h"

namespace cyime::algo {

uint32_t utf8_next_unchecked(const char*& p);
char* utf8_append_unchecked(char* out, uint32_t cp);

constexpr double kAbbreviationPenalty = -0.6931471805599453;
constexpr double kFuzzySpellingPenalty = -0.6931471805599453;
constexpr double kCorrectionPenalty = -4.605170185988091;

class Calculation {
 public:
  virtual ~Calculation() = default;
  virtual bool Apply(Spelling* spelling) = 0;
  virtual bool addition() const { return true; }
  virtual bool deletion() const { return true; }
};

class Calculus {
 public:
  std::unique_ptr<Calculation> Parse(const std::string& definition) const;
};

class Transliteration : public Calculation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;

 private:
  std::map<uint32_t, uint32_t> char_map_;
};

class Transformation : public Calculation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;

 protected:
  Transformation(std::string pattern, std::string replacement)
      : pattern_(std::move(pattern), std::regex::ECMAScript),
        replacement_(std::move(replacement)) {}

  std::regex pattern_;
  std::string replacement_;
};

class Erasion : public Calculation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;
  bool addition() const override { return false; }

 private:
  explicit Erasion(std::string pattern)
      : pattern_(std::move(pattern), std::regex::ECMAScript) {}

  std::regex pattern_;
};

class Derivation : public Transformation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool deletion() const override { return false; }

 protected:
  using Transformation::Transformation;
};

class Fuzzing : public Derivation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;

 private:
  using Derivation::Derivation;
};

class Abbreviation : public Derivation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;

 private:
  using Derivation::Derivation;
};

class Correction : public Derivation {
 public:
  static std::unique_ptr<Calculation> Parse(const std::vector<std::string>& args);
  bool Apply(Spelling* spelling) override;

 private:
  using Derivation::Derivation;
};

}  // namespace cyime::algo

#endif
