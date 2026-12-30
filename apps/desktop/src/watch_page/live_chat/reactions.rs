use std::collections::VecDeque;
use std::time::{Duration, Instant};

use ferristube_innertube::ChatReaction;
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Context, Div, SharedString, Task, div, px};

use super::ChatPanel;

const FLIGHT: Duration = Duration::from_millis(2600);
const HEIGHT: f32 = 220.0;
const WIDTH: f32 = 72.0;
const SIZE: f32 = 24.0;
// Of one answer. A popular stream gets thousands.
const MOST: usize = 24;
const SHORTEST_STEP: Duration = Duration::from_millis(80);
const LONGEST_STEP: Duration = Duration::from_millis(600);
// Spreads neighbours over the width.
const GOLDEN: f32 = 0.618_034;

// What people send to the stream, floating up beside the messages.
#[derive(Default)]
pub struct Reactions {
    waiting: VecDeque<SharedString>,
    flying: VecDeque<Flying>,
    count: u64,
    clock: Option<Task<()>>,
}

struct Flying {
    number: u64,
    emoji: SharedString,
    ends: Instant,
}

// Fewer of each if there are too many, and at least one of each.
fn thinned(reactions: &[ChatReaction]) -> VecDeque<SharedString> {
    let total: usize = reactions.iter().map(|reaction| reaction.count as usize).sum();
    let every = total.div_ceil(MOST).max(1);
    let some = reactions.iter().flat_map(|reaction| {
        let count = (reaction.count as usize).div_ceil(every);
        std::iter::repeat_n(SharedString::from(reaction.emoji.clone()), count)
    });
    some.take(MOST).collect()
}

impl Reactions {
    fn step(&mut self) -> bool {
        let now = Instant::now();
        while self.flying.pop_front_if(|flying| flying.ends <= now).is_some() {}
        if let Some(emoji) = self.waiting.pop_front() {
            self.count += 1;
            self.flying.push_back(Flying { number: self.count, emoji, ends: now + FLIGHT });
        }
        !self.waiting.is_empty() || !self.flying.is_empty()
    }

    pub fn view(&self) -> Option<Div> {
        if self.flying.is_empty() {
            return None;
        }
        let emojis = self.flying.iter().map(|flying| {
            let lane = (flying.number as f32 * GOLDEN).fract() * (WIDTH - SIZE);
            div().absolute().text_size(px(SIZE)).line_height(px(SIZE * 1.3)).child(flying.emoji.clone()).with_animation(
                ("reaction", flying.number),
                Animation::new(FLIGHT),
                move |emoji, time| {
                    // Slower towards the end.
                    let way = 1.0 - (1.0 - time) * (1.0 - time);
                    let sway = (time * 9.0).sin() * 4.0;
                    let fade = ((1.0 - time) * 3.0).min(1.0);
                    emoji.right(px(lane + sway)).bottom(px(way * (HEIGHT - SIZE))).opacity(fade)
                },
            )
        });
        Some(div().absolute().right_4().bottom_2().w(px(WIDTH)).h(px(HEIGHT)).children(emojis))
    }
}

impl ChatPanel {
    // Lets them go one by one until the next ones come.
    pub(super) fn float(&mut self, reactions: &[ChatReaction], time: Duration, cx: &mut Context<Self>) {
        if reactions.is_empty() || cx.reduce_motion() {
            return;
        }
        self.reactions.waiting = thinned(reactions);
        let count = self.reactions.waiting.len().max(1) as u32;
        let step = (time / count).clamp(SHORTEST_STEP, LONGEST_STEP);
        self.reactions.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                let goes_on = this.update(cx, |this, cx| {
                    let goes_on = this.reactions.step();
                    cx.notify();
                    goes_on
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(step).await;
            }
        }));
    }
}
