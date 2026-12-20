#ifndef CYIME_NATIVE_SENTENCE_SCORE_H_
#define CYIME_NATIVE_SENTENCE_SCORE_H_

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace cyime::sentence_score {

// Word trigram model shared with CyIME (CYT9NGR2 / CYT9NGR3 layouts, natural-log scores).
// Pure C++ with no Rime/ONNX dependencies. Layout rerank is deliberately not part of it.
class NgramModel {
 public:
  static constexpr int32_t kUnseen = -1;

  // Cached per path for the process lifetime; nullptr when absent or invalid.
  static std::shared_ptr<const NgramModel> Open(const std::string& path);
  static std::shared_ptr<const NgramModel> FromBytes(std::vector<char> bytes);
  static void ForgetOpened();

  int32_t Id(const char* text, size_t size) const;
  int32_t Id(const std::string& text) const { return Id(text.data(), text.size()); }
  int32_t Bos() const { return bos_; }
  int32_t Eos() const { return eos_; }
  uint32_t Words() const { return words_count_; }
  uint32_t Version() const { return version_; }

  double Start(int32_t word, bool sentence_start) const;
  double LogProb(int32_t history, int32_t word) const;
  double LogProb3(int32_t history2, int32_t history, int32_t word) const;
  void Decompose(const std::string& text, std::vector<int32_t>* parts) const;
  // ln P(text) over the best split into model words (up to 8 characters) with a beam of 4
  // last-word states; matches the original T9TextLogProb.
  double TextLogProb(const std::string& text, bool sentence_start = false) const;

 private:
  NgramModel() = default;
  bool Parse();
  bool ParseV2(const char* header);
  bool ParseV3(const char* header);

  template <typename T>
  T ReadAt(uint64_t offset) const {
    T value{};
    if (offset > data_.size() || sizeof(T) > data_.size() - offset) return value;
    __builtin_memcpy(&value, data_.data() + offset, sizeof(T));
    return value;
  }

  double LnLower(int32_t word) const;
  double LnMl(int32_t word) const;
  double LnBackoff(int32_t word) const;
  double BigramLogp(uint64_t index) const;
  double BigramBackoff(uint64_t index) const;
  double TriLogp(uint64_t index) const;
  uint64_t TriBegin(uint64_t bigram) const;
  uint32_t Begin(uint32_t word) const;
  int64_t FindBigram(uint64_t first, uint64_t last, uint32_t word) const;
  int64_t FindTrigram(uint64_t first, uint64_t last, uint32_t word) const;

  bool compact_ = false;
  uint32_t version_ = 0;
  uint32_t words_count_ = 0;
  int32_t eos_ = kUnseen;
  int32_t bos_ = kUnseen;
  uint64_t bigrams_ = 0;
  uint64_t trigrams_ = 0;
  uint64_t hash_mask_ = 0;
  float unseen_lower_ = 0;
  float unseen_ml_ = 0;
  uint32_t tri_block_shift_ = 0;
  uint64_t hash_offset_ = 0;
  uint64_t word_offset_ = 0;
  uint64_t begin_offset_ = 0;
  uint64_t next_offset_ = 0;
  uint64_t logp_offset_ = 0;
  uint64_t bigram_backoff_offset_ = 0;
  uint64_t tri_begin_offset_ = 0;
  uint64_t tri_next_offset_ = 0;
  uint64_t tri_logp_offset_ = 0;
  uint64_t tri_base_offset_ = 0;
  uint64_t tri_lo_offset_ = 0;
  std::vector<char> data_;
};

uint64_t HashText(const char* text, size_t size);

}  // namespace cyime::sentence_score

#endif
