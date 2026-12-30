use ferristube_account::Identity;
use ferristube_backend::{Backend, Clicks, DislikeCount};
use ferristube_extension::{Extension, Options};
use ferristube_innertube::{CommentAnswer, EditFailure, LikeStatus};
use gpui::{App, SharedString, Task};

use crate::Votes;
use crate::settings::Settings;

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
    cx.spawn(async move |_| {
        turn.start().await;
        let youtube = backend.youtube.clone();
        let sent = backend.run(async move { Ok(youtube.rate(&who, &id, wanted).await) }).await;
        let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
        // A later tap says itself how it went.
        let settled = clicks.settle(result.is_ok().then_some(wanted))?;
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

// Nothing if the person doesn't want to see it, as asking tells the service what they watch.
pub fn count_dislikes(id: SharedString, backend: &Backend, cx: &App) -> Option<Task<Option<DislikeCount>>> {
    if !cx.global::<Settings>().shows_dislikes {
        return None;
    }
    let service = cx.global::<Votes>().0.clone();
    let votes = backend.run(async move { service.video(&id, None, &Options::default()).await });
    Some(cx.spawn(async move |_| match votes.await {
        Ok(votes) => votes.dislikes.map(|votes| DislikeCount::new(votes.dislikes, false)),
        Err(error) => {
            log::warn!("no number of dislikes: {error:#}");
            None
        }
    }))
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
