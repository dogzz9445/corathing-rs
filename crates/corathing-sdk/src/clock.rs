//! 이 PC 의 지역 시각. 시간대를 읽는 일은 운영체제 API 를 부르므로 SDK 안에 둔다 ([`crate::net`] 참고).

use chrono::{Datelike as _, Timelike as _};

/// 오늘 (년, 월, 일).
#[inline(never)]
pub fn today() -> (i32, u32, u32) {
    let now = chrono::Local::now();
    (now.year(), now.month(), now.day())
}

/// 지금 (시, 분, 초).
#[inline(never)]
pub fn time_of_day() -> (u32, u32, u32) {
    let now = chrono::Local::now();
    (now.hour(), now.minute(), now.second())
}

/// 지금 (UTC 초).
#[inline(never)]
pub fn now_utc() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 지금 이 PC 의 시차 (초, 한국은 32400).
#[inline(never)]
pub fn local_offset() -> i32 {
    chrono::Local::now().offset().local_minus_utc()
}
