use ferristube_android_sys::Argument::Int;
use ferristube_android_sys::{call_static_bool, call_static_text};

const PHONE: &str = "Phone";

pub fn is_on_battery() -> bool {
    call_static_bool(PHONE, "isOnBattery", &[]).unwrap_or(true)
}

// Android's switch for people who want less motion turns all animations off.
pub fn are_animations_on() -> bool {
    call_static_bool(PHONE, "areAnimationsOn", &[]).unwrap_or(true)
}

// Like "5 Mar 2007", in the person's language and order.
pub fn write_date(year: u16, month: u16, day: u16) -> Option<String> {
    let numbers = [Int(year.into()), Int(month.into()), Int(day.into())];
    call_static_text(PHONE, "writeDate", &numbers).ok()?
}
