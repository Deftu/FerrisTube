mod hiding;
mod needle;
mod options;
mod part;
mod sieve;
mod sifted;
mod types;
mod words;

use ferristube_extension::{Choice, Entries, Extension, Info, Kind, OptionInfo, Options};

pub use hiding::{Hiding, Listed, ListedKind};
pub use needle::Needle;
pub use options::{Frame, Tidy};
pub use part::{Part, Parts};
pub use sieve::{Sieve, Spot};
pub use sifted::Sifted;
pub use types::Types;

pub const CHANNELS: &str = "channels";
const WORDS: &str = "words";
const WATCHED: &str = "watched";
const WATCHED_FROM: &str = "watched-from";
const MEMBERS: &str = "members";
const LIVE: &str = "live";
const UPCOMING: &str = "upcoming";
const MIXES: &str = "mixes";
const PLAYLISTS: &str = "playlists";
const SHORT_VIDEOS: &str = "short-videos";
const SHORTER_THAN: &str = "shorter-than";
const LONG_VIDEOS: &str = "long-videos";
const LONGER_THAN: &str = "longer-than";
pub const ALL_SHORTS: &str = "hide-shorts";
const SHORTS_AS_VIDEOS: &str = "shorts-as-videos";
const MUSIC: &str = "type-music";
const ARTISTS: &str = "type-artists";
const PODCASTS: &str = "type-podcasts";
const PRODUCTS: &str = "type-products";
const CAPITALS: &str = "type-capitals";
const TYPES_IN_SEARCH: &str = "types-in-search";
const BELL: &str = "bell";
const BELL_COUNT: &str = "bell-count";
const COMMENTS: &str = "comments";
const DESCRIPTION: &str = "description";
const PICTURES: &str = "pictures";
const REPLAY_GRAPH: &str = "replay-graph";
const MOST_REPLAYED: &str = "most-replayed";

const SHORTS: [(&str, Part); 5] = [
    ("shorts-home", Part::ShortsOnHome),
    ("shorts-subscriptions", Part::ShortsInSubscriptions),
    ("shorts-search", Part::ShortsInSearch),
    ("shorts-channels", Part::ShortsOnChannels),
    ("shorts-guide", Part::ShortsInGuide),
];

const SWITCHES: [(&str, Part); 57] = [
    ("home", Part::HomeVideos),
    ("feed-chips", Part::FeedChips),
    ("feed-shelves", Part::FeedShelves),
    ("posts", Part::Posts),
    ("channel-trailer", Part::ChannelTrailer),
    ("guide-subscriptions", Part::GuideSubscriptions),
    ("guide-you", Part::GuideYou),
    ("guide-explore", Part::GuideExplore),
    ("guide-more", Part::GuideMore),
    ("guide-links", Part::GuideLinks),
    ("create-button", Part::CreateButton),
    ("voice-button", Part::VoiceButton),
    ("downloads-button", Part::DownloadsButton),
    (BELL, Part::Bell),
    (BELL_COUNT, Part::BellCount),
    ("search-suggestions", Part::SearchSuggestions),
    ("search-shelves", Part::SearchShelves),
    ("related", Part::Related),
    ("live-chat", Part::LiveChat),
    ("like-buttons", Part::LikeButtons),
    ("share-button", Part::ShareButton),
    ("download-button", Part::DownloadButton),
    ("save-button", Part::SaveButton),
    ("clip-button", Part::ClipButton),
    ("thanks-button", Part::ThanksButton),
    ("hype-button", Part::HypeButton),
    ("join-button", Part::JoinButton),
    ("more-button", Part::MoreButton),
    (DESCRIPTION, Part::Description),
    ("chapters", Part::Chapters),
    ("transcript", Part::Transcript),
    ("summaries", Part::Summaries),
    ("subjects", Part::Subjects),
    ("creator-links", Part::CreatorLinks),
    ("shop", Part::Shop),
    ("info-cards", Part::InfoCards),
    ("end-cards", Part::EndCards),
    ("end-videos", Part::EndVideos),
    ("watermark", Part::Watermark),
    (REPLAY_GRAPH, Part::ReplayGraph),
    ("autoplay-switch", Part::AutoplaySwitch),
    ("theater-button", Part::TheaterButton),
    ("devices-button", Part::DevicesButton),
    ("screenshot-button", Part::ScreenshotButton),
    ("volume-boost", Part::VolumeBoost),
    ("section-loop", Part::SectionLoop),
    ("channel-speed", Part::ChannelSpeed),
    ("picture-menu", Part::PictureMenu),
    (MOST_REPLAYED, Part::MostReplayed),
    ("on-top-switch", Part::OnTopSwitch),
    (COMMENTS, Part::Comments),
    ("replies", Part::Replies),
    ("comment-pictures", Part::CommentPictures),
    ("comment-order", Part::CommentOrder),
    ("member-badges", Part::MemberBadges),
    ("counts", Part::Counts),
    ("channel-pictures", Part::ChannelPictures),
];

pub static INFO: Info = Info {
    id: "tidy",
    name: "Tidy up",
    description: "Hides videos, counts and parts of pages you don't want to see.",
    credit: None,
    license: None,
    is_on_by_default: false,
    options: &[
        heading("shorts", "Hide Shorts", "Your history, playlists and downloads still show the ones you put there."),
        switch(ALL_SHORTS, "Hide Shorts everywhere", None),
        switch("shorts-home", "Shorts on Home", None),
        switch("shorts-subscriptions", "Shorts in Subscriptions", None),
        switch("shorts-search", "Shorts in search and related videos", None),
        switch("shorts-channels", "Shorts on channel pages", None),
        switch("shorts-guide", "Shorts in the guide", None),
        switch(
            SHORTS_AS_VIDEOS,
            "Open Shorts as normal videos",
            Some("When you open one from a link, your history or a playlist."),
        ),
        heading(
            "hide",
            "Hide videos",
            "On the home page, in search, in related videos, and when autoplay picks the next video. Channel pages, playlists, subscriptions and your history still show everything.",
        ),
        OptionInfo {
            id: CHANNELS,
            name: "Channels",
            description: Some(
                "A link or handle hides that one channel. A name hides every channel called exactly that. Shorts often don't say who made them, so some can still show up.",
            ),
            kind: Kind::List { of: Entries::Channels, hint: "Link, @handle or name" },
        },
        OptionInfo {
            id: WORDS,
            name: "Words in titles",
            description: Some("Whole words or phrases. Capital letters don't matter."),
            kind: Kind::List { of: Entries::Words, hint: "Word or phrase" },
        },
        switch(WATCHED, "Videos you've watched", Some("Goes by the red bar on the thumbnail.")),
        number(WATCHED_FROM, "Counts as watched from", (5.0, 100.0), 5.0, "%", 80.0),
        switch(MEMBERS, "Members-only videos", None),
        switch(LIVE, "Live streams", None),
        switch(UPCOMING, "Upcoming streams and premieres", None),
        switch(MIXES, "Mixes", None),
        switch(PLAYLISTS, "Playlists between videos", Some("Podcasts and albums too.")),
        switch(SHORT_VIDEOS, "Short videos", None),
        number(SHORTER_THAN, "Shorter than", (1.0, 30.0), 1.0, "min", 2.0),
        switch(LONG_VIDEOS, "Long videos", None),
        number(LONGER_THAN, "Longer than", (10.0, 240.0), 5.0, "min", 60.0),
        heading(
            "types",
            "Hide types of videos",
            "On Home, in Subscriptions, in related videos, and when autoplay picks the next video.",
        ),
        switch(MUSIC, "Music", Some("Songs, music videos, albums and music playlists.")),
        switch(ARTISTS, "Artists' own channels", Some("Everything they upload, like tour videos and trailers.")),
        switch(
            PODCASTS,
            "Podcasts",
            Some("Shows and their playlists. YouTube doesn't mark single episodes, so those still show up."),
        ),
        switch(PRODUCTS, "Videos with products for sale", None),
        switch(
            CAPITALS,
            "Titles in capitals",
            Some("When most of the words are. DeArrow's titles don't count, only the original ones."),
        ),
        switch(TYPES_IN_SEARCH, "Also in search results", None),
        heading("feeds", "Hide on Home and in Subscriptions", "Search and the guide stay."),
        switch("home", "All videos on Home", None),
        switch("feed-chips", "Topics at the top", Some("The row of buttons like Music and Gaming.")),
        switch(
            "feed-shelves",
            "Shelves between the videos",
            Some("Such as news and other picks with a title of their own."),
        ),
        switch("posts", "Posts between videos", Some("In search results and on channel pages too.")),
        switch("channel-trailer", "The trailer on channel pages", None),
        heading("bars", "Hide in the guide and top bar", "Home and Settings always stay."),
        switch("guide-subscriptions", "Your subscriptions", Some("The list of channels.")),
        switch("guide-you", "You", Some("History, playlists, Watch later and the rest of that part.")),
        switch("guide-explore", "Explore", None),
        switch("guide-more", "More from YouTube", None),
        switch("guide-links", "Links at the bottom", None),
        switch("create-button", "Create button", None),
        switch("voice-button", "Voice search button", Some("The microphone beside the search box.")),
        switch("downloads-button", "Downloads", Some("The button in the top bar. The guide shows Downloads instead.")),
        switch(BELL, "Notifications", Some("The bell in the top bar.")),
        switch(BELL_COUNT, "Number on the bell", None),
        heading("search", "Hide in search", ""),
        switch("search-suggestions", "Suggestions while you type", None),
        switch("search-shelves", "Shelves between the results", Some("Such as \u{201c}People also watched\u{201d}.")),
        heading("focus", "Hide on the video page", ""),
        switch("related", "Related videos", None),
        switch("live-chat", "Live chat", None),
        switch("like-buttons", "Like and dislike buttons", None),
        switch("share-button", "Share button", None),
        switch("download-button", "Download button", None),
        switch("save-button", "Save button", None),
        switch("clip-button", "Clip button", None),
        switch("thanks-button", "Thanks button", None),
        switch("hype-button", "Hype button", None),
        switch("join-button", "Join button", None),
        switch("more-button", "More actions button", None),
        switch(DESCRIPTION, "Description", Some("YouTube's notes about a video's subject stay.")),
        switch("chapters", "Chapters in the description", None),
        switch("transcript", "Transcript in the description", None),
        switch("summaries", "AI summaries", Some("In search results too.")),
        switch("subjects", "Music, games, people and places in the description", None),
        switch("creator-links", "The creator's links and cards in the description", None),
        switch("shop", "The creator's shop", None),
        heading("player", "Hide in the player", "The keyboard shortcuts still work."),
        switch("info-cards", "Info cards", Some("The \u{201c}i\u{201d} in the corner and what it opens.")),
        switch("end-cards", "End cards", Some("The videos and links over the last seconds of a video.")),
        switch("end-videos", "Videos after the end", Some("The ones that fill the player when a video is over.")),
        switch("watermark", "Channel's picture in the corner", None),
        switch(REPLAY_GRAPH, "Most replayed graph", None),
        switch(MOST_REPLAYED, "Most replayed label", Some("The one on the graph that goes to its highest part.")),
        switch("autoplay-switch", "Autoplay switch", Some("Autoplay stays as it is.")),
        switch("theater-button", "Theater mode button", None),
        switch("devices-button", "Devices button", Some("The one that plays a video on a TV or another computer.")),
        switch("screenshot-button", "Screenshot button", None),
        switch("volume-boost", "Volume above 100%", Some("The slider ends at 100% then.")),
        switch("section-loop", "Loop a section", Some("In the menus you get with a right-click.")),
        switch(
            "channel-speed",
            "Speed for each channel",
            Some("Channels you gave a speed of their own play at your usual speed then."),
        ),
        switch("picture-menu", "Picture in the settings menu", Some("Brightness, contrast, saturation and sharpness.")),
        switch("on-top-switch", "Keep window on top in the settings menu", None),
        heading("talk", "Hide in comments", ""),
        switch(COMMENTS, "All comments", None),
        switch("replies", "Replies", None),
        switch("comment-pictures", "Pictures of the writers", None),
        switch("comment-order", "Sort menu", None),
        switch("member-badges", "Badges of channel members", Some("In posts too.")),
        heading("numbers", "Counts", ""),
        switch("counts", "Hide counts", Some("Views, likes, subscribers and comments.")),
        heading("look", "Pictures", ""),
        OptionInfo {
            id: PICTURES,
            name: "Thumbnails show",
            description: Some("If a video has no such picture, you see its normal thumbnail."),
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "normal", name: "Normal thumbnail" },
                    Choice { id: "start", name: "Start of the video" },
                    Choice { id: "middle", name: "Middle of the video" },
                    Choice { id: "end", name: "End of the video" },
                    Choice { id: "none", name: "No picture" },
                ],
                default: "normal",
            },
        },
        switch("channel-pictures", "Hide channel pictures", None),
    ],
};

pub struct TidyUp;

impl Extension for TidyUp {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }

    fn is_available(&self, option: &str, options: &Options) -> bool {
        let is_on = |id| options.is_on(&INFO, id);
        match option {
            WATCHED_FROM => is_on(WATCHED),
            SHORTER_THAN => is_on(SHORT_VIDEOS),
            LONGER_THAN => is_on(LONG_VIDEOS),
            TYPES_IN_SEARCH => !Types::read(options).is_empty(),
            BELL_COUNT => !is_on(BELL),
            MOST_REPLAYED => !is_on(REPLAY_GRAPH),
            "chapters" | "transcript" | "subjects" | "creator-links" => !is_on(DESCRIPTION),
            "replies" | "comment-pictures" | "comment-order" => !is_on(COMMENTS),
            _ => !is_on(ALL_SHORTS) || SHORTS.iter().all(|(id, _)| *id != option),
        }
    }

    fn search_words(&self, option: &str) -> &'static str {
        match option {
            ALL_SHORTS
            | "shorts-home"
            | "shorts-subscriptions"
            | "shorts-search"
            | "shorts-channels"
            | "shorts-guide" => "shorts reels short videos distraction remove block",
            SHORTS_AS_VIDEOS => "reels player",
            CHANNELS | WORDS => "block mute filter remove",
            MUSIC | ARTISTS => "songs artists bands genre category type filter",
            PODCASTS => "shows episodes genre category type filter",
            PRODUCTS => "shopping merch store category type filter",
            CAPITALS => "clickbait caps shouting loud uppercase type filter",
            TYPES_IN_SEARCH => "music podcasts category genre",
            LIVE | UPCOMING => "stream premiere broadcast filter",
            MIXES | PLAYLISTS => "radio album podcast filter",
            SHORT_VIDEOS | SHORTER_THAN | LONG_VIDEOS | LONGER_THAN => "length duration minutes filter",
            "home" | "related" | "end-videos" => "recommendations suggestions distraction focus feed",
            "feed-chips" => "chips filters categories distraction",
            "feed-shelves" | "search-shelves" => "news sections recommendations distraction",
            BELL | BELL_COUNT => "badge alerts red distraction",
            "guide-subscriptions" | "guide-you" | "guide-explore" | "guide-more" | "guide-links" => {
                "sidebar menu remove"
            }
            "voice-button" => "microphone mic speech remove",
            "downloads-button" => "progress offline saved",
            "watermark" => "watermark logo branding",
            REPLAY_GRAPH => "heatmap wave peaks",
            // The words these had when they were an extension of their own.
            MOST_REPLAYED => "enhancer tools show jump to most replayed part peak heatmap",
            "screenshot-button" => "enhancer tools show screenshot picture capture camera copy save image",
            "volume-boost" => "enhancer tools show volume boost louder loud quiet gain",
            "section-loop" => "enhancer tools show section loop repeat a-b part",
            "channel-speed" => "enhancer tools show fine speed control for each channel playback always",
            "picture-menu" => "enhancer tools show picture filters brightness contrast saturation sharpness",
            "on-top-switch" => "enhancer tools show keep-on-top switch pin always above",
            "comment-pictures" | "channel-pictures" => "avatars photos",
            "counts" => "numbers views likes subscribers",
            PICTURES => "clickbait distraction blank",
            _ => "distraction remove",
        }
    }
}

const fn heading(id: &'static str, name: &'static str, description: &'static str) -> OptionInfo {
    let description = if description.is_empty() { None } else { Some(description) };
    OptionInfo { id, name, description, kind: Kind::Heading }
}

const fn switch(id: &'static str, name: &'static str, description: Option<&'static str>) -> OptionInfo {
    OptionInfo { id, name, description, kind: Kind::Switch { default: false } }
}

const fn number(
    id: &'static str,
    name: &'static str,
    (min, max): (f64, f64),
    step: f64,
    unit: &'static str,
    default: f64,
) -> OptionInfo {
    OptionInfo { id, name, description: None, kind: Kind::Number { min, max, step, unit, default } }
}
