//! Safe bindings over the `cyime_native.h` C ABI.
//!
//! Every exported C function takes one JSON request and returns one JSON
//! response (possibly an error object). The typed wrappers serialize the
//! request, call into C++, free the native buffer and deserialize the response.

use std::ffi::{CStr, CString};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::types::*;
use crate::NativeError;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NativeBuffer {
    pub data: *mut std::ffi::c_char,
    pub len: usize,
}

mod raw {
    use super::NativeBuffer;
    use std::ffi::c_char;

    extern "C" {
        pub fn cyime_algebra_by_part(request_json: *const c_char) -> NativeBuffer;
        pub fn cyime_full_pinyin_aux(request_json: *const c_char) -> NativeBuffer;
        pub fn cyime_full_pinyin_tail(request_json: *const c_char) -> NativeBuffer;
        pub fn cyime_offer_full_pinyin_tails(request_json: *const c_char) -> NativeBuffer;
        pub fn cyime_sentence_rescore_scores(request_json: *const c_char) -> NativeBuffer;
        pub fn cyime_native_free(buffer: NativeBuffer);
        pub fn cyime_sentence_forget_models();
        pub fn cyime_native_version() -> *const c_char;
    }
}

type RawFunction = unsafe extern "C" fn(*const std::ffi::c_char) -> NativeBuffer;

fn call_raw(function: RawFunction, request_json: &str) -> String {
    let Ok(c_request) = CString::new(request_json) else {
        return r#"{"ok":false,"error":"request contains a NUL byte"}"#.to_string();
    };
    let buffer = unsafe { function(c_request.as_ptr()) };
    let bytes = if buffer.data.is_null() || buffer.len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(buffer.data as *const u8, buffer.len) }.to_vec()
    };
    unsafe { raw::cyime_native_free(buffer) };
    String::from_utf8_lossy(&bytes).into_owned()
}

fn call_typed<Request: Serialize, Response: DeserializeOwned>(
    function: RawFunction,
    request: &Request,
) -> Result<Response, NativeError> {
    let request_json = serde_json::to_string(request)
        .map_err(|error| NativeError::Request(format!("failed to encode native request: {error}")))?;
    decode_response(call_raw(function, &request_json))
}

fn decode_response<Response: DeserializeOwned>(response_json: String) -> Result<Response, NativeError> {
    let value: serde_json::Value = serde_json::from_str(&response_json)
        .map_err(|error| NativeError::Response(format!("invalid native JSON response: {error}")))?;
    let Some(object) = value.as_object() else {
        return Err(NativeError::Response("native response is not a JSON object".into()));
    };
    match object.get("ok").and_then(|value| value.as_bool()) {
        Some(true) => serde_json::from_value(value)
            .map_err(|error| NativeError::Response(format!("unexpected native response shape: {error}"))),
        Some(false) => {
            let message = object
                .get("error")
                .and_then(|value| value.as_str())
                .unwrap_or("unknown native error");
            Err(NativeError::from_message(message))
        }
        None => Err(NativeError::Response("native response is missing 'ok'".into())),
    }
}

pub fn algebra_by_part(request: &AlgebraRequest) -> Result<AlgebraResult, NativeError> {
    call_typed(raw::cyime_algebra_by_part, request)
}

pub fn full_pinyin_aux(request: &FullPinyinAuxRequest) -> Result<FullPinyinAuxResponse, NativeError> {
    call_typed(raw::cyime_full_pinyin_aux, request)
}

pub fn full_pinyin_tail(request: &FullPinyinTailRequest) -> Result<FullPinyinTailResponse, NativeError> {
    call_typed(raw::cyime_full_pinyin_tail, request)
}

pub fn offer_full_pinyin_tails(
    request: &OfferFullPinyinTailsRequest,
) -> Result<OfferFullPinyinTailsResponse, NativeError> {
    call_typed(raw::cyime_offer_full_pinyin_tails, request)
}

pub fn sentence_rescore_scores(
    request: &SentenceRescoreRequest,
) -> Result<SentenceRescoreResponse, NativeError> {
    call_typed(raw::cyime_sentence_rescore_scores, request)
}

/// Raw JSON entry points for debugging and cross-language harnesses.
pub fn algebra_by_part_json(request_json: &str) -> String {
    call_raw(raw::cyime_algebra_by_part, request_json)
}

pub fn full_pinyin_aux_json(request_json: &str) -> String {
    call_raw(raw::cyime_full_pinyin_aux, request_json)
}

pub fn full_pinyin_tail_json(request_json: &str) -> String {
    call_raw(raw::cyime_full_pinyin_tail, request_json)
}

pub fn offer_full_pinyin_tails_json(request_json: &str) -> String {
    call_raw(raw::cyime_offer_full_pinyin_tails, request_json)
}

pub fn sentence_rescore_scores_json(request_json: &str) -> String {
    call_raw(raw::cyime_sentence_rescore_scores, request_json)
}

/// Drop the C++ sentence-model cache (useful when model files are replaced).
pub fn sentence_forget_models() {
    unsafe { raw::cyime_sentence_forget_models() };
}

pub fn native_version() -> String {
    unsafe { CStr::from_ptr(raw::cyime_native_version()) }
        .to_string_lossy()
        .into_owned()
}
