//! UTC timestamps for manifests, model state and diagnostic filenames.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn utc_at(elapsed: Duration, compact: bool) -> String {
    let seconds = elapsed.as_secs() as libc::time_t;
    let mut utc = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: gmtime_r writes to the caller's buffer on success and holds no
    // references after returning. It does not share the static gmtime buffer.
    let t = unsafe {
        if libc::gmtime_r(&seconds, utc.as_mut_ptr()).is_null() {
            return if compact {
                "19700101T000000.000Z"
            } else {
                "1970-01-01T00:00:00.000Z"
            }
            .into();
        }
        utc.assume_init()
    };
    let (date_sep, time_sep) = if compact { ("", "") } else { ("-", ":") };
    format!(
        "{:04}{date_sep}{:02}{date_sep}{:02}T{:02}{time_sep}{:02}{time_sep}{:02}.{:03}Z",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
        elapsed.subsec_millis()
    )
}

pub fn utc_timestamp() -> String {
    utc_at(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default(),
        false,
    )
}

pub fn utc_filename_timestamp() -> String {
    utc_at(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default(),
        true,
    )
}

#[test]
fn utc_formats_keep_leap_day_and_milliseconds() {
    let time = Duration::from_millis(1_709_164_800_123);
    assert_eq!(utc_at(time, false), "2024-02-29T00:00:00.123Z");
    assert_eq!(utc_at(time, true), "20240229T000000.123Z");
}
