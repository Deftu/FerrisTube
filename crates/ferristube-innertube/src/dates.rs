use jiff::civil::{Date, Weekday};
use jiff::{Span, ToSpan, ZonedDateTime};

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("Monday", Weekday::Monday),
    ("Tuesday", Weekday::Tuesday),
    ("Wednesday", Weekday::Wednesday),
    ("Thursday", Weekday::Thursday),
    ("Friday", Weekday::Friday),
    ("Saturday", Weekday::Saturday),
    ("Sunday", Weekday::Sunday),
];

pub fn today() -> Date {
    ZonedDateTime::now().date()
}

// Reads "3 years ago" or "Streamed 2 weeks ago". YouTube rounds down, so it's this day or an earlier one.
pub fn ago(text: &str, today: Date) -> Option<Date> {
    let mut words = text.strip_suffix(" ago")?.rsplit(' ');
    let unit = words.next()?;
    let count: i32 = words.next()?.parse().ok()?;
    let span: Span = match unit.strip_suffix('s').unwrap_or(unit) {
        "second" | "minute" | "hour" => 0.days(),
        "day" => Span::new().try_days(count).ok()?,
        "week" => Span::new().try_weeks(count).ok()?,
        "month" => Span::new().try_months(count).ok()?,
        "year" => Span::new().try_years(count).ok()?,
        _ => return None,
    };
    today.checked_sub(span).ok()
}

// Reads what History puts above a day: "Today", "Monday", "Dec 12" or "Dec 12, 2024".
pub fn heading(text: &str, today: Date) -> Option<Date> {
    let text = text.trim();
    match text {
        "Today" => return Some(today),
        "Yesterday" => return today.yesterday().ok(),
        _ => {}
    }
    if let Some((_, day)) = WEEKDAYS.iter().find(|(name, _)| *name == text) {
        return today.nth_weekday(-1, *day).ok();
    }
    let parse = |text: &str| ["%b %d, %Y", "%B %d, %Y"].iter().find_map(|format| Date::strptime(format, text).ok());
    if let Some(date) = parse(text) {
        return Some(date);
    }
    let this_year = parse(&format!("{text}, {}", today.year()));
    if let Some(date) = this_year.filter(|date| *date <= today) {
        return Some(date);
    }
    parse(&format!("{text}, {}", today.year() - 1))
}
