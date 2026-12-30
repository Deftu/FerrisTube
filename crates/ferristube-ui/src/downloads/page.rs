use ferristube_downloads::{Creator, Picture, Saved, SubjectList};
use ferristube_innertube::{
    Channel, Chapter, Collaborator, DescriptionSection, RichText, SubjectEntry, Subjects, Target, Watch,
};
use gpui::SharedString;

use super::text::{UNTITLED, length};

// What a download knows of its video, as if YouTube had answered with it.
pub fn page_of(saved: &Saved) -> Watch {
    let info = &*saved.info;
    let picture = |picture: &Option<Picture>| {
        let file = saved.picture(picture.as_ref()?)?;
        Some(file.to_str()?.to_owned())
    };
    let chapters = info.chapters.iter().map(|chapter| Chapter {
        title: chapter.title.clone(),
        time: SharedString::to_string(&length(chapter.start)),
        start: chapter.start,
        thumbnail: picture(&chapter.picture),
    });
    let first = info.channels.first();
    let several = info.channels.iter().filter(|_| info.channels.len() > 1);
    let channel = Channel {
        id: saved.channel_id.clone(),
        name: saved.channel.clone(),
        avatar: first.and_then(|channel| picture(&channel.picture)),
        subscribers: first.and_then(|channel| channel.subscribers.clone()),
        is_verified: first.is_some_and(|channel| channel.is_verified),
        credit: info.credit.clone(),
        collaborators: several.map(|channel| collaborator(channel, picture(&channel.picture))).collect(),
        ..Channel::default()
    };
    let subjects = info.subjects.iter().map(|list| {
        let SubjectList { title, subtitle, entries } = list;
        let entries = entries.iter().map(|entry| SubjectEntry {
            title: entry.title.clone(),
            subtitle: entry.subtitle.clone(),
            detail: entry.detail.clone(),
            picture: picture(&entry.picture),
            target: entry.url.clone().map(Target::Web),
        });
        DescriptionSection::Subjects(Subjects {
            title: title.clone(),
            subtitle: subtitle.clone(),
            note: RichText::default(),
            entries: entries.collect(),
        })
    });
    Watch {
        title: if saved.title.is_empty() { UNTITLED.to_owned() } else { saved.title.clone() },
        date: info.date.clone(),
        exact_date: info.date.clone(),
        hashtags: (&info.hashtags).into(),
        description: (&info.description).into(),
        channel,
        chapters: chapters.collect(),
        most_replayed: info.replays.as_ref().map(Into::into),
        sections: [DescriptionSection::Chapters].into_iter().chain(subjects).collect(),
        ..Watch::default()
    }
}

fn collaborator(channel: &Creator, avatar: Option<String>) -> Collaborator {
    let details: Vec<_> = [&channel.handle, &channel.subscribers].into_iter().flatten().map(String::as_str).collect();
    Collaborator {
        id: channel.id.clone(),
        name: channel.name.clone(),
        avatar,
        details: (!details.is_empty()).then(|| details.join(" • ")),
        is_verified: channel.is_verified,
        is_subscribed: None,
    }
}
