#include "algebra.h"

#include <algorithm>

namespace cyime::algo {

bool Script::AddSyllable(const std::string& syllable) {
  if (find(syllable) != end()) return false;
  (*this)[syllable].push_back(Spelling(syllable));
  return true;
}

void Script::Merge(const std::string& s,
                   const SpellingProperties& sp,
                   const std::vector<Spelling>& v) {
  std::vector<Spelling>& m = (*this)[s];
  for (const Spelling& x : v) {
    Spelling y(x);
    y.properties.Compose(sp);
    auto e = std::find(m.begin(), m.end(), x);
    if (e == m.end()) {
      m.push_back(y);
    } else {
      e->properties.Update(y.properties);
    }
  }
}

bool Projection::Load(const std::vector<std::string>& rules) {
  calculations_.clear();
  Calculus calc;
  std::vector<std::unique_ptr<Calculation>> parsed;
  bool success = true;
  for (const std::string& formula : rules) {
    std::unique_ptr<Calculation> x = calc.Parse(formula);
    if (!x) {
      success = false;
      break;
    }
    parsed.push_back(std::move(x));
  }
  if (!success) return false;
  calculations_ = std::move(parsed);
  return true;
}

bool Projection::Apply(std::string* value) const {
  if (!value || value->empty()) return false;
  bool modified = false;
  Spelling s(*value);
  for (const auto& x : calculations_) {
    if (x->Apply(&s)) modified = true;
  }
  if (modified) value->assign(s.str);
  return modified;
}

bool Projection::Apply(Script* value) const {
  if (!value || value->empty()) return false;
  bool modified = false;
  for (const auto& x : calculations_) {
    Script temp;
    for (const auto& entry : *value) {
      Spelling s(entry.first);
      bool applied = x->Apply(&s);
      if (applied) {
        modified = true;
        if (!x->deletion()) {
          temp.Merge(entry.first, SpellingProperties(), entry.second);
        }
        if (x->addition() && !s.str.empty()) {
          temp.Merge(s.str, s.properties, entry.second);
        }
      } else {
        temp.Merge(entry.first, SpellingProperties(), entry.second);
      }
    }
    value->swap(temp);
  }
  return modified;
}

}  // namespace cyime::algo
