#ifndef CYIME_NATIVE_H_
#define CYIME_NATIVE_H_

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct cyime_native_buffer {
  char* data;
  size_t len;
} cyime_native_buffer;

/*
 * All functions take a UTF-8 JSON request and return a UTF-8 JSON response
 * owned by the caller (release with cyime_native_free). Responses are always
 * objects; failures are {"ok":false,"error":"..."}.
 *
 * cyime_algebra_by_part:
 *   req {"rules":[str,...], "syllables":[str,...], "delimiter":str}
 *   rsp {"ok":true, "rules_loaded":bool, "applied":bool,
 *        "script":[{"key":str,"spellings":[{"text":str,"kind":str,
 *                   "end_pos":u64,"credibility":f64,"tips":str,
 *                   "is_correction":bool}]}]}
 *
 * cyime_full_pinyin_aux:
 *   req {"syllables":[str,...], "checks":[{"input":str,"end":u64?}]}
 *   rsp {"ok":true, "results":[bool,...]}
 *
 * cyime_full_pinyin_tail:
 *   req {"syllables":[str,...], "inputs":[str,...]}
 *   rsp {"ok":true, "shapes":[{"matched":false} |
 *        {"matched":true,"pinyin_length":u64,"code":str,
 *         "last_syllables":[[start,len],...]}]}
 *
 * cyime_offer_full_pinyin_tails:
 *   req {"input":str, "syllables":[str,...], "readings":[str,...],
 *        "double_pinyin":bool,
 *        "double_pinyin_keys":{key:[u32,...]},
 *        "sentences":[{"text":str,"components":[{"text":str,
 *                     "code":[u32,...],"weight":f64}],
 *                     "code":[u32,...],"word_lengths":[u64,...],
 *                     "start":u64,"weight":f64}],
 *        "tail_model_path":str, "tail_rows":[{"key":u64,"choices":[u16,...]}]}
 *   rsp {"ok":true, "sentences":[sentence,...]}   (same shape as input sentences)
 *
 * cyime_sentence_rescore_scores:
 *   req {"model_path":str, "texts":[str,...], "sentence_start":bool?}
 *   rsp {"ok":true, "scores":[f64 | null,...]}    (null = -inf)
 *   or {"ok":false,"error":"model_unavailable"}
 */
cyime_native_buffer cyime_algebra_by_part(const char* request_json);
cyime_native_buffer cyime_full_pinyin_aux(const char* request_json);
cyime_native_buffer cyime_full_pinyin_tail(const char* request_json);
cyime_native_buffer cyime_offer_full_pinyin_tails(const char* request_json);
cyime_native_buffer cyime_sentence_rescore_scores(const char* request_json);

void cyime_native_free(cyime_native_buffer buffer);
void cyime_sentence_forget_models(void);
const char* cyime_native_version(void);

#ifdef __cplusplus
}
#endif

#endif
