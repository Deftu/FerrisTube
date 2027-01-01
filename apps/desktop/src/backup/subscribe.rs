use ferristube_innertube::{EditFailure, SubscribeAction};
use gpui::Context;
use log::Level;
use reqwest::{Error as RequestError, StatusCode};

use super::wanted::{Load, Note, Work};
use super::{Backups, Channel, Step};
use crate::backend::unless_offline;
use crate::cleanup_page::{ListName, SUBSCRIPTION_PAUSE};
use crate::library::Subscriptions;
use crate::navigation::PageEvent;

const MAX_REFUSALS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Finished,
    Stopped,
    // A bot check, or too many at once.
    Limit,
    Refusals,
    NoAnswer,
    Offline,
    OtherAccount,
}

impl End {
    fn text(self) -> &'static str {
        match self {
            Self::Finished => "",
            Self::Stopped => "Stopped. ",
            Self::Limit => "YouTube doesn't allow more right now, so FerrisTube stopped. Try again in a few hours. ",
            Self::Refusals => "YouTube refused three channels in a row, so FerrisTube stopped. ",
            Self::NoAnswer => "YouTube didn't answer, so FerrisTube stopped. ",
            Self::Offline => "YouTube can't be reached, so FerrisTube stopped. Check your internet connection. ",
            Self::OtherAccount => "FerrisTube stopped, because the account isn't the same anymore. ",
        }
    }
}

fn status(failure: &EditFailure) -> (Option<StatusCode>, bool) {
    let (EditFailure::Refused(error) | EditFailure::Unclear(error)) = failure;
    let request = error.chain().find_map(|cause| cause.downcast_ref::<RequestError>());
    (request.and_then(RequestError::status), request.is_some_and(RequestError::is_connect))
}

// Nothing if the next channel can still go out.
fn end_after(failure: &EditFailure, refusals: usize) -> Option<End> {
    let (status, is_offline) = status(failure);
    let is_limit =
        matches!(status, Some(StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED));
    match failure {
        _ if is_limit => Some(End::Limit),
        _ if is_offline => Some(End::Offline),
        EditFailure::Unclear(_) => Some(End::NoAnswer),
        EditFailure::Refused(_) => (refusals >= MAX_REFUSALS).then_some(End::Refusals),
    }
}

impl Backups {
    pub fn is_subscribing(&self) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| wanted.work.is_some())
    }

    // Whether the list was compared with the subscriptions of who is signed in now.
    pub(super) fn is_right_account(&self) -> bool {
        let who = self.backend.youtube.account().identity();
        self.wanted.as_ref().is_some_and(|wanted| wanted.who == who)
    }

    // Finds out which of the channels aren't subscribed to yet.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let (backend, who) = (self.backend.clone(), self.backend.youtube.account().identity());
        let Some(wanted) = self.wanted.as_mut().filter(|wanted| wanted.work.is_none()) else { return };
        let Some(who) = who else { return cx.notify() };
        wanted.start_over(who.clone());
        let is_first = wanted.rows.is_empty() && wanted.report.is_empty();
        wanted.load = Load::Running(cx.spawn(async move |this, cx| {
            let (youtube, asked) = (backend.youtube.clone(), who.clone());
            let subscribed = backend.run(async move { Channel::subscribed(&youtube, &asked).await }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(wanted) = this.wanted.as_mut() else { return };
                match subscribed {
                    Ok(subscribed) => {
                        let was_unsure = wanted.count_of(Note::Unsure) > 0;
                        wanted.compare(&subscribed, is_first);
                        let missing = wanted.count_of(Note::Missing);
                        if missing > 0 {
                            let count = ListName::Subscriptions.count(missing);
                            wanted.report =
                                format!("{count} didn't show up in your subscriptions. Check again later.").into();
                        } else if was_unsure {
                            wanted.report = Default::default();
                        }
                        if wanted.is_over() && !this.presence.is_shown() {
                            this.wanted = None;
                        }
                    }
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Error),
                            "the subscriptions didn't load after a restore: {error:#}"
                        );
                        // What is there already can still be used.
                        wanted.load = if is_first { Load::Failed } else { Load::Done };
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn subscribe(&mut self, cx: &mut Context<Self>) {
        if !self.is_right_account() {
            return self.check(cx);
        }
        let backend = self.backend.clone();
        let Some(wanted) = &mut self.wanted else { return };
        let Some(who) = wanted.who.clone().filter(|_| wanted.work.is_none() && matches!(wanted.load, Load::Done))
        else {
            return;
        };
        let ids: Vec<_> = wanted.rows.iter().filter(|row| row.is_ticked).map(|row| row.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let total = ids.len();
        let task = cx.spawn(async move |this, cx| {
            let (mut end, mut refusals) = (End::Finished, 0);
            for (index, id) in ids.into_iter().enumerate() {
                if index > 0 {
                    cx.background_executor().timer(SUBSCRIPTION_PAUSE).await;
                }
                let next = this.update(cx, |this, _| {
                    if !this.is_right_account() {
                        return Some(End::OtherAccount);
                    }
                    let work = this.wanted.as_mut().and_then(|wanted| wanted.work.as_mut());
                    let Some(work) = work else { return Some(End::Stopped) };
                    work.is_sending = true;
                    None
                });
                match next {
                    Ok(None) => {}
                    Ok(Some(early)) => {
                        end = early;
                        break;
                    }
                    Err(_) => return,
                }
                let (youtube, who, asked) = (backend.youtube.clone(), who.clone(), id.clone());
                let send =
                    async move { Ok(youtube.change_subscription(&who, &asked, SubscribeAction::Subscribe).await) };
                let answer = backend.run(send).await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
                cx.update(|cx| Subscriptions::report(id.clone().into(), true, &answer, cx));
                let next = this.update(cx, |this, cx| {
                    let is_right_account = this.is_right_account();
                    let wanted = this.wanted.as_mut()?;
                    let work = wanted.work.as_mut()?;
                    work.is_sending = false;
                    let is_stopping = work.is_stopping;
                    let end = match &answer {
                        Ok(()) => {
                            refusals = 0;
                            work.done += 1;
                            wanted.remove(&id);
                            None
                        }
                        // It was never sent.
                        Err(EditFailure::Refused(_)) if !is_right_account => Some(End::OtherAccount),
                        Err(failure) => {
                            log::warn!("a channel wasn't subscribed to: {failure}");
                            refusals += 1;
                            let end = end_after(failure, refusals);
                            match failure {
                                EditFailure::Unclear(_) => wanted.mark(&id, Note::Unsure),
                                // The channel had nothing to do with it.
                                EditFailure::Refused(_) if matches!(end, Some(End::Limit | End::Offline)) => {}
                                EditFailure::Refused(_) => wanted.mark(&id, Note::Refused),
                            }
                            end
                        }
                    };
                    cx.notify();
                    end.or(is_stopping.then_some(End::Stopped))
                });
                match next {
                    Ok(None) => {}
                    Ok(Some(early)) => {
                        end = early;
                        break;
                    }
                    Err(_) => return,
                }
            }
            let _ = this.update(cx, |this, cx| this.finish(end, cx));
        });
        for row in &mut wanted.rows {
            if row.is_ticked {
                row.note = None;
            }
        }
        wanted.report = Default::default();
        wanted.work = Some(Work { done: 0, total, is_sending: false, is_stopping: false, _task: task });
        cx.notify();
    }

    // At once between two channels, or when the answer about the current one is there.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some(work) = self.wanted.as_mut().and_then(|wanted| wanted.work.as_mut()) else { return };
        work.is_stopping = true;
        if !work.is_sending {
            self.finish(End::Stopped, cx);
        }
        cx.notify();
    }

    fn finish(&mut self, end: End, cx: &mut Context<Self>) {
        let Some(wanted) = &mut self.wanted else { return };
        let Some(work) = wanted.work.take() else { return };
        let mut text = end.text().to_owned();
        text += &match work.done {
            0 => "No channel was subscribed to.".to_owned(),
            done => format!("Subscribed to {}.", ListName::Subscriptions.count(done)),
        };
        let refused = wanted.count_of(Note::Refused);
        if refused > 0 && end != End::Refusals {
            text += &format!(" YouTube refused {}.", ListName::Subscriptions.count(refused));
        }
        if wanted.count_of(Note::Unsure) > 0 {
            text += " It's unclear whether the last one went through. Check again to find out.";
        }
        wanted.report = text.into();
        if !(self.presence.is_shown() && matches!(self.step, Step::Channels)) {
            cx.emit(PageEvent::Notice(wanted.report.clone()));
        }
        // YouTube's own list has the last word. After anything that went wrong, nothing more is sent.
        if end == End::Finished && work.done > 0 {
            self.check(cx);
        }
        cx.notify();
    }
}
