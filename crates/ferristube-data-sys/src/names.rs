pub const SETTINGS: &str = "settings.json";
pub const CACHE: &str = "cache";
pub const SIGN_IN: &str = "sign-in";
pub const VOICE: &str = "voice";
pub const LOGS: &str = "logs";
pub const DOWNLOADS: &str = "downloads";

// A file that was being written when the app was killed.
const UNFINISHED: [&str; 2] = [".partial", ".new"];

// Whatever the app saves beside its settings has to be in one of these, or it's taken for somebody else's and stays.
const OF_SETTINGS: [&str; 16] = [
    SETTINGS,
    "settings-damaged.json",
    "past-searches.json",
    "left-off.json",
    "notifications.json",
    "updates.json",
    "failed-update.json",
    "return-dislike-id",
    "now-playing.txt",
    "cleanup",
    "extensions",
    "running.lock",
    "running.sock",
    "secrets",
    "secrets.key",
    "secrets.lock",
];
const OF_REST: [&str; 6] = [SIGN_IN, "sign-in.old", "sign-in-for-others", "sign-in-for-others.old", VOICE, LOGS];
const OF_VIDEOS: [&str; 1] = [DOWNLOADS];
// Copies with a number at the end.
const COPIES: &str = "settings-before-restore";

const MANIFEST: &str = "manifest";
const SINGLE: [&str; 5] = [MANIFEST, "video", "audio", "thumbnail", "comments"];
const NUMBERED: [&str; 5] = ["captions", "channel", "chapter", "subject", "previews"];
const ENDINGS: [&str; 8] = ["json", "mp4", "webm", "m4a", "jpg", "png", "webp", "new"];
const BESIDE_VIDEOS: [&str; 3] = ["order.json", "order.new", "in-use.lock"];
pub const IN_USE: &str = BESIDE_VIDEOS[2];
const ID: usize = 11;

// For whoever compares them with what the app really writes.
pub const CHECKED_NAMES: [&[&str]; 3] = [&OF_SETTINGS, &OF_REST, &OF_VIDEOS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Settings,
    Videos,
    Rest,
}

// Of something right in a folder of the app. Nothing if the app doesn't make it.
pub fn group(name: &str) -> Option<Group> {
    if is_of_videos(name) {
        return Some(Group::Videos);
    }
    let whole = UNFINISHED.iter().find_map(|ending| name.strip_suffix(ending)).unwrap_or(name);
    // `with_extension` puts the ending in the place of the old one.
    let is = |known: &str| {
        known == whole || (whole != name && known.rsplit_once('.').is_some_and(|(stem, _)| stem == whole))
    };
    if OF_SETTINGS.into_iter().any(is) || is_copy(whole) {
        Some(Group::Settings)
    } else if OF_REST.into_iter().any(is) {
        Some(Group::Rest)
    } else {
        OF_VIDEOS.into_iter().any(is).then_some(Group::Videos)
    }
}

pub fn is_copy(name: &str) -> bool {
    let Some(end) = name.strip_prefix(COPIES) else { return false };
    let number = end.strip_suffix(".json").unwrap_or(end);
    number.is_empty() || number.strip_prefix('-').is_some_and(is_number)
}

// What is right in a folder for videos.
pub fn is_of_videos(name: &str) -> bool {
    is_beside_videos(name) || is_video(name)
}

pub fn is_beside_videos(name: &str) -> bool {
    BESIDE_VIDEOS.contains(&name)
}

// The video's ID, and then which of its letters are capital. Nobody gives a folder such a name by chance.
pub fn is_video(name: &str) -> bool {
    let Some((id, capitals)) = name.split_at_checked(ID).filter(|(id, _)| id.is_ascii()) else { return false };
    let is_id = id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    let bits = id.bytes().fold(0_u16, |bits, byte| bits << 1 | u16::from(byte.is_ascii_uppercase()));
    is_id && capitals.strip_prefix('.').is_some_and(|capitals| capitals == format!("{bits:03x}"))
}

// What is in the folder of one video.
pub fn is_part_of_video(name: &str) -> bool {
    let Some((stem, ending)) = name.split_once('.') else { return false };
    let is_numbered =
        || stem.rsplit_once('-').is_some_and(|(kind, number)| NUMBERED.contains(&kind) && is_number(number));
    ENDINGS.contains(&ending) && (SINGLE.contains(&stem) || is_numbered())
}

// Goes last, as it says what the folder is.
pub fn is_manifest(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, _)| stem == MANIFEST)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
