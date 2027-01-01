use ferristube_innertube::{Privacy, Question};

use crate::icons::Icon;

// As the website puts it: the name, and what it means.
pub fn privacy_words(privacy: Privacy) -> (Icon, &'static str, &'static str) {
    match privacy {
        Privacy::Public => (Icon::Country, "Public", "Anyone can search for and view"),
        Privacy::Unlisted => (Icon::Link, "Unlisted", "Anyone with the link can view"),
        Privacy::Private => (Icon::Lock, "Private", "Only you can view"),
    }
}

// In the website's words, for when its answer doesn't have them.
pub fn delete_question(title: &str) -> Question {
    Question {
        title: "Delete playlist".into(),
        lines: vec![
            format!("Are you sure you want to delete {title}?"),
            "Note: Deleting playlists is a permanent action and cannot be undone.".into(),
        ],
        answer: "Delete".into(),
    }
}

// "12 videos • 3 views" with fewer videos. In another language the number of videos, which comes first, is left out once
// it's wrong.
pub fn without_videos(details: &str, removed: usize) -> String {
    let part = |part: &str| {
        let count = part.strip_suffix(" videos").or_else(|| part.strip_suffix(" video"))?;
        let count = count.replace(',', "").parse::<usize>().ok()?.saturating_sub(removed);
        Some(match count {
            0 => "No videos".to_owned(),
            1 => "1 video".to_owned(),
            count => format!("{} videos", grouped(count)),
        })
    };
    let is_english = details.split(" • ").any(|part| part.ends_with(" videos") || part.ends_with(" video"));
    if !is_english && removed > 0 {
        let mut parts: Vec<_> = details.split(" • ").collect();
        if let Some(videos) = parts.iter().position(|part| part.contains(char::is_numeric)) {
            parts.remove(videos);
        }
        return parts.join(" • ");
    }
    let parts = details.split(" • ").map(|text| part(text).unwrap_or_else(|| text.to_owned()));
    parts.collect::<Vec<_>>().join(" • ")
}

fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let first = digits.len() % 3;
    let mut text = digits[..first].to_owned();
    for start in (first..digits.len()).step_by(3) {
        if !text.is_empty() {
            text.push(',');
        }
        text.push_str(&digits[start..start + 3]);
    }
    text
}
