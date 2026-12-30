use ferristube_gpui_sys::{Progress, Taskbar};
use gpui::prelude::*;
use gpui::{App, Window};

use crate::downloads::Total;

// Shows on the window's taskbar button how far the downloads are.
pub fn show_in_taskbar(window: &mut Window, cx: &mut App) {
    let taskbar = match Taskbar::of(window) {
        Ok(taskbar) => taskbar,
        Err(error) => return log::warn!("downloads don't show in the taskbar: {error:#}"),
    };
    let progress = cx.new(|cx| {
        cx.observe_window_activation(window, |this: &mut DownloadProgress, window, cx| {
            this.is_seen = window.is_window_active();
            this.follow(cx);
        })
        .detach();
        // The taskbar forgets it while the window is hidden.
        cx.observe_window_visibility(window, |this: &mut DownloadProgress, visibility, _, cx| {
            if visibility.is_visible() && this.shown != Progress::None {
                this.taskbar.show(this.shown, cx);
            }
        })
        .detach();
        let is_seen = window.is_window_active();
        DownloadProgress { taskbar, is_seen, is_failure_seen: false, shown: Progress::None }
    });
    cx.observe(&Total::of(cx), move |_, cx| progress.update(cx, |this, cx| this.follow(cx))).detach();
}

struct DownloadProgress {
    taskbar: Taskbar,
    is_seen: bool,
    is_failure_seen: bool,
    shown: Progress,
}

impl DownloadProgress {
    fn follow(&mut self, cx: &App) {
        let progress = Total::of(cx).read(cx).progress();
        let has_failed = matches!(progress, Progress::Failed(_));
        self.is_failure_seen = has_failed && (self.is_failure_seen || self.is_seen);
        let progress = if self.is_failure_seen { Progress::None } else { progress };
        if progress != self.shown {
            self.shown = progress;
            self.taskbar.show(progress, cx);
        }
    }
}
