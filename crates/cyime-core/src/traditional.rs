use std::ffi::c_void;

extern "C" {
    fn cyime_traditional_open() -> *mut c_void;
    fn cyime_traditional_close(handle: *mut c_void);
    fn cyime_traditional_convert(handle: *mut c_void, text: *mut u16, len: i32, cap: i32) -> i32;
}

struct Converter(*mut c_void);

impl Drop for Converter {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: one matching open per thread. The handle never escapes this module.
            unsafe { cyime_traditional_close(self.0) };
        }
    }
}

pub(crate) fn convert(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    thread_local! {
        // SAFETY: no arguments. A null result is handled below.
        static ICU: Converter = Converter(unsafe { cyime_traditional_open() });
    }
    ICU.with(|converter| {
        if converter.0.is_null() {
            return text.to_owned();
        }
        let mut buf: Vec<u16> = text.encode_utf16().collect();
        let len = buf.len();
        buf.resize(len * 2 + 1, 0);
        // SAFETY: ICU receives a live thread-local handle and a writable UTF-16
        // buffer with the original length and total capacity measured in units.
        let n = unsafe {
            cyime_traditional_convert(converter.0, buf.as_mut_ptr(), len as i32, buf.len() as i32)
        };
        buf.get(..n as usize)
            .and_then(|s| String::from_utf16(s).ok())
            .unwrap_or_else(|| text.to_owned())
    })
}
