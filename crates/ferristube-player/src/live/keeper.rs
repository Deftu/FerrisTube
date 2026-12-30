use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval};

use crate::clock::Clock;
use crate::live::timeline::{Moment, Timeline};

const INTERVAL: Duration = Duration::from_millis(500);
pub const CATCH_UP_SPEED: f64 = 1.05;
// Further behind than this after a break, watching live means jumping.
const LONGEST_LAG: f64 = 30.0;

// Keeps whoever watches live close to the live edge, and stops when the clock does.
pub async fn keep(clock: Weak<Clock>, timeline: Arc<Timeline>) {
    let mut ticks = interval(INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let Some(clock) = clock.upgrade().filter(|clock| !clock.is_closed()) else { return };
        let Some(moment) = timeline.moment() else { continue };
        if moment.is_over {
            clock.set_pace(clock.wanted_speed());
            return;
        }
        if clock.control.take_dry() && clock.is_following() {
            timeline.note_stop();
        }
        if clock.control.is_wanted() && !clock.is_going_live() {
            tend(&clock, &moment);
        }
    }
}

fn tend(clock: &Clock, moment: &Moment) {
    let surplus = moment.edge - clock.position() - moment.latency;
    if clock.is_following() && surplus > LONGEST_LAG.max(6.0 * moment.segment) {
        clock.go_live();
        return;
    }
    clock.set_pace(pace(clock, moment, surplus));
}

fn pace(clock: &Clock, moment: &Moment, surplus: f64) -> f64 {
    let (wanted, current) = (clock.wanted_speed(), clock.pace());
    if wanted > 1.0 {
        // Nothing can play faster than it happens.
        let is_held_back = current < wanted;
        let is_too_close = surplus < if is_held_back { moment.segment } else { -0.5 * moment.segment };
        return if is_too_close { 1.0 } else { wanted };
    }
    if wanted < 1.0 || !clock.is_following() {
        return wanted;
    }
    let is_catching_up = current > 1.0;
    let is_behind = moment.is_low_latency && surplus > (0.3 * moment.segment).max(0.5);
    if (is_catching_up && surplus > 0.0) || is_behind { CATCH_UP_SPEED } else { 1.0 }
}
