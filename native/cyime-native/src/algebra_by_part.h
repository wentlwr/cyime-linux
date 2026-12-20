#ifndef CYIME_NATIVE_ALGEBRA_BY_PART_H_
#define CYIME_NATIVE_ALGEBRA_BY_PART_H_

#include <set>
#include <string>
#include <vector>

#include "algebra.h"

namespace cyime::algebra {

std::vector<std::string> Split(const std::string& text, const std::string& delimiter);

bool ApplyAlgebraByPart(const algo::Projection& projection,
                        const std::set<std::string>& syllables,
                        const std::string& delimiter,
                        algo::Script* script);

}  // namespace cyime::algebra

#endif
