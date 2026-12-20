#ifndef CYIME_NATIVE_ALGEBRA_H_
#define CYIME_NATIVE_ALGEBRA_H_

#include <map>
#include <memory>
#include <string>
#include <vector>

#include "calculus.h"

namespace cyime::algo {

struct Script : std::map<std::string, std::vector<Spelling>> {
  bool AddSyllable(const std::string& syllable);
  void Merge(const std::string& s,
             const SpellingProperties& sp,
             const std::vector<Spelling>& v);
};

class Projection {
 public:
  bool Load(const std::vector<std::string>& rules);
  bool Apply(Script* value) const;
  bool Apply(std::string* value) const;
  size_t size() const { return calculations_.size(); }

 private:
  std::vector<std::unique_ptr<Calculation>> calculations_;
};

}  // namespace cyime::algo

#endif
