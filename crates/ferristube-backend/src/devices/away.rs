use ferristube_link::{Device, Status};
use ferristube_text::devices::{last_seen_months, last_seen_weeks, last_seen_years};

const DAY: u64 = 24 * 60 * 60;
// Until then, nobody wonders where it is.
const LONG: u64 = 14;

// For a device that is probably gone for good, as "Last seen 3 weeks ago".
pub fn last_seen(device: &Device) -> Option<String> {
    let days = device.last_seen.elapsed().ok()?.as_secs() / DAY;
    match days {
        _ if device.status != Status::Away => None,
        0..LONG => None,
        LONG..60 => Some(last_seen_weeks(days / 7)),
        60..730 => Some(last_seen_months(days / 30)),
        _ => Some(last_seen_years(days / 365)),
    }
}
