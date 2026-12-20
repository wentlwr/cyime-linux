#include "sentence_score.h"

#include <algorithm>
#include <cstring>
#include <fstream>
#include <limits>
#include <map>
#include <mutex>

namespace cyime::sentence_score {
namespace {

constexpr char kMagic[8] = {'C', 'Y', 'T', '9', 'N', 'G', 'R', '2'};
constexpr uint32_t kVersion = 2;
constexpr char kMagic3[8] = {'C', 'Y', 'T', '9', 'N', 'G', 'R', '3'};
constexpr uint32_t kVersion3 = 3;
constexpr double kLogScale = 1024.0;
constexpr uint64_t kKeyMask = ~uint64_t{0xFFFFFF};
constexpr uint32_t kMaxCompactWords = 0xFFFFFE;

struct HeaderV2 {
  char magic[8];
  uint32_t version;
  uint32_t words;
  uint32_t eos;
  uint32_t bos;
  uint64_t bigrams;
  uint64_t trigrams;
  uint64_t hash_capacity;
  float unseen_lower;
  float unseen_ml;
  uint64_t hash_offset;
  uint64_t word_offset;
  uint64_t begin_offset;
  uint64_t next_offset;
  uint64_t logp_offset;
  uint64_t bigram_backoff_offset;
  uint64_t tri_begin_offset;
  uint64_t tri_next_offset;
  uint64_t tri_logp_offset;
};
static_assert(sizeof(HeaderV2) == 128, "v2 header layout");

struct HeaderV3 {
  char magic[8];
  uint32_t version;
  uint32_t words;
  uint32_t eos;
  uint32_t bos;
  uint64_t bigrams;
  uint64_t trigrams;
  uint64_t hash_capacity;
  float unseen_lower;
  float unseen_ml;
  uint32_t tri_block_shift;
  uint32_t reserved;
  uint64_t hash_offset;
  uint64_t word_offset;
  uint64_t begin_offset;
  uint64_t next_offset;
  uint64_t logp_offset;
  uint64_t bigram_backoff_offset;
  uint64_t tri_base_offset;
  uint64_t tri_lo_offset;
  uint64_t tri_next_offset;
  uint64_t tri_logp_offset;
};
static_assert(sizeof(HeaderV3) == 144, "v3 header layout");

struct HashSlotV2 {
  uint64_t key;
  uint32_t id;
  uint32_t reserved;
};
static_assert(sizeof(HashSlotV2) == 16, "v2 hash slot layout");

struct WordEntryV2 {
  float ln_lower;
  float ln_ml;
  float ln_backoff;
  float reserved;
};
static_assert(sizeof(WordEntryV2) == 16, "v2 word entry layout");

bool Fits(uint64_t offset, uint64_t count, uint64_t width, uint64_t size) {
  return offset <= size && width > 0 && count <= (size - offset) / width;
}

bool Aligned(uint64_t offset, uint64_t alignment) { return offset % alignment == 0; }

uint32_t ReadId24(const char* p) {
  const auto* b = reinterpret_cast<const unsigned char*>(p);
  return static_cast<uint32_t>(b[0]) | (static_cast<uint32_t>(b[1]) << 8) |
         (static_cast<uint32_t>(b[2]) << 16);
}

double Dequantize(int16_t q) { return q / kLogScale; }

std::mutex& OpenMutex() {
  static std::mutex mutex;
  return mutex;
}

std::map<std::string, std::shared_ptr<const NgramModel>>& OpenModels() {
  static std::map<std::string, std::shared_ptr<const NgramModel>> models;
  return models;
}

}  // namespace

uint64_t HashText(const char* text, size_t size) {
  uint64_t h = 14695981039346656037ULL;
  for (size_t i = 0; i < size; ++i) {
    h ^= static_cast<unsigned char>(text[i]);
    h *= 1099511628211ULL;
  }
  return h ? h : 1;
}

void NgramModel::ForgetOpened() {
  std::lock_guard<std::mutex> lock(OpenMutex());
  OpenModels().clear();
}

std::shared_ptr<const NgramModel> NgramModel::Open(const std::string& path) {
  std::lock_guard<std::mutex> lock(OpenMutex());
  auto& models = OpenModels();
  auto found = models.find(path);
  if (found != models.end()) return found->second;
  std::shared_ptr<const NgramModel> model;
  if (!path.empty()) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (in) {
      const auto size = static_cast<std::streamoff>(in.tellg());
      if (size >= static_cast<std::streamoff>(sizeof(HeaderV2)) && size <= (256LL << 20)) {
        std::vector<char> bytes(static_cast<size_t>(size));
        in.seekg(0);
        if (in.read(bytes.data(), static_cast<std::streamsize>(bytes.size()))) {
          model = FromBytes(std::move(bytes));
        }
      }
    }
  }
  models[path] = model;
  return model;
}

std::shared_ptr<const NgramModel> NgramModel::FromBytes(std::vector<char> bytes) {
  if (bytes.size() < sizeof(HeaderV2)) return nullptr;
  std::shared_ptr<NgramModel> model(new NgramModel());
  model->data_ = std::move(bytes);
  bool valid = false;
  if (std::memcmp(model->data_.data(), kMagic, sizeof(kMagic)) == 0) {
    valid = model->ParseV2(model->data_.data());
  } else if (std::memcmp(model->data_.data(), kMagic3, sizeof(kMagic3)) == 0 &&
             model->data_.size() >= sizeof(HeaderV3)) {
    valid = model->ParseV3(model->data_.data());
  }
  if (!valid) return nullptr;
  return model;
}

bool NgramModel::ParseV2(const char* bytes) {
  HeaderV2 h;
  std::memcpy(&h, bytes, sizeof(h));
  const uint64_t size = data_.size();
  const uint64_t words = h.words, bigrams = h.bigrams, trigrams = h.trigrams;
  const bool valid = h.version == kVersion && h.hash_capacity &&
                     !(h.hash_capacity & (h.hash_capacity - 1)) && h.eos < words && h.bos < words &&
                     words < size && bigrams < size && trigrams < size &&
                     bigrams <= UINT32_MAX && trigrams <= UINT32_MAX &&
                     Fits(h.hash_offset, h.hash_capacity, sizeof(HashSlotV2), size) &&
                     Fits(h.word_offset, words, sizeof(WordEntryV2), size) &&
                     Fits(h.begin_offset, words + 1, sizeof(uint32_t), size) &&
                     Fits(h.next_offset, bigrams, sizeof(uint32_t), size) &&
                     Fits(h.logp_offset, bigrams, sizeof(float), size) &&
                     Fits(h.bigram_backoff_offset, bigrams, sizeof(float), size) &&
                     Fits(h.tri_begin_offset, bigrams + 1, sizeof(uint32_t), size) &&
                     Fits(h.tri_next_offset, trigrams, sizeof(uint32_t), size) &&
                     Fits(h.tri_logp_offset, trigrams, sizeof(float), size) &&
                     Aligned(h.hash_offset, alignof(HashSlotV2)) &&
                     Aligned(h.word_offset, alignof(WordEntryV2)) &&
                     Aligned(h.begin_offset, 4) && Aligned(h.next_offset, 4) &&
                     Aligned(h.logp_offset, 4) && Aligned(h.bigram_backoff_offset, 4) &&
                     Aligned(h.tri_begin_offset, 4) && Aligned(h.tri_next_offset, 4) &&
                     Aligned(h.tri_logp_offset, 4);
  if (!valid) return false;
  compact_ = false;
  version_ = h.version;
  words_count_ = h.words;
  eos_ = static_cast<int32_t>(h.eos);
  bos_ = static_cast<int32_t>(h.bos);
  bigrams_ = bigrams;
  trigrams_ = trigrams;
  hash_mask_ = h.hash_capacity - 1;
  unseen_lower_ = h.unseen_lower;
  unseen_ml_ = h.unseen_ml;
  hash_offset_ = h.hash_offset;
  word_offset_ = h.word_offset;
  begin_offset_ = h.begin_offset;
  next_offset_ = h.next_offset;
  logp_offset_ = h.logp_offset;
  bigram_backoff_offset_ = h.bigram_backoff_offset;
  tri_begin_offset_ = h.tri_begin_offset;
  tri_next_offset_ = h.tri_next_offset;
  tri_logp_offset_ = h.tri_logp_offset;
  uint32_t previous = 0;
  for (uint64_t i = 0; i <= words; ++i) {
    const uint32_t value = ReadAt<uint32_t>(begin_offset_ + i * 4);
    if (value < previous || value > bigrams) return false;
    previous = value;
  }
  if (previous != bigrams) return false;
  previous = 0;
  for (uint64_t i = 0; i <= bigrams; ++i) {
    const uint32_t value = ReadAt<uint32_t>(tri_begin_offset_ + i * 4);
    if (value < previous || value > trigrams) return false;
    previous = value;
  }
  return previous == trigrams;
}

bool NgramModel::ParseV3(const char* bytes) {
  HeaderV3 h;
  std::memcpy(&h, bytes, sizeof(h));
  const uint64_t size = data_.size();
  const uint64_t words = h.words, bigrams = h.bigrams, trigrams = h.trigrams;
  const uint64_t blocks = h.tri_block_shift <= 16 ? (bigrams >> h.tri_block_shift) + 1 : 0;
  const bool valid = h.version == kVersion3 && h.hash_capacity &&
                     !(h.hash_capacity & (h.hash_capacity - 1)) && h.eos < words && h.bos < words &&
                     words <= kMaxCompactWords && h.tri_block_shift <= 16 && words < size &&
                     bigrams < size && trigrams < size &&
                     bigrams <= UINT32_MAX && trigrams <= UINT32_MAX &&
                     Fits(h.hash_offset, h.hash_capacity, sizeof(uint64_t), size) &&
                     Fits(h.word_offset, words, 3 * sizeof(int16_t), size) &&
                     Fits(h.begin_offset, words + 1, sizeof(uint32_t), size) &&
                     Fits(h.next_offset, bigrams, 3, size) &&
                     Fits(h.logp_offset, bigrams, sizeof(int16_t), size) &&
                     Fits(h.bigram_backoff_offset, bigrams, sizeof(int16_t), size) &&
                     Fits(h.tri_base_offset, blocks, sizeof(uint32_t), size) &&
                     Fits(h.tri_lo_offset, bigrams + 1, sizeof(uint16_t), size) &&
                     Fits(h.tri_next_offset, trigrams, 3, size) &&
                     Fits(h.tri_logp_offset, trigrams, sizeof(int16_t), size) &&
                     Aligned(h.hash_offset, 8) && Aligned(h.word_offset, 2) &&
                     Aligned(h.begin_offset, 4) && Aligned(h.logp_offset, 2) &&
                     Aligned(h.bigram_backoff_offset, 2) && Aligned(h.tri_base_offset, 4) &&
                     Aligned(h.tri_lo_offset, 2) && Aligned(h.tri_logp_offset, 2);
  if (!valid) return false;
  compact_ = true;
  version_ = h.version;
  words_count_ = h.words;
  eos_ = static_cast<int32_t>(h.eos);
  bos_ = static_cast<int32_t>(h.bos);
  bigrams_ = bigrams;
  trigrams_ = trigrams;
  hash_mask_ = h.hash_capacity - 1;
  unseen_lower_ = h.unseen_lower;
  unseen_ml_ = h.unseen_ml;
  tri_block_shift_ = h.tri_block_shift;
  hash_offset_ = h.hash_offset;
  word_offset_ = h.word_offset;
  begin_offset_ = h.begin_offset;
  next_offset_ = h.next_offset;
  logp_offset_ = h.logp_offset;
  bigram_backoff_offset_ = h.bigram_backoff_offset;
  tri_base_offset_ = h.tri_base_offset;
  tri_lo_offset_ = h.tri_lo_offset;
  tri_next_offset_ = h.tri_next_offset;
  tri_logp_offset_ = h.tri_logp_offset;
  uint32_t previous = 0;
  for (uint64_t i = 0; i <= words; ++i) {
    const uint32_t value = ReadAt<uint32_t>(begin_offset_ + i * 4);
    if (value < previous || value > bigrams) return false;
    previous = value;
  }
  if (previous != bigrams) return false;
  previous = 0;
  for (uint64_t i = 0; i <= bigrams; ++i) {
    const uint64_t value = TriBegin(i);
    if (value < previous || value > trigrams) return false;
    previous = static_cast<uint32_t>(value);
  }
  return previous == trigrams;
}

double NgramModel::LnLower(int32_t word) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(word_offset_ + static_cast<uint64_t>(word) * 6))
                  : ReadAt<WordEntryV2>(word_offset_ + static_cast<uint64_t>(word) * sizeof(WordEntryV2))
                        .ln_lower;
}

double NgramModel::LnMl(int32_t word) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(word_offset_ + static_cast<uint64_t>(word) * 6 + 2))
                  : ReadAt<WordEntryV2>(word_offset_ + static_cast<uint64_t>(word) * sizeof(WordEntryV2))
                        .ln_ml;
}

double NgramModel::LnBackoff(int32_t word) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(word_offset_ + static_cast<uint64_t>(word) * 6 + 4))
                  : ReadAt<WordEntryV2>(word_offset_ + static_cast<uint64_t>(word) * sizeof(WordEntryV2))
                        .ln_backoff;
}

double NgramModel::BigramLogp(uint64_t index) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(logp_offset_ + index * 2))
                  : ReadAt<float>(logp_offset_ + index * 4);
}

double NgramModel::BigramBackoff(uint64_t index) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(bigram_backoff_offset_ + index * 2))
                  : ReadAt<float>(bigram_backoff_offset_ + index * 4);
}

double NgramModel::TriLogp(uint64_t index) const {
  return compact_ ? Dequantize(ReadAt<int16_t>(tri_logp_offset_ + index * 2))
                  : ReadAt<float>(tri_logp_offset_ + index * 4);
}

uint64_t NgramModel::TriBegin(uint64_t bigram) const {
  if (compact_) {
    return static_cast<uint64_t>(ReadAt<uint32_t>(tri_base_offset_ +
                                                  (bigram >> tri_block_shift_) * 4)) +
           ReadAt<uint16_t>(tri_lo_offset_ + bigram * 2);
  }
  return ReadAt<uint32_t>(tri_begin_offset_ + bigram * 4);
}

uint32_t NgramModel::Begin(uint32_t word) const {
  return ReadAt<uint32_t>(begin_offset_ + static_cast<uint64_t>(word) * 4);
}

int32_t NgramModel::Id(const char* text, size_t size) const {
  const uint64_t key = HashText(text, size);
  if (compact_) {
    const uint64_t high = key & kKeyMask;
    for (uint64_t i = key & hash_mask_, probes = 0; probes <= hash_mask_;
         i = (i + 1) & hash_mask_, ++probes) {
      const uint64_t slot = ReadAt<uint64_t>(hash_offset_ + i * 8);
      if (!slot) return kUnseen;
      if ((slot & kKeyMask) == high) {
        const uint64_t id = (slot & 0xFFFFFF) - 1;
        return id < words_count_ ? static_cast<int32_t>(id) : kUnseen;
      }
    }
    return kUnseen;
  }
  for (uint64_t i = key & hash_mask_, probes = 0; probes <= hash_mask_;
       i = (i + 1) & hash_mask_, ++probes) {
    const HashSlotV2 slot = ReadAt<HashSlotV2>(hash_offset_ + i * sizeof(HashSlotV2));
    if (slot.key == key) return slot.id < words_count_ ? static_cast<int32_t>(slot.id) : kUnseen;
    if (!slot.key) return kUnseen;
  }
  return kUnseen;
}

int64_t NgramModel::FindBigram(uint64_t first, uint64_t last, uint32_t word) const {
  if (!compact_) {
    uint64_t lo = first, hi = last;
    while (lo < hi) {
      const uint64_t mid = lo + (hi - lo) / 2;
      if (ReadAt<uint32_t>(next_offset_ + mid * 4) < word)
        lo = mid + 1;
      else
        hi = mid;
    }
    return lo < last && ReadAt<uint32_t>(next_offset_ + lo * 4) == word
               ? static_cast<int64_t>(lo)
               : -1;
  }
  const uint64_t end = last;
  while (first < last) {
    const uint64_t mid = first + (last - first) / 2;
    if (ReadId24(data_.data() + next_offset_ + mid * 3) < word)
      first = mid + 1;
    else
      last = mid;
  }
  return first < end && ReadId24(data_.data() + next_offset_ + first * 3) == word
             ? static_cast<int64_t>(first)
             : -1;
}

int64_t NgramModel::FindTrigram(uint64_t first, uint64_t last, uint32_t word) const {
  if (!compact_) {
    uint64_t lo = first, hi = last;
    while (lo < hi) {
      const uint64_t mid = lo + (hi - lo) / 2;
      if (ReadAt<uint32_t>(tri_next_offset_ + mid * 4) < word)
        lo = mid + 1;
      else
        hi = mid;
    }
    return lo < last && ReadAt<uint32_t>(tri_next_offset_ + lo * 4) == word
               ? static_cast<int64_t>(lo)
               : -1;
  }
  const uint64_t end = last;
  while (first < last) {
    const uint64_t mid = first + (last - first) / 2;
    if (ReadId24(data_.data() + tri_next_offset_ + mid * 3) < word)
      first = mid + 1;
    else
      last = mid;
  }
  return first < end && ReadId24(data_.data() + tri_next_offset_ + first * 3) == word
             ? static_cast<int64_t>(first)
             : -1;
}

double NgramModel::Start(int32_t word, bool sentence_start) const {
  if (sentence_start) return LogProb(Bos(), word);
  return word == kUnseen ? static_cast<double>(unseen_ml_) : LnMl(word);
}

double NgramModel::LogProb(int32_t history, int32_t word) const {
  const double lower = word == kUnseen ? static_cast<double>(unseen_lower_) : LnLower(word);
  if (history == kUnseen) return lower;
  if (word != kUnseen) {
    const int64_t found = FindBigram(Begin(static_cast<uint32_t>(history)),
                                     Begin(static_cast<uint32_t>(history) + 1),
                                     static_cast<uint32_t>(word));
    if (found >= 0) return BigramLogp(static_cast<uint64_t>(found));
  }
  return LnBackoff(history) + lower;
}

double NgramModel::LogProb3(int32_t history2, int32_t history, int32_t word) const {
  const double bigram = LogProb(history, word);
  if (history2 == kUnseen || history == kUnseen) return bigram;
  const int64_t pair = FindBigram(Begin(static_cast<uint32_t>(history2)),
                                  Begin(static_cast<uint32_t>(history2) + 1),
                                  static_cast<uint32_t>(history));
  if (pair < 0) return bigram;
  const uint64_t b = static_cast<uint64_t>(pair);
  if (word != kUnseen) {
    const int64_t found = FindTrigram(TriBegin(b), TriBegin(b + 1), static_cast<uint32_t>(word));
    if (found >= 0) return TriLogp(static_cast<uint64_t>(found));
  }
  return BigramBackoff(b) + bigram;
}

void NgramModel::Decompose(const std::string& text, std::vector<int32_t>* parts) const {
  constexpr size_t kMaxChars = 8;
  std::vector<size_t> starts;
  for (size_t i = 0; i < text.size(); ++i)
    if ((static_cast<unsigned char>(text[i]) & 0xC0) != 0x80) starts.push_back(i);
  starts.push_back(text.size());
  const size_t n = starts.size() - 1;
  std::vector<double> best(n + 1, -std::numeric_limits<double>::infinity());
  std::vector<size_t> back(n + 1, 0);
  std::vector<int32_t> ids(n + 1, kUnseen);
  best[0] = 0;
  for (size_t i = 0; i < n; ++i) {
    for (size_t j = i + 1; j <= n && j - i <= kMaxChars; ++j) {
      const int32_t id = Id(text.data() + starts[i], starts[j] - starts[i]);
      if (id == kUnseen && j > i + 1) continue;
      const double score = best[i] + (id == kUnseen ? static_cast<double>(unseen_ml_) : LnMl(id));
      if (score > best[j]) {
        best[j] = score;
        back[j] = i;
        ids[j] = id;
      }
    }
  }
  parts->clear();
  for (size_t k = n; k > 0; k = back[k]) parts->push_back(ids[k]);
  std::reverse(parts->begin(), parts->end());
}

double NgramModel::TextLogProb(const std::string& text, bool sentence_start) const {
  std::vector<size_t> at{0};
  for (size_t i = 0; i < text.size();) {
    const unsigned char c = static_cast<unsigned char>(text[i]);
    i += c < 0x80 ? 1 : c < 0xE0 ? 2 : c < 0xF0 ? 3 : 4;
    at.push_back(std::min(i, text.size()));
  }
  const size_t n = at.size() - 1;
  struct State {
    double value;
    int32_t prev2, prev1;
  };
  std::vector<std::vector<State>> states(n + 1);
  constexpr size_t kStates = 4;
  for (size_t end = 1; end <= n; ++end) {
    auto& here = states[end];
    for (size_t start = end > 8 ? end - 8 : 0; start < end; ++start) {
      if (start && states[start].empty()) continue;
      const int32_t id = Id(text.data() + at[start], at[end] - at[start]);
      if (id == kUnseen && end - start > 1) continue;
      const std::vector<State> fresh{{0, kUnseen, kUnseen}};
      const std::vector<State>& from = start ? states[start] : fresh;
      for (const State& s : from) {
        const double value =
            s.value + (start ? LogProb3(s.prev2, s.prev1, id) : Start(id, sentence_start));
        const State next{value, s.prev1, id};
        auto same = std::find_if(here.begin(), here.end(),
                                 [&](const State& o) { return o.prev1 == id; });
        if (same != here.end()) {
          if (value > same->value) *same = next;
          continue;
        }
        if (here.size() < kStates) {
          here.push_back(next);
          continue;
        }
        auto worst = std::min_element(here.begin(), here.end(),
                                      [](const State& a, const State& b) { return a.value < b.value; });
        if (value > worst->value) *worst = next;
      }
    }
  }
  double best = -std::numeric_limits<double>::infinity();
  for (const State& s : states[n]) best = std::max(best, s.value);
  return best;
}

}  // namespace cyime::sentence_score
