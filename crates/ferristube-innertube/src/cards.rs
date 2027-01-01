use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;

use crate::bell::ChannelBell;
use crate::dismissal::Dismissal;
use crate::explore::ExplorePage;
use crate::json::{array, find, find_all, image, number, text};
use crate::posts::{Post, is_post};
use crate::rich_text::RichText;
use crate::shorts::ShortLink;
use crate::summary::Summary;
use crate::watch::Collaborator;

// The icon of the badge on videos that show products to buy.
const PRODUCTS: &str = "OUTLINE_BAG";

#[derive(Clone, Debug)]
pub enum Card {
    Video(FoundVideo),
    Short(FoundShort),
    Playlist(FoundPlaylist),
    Channel(FoundChannel),
    Game(FoundGame),
    Post(Box<Post>),
    Trailer(Box<Trailer>),
}

// The video at the top of a channel's page.
#[derive(Clone, Debug)]
pub struct Trailer {
    pub video: FoundVideo,
    pub about: RichText,
}

#[derive(Clone, Debug, Default)]
pub struct FoundVideo {
    pub video_id: String,
    pub title: String,
    pub channel: Option<String>,
    pub channel_id: Option<String>,
    // Reads like "@somechannel".
    pub handle: Option<String>,
    pub channel_avatar: Option<String>,
    pub is_verified: bool,
    pub details: Option<String>,
    // How much of `details`, from its start, is the number of views.
    pub views_length: usize,
    // They are only a number then, and YouTube shows an icon in front of it.
    pub has_bare_views: bool,
    pub snippet: Option<String>,
    pub length: Option<String>,
    // `length` says "LIVE" then.
    pub is_live: bool,
    // A stream or premiere that hasn't started.
    pub is_upcoming: bool,
    // Private, deleted or gone for another reason. Only lists that somebody made have such ones.
    pub is_unavailable: bool,
    // `length` has a note in front of it then.
    pub is_song: bool,
    // Also where the note isn't shown.
    pub is_music: bool,
    // From an artist's own channel, whatever it's about.
    pub is_from_artist: bool,
    pub has_products: bool,
    pub badges: Vec<String>,
    pub is_for_members: bool,
    pub thumbnail: Option<String>,
    // How much of it has been watched, from 0 to 1.
    pub progress: Option<f32>,
    // Set when it's a Short in a list of normal videos.
    pub short: Option<ShortLink>,
    // Set when several channels made it. `channel` names them all then, and `channel_id` is the first one's.
    pub collaborators: Vec<Collaborator>,
    // Only in search results.
    pub summary: Option<Box<Summary>>,
    pub dismissals: Vec<Dismissal>,
}

#[derive(Clone, Debug, Default)]
pub struct FoundChannel {
    pub id: String,
    pub name: String,
    pub is_verified: bool,
    pub details: Option<String>,
    pub snippet: Option<String>,
    pub avatar: Option<String>,
    // Nothing where YouTube has no button for it, such as on the person's own channel.
    pub subscription: Option<ChannelSubscription>,
}

#[derive(Clone, Debug, Default)]
pub struct ChannelSubscription {
    pub is_on: bool,
    pub bell: ChannelBell,
}

#[derive(Clone, Debug, Default)]
pub struct FoundShort {
    pub video_id: String,
    pub title: String,
    pub details: Option<String>,
    // "New".
    pub badge: Option<String>,
    pub thumbnail: Option<String>,
    pub link: ShortLink,
    pub dismissals: Vec<Dismissal>,
}

#[derive(Clone, Debug, Default)]
pub struct FoundPlaylist {
    pub id: String,
    pub title: String,
    pub channel: Option<String>,
    pub channel_id: Option<String>,
    pub details: Option<String>,
    // "12 videos", "Mix"
    pub count: Option<String>,
    pub first_video: Option<String>,
    pub thumbnail: Option<String>,
    // As wide as tall, like a record's.
    pub is_square: bool,
    // For around a square picture in a wide frame.
    pub backdrop: Option<u32>,
    pub kind: PlaylistKind,
    pub is_from_artist: bool,
    // The colour of what lies behind it, in a light and a dark window.
    pub stack_colors: Option<[u32; 2]>,
    pub dismissals: Vec<Dismissal>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaylistKind {
    #[default]
    Videos,
    Songs,
    Podcast,
}

#[derive(Clone, Debug)]
pub struct FoundGame {
    pub name: String,
    // "50K watching worldwide"
    pub details: Option<String>,
    pub picture: Option<String>,
    pub page: ExplorePage,
}

// Shelves differ in shape, so cards are taken from any depth, in page order.
pub fn collect(value: &Value, items: &mut Vec<Card>) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                if is_card(name) || is_post(name) {
                    items.extend(read(name, field));
                } else if name != "adSlotRenderer" {
                    collect(field, items);
                }
            }
        }
        Value::Array(values) => values.iter().for_each(|value| collect(value, items)),
        _ => {}
    }
}

fn is_card(name: &str) -> bool {
    matches!(
        name,
        "lockupViewModel"
            | "videoRenderer"
            | "gridVideoRenderer"
            | "compactVideoRenderer"
            | "shortsLockupViewModel"
            | "reelItemRenderer"
            | "playlistRenderer"
            | "gridPlaylistRenderer"
            | "compactPlaylistRenderer"
            | "radioRenderer"
            | "compactRadioRenderer"
            | "channelRenderer"
            | "gridChannelRenderer"
    )
}

// `name` is the key that `card` was found under.
pub fn read(name: &str, card: &Value) -> Option<Card> {
    match name {
        "lockupViewModel" => read_lockup(card),
        "videoRenderer" | "gridVideoRenderer" | "compactVideoRenderer" => read_video(card).map(Card::Video),
        "shortsLockupViewModel" => read_short(card).map(Card::Short),
        "reelItemRenderer" => read_reel(card).map(Card::Short),
        "playlistRenderer"
        | "gridPlaylistRenderer"
        | "compactPlaylistRenderer"
        | "radioRenderer"
        | "compactRadioRenderer" => read_playlist(card).map(Card::Playlist),
        "channelRenderer" | "gridChannelRenderer" => read_channel(card).map(Card::Channel),
        "videoCardRenderer" => read_video_card(card).map(Card::Video),
        "gameCardRenderer" => read_game(&card["game"]["gameDetailsRenderer"]).map(Card::Game),
        _ => Post::read(name, card).map(Box::new).map(Card::Post),
    }
}

fn read_lockup(lockup: &Value) -> Option<Card> {
    match lockup["contentType"].as_str()?.strip_prefix("LOCKUP_CONTENT_TYPE_")? {
        "VIDEO" | "SHORT" => read_video_lockup(lockup).map(Card::Video),
        "PLAYLIST" | "PODCAST" | "ALBUM" | "STATION" => read_playlist_lockup(lockup).map(Card::Playlist),
        "CHANNEL" => read_channel_lockup(lockup).map(Card::Channel),
        _ => None,
    }
}

fn read_video(video: &Value) -> Option<FoundVideo> {
    let owner = owner(video);
    let views = [&video["shortViewCountText"], &video["viewCountText"]].into_iter().find_map(text);
    let views_length = views.as_ref().map_or(0, String::len);
    let date = text(&video["publishedTimeText"]).or_else(|| scheduled(&video["upcomingEventData"]));
    let details: Vec<_> = [views, date].into_iter().flatten().collect();
    let badges = array(&video["badges"]).iter().filter_map(|badge| text(&badge["metadataBadgeRenderer"]["label"]));
    let overlays = &video["thumbnailOverlays"];
    let status = find(overlays, "thumbnailOverlayTimeStatusRenderer");
    let avatar = [&video["avatar"], &video["channelThumbnail"], &video["channelThumbnailSupportedRenderers"]];
    let snippet = array(&video["detailedMetadataSnippets"]).first().map(|snippet| &snippet["snippetText"]);
    let video_id = video["videoId"].as_str()?;
    let is_short = status.is_some_and(|status| status["style"] == "SHORTS");
    Some(FoundVideo {
        video_id: video_id.to_owned(),
        title: text(&video["title"])?,
        channel: text(owner),
        channel_id: channel_id(owner),
        handle: handle(owner),
        channel_avatar: avatar.into_iter().find_map(|avatar| picture(avatar, 68)),
        is_verified: is_verified(&video["ownerBadges"]),
        details: join(&details),
        views_length,
        has_bare_views: false,
        snippet: snippet.or(Some(&video["descriptionSnippet"])).and_then(text),
        length: text(&video["lengthText"]).or_else(|| text(&status?["text"])),
        is_live: status.is_some_and(|status| status["style"] == "LIVE"),
        is_upcoming: video["upcomingEventData"].is_object(),
        is_unavailable: false,
        is_song: false,
        is_music: status.is_some_and(|status| status["icon"]["iconType"] == "MUSIC"),
        is_from_artist: is_artist(&video["ownerBadges"]),
        has_products: array(&video["badges"])
            .iter()
            .any(|badge| badge["metadataBadgeRenderer"]["icon"]["iconType"] == PRODUCTS),
        badges: badges.collect(),
        is_for_members: is_for_members(&video["badges"], "style"),
        thumbnail: image(&video["thumbnail"], 720),
        progress: find(overlays, "percentDurationWatched").and_then(progress),
        short: short_link(&video["navigationEndpoint"], video_id, is_short),
        collaborators: Collaborator::find_all(owner),
        summary: Summary::read(&video["expandableMetadata"]["expandableMetadataRenderer"]).map(Box::new),
        dismissals: Dismissal::read_all(&video["menu"]),
    })
}

// "Scheduled for DATE_PLACEHOLDER", where the website puts in the viewer's own time.
fn scheduled(event: &Value) -> Option<String> {
    let start = Timestamp::from_second(event["startTime"].as_str()?.parse().ok()?).ok()?;
    let start = start.to_zoned_datetime(TimeZone::system()).strftime("%-m/%-d/%y, %-I:%M %p").to_string();
    Some(text(&event["upcomingEventText"])?.replace("DATE_PLACEHOLDER", &start))
}

fn read_video_card(card: &Value) -> Option<FoundVideo> {
    let mut video = read_video(card)?;
    let owner = &card["bylineText"];
    video.channel = text(owner);
    video.channel_id = channel_id(owner);
    video.handle = handle(owner);
    if let Some(facts) = text(&card["metadataText"]).filter(|facts| !facts.is_empty()) {
        let details: Vec<_> = facts.split(" · ").map(str::to_owned).collect();
        video.views_length = views_length(&details, video.is_live);
        video.details = join(&details);
    }
    Some(video)
}

fn read_game(game: &Value) -> Option<FoundGame> {
    Some(FoundGame {
        name: text(&game["title"])?,
        details: text(&game["liveViewersText"]),
        picture: image(&game["boxArt"], 420),
        page: ExplorePage::read(&game["endpoint"])?,
    })
}

fn read_video_lockup(lockup: &Value) -> Option<FoundVideo> {
    let metadata = &lockup["metadata"]["lockupMetadataViewModel"];
    let rows = &metadata["metadata"]["contentMetadataViewModel"]["metadataRows"];
    let mut badges = Vec::new();
    find_all(rows, "badgeText", &mut badges);
    let is_for_members = is_for_members(rows, "badgeStyle");
    let has_products = has_icon(rows, PRODUCTS);
    let is_snippet =
        |row: &Value| find(row, "contentType").is_some_and(|kind| *kind == "METADATA_ROW_CONTENT_TYPE_DESCRIPTION");
    let (snippets, rows): (Vec<_>, Vec<_>) =
        array(rows).iter().filter(|row| !array(&row["metadataParts"]).is_empty()).partition(|row| is_snippet(row));
    // A channel's own page leaves its name out. Elsewhere it's a link, or on a line of its own.
    let has_channel_line = rows.len() > 1 && array(&rows[0]["metadataParts"]).len() == 1;
    let mut parts = rows.iter().flat_map(|row| array(&row["metadataParts"])).peekable();
    let channel = parts.next_if(|part| has_channel_line || channel_id(part).is_some()).unwrap_or(&Value::Null);
    let starts_with_views = parts.peek().is_some_and(|part| part["leadingIcon"]["name"] == "PLAY_ARROW_OUTLINED");
    let details: Vec<_> = parts.filter_map(|part| text(&part["text"])).collect();
    let picture = &lockup["contentImage"]["thumbnailViewModel"];
    let badge = find(&picture["overlays"], "thumbnailBadgeViewModel");
    let is_live = badge.is_some_and(|badge| badge["badgeStyle"] == "THUMBNAIL_OVERLAY_BADGE_STYLE_LIVE");
    let is_song = badge.and_then(|badge| find(badge, "imageName")).is_some_and(|icon| *icon == "MUSIC");
    let video_id = lockup["contentId"].as_str()?;
    let command = &lockup["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"];
    Some(FoundVideo {
        video_id: video_id.to_owned(),
        title: text(&metadata["title"])?,
        channel: text(&channel["text"]),
        channel_id: channel_id(channel).or_else(|| channel_id(&metadata["image"])),
        handle: handle(channel).or_else(|| handle(&metadata["image"])),
        channel_avatar: find(&metadata["image"], "avatarViewModel").and_then(|avatar| image(&avatar["image"], 68)),
        is_verified: is_verified_part(channel),
        details: join(&details),
        views_length: match details.first() {
            Some(views) if starts_with_views => views.len(),
            _ => views_length(&details, is_live),
        },
        has_bare_views: starts_with_views,
        snippet: snippets.first().and_then(|row| text(&row["metadataParts"][0]["text"])),
        length: badge.and_then(|badge| text(&badge["text"])),
        is_live,
        is_upcoming: badge.is_some_and(|badge| badge["badgeStyle"] == "THUMBNAIL_OVERLAY_BADGE_STYLE_UPCOMING")
            || find(lockup, "addUpcomingEventReminderEndpoint").is_some(),
        is_unavailable: false,
        is_song,
        is_music: is_song,
        is_from_artist: is_artist_part(channel),
        has_products,
        badges: badges.into_iter().filter_map(text).collect(),
        is_for_members,
        thumbnail: image(&picture["image"], 720),
        progress: find(&picture["overlays"], "startPercent").and_then(progress),
        short: short_link(command, video_id, lockup["contentType"] == "LOCKUP_CONTENT_TYPE_SHORT"),
        collaborators: Collaborator::find_all(&metadata["image"]),
        summary: None,
        dismissals: Dismissal::read_all(&metadata["menuButton"]),
    })
}

fn read_short(short: &Value) -> Option<FoundShort> {
    let texts = &short["overlayMetadata"];
    let details: Vec<_> =
        array(&texts["secondRow"]["metadataParts"]).iter().filter_map(|part| text(&part["text"])).collect();
    let video_id = find(&short["onTap"], "videoId")?.as_str()?;
    Some(FoundShort {
        video_id: video_id.to_owned(),
        // The list of Shorts with one sound leaves titles out.
        title: text(&texts["primaryText"]).unwrap_or_default(),
        details: join(&details).or_else(|| text(&texts["secondaryText"])),
        badge: text(&short["badge"]["badgeViewModel"]["badgeText"]),
        thumbnail: picture(&short["thumbnailViewModel"], 405).or_else(|| picture(&short["thumbnail"], 405)),
        link: short_link(&short["onTap"]["innertubeCommand"], video_id, true)?,
        dismissals: Dismissal::read_all(&short["menuOnTap"]),
    })
}

fn read_reel(reel: &Value) -> Option<FoundShort> {
    let video_id = reel["videoId"].as_str()?;
    Some(FoundShort {
        video_id: video_id.to_owned(),
        title: text(&reel["headline"])?,
        details: text(&reel["viewCountText"]),
        badge: None,
        thumbnail: image(&reel["thumbnail"], 405),
        link: short_link(&reel["navigationEndpoint"], video_id, true)?,
        dismissals: Dismissal::read_all(&reel["menu"]),
    })
}

fn short_link(command: &Value, video_id: &str, is_short: bool) -> Option<ShortLink> {
    ShortLink::read(&command["reelWatchEndpoint"]).or_else(|| is_short.then(|| ShortLink::from_id(video_id)))
}

fn read_playlist(playlist: &Value) -> Option<FoundPlaylist> {
    let owner = owner(playlist);
    let thumbnail = [&playlist["thumbnail"], &playlist["thumbnails"], &playlist["thumbnailRenderer"]];
    let count = [&playlist["videoCountText"], &playlist["videoCountShortText"], &playlist["videoCount"]];
    Some(FoundPlaylist {
        id: playlist["playlistId"].as_str()?.to_owned(),
        title: text(&playlist["title"])?,
        channel: text(owner),
        channel_id: channel_id(owner),
        details: text(&playlist["publishedTimeText"]),
        count: count.into_iter().find_map(text),
        first_video: find(&playlist["navigationEndpoint"], "videoId").and_then(text),
        thumbnail: thumbnail.into_iter().find_map(|thumbnail| picture(thumbnail, 480)),
        is_from_artist: is_artist(&playlist["ownerBadges"]),
        dismissals: Dismissal::read_all(&playlist["menu"]),
        ..FoundPlaylist::default()
    })
}

fn read_playlist_lockup(lockup: &Value) -> Option<FoundPlaylist> {
    let metadata = &lockup["metadata"]["lockupMetadataViewModel"];
    let rows = array(&metadata["metadata"]["contentMetadataViewModel"]["metadataRows"]);
    let first = rows.first().map_or(&[][..], |row| array(&row["metadataParts"]));
    // On a channel's own page, the word "Playlist" is what links to the channel.
    let owner = first.first().filter(|part| first.len() > 1 && channel_id(part).is_some());
    // After the gap come lines about what's in it.
    let details: Vec<_> = rows
        .iter()
        .take_while(|row| row["isSpacerRow"] != true)
        .flat_map(|row| array(&row["metadataParts"]))
        .skip(usize::from(owner.is_some()))
        .filter(|part| !links_to_playlist(part))
        .filter_map(|part| text(&part["text"]))
        .collect();
    let picture = find(&lockup["contentImage"], "thumbnailViewModel")?;
    let badge = find(&picture["overlays"], "thumbnailBadgeViewModel");
    let kind = match badge.and_then(|badge| find(badge, "imageName")).and_then(Value::as_str) {
        Some("MUSIC") => PlaylistKind::Songs,
        Some("BROADCAST") => PlaylistKind::Podcast,
        _ if matches!(
            lockup["contentType"].as_str(),
            Some("LOCKUP_CONTENT_TYPE_ALBUM" | "LOCKUP_CONTENT_TYPE_STATION")
        ) =>
        {
            PlaylistKind::Songs
        }
        _ if lockup["contentType"] == "LOCKUP_CONTENT_TYPE_PODCAST" => PlaylistKind::Podcast,
        _ => PlaylistKind::Videos,
    };
    Some(FoundPlaylist {
        id: lockup["contentId"].as_str()?.to_owned(),
        title: text(&metadata["title"])?,
        channel: owner.and_then(|part| text(&part["text"])),
        channel_id: owner.and_then(channel_id),
        details: join(&details),
        count: badge.and_then(|badge| text(&badge["text"])),
        first_video: find(&lockup["rendererContext"], "watchEndpoint").and_then(|watch| text(&watch["videoId"])),
        thumbnail: image(&picture["image"], 480),
        is_square: is_square(&picture["image"]),
        backdrop: color(&picture["backgroundColor"]["darkTheme"]),
        kind,
        is_from_artist: owner.is_some_and(is_artist_part),
        stack_colors: stack_colors(&lockup["contentImage"]["collectionThumbnailViewModel"]["stackColor"]),
        dismissals: Dismissal::read_all(&metadata["menuButton"]),
    })
}

fn is_square(picture: &Value) -> bool {
    let first = &picture["sources"][0];
    first["width"].as_u64().is_some_and(|width| Some(width) == first["height"].as_u64())
}

fn stack_colors(colors: &Value) -> Option<[u32; 2]> {
    Some([color(&colors["lightTheme"])?, color(&colors["darkTheme"])?])
}

fn color(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok().map(|color| color & 0x00ff_ffff)
}

fn read_channel(channel: &Value) -> Option<FoundChannel> {
    let details = [&channel["subscriberCountText"], &channel["videoCountText"]];
    let details: Vec<_> = details.into_iter().filter_map(text).collect();
    Some(FoundChannel {
        id: channel["channelId"].as_str()?.to_owned(),
        name: text(&channel["title"])?,
        is_verified: is_verified(&channel["ownerBadges"]),
        details: join(&details),
        snippet: text(&channel["descriptionSnippet"]),
        avatar: image(&channel["thumbnail"], 136),
        subscription: ChannelSubscription::read(channel),
    })
}

impl ChannelSubscription {
    fn read(channel: &Value) -> Option<Self> {
        let button = &channel["subscribeButton"];
        button.is_object().then(|| Self {
            is_on: channel["subscriptionButton"]["subscribed"] == true
                || button["subscribeButtonRenderer"]["subscribed"] == true,
            bell: ChannelBell::of_button(&button["subscribeButtonRenderer"]),
        })
    }
}

fn read_channel_lockup(lockup: &Value) -> Option<FoundChannel> {
    let metadata = &lockup["metadata"]["lockupMetadataViewModel"];
    let rows = &metadata["metadata"]["contentMetadataViewModel"]["metadataRows"];
    let details: Vec<_> = array(rows)
        .iter()
        .flat_map(|row| array(&row["metadataParts"]))
        .filter_map(|part| text(&part["text"]))
        .collect();
    Some(FoundChannel {
        id: lockup["contentId"].as_str()?.to_owned(),
        name: text(&metadata["title"])?,
        is_verified: is_verified_part(&metadata["title"]),
        details: join(&details),
        snippet: None,
        avatar: picture(&lockup["contentImage"], 136),
        subscription: None,
    })
}

fn owner(card: &Value) -> &Value {
    let names = ["ownerText", "longBylineText", "shortBylineText"];
    names.into_iter().map(|name| &card[name]).find(|owner| owner.is_object()).unwrap_or(&Value::Null)
}

fn channel_id(value: &Value) -> Option<String> {
    let mut ids = Vec::new();
    find_all(value, "browseId", &mut ids);
    ids.into_iter().filter_map(Value::as_str).find(|id| id.starts_with("UC")).map(str::to_owned)
}

// Channels without one have their id in the address.
pub fn handle(value: &Value) -> Option<String> {
    let mut addresses = Vec::new();
    find_all(value, "canonicalBaseUrl", &mut addresses);
    let mut handles = addresses.into_iter().filter_map(|address| address.as_str()?.strip_prefix('/'));
    handles.find(|handle| handle.starts_with('@')).map(str::to_owned)
}

// Such as "View full playlist".
pub(crate) fn links_to_playlist(part: &Value) -> bool {
    find(part, "browseId").and_then(Value::as_str).is_some_and(|id| id.starts_with("VL"))
}

fn is_for_members(badges: &Value, style: &str) -> bool {
    let mut styles = Vec::new();
    find_all(badges, style, &mut styles);
    styles.into_iter().filter_map(Value::as_str).any(|style| style.contains("MEMBERS_ONLY"))
}

// The views come before the date. Only English words say which one a line with a single part has.
pub(crate) fn views_length(details: &[String], is_live: bool) -> usize {
    match details {
        [views, _, ..] => views.len(),
        [viewers] if is_live => viewers.len(),
        [only] if [" views", " view", " watching"].iter().any(|end| only.ends_with(end)) => only.len(),
        _ => 0,
    }
}

fn is_verified(badges: &Value) -> bool {
    array(badges).iter().any(|badge| {
        let style = badge["metadataBadgeRenderer"]["style"].as_str().unwrap_or_default();
        style.contains("VERIFIED")
    })
}

fn is_artist(badges: &Value) -> bool {
    array(badges).iter().any(|badge| badge["metadataBadgeRenderer"]["style"] == "BADGE_STYLE_TYPE_VERIFIED_ARTIST")
}

fn is_verified_part(part: &Value) -> bool {
    has_icon(part, "CHECK_CIRCLE_FILLED") || is_artist_part(part)
}

fn is_artist_part(part: &Value) -> bool {
    has_icon(part, "AUDIO_BADGE")
}

fn has_icon(part: &Value, name: &str) -> bool {
    let mut icons = Vec::new();
    find_all(part, "imageName", &mut icons);
    part["icon"]["name"] == name || icons.into_iter().any(|icon| *icon == name)
}

// The outermost image in `value`, however it's wrapped.
fn picture(value: &Value, min_width: u64) -> Option<String> {
    if let Some(url) = image(value, min_width) {
        return Some(url);
    }
    match value {
        Value::Object(fields) => fields.values().find_map(|field| picture(field, min_width)),
        Value::Array(items) => items.iter().find_map(|item| picture(item, min_width)),
        _ => None,
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a percentage fits")]
fn progress(percent: &Value) -> Option<f32> {
    let share = number(percent)? as f32 / 100.0;
    (share > 0.0).then(|| share.min(1.0))
}

pub(crate) fn join(parts: &[String]) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(" • "))
}
