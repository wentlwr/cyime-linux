//! Pure-Rust equivalents of the portable C++20 native code.
//!
//! Every function mirrors the corresponding C++ implementation bit for bit
//! (verified by `tests/portable_parity.rs`), so the crate remains usable and
//! testable without a C++ toolchain.

pub mod algebra;
pub mod full_pinyin_aux;
pub mod full_pinyin_tail;
pub mod ngram;

use std::path::Path;

use crate::types::{
    AlgebraRequest, AlgebraResult, FullPinyinAuxRequest, FullPinyinAuxResponse,
    FullPinyinTailRequest, FullPinyinTailResponse, OfferFullPinyinTailsRequest,
    OfferFullPinyinTailsResponse, SentenceRescoreRequest, SentenceRescoreResponse,
};
use crate::NativeError;

pub fn algebra_by_part(request: &AlgebraRequest) -> AlgebraResult {
    algebra::algebra_by_part(request)
}

pub fn full_pinyin_aux(
    request: &FullPinyinAuxRequest,
) -> Result<FullPinyinAuxResponse, NativeError> {
    full_pinyin_aux::full_pinyin_aux_request(request)
}

pub fn full_pinyin_tail(request: &FullPinyinTailRequest) -> FullPinyinTailResponse {
    full_pinyin_aux::full_pinyin_tail_request(request)
}

pub fn offer_full_pinyin_tails(
    request: &OfferFullPinyinTailsRequest,
) -> Result<OfferFullPinyinTailsResponse, NativeError> {
    full_pinyin_tail::offer_full_pinyin_tails_request(request)
}

pub fn sentence_rescore_scores(
    request: &SentenceRescoreRequest,
) -> Result<SentenceRescoreResponse, NativeError> {
    let model = ngram::NgramModel::open(Path::new(&request.model_path))
        .ok_or(NativeError::ModelUnavailable)?;
    let scores = request
        .texts
        .iter()
        .map(|text| {
            let score = model.text_log_prob(text, request.sentence_start);
            if score.is_finite() {
                Some(score)
            } else {
                None
            }
        })
        .collect();
    Ok(SentenceRescoreResponse { scores, ok: true })
}
