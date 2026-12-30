use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetLocaleInfoEx, LOCALE_SLONGDATE};
use windows::core::PCWSTR;

const MAX_LENGTH: usize = 128;

// Like "5 Mar 2007", in the order and the language that the person chose in Windows.
pub fn write_date(year: u16, month: u16, day: u16) -> Option<String> {
    let mut pattern = [0; MAX_LENGTH];
    // SAFETY: Windows writes no more than the length of `pattern`. Without a name, it's the person's own format.
    let length = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SLONGDATE, Some(&mut pattern)) };
    let pattern = String::from_utf16(pattern.get(..usize::try_from(length).ok()?.checked_sub(1)?)?).ok()?;
    let pattern: Vec<u16> = short_pattern(&pattern).encode_utf16().chain([0]).collect();
    let date = SYSTEMTIME { wYear: year, wMonth: month, wDay: day, ..SYSTEMTIME::default() };
    let mut text = [0; MAX_LENGTH];
    // SAFETY: `pattern` ends with a zero, and both live until the call is over. Windows writes no more than the
    // length of `text`.
    let length = unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            Some(&raw const date),
            PCWSTR(pattern.as_ptr()),
            Some(&mut text),
            PCWSTR::null(),
        )
    };
    String::from_utf16(text.get(..usize::try_from(length).ok()?.checked_sub(1)?)?).ok()
}

// The long date without the day of the week, and with a short month.
fn short_pattern(pattern: &str) -> String {
    let (mut short, mut is_quoted, mut rest) = (String::new(), false, pattern);
    while let Some(letter) = rest.chars().next() {
        let run = rest.chars().take_while(|next| *next == letter).count();
        let length = run * letter.len_utf8();
        match letter {
            '\'' => {
                is_quoted ^= run % 2 == 1;
                short.push_str(&rest[..length]);
            }
            'd' if !is_quoted && run >= 3 => {}
            'M' if !is_quoted && run >= 3 => short.push_str("MMM"),
            _ => short.push_str(&rest[..length]),
        }
        rest = &rest[length..];
    }
    short.trim_matches(|letter: char| letter.is_whitespace() || matches!(letter, ',' | '.' | '،')).to_owned()
}
