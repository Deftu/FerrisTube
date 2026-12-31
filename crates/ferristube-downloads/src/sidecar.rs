use std::fmt::Display;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use log::Level;
use serde_json::{Map, Value, from_slice, json, to_vec_pretty};
use tempfile::Builder;

use crate::comments::SavedComment;
use crate::info::Info;
use crate::linked_text::{channel_address, playlist_address, video_address};
use crate::problem::{Problem, ProblemKind};
use crate::saved::Saved;

const EXTENSION: &str = "info.json";
const LARGEST: u64 = 64 << 20;
// What YouTube asks people to be.
const AGE_LIMIT: u32 = 18;

// Writes what is known about a video beside its exported file.
pub fn write_details(saved: &Saved, comments: &[SavedComment], beside: &Path) -> Result<PathBuf, Problem> {
    let path = beside.with_extension(EXTENSION);
    let failed = |error: &dyn Display| {
        saved.id.note(Level::Warn, format_args!("writing its details: {error}"));
        Problem::new(ProblemKind::Export, "The details weren't saved.")
    };
    // The person was only asked about the video's own file.
    if fs::symlink_metadata(&path).is_ok() && !is_about(&path, saved) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let message = format!("The details weren't saved: there is already a file named {name}.");
        return Err(Problem::new(ProblemKind::FileExists, message));
    }
    let text = to_vec_pretty(&details(saved, comments)).map_err(|error| failed(&error))?;
    let folder = path.parent().ok_or_else(|| failed(&ErrorKind::NotFound))?;
    let file = Builder::new().prefix(".ferristube-").suffix(".tmp").tempfile_in(folder);
    let mut file = file.map_err(|error| failed(&error))?;
    file.write_all(&text).map_err(|error| failed(&error))?;
    file.persist(&path).map_err(|error| failed(&error))?;
    Ok(path)
}

fn is_about(path: &Path, saved: &Saved) -> bool {
    let is_small = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() <= LARGEST);
    let read = || from_slice::<Value>(&fs::read(path).ok()?).ok();
    is_small && read().is_some_and(|value| value["id"] == saved.id.as_str())
}

// Other programs know these names from yt-dlp.
fn details(saved: &Saved, comments: &[SavedComment]) -> Value {
    let info: &Info = &saved.info;
    let day = info.published.map(|day| day.strftime("%Y%m%d").to_string());
    let ends = info.chapters.iter().skip(1).map(|chapter| chapter.start).chain([saved.duration]);
    let chapters = info.chapters.iter().zip(ends);
    let chapters =
        chapters.map(|(chapter, end)| json!({"title": chapter.title, "start_time": chapter.start, "end_time": end}));
    let channels = info.channels.iter().map(|channel| {
        json!({
            "id": channel.id,
            "name": channel.name,
            "handle": channel.handle,
            "subscribers": channel.subscribers,
            "url": channel_address(&channel.id),
        })
    });
    let subjects = info.subjects.iter().map(|list| {
        let entries = list.entries.iter();
        let entries = entries.map(
            |entry| json!({"title": entry.title, "subtitle": entry.subtitle, "detail": entry.detail, "url": entry.url}),
        );
        json!({"title": list.title, "entries": entries.collect::<Vec<_>>()})
    });
    let end_cards = info.end_cards.iter().map(|card| {
        json!({
            "title": card.title,
            "details": card.details,
            "start_time": card.start,
            "end_time": card.end,
            "url": card.url,
        })
    });
    let was_live = info.broadcast.as_ref().map(|broadcast| !broadcast.is_premiere);
    let broadcast = info.broadcast.as_ref().map(
        |broadcast| json!({"premiere": broadcast.is_premiere, "started": broadcast.started, "ended": broadcast.ended}),
    );
    let comments = comments
        .iter()
        .map(|comment| json!({"author": comment.author, "text": comment.text, "reply_count": comment.replies}));
    let all = json!({
        "id": saved.id,
        "title": saved.title,
        "webpage_url": video_address(saved.id.as_str()),
        "channel": saved.channel,
        "channel_id": saved.channel_id,
        "channel_url": (!saved.channel_id.is_empty()).then(|| channel_address(&saved.channel_id)),
        "channels": channels.collect::<Vec<_>>(),
        "description": info.description.text,
        "hashtags": info.hashtags.text,
        "duration": saved.duration,
        "upload_date": day,
        "upload_date_text": info.date,
        "view_count": info.view_count,
        "views": info.exact_views.as_ref().or(info.views.as_ref()),
        "like_count": info.like_count,
        "likes": info.likes,
        "dislike_count": info.dislikes,
        "counted": info.asked,
        "categories": info.category.iter().collect::<Vec<_>>(),
        "tags": info.keywords,
        "language": info.language,
        "age_limit": info.is_age_limited.map(|is_limited| if is_limited { AGE_LIMIT } else { 0 }),
        "was_live": was_live,
        "broadcast": broadcast,
        "chapters": chapters.collect::<Vec<_>>(),
        "in_this_video": subjects.collect::<Vec<_>>(),
        "end_cards": end_cards.collect::<Vec<_>>(),
        "playlist_id": info.playlist.as_ref().map(|playlist| &playlist.id),
        "playlist_title": info.playlist.as_ref().map(|playlist| &playlist.title),
        "playlist_url": info.playlist.as_ref().map(|playlist| playlist_address(&playlist.id)),
        "comments": comments.collect::<Vec<_>>(),
    });
    let Value::Object(all) = all else { return Value::Null };
    let is_something = |value: &Value| match value {
        Value::Null => false,
        Value::Array(items) => !items.is_empty(),
        Value::String(text) => !text.is_empty(),
        _ => true,
    };
    Value::Object(all.into_iter().filter(|(_, value)| is_something(value)).collect::<Map<_, _>>())
}
