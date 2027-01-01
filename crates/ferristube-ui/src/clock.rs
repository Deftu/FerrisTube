use ferristube_innertube::plain_digit;

// "1:02:03", as every place in a video is written.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

// Of "1:02:03", with the digits of any language. Nothing for "LIVE".
pub fn seconds(length: &str) -> Option<u32> {
    length.split(':').try_fold(0_u32, |sum, part| {
        let part = part.chars().filter(|letter| !matches!(letter, '\u{200e}' | '\u{200f}'));
        let digits = part.map(|letter| plain_digit(letter).to_digit(10));
        let part = digits.reduce(|sum, digit| sum?.checked_mul(10)?.checked_add(digit?))??;
        sum.checked_mul(60)?.checked_add(part)
    })
}

// Tenths of a second, because a section often starts between two seconds.
pub fn exact_clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let (hours, minutes, seconds, tenths) = (tenths / 36_000, tenths / 600 % 60, tenths / 10 % 60, tenths % 10);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{tenths}")
    } else {
        format!("{minutes}:{seconds:02}.{tenths}")
    }
}
