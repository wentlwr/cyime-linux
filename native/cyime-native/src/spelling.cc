#include "spelling.h"

namespace cyime::algo {

void SpellingProperties::Compose(const SpellingProperties& delta) {
  if (delta.type > type) {
    type = delta.type;
  }
  credibility += delta.credibility;
  if (delta.is_correction) {
    is_correction = true;
  }
  if (!delta.tips.empty()) {
    tips = delta.tips;
  }
}

void SpellingProperties::Update(const SpellingProperties& other) {
  if (type == other.type) {
    is_correction = is_correction && other.is_correction;
  } else if (other.type < type) {
    type = other.type;
    is_correction = other.is_correction;
  }
  if (other.credibility > credibility) {
    credibility = other.credibility;
  }
  tips.clear();
}

}  // namespace cyime::algo
