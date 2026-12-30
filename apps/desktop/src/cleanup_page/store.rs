use jiff::Timestamp;

const DAY: i64 = 24 * 60 * 60;

pub fn now() -> i64 {
    Timestamp::now().as_second()
}

// Whether what was asked at `time` still counts. A clock that was set back doesn't make it last longer.
pub fn is_fresh(time: i64) -> bool {
    (0..DAY).contains(&(now() - time))
}
