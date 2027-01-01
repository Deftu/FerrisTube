use std::rc::Rc;

use ferristube_backend::Clicks;
use ferristube_innertube::{Dismissal, LikeStatus, RichText, Short, ShortFact, ShortLabel, Target};
use gpui::{ImageSource, SharedString};

use crate::motion::Pop;

// A Short's details in the types that GPUI draws.
pub struct About {
    pub texts: Rc<Texts>,
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    pub handle: SharedString,
    pub avatar: Option<ImageSource>,
    pub is_subscribed: bool,
    pub subscriptions: Clicks<bool>,
    // Nothing for these three where YouTube only has a word.
    pub likes: Option<SharedString>,
    pub likes_when_liked: Option<SharedString>,
    pub like_status: LikeStatus,
    pub ratings: Clicks<LikeStatus>,
    pub pop: Pop,
    pub comment_count: Option<SharedString>,
    pub sound_picture: Option<ImageSource>,
    pub labels: Vec<Label>,
    pub dismissals: Vec<Dismissal>,
    pub report: Option<SharedString>,
}

// What the panel shows too.
pub struct Texts {
    pub title: RichText,
    pub plain_title: SharedString,
    pub facts: Vec<Fact>,
    pub description: RichText,
    // Pass it to `CommentsView::open`.
    pub comments: Option<String>,
    pub sound: Option<Sound>,
}

pub struct Fact {
    pub value: SharedString,
    pub label: SharedString,
    pub is_count: bool,
}

pub struct Sound {
    pub title: SharedString,
    pub name: SharedString,
    pub owner: Option<SharedString>,
    pub shorts: Option<String>,
}

pub struct Label {
    pub text: SharedString,
    pub target: Option<Target>,
}

impl From<Short> for About {
    fn from(short: Short) -> Self {
        let likes = short.likes.map(SharedString::from);
        let channel_name = SharedString::from(short.channel.name);
        let handle = short.handle.map_or_else(|| channel_name.clone(), Into::into);
        let sound_picture = short.sound.as_ref().and_then(|sound| sound.picture.clone()).map(Into::into);
        let sound = short.sound.map(|sound| {
            let title = SharedString::from(sound.title);
            let name = sound.name.map_or_else(|| title.clone(), Into::into);
            Sound { title, name, owner: sound.owner.map(Into::into), shorts: sound.shorts }
        });
        let fact =
            |fact: ShortFact| Fact { value: fact.value.into(), label: fact.label.into(), is_count: fact.is_count };
        let facts = short.facts.into_iter().map(fact).collect();
        let label = |label: ShortLabel| Label { text: label.text.into(), target: label.target };
        Self {
            channel_id: short.channel.id.into(),
            channel_name,
            handle,
            avatar: short.channel.avatar.map(Into::into),
            is_subscribed: short.channel.is_subscribed,
            subscriptions: Clicks::new(short.channel.is_subscribed),
            likes_when_liked: short.likes_when_liked.map(Into::into).or_else(|| likes.clone()),
            likes,
            like_status: short.like_status,
            ratings: Clicks::new(short.like_status),
            pop: Pop::default(),
            comment_count: short.comment_count.map(Into::into),
            sound_picture,
            labels: short.labels.into_iter().map(label).collect(),
            dismissals: short.dismissals,
            report: short.report.map(Into::into),
            texts: Rc::new(Texts {
                plain_title: short.title.text.clone().into(),
                title: short.title,
                facts,
                description: short.description,
                comments: short.comments,
                sound,
            }),
        }
    }
}
