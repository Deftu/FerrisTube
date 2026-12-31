use ferristube_extension::Info;

// How a phone calls an option. A computer has room for more.
#[derive(Clone, Copy)]
pub struct Words {
    pub name: &'static str,
}

const fn words(name: &'static str) -> Option<Words> {
    Some(Words { name })
}

pub fn sponsorblock(id: &str) -> Option<Words> {
    match id {
        "sponsor" => words("Sponsors"),
        "selfpromo" => words("Self-promotion"),
        "interaction" => words("Subscribe reminders"),
        "intro" => words("Intros"),
        "outro" => words("Credits"),
        "preview" => words("Previews and recaps"),
        "hook" => words("Greetings"),
        "filler" => words("Tangents and jokes"),
        "music_offtopic" => words("Not music"),
        _ => None,
    }
}

pub fn dearrow(id: &str) -> Option<Words> {
    match id {
        "titles" => words("Titles"),
        "title-format" => words("Capital letters"),
        "no-emojis" => words("Remove emojis"),
        "thumbnails" => words("Thumbnails"),
        "frames" => words("Use a frame if there's none"),
        _ => None,
    }
}

pub fn dislikes(id: &str) -> Option<Words> {
    match id {
        "shares-ratings" => words("Share your ratings"),
        _ => None,
    }
}

pub fn ambient(id: &str) -> Option<Words> {
    match id {
        "spread" => words("Spread"),
        "blur" => words("Blur"),
        "brightness" => words("Brightness"),
        "saturation" => words("Saturation"),
        "fill-bars" => words("Cover black bars"),
        _ => None,
    }
}

// Only what this app has and really hides.
pub fn tidy(id: &str) -> Option<Words> {
    match id {
        "shorts" => words("Hide Shorts"),
        "hide-shorts" => words("Everywhere"),
        "shorts-home" => words("Home"),
        "shorts-subscriptions" => words("Subscriptions"),
        "shorts-search" => words("Search and related videos"),
        "shorts-channels" => words("Channels"),
        "shorts-guide" => words("Tab"),
        "shorts-as-videos" => words("Open as normal videos"),
        "hide" => words("Hide videos"),
        "channels" => words("Channels"),
        "words" => words("Words in titles"),
        "watched" => words("Watched"),
        "watched-from" => words("Watched from"),
        "members" => words("Members only"),
        "live" => words("Live"),
        "upcoming" => words("Upcoming"),
        "mixes" => words("Mixes"),
        "playlists" => words("Playlists"),
        "short-videos" => words("Short videos"),
        "shorter-than" => words("Shorter than"),
        "long-videos" => words("Long videos"),
        "longer-than" => words("Longer than"),
        "types" => words("Hide types"),
        "type-music" => words("Music"),
        "type-artists" => words("Artists' channels"),
        "type-podcasts" => words("Podcasts"),
        "type-products" => words("With products"),
        "type-capitals" => words("Titles in capitals"),
        "types-in-search" => words("In search too"),
        "feeds" => words("Hide on Home and in Subscriptions"),
        "feed-chips" => words("Topics"),
        "posts" => words("Posts"),
        "channel-trailer" => words("Channel trailers"),
        "bars" => words("Hide in the bars"),
        "create-button" => words("Create button"),
        "bell" => words("Bell"),
        "bell-count" => words("Number on the bell"),
        "search" => words("Hide in search"),
        "search-suggestions" => words("Suggestions"),
        "focus" => words("Hide on the video page"),
        "related" => words("Related videos"),
        "live-chat" => words("Live chat"),
        "transcript" => words("Transcript"),
        "summaries" => words("AI summaries"),
        "subjects" => words("Music and people"),
        "creator-links" => words("The channel's links"),
        "like-buttons" => words("Like and dislike"),
        "share-button" => words("Share"),
        "save-button" => words("Save"),
        "download-button" => words("Download"),
        "player" => words("Hide in the player"),
        "info-cards" => words("Cards"),
        "autoplay-switch" => words("Autoplay switch"),
        "replay-graph" => words("Most replayed graph"),
        "screenshot-button" => words("Screenshot"),
        "devices-button" => words("Play on a TV or computer"),
        "section-loop" => words("Looping a part"),
        "channel-speed" => words("Speed for channels"),
        "picture-menu" => words("Picture"),
        "talk" => words("Hide comments"),
        "comments" => words("All comments"),
        _ => None,
    }
}

// Only where nobody could guess it.
pub fn note(info: &Info, id: &str) -> Option<&'static str> {
    match (info.id, id) {
        ("ambient-light", "fill-bars") => Some("In the video's own picture"),
        ("dearrow", "thumbnails") => Some("DeArrow sees which videos these are"),
        ("return-dislike", "shares-ratings") => Some("Under a random ID"),
        ("tidy", "type-podcasts") => Some("Not single episodes"),
        _ => None,
    }
}

pub fn steps(id: &str) -> &'static [f64] {
    match id {
        "spread" => &[10.0, 17.0, 30.0, 50.0, 80.0],
        "blur" => &[0.0, 15.0, 30.0, 50.0, 75.0, 100.0],
        "brightness" | "saturation" => &[50.0, 75.0, 100.0, 125.0, 150.0, 200.0],
        "watched-from" => &[25.0, 50.0, 70.0, 80.0, 90.0, 100.0],
        "shorter-than" => &[1.0, 2.0, 3.0, 5.0, 10.0, 20.0, 30.0],
        "longer-than" => &[10.0, 20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0, 240.0],
        _ => &[],
    }
}
