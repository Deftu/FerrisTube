use std::ops::RangeInclusive;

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

// YouTube is from 2005. Other calendars have other years.
const YEARS: RangeInclusive<i16> = 2005..=2100;

// Reads "Mar 5, 2007" and "5 Mar 2007", also with words in front, and in other languages "05.03.2007" or "2007/03/05".
// `shown` is the same day as the description writes it, like "5. März". It tells the day from the month.
pub fn written(text: &str, shown: &str) -> Option<Date> {
    let text: String = text.chars().filter(|letter| !is_direction_mark(*letter)).collect();
    let start = text.rmatch_indices(' ').nth(2).map_or(0, |(space, _)| space + 1);
    let words = &text[start..];
    if let Some(date) = ["%b %d, %Y", "%d %b %Y"].iter().find_map(|format| Date::strptime(format, words).ok()) {
        return Some(date);
    }
    let start = text.find(|letter: char| letter.is_ascii_digit())?;
    let end = text.rfind(|letter: char| letter.is_ascii_digit())? + 1;
    let parts: Vec<_> = text[start..end].split(['.', '/', '-']).map(str::trim).collect();
    let &[first, second, third] = parts.as_slice() else { return None };
    let is_year = |part: &str| part.len() == 4;
    let number = |part: &str| part.parse::<i8>().ok();
    let year = |part: &str| part.parse::<i16>().ok().filter(|year| YEARS.contains(year));
    if is_year(first) {
        return Date::new(year(first)?, number(second)?, number(third)?).ok();
    }
    let (year, first, second) = (year(third).filter(|_| is_year(third))?, number(first)?, number(second)?);
    let mut shown = shown.split(|letter: char| !letter.is_ascii_digit()).filter(|part| !part.is_empty());
    let day = match (shown.next(), shown.next()) {
        (Some(only), None) => number(only),
        _ => None,
    };
    let (month, day) = match day {
        _ if first == second || first > 12 => (second, first),
        _ if second > 12 => (first, second),
        Some(day) if day == first => (second, first),
        Some(day) if day == second => (first, second),
        _ => return None,
    };
    Date::new(year, month, day).ok()
}

// YouTube puts them around names and into dates, for languages that are written from right to left.
pub fn is_direction_mark(letter: char) -> bool {
    matches!(letter, '\u{200e}' | '\u{200f}' | '\u{2066}'..='\u{2069}')
}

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
