use ferristube_log::{answer, on_work, watch};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui::{App, set_work_listener};

// Writes into the log when the thread that draws hangs. Nothing wakes an app in which nothing happens.
pub fn watch_for_freezes(cx: &App) {
    let (question, mut questions) = unbounded();
    cx.spawn(async move |_| {
        while questions.next().await.is_some() {
            answer();
        }
    })
    .detach();
    set_work_listener(on_work);
    watch(move || drop(question.unbounded_send(())));
}
