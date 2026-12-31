use ferristube_account::Identity;
use ferristube_backend::{Backend, Clicks, DislikeCount};
use ferristube_extension::Rating;
use ferristube_innertube::{CommentAnswer, EditFailure, LikeStatus};
use gpui::{App, SharedString, Task};

use crate::tools::Tools;

// How a tap on a thumb went, once no later tap is on its way.
pub struct Rated {
    pub value: LikeStatus,
    pub trouble: Option<SharedString>,
}

// Has to be called with the tap, so that several of them go out in their order.
pub fn rate(
    clicks: &Clicks<LikeStatus>,
    backend: &Backend,
    who: Identity,
    id: SharedString,
    wanted: LikeStatus,
    cx: &App,
) -> Task<Option<Rated>> {
    let (clicks, backend) = (clicks.clone(), backend.clone());
    let mut turn = clicks.take_turn();
    cx.spawn(async move |cx| {
        turn.start().await;
        let (youtube, video_id) = (backend.youtube.clone(), id.clone());
        let sent = backend.run(async move { Ok(youtube.rate(&who, &video_id, wanted).await) }).await;
        let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
        // A later tap says itself how it went.
        let settled = clicks.settle(result.is_ok().then_some(wanted))?;
        cx.update(|cx| cx.global::<Tools>().rated(&id, shared(settled.value)));
        let trouble = result.err().map(|failure| {
            log::warn!("the rating wasn't saved: {failure}");
            match failure {
                EditFailure::Refused(_) => "Your rating wasn't saved. Try again.",
                EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether your rating was saved.",
            }
            .into()
        });
        Some(Rated { value: settled.value, trouble })
    })
}

// How a tap on the button that keeps somebody else's playlist in the library went.
pub struct Kept {
    pub value: bool,
    pub words: SharedString,
}

// As with `rate`.
pub fn keep_playlist(
    clicks: &Clicks<bool>,
    backend: &Backend,
    who: Identity,
    id: String,
    wanted: bool,
    cx: &App,
) -> Task<Option<Kept>> {
    let (clicks, backend) = (clicks.clone(), backend.clone());
    let mut turn = clicks.take_turn();
    cx.spawn(async move |_| {
        turn.start().await;
        let youtube = backend.youtube.clone();
        let sent = backend.run(async move { Ok(youtube.save_playlist(&who, &id, wanted).await) }).await;
        let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
        // A later tap says itself how it went.
        let settled = clicks.settle(result.is_ok().then_some(wanted))?;
        let words = match result {
            Ok(()) if wanted => "Saved to your library",
            Ok(()) => "Removed from your library",
            Err(failure) => {
                log::warn!("a playlist wasn't kept or let go: {failure}");
                match failure {
                    EditFailure::Refused(_) => "Your library wasn't changed. Try again.",
                    EditFailure::Unclear(_) => {
                        "YouTube didn't answer, so it's unclear whether your library was changed."
                    }
                }
            }
        };
        Some(Kept { value: settled.value, words: words.into() })
    })
}

fn shared(status: LikeStatus) -> Rating {
    match status {
        LikeStatus::None => Rating::None,
        LikeStatus::Liked => Rating::Liked,
        LikeStatus::Disliked => Rating::Disliked,
    }
}

// Nothing if the person doesn't want to see it, as asking tells the service what they watch.
pub fn count_dislikes(id: &str, cx: &App) -> Option<Task<Option<DislikeCount>>> {
    let votes = cx.global::<Tools>().dislikes(id, cx)?;
    Some(cx.spawn(async move |_| votes.await.map(|votes| DislikeCount::new(votes.dislikes, false))))
}

// What to say about a change to a comment or a post, or nothing if it worked.
pub fn trouble(answer: Result<CommentAnswer, EditFailure>, refused: &'static str) -> Option<SharedString> {
    match answer {
        Ok(CommentAnswer::Done(())) => None,
        Ok(CommentAnswer::Refused(reason)) => Some(reason.map_or(refused.into(), SharedString::from)),
        Err(failure) => {
            log::warn!("a comment or post wasn't changed: {failure}");
            Some(match failure {
                EditFailure::Refused(_) => refused.into(),
                EditFailure::Unclear(_) => "No answer from YouTube".into(),
            })
        }
    }
}
