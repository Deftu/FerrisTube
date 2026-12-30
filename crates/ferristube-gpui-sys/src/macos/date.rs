use objc2_foundation::{NSCalendar, NSDateComponents, NSDateFormatter, NSDateFormatterStyle};

// Like "5 Mar 2007", in the order and the language that the person chose in the system.
pub fn write_date(year: u16, month: u16, day: u16) -> Option<String> {
    let parts = NSDateComponents::new();
    parts.setYear(isize::try_from(year).ok()?);
    parts.setMonth(isize::try_from(month).ok()?);
    parts.setDay(isize::try_from(day).ok()?);
    let date = NSCalendar::currentCalendar().dateFromComponents(&parts)?;
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::MediumStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::NoStyle);
    Some(formatter.stringFromDate(&date).to_string())
}
