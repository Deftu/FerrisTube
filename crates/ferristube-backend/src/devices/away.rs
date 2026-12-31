use ferristube_link::{Device, Status};

const DAY: u64 = 24 * 60 * 60;
// Until then, nobody wonders where it is.
const LONG: u64 = 14;

// For a device that is probably gone for good, as "3 weeks ago".
pub fn last_seen(device: &Device) -> Option<String> {
    let days = device.last_seen.elapsed().ok()?.as_secs() / DAY;
    match days {
        _ if device.status != Status::Away => None,
        0..LONG => None,
        LONG..60 => Some(format!("{} weeks ago", days / 7)),
        60..730 => Some(format!("{} months ago", days / 30)),
        _ => Some(format!("{} years ago", days / 365)),
    }
}
