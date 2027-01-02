use std::time::Instant;

use ferristube_text as text;
use ferristube_ui::SleepPlan;
use gpui::{Context, Task};

use super::repeat::Repeat;
use super::{Player, PlayerEvent};
use crate::listening::Why;
use crate::player::up_next::UpNext;

// Pauses the video later on. It outlives the video, and only the app's end forgets it.
#[derive(Default)]
pub struct SleepTimer {
    pub plan: Option<SleepPlan>,
    clock: Option<Task<()>>,
}

impl Player {
    pub(super) fn sleep_after(&mut self, plan: Option<SleepPlan>, cx: &mut Context<Self>) {
        self.sleep = SleepTimer { plan, clock: None };
        if let Some(SleepPlan::After { end, .. }) = plan {
            self.sleep.clock = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(end.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, Self::fall_asleep);
            }));
        }
        cx.notify();
    }

    fn fall_asleep(&mut self, cx: &mut Context<Self>) {
        self.sleep = SleepTimer::default();
        // Another video could be about to start.
        self.up_next = UpNext::default();
        cx.notify();
        if self.has_ended {
            return;
        }
        self.air.update(cx, |air, _| air.note(Why::Other));
        self.set_playing(false, cx);
        cx.emit(PlayerEvent::Say(text::player::SLEEP_PAUSED.get().into()));
    }

    pub(super) fn sleeps_at_end(&self) -> bool {
        self.sleep.plan == Some(SleepPlan::AtEnd)
    }

    // Returns whether the video that has just ended was the last one.
    pub(super) fn falls_asleep_at_end(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sleeps_at_end() {
            return false;
        }
        self.sleep = SleepTimer::default();
        self.repeat = Repeat::default();
        cx.emit(PlayerEvent::Say(text::player::SLEEP_ENDED.get().into()));
        true
    }
}
