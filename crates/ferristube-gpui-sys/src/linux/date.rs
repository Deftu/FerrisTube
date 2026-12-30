use std::ffi::{CStr, c_char, c_int};
use std::mem::zeroed;
use std::ptr::null_mut;

const MAX_LENGTH: usize = 128;

// Like "5 Mar 2007", in the order and the language of the person's `LC_TIME`.
pub fn write_date(year: u16, month: u16, day: u16) -> Option<String> {
    // SAFETY: the name ends with a zero, and an empty one stands for what the person has set.
    let locale = unsafe { libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), null_mut()) };
    if locale.is_null() {
        return None;
    }
    let text = write(locale, year, month, day);
    // SAFETY: it's ours, and nothing uses it any more.
    unsafe { libc::freelocale(locale) };
    text
}

fn write(locale: libc::locale_t, year: u16, month: u16, day: u16) -> Option<String> {
    // SAFETY: the locale is alive, and the text is only looked at before the next call.
    let usual = unsafe { CStr::from_ptr(libc::nl_langinfo_l(libc::D_FMT, locale)) }.to_str().ok()?;
    let pattern = match usual.find(['d', 'e', 'm', 'Y', 'y', 'D', 'F']).and_then(|at| usual[at..].chars().next()) {
        Some('m' | 'D') => c"%b %e, %Y",
        Some('Y' | 'y' | 'F') => c"%Y %b %e",
        _ => c"%e %b %Y",
    };
    // SAFETY: all zeros is a valid time.
    let mut time: libc::tm = unsafe { zeroed() };
    time.tm_year = c_int::from(year) - 1900;
    time.tm_mon = c_int::from(month) - 1;
    time.tm_mday = c_int::from(day);
    let mut text = [0_u8; MAX_LENGTH];
    // SAFETY: the month is between 0 and 11 for every date there is, and no more than the length is written.
    let length = unsafe {
        libc::strftime_l(text.as_mut_ptr().cast::<c_char>(), text.len(), pattern.as_ptr(), &raw const time, locale)
    };
    // A day with one digit has a space in front of it.
    let text = String::from_utf8(text.get(..length)?.to_vec()).ok()?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}
