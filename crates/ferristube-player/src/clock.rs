use std::sync::atomic::Ordering::Acquire;
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::Error;
use parking_lot::{Condvar, Mutex, MutexGuard};

use crate::control::Control;
use crate::live::Timeline;
use crate::output::Output;
use crate::source::{HttpSource, Place, Source};

// Asking for the last moment of a live stream means going live.
const END_OF_LIVE: f64 = 0.5;
// Sound that starts less than this apart starts together.
pub const SAME_PLACE: f64 = 0.05;

// The audio device drives time. Each seek starts a new epoch, and work from an older one is dropped.
pub struct Clock {
    pub control: Arc<Control>,
    pub live: Option<Arc<Timeline>>,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    seeks: u64,
    // Also counts changes that only the audio has to restart for.
    audio_starts: u64,
    target: f64,
    // On the way to the live edge, which only turns out where it is once its segments are there.
    is_going_live: bool,
    // Watching live, not something further back.
    is_following: bool,
    // Differs from `wanted_speed` close to the live edge.
    speed: f64,
    wanted_speed: f64,
    segment: Option<Segment>,
    // Heard until `segment` takes over, at the speed from before.
    previous: Option<Segment>,
    duration: f64,
    // Sound ends before a part that's missing, and goes on after it.
    is_before_gap: bool,
    // Where the last picture ends, once the video is decoded up to there.
    video_end: Option<f64>,
    video_error: Option<String>,
    audio_error: Option<String>,
    closed: bool,
    has_video: bool,
    audio_location: Option<Place>,
    audio_source: Weak<dyn Source>,
    video_sources: Vec<Weak<dyn Source>>,
}

#[derive(Clone, Copy)]
pub struct Segment {
    pub frame: u64,
    pub start: f64,
    pub speed: f64,
    rate: u32,
}

impl Segment {
    pub fn position(&self, frame: u64) -> f64 {
        self.start + frame.saturating_sub(self.frame) as f64 / f64::from(self.rate) * self.speed
    }
}

pub enum NextAudio {
    Job(AudioJob),
    // Nothing to play, but the output may need attention.
    Tend,
    Closed,
}

pub struct AudioJob {
    pub epoch: u64,
    // Nothing is the live edge.
    pub place: Option<f64>,
    pub start: f64,
    pub speed: f64,
    pub location: Option<Place>,
}

pub struct VideoJob {
    pub epoch: u64,
    // As above.
    pub place: Option<f64>,
}

impl State {
    fn segment_at(&self, heard: u64) -> Option<Segment> {
        let segment = self.segment?;
        Some(self.previous.filter(|_| heard < segment.frame).unwrap_or(segment))
    }
}

impl Clock {
    pub fn new(
        control: Arc<Control>,
        start: Option<f64>,
        speed: f64,
        audio: Place,
        has_video: bool,
        live: Option<Arc<Timeline>>,
    ) -> Self {
        Self {
            control,
            live,
            state: Mutex::new(State {
                seeks: 1,
                audio_starts: 1,
                target: start.unwrap_or(0.0),
                is_going_live: start.is_none(),
                is_following: start.is_none(),
                speed,
                wanted_speed: speed,
                segment: None,
                previous: None,
                duration: 0.0,
                is_before_gap: false,
                video_end: (!has_video).then_some(0.0),
                video_error: None,
                audio_error: None,
                closed: false,
                has_video,
                audio_location: Some(audio),
                audio_source: Weak::<HttpSource>::new(),
                video_sources: Vec::new(),
            }),
            changed: Condvar::new(),
        }
    }

    pub fn position(&self) -> f64 {
        self.position_of(&self.state.lock())
    }

    fn position_of(&self, state: &State) -> f64 {
        let heard = self.control.heard();
        let Some(segment) = state.segment_at(heard) else { return state.target };
        let position = segment.position(heard);
        if state.duration > 0.0 { position.min(state.duration) } else { position }
    }

    // Of a live stream, up to now.
    pub fn duration(&self) -> f64 {
        let live = self.live.as_ref().and_then(|live| live.moment()).map(|moment| moment.edge);
        live.unwrap_or_else(|| self.state.lock().duration)
    }

    pub fn offer_duration(&self, duration: f64) {
        if self.live.is_none() {
            let mut state = self.state.lock();
            state.duration = state.duration.max(duration);
        }
    }

    pub fn seek(&self, position: f64) -> u64 {
        let moment = self.live.as_ref().and_then(|live| live.moment());
        if let Some(moment) = &moment
            && !moment.is_over
            && position >= moment.seekable.end - END_OF_LIVE
        {
            return self.go_live();
        }
        let mut state = self.state.lock();
        state.target = match (&self.live, moment) {
            (Some(live), Some(moment)) => {
                live.forget_hold();
                let end = moment.seekable.end - if moment.is_over { END_OF_LIVE } else { 0.0 };
                position.min(end).max(moment.seekable.start)
            }
            _ if state.duration > 0.0 => position.clamp(0.0, state.duration),
            _ => position.max(0.0),
        };
        state.is_going_live = false;
        state.is_following = false;
        self.restart_video_in(&mut state);
        self.restart_audio_in(&mut state);
        state.seeks
    }

    pub fn go_live(&self) -> u64 {
        let moment = self.live.as_ref().and_then(|live| live.moment());
        let mut state = self.state.lock();
        if let Some(live) = &self.live {
            live.forget_hold();
        }
        if let Some(moment) = moment {
            state.target = moment.seekable.end;
        }
        state.is_going_live = true;
        state.is_following = true;
        state.speed = 1.0;
        self.restart_video_in(&mut state);
        self.restart_audio_in(&mut state);
        state.seeks
    }

    // Whichever track gets to the live edge first says where playback starts.
    pub fn settle(&self, position: f64) -> f64 {
        let mut state = self.state.lock();
        if state.is_going_live {
            state.is_going_live = false;
            state.target = position;
        }
        self.position_of(&state)
    }

    // Goes on after a part that's missing.
    pub fn skip_to(&self, epoch: u64, position: f64) {
        let mut state = self.state.lock();
        if state.audio_starts == epoch && !state.closed {
            state.target = position;
            self.restart_video_in(&mut state);
            self.restart_audio_in(&mut state);
        }
    }

    pub fn is_going_live(&self) -> bool {
        self.state.lock().is_going_live
    }

    pub fn is_following(&self) -> bool {
        self.state.lock().is_following
    }

    pub fn follow(&self) {
        self.state.lock().is_following = true;
    }

    pub fn wanted_speed(&self) -> f64 {
        self.state.lock().wanted_speed
    }

    pub fn pace(&self) -> f64 {
        self.state.lock().speed
    }

    pub fn set_pace(&self, speed: f64) {
        let mut state = self.state.lock();
        if state.speed != speed {
            self.change_speed(&mut state, speed);
        }
    }

    // How fast the position moves. While that changes, the faster one of both.
    pub fn rate(&self) -> f64 {
        let state = self.state.lock();
        state.segment_at(self.control.heard()).map_or(state.speed, |segment| segment.speed.max(state.speed))
    }

    // Decodes the picture for the current position again.
    pub fn restart_video(&self) -> u64 {
        let mut state = self.state.lock();
        self.restart_video_in(&mut state);
        state.seeks
    }

    fn restart_video_in(&self, state: &mut State) {
        state.seeks += 1;
        state.video_end = (!state.has_video).then_some(0.0);
        state.video_error = None;
        state.video_sources.retain(|source| source.upgrade().inspect(|source| source.interrupt()).is_some());
        self.changed.notify_all();
    }

    pub fn set_speed(&self, speed: f64) {
        let mut state = self.state.lock();
        state.wanted_speed = speed;
        if state.speed != speed {
            self.change_speed(&mut state, speed);
        }
    }

    // What plays goes on until the sound at the new speed is there. See `splice`.
    fn change_speed(&self, state: &mut State, speed: f64) {
        let is_playing = state.segment.is_some() && self.control.is_wanted() && self.control.is_ready();
        state.speed = speed;
        if is_playing && !self.has_ended_in(state) {
            self.changed.notify_all();
        } else {
            state.target = self.position_of(state);
            self.restart_audio_in(state);
        }
    }

    // Begins a segment at the new speed, if there is one. Its sound has to start where the segment does. `known` is where
    // the decoded sound starts that's still there.
    pub fn splice(&self, epoch: u64, output: &mut Output, known: Option<f64>) -> Option<Segment> {
        let mut state = self.state.lock();
        let is_current = state.audio_starts == epoch && !state.closed;
        let old = state.segment.filter(|old| is_current && old.speed != state.speed)?;
        // One after the other: a device far away may not have played the last change yet.
        if self.control.heard() < old.frame {
            return None;
        }
        let read = self.control.read.load(Acquire);
        let start = old.position(read);
        if known.is_none_or(|known| known > start + SAME_PLACE) {
            state.target = self.position_of(&state);
            self.restart_audio_in(&mut state);
            return None;
        }
        let frame = output.splice(read, old.speed / state.speed);
        state.previous = Some(old);
        state.segment = Some(Segment { frame, start, speed: state.speed, rate: old.rate });
        state.segment
    }

    pub fn set_audio(&self, location: Place) {
        let mut state = self.state.lock();
        state.target = self.position_of(&state);
        state.audio_location = Some(location);
        self.restart_audio_in(&mut state);
    }

    pub fn restart_audio(&self) {
        let mut state = self.state.lock();
        state.target = self.position_of(&state);
        self.restart_audio_in(&mut state);
    }

    fn restart_audio_in(&self, state: &mut State) {
        self.control.outdate();
        state.segment = None;
        state.previous = None;
        state.is_before_gap = false;
        state.audio_error = None;
        state.audio_starts += 1;
        if let Some(source) = state.audio_source.upgrade() {
            source.interrupt();
        }
        self.changed.notify_all();
    }

    pub fn wake(&self) {
        let _state = self.state.lock();
        self.changed.notify_all();
    }

    pub fn close(&self) {
        let mut state = self.state.lock();
        state.closed = true;
        self.control.stop();
        let sources = state.video_sources.iter().chain([&state.audio_source]);
        sources.filter_map(Weak::upgrade).for_each(|source| source.close());
        self.changed.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().closed
    }

    pub fn fail_audio(&self, epoch: u64, error: &Error) {
        let mut state = self.state.lock();
        if state.audio_starts == epoch && !state.closed {
            log::error!("playback: {error:#}");
            state.audio_error = Some(format!("{error:#}"));
        }
    }

    pub fn fail_video(&self, epoch: u64, error: &Error) {
        let mut state = self.state.lock();
        if state.seeks == epoch && !state.closed {
            log::error!("playback: {error:#}");
            state.video_error = Some(format!("{error:#}"));
        }
    }

    // Another quality took over, and `end` is where it ends if that's known already.
    pub fn replace_video(&self, end: Option<f64>) {
        let mut state = self.state.lock();
        state.has_video = true;
        state.video_error = None;
        state.video_end = end;
        self.changed.notify_all();
    }

    // Nothing waits for a picture any more, neither to go on nor to end.
    pub fn drop_video(&self) {
        let mut state = self.state.lock();
        state.has_video = false;
        state.video_error = None;
        state.video_end = Some(0.0);
        self.control.set_video_ready(true);
        self.changed.notify_all();
    }

    pub fn end_video(&self, epoch: u64, end: f64) {
        let mut state = self.state.lock();
        if state.seeks == epoch {
            state.video_end = Some(end);
            self.changed.notify_all();
        }
    }

    pub fn video_end(&self) -> Option<f64> {
        self.state.lock().video_end
    }

    pub fn error(&self) -> Option<String> {
        let state = self.state.lock();
        state.video_error.as_ref().or(state.audio_error.as_ref()).cloned()
    }

    pub fn has_ended(&self) -> bool {
        self.has_ended_in(&self.state.lock())
    }

    fn has_ended_in(&self, state: &State) -> bool {
        state.segment.is_some() && !state.is_before_gap && self.control.has_ended()
    }

    pub fn wants_sound(&self) -> bool {
        self.wants_sound_in(&self.state.lock())
    }

    fn wants_sound_in(&self, state: &State) -> bool {
        let has_failed = state.video_error.is_some() || state.audio_error.is_some();
        self.control.is_wanted() && !has_failed && !self.has_ended_in(state)
    }

    // Returns early when `was_wanted` no longer holds, so a wake-up just before this isn't missed.
    fn wait_in(&self, state: &mut MutexGuard<State>, was_wanted: bool, timeout: Option<Duration>) {
        if self.wants_sound_in(state) != was_wanted {
            return;
        }
        match timeout {
            Some(timeout) => {
                self.changed.wait_for(state, timeout);
            }
            None => self.changed.wait(state),
        }
    }

    // Resuming under the lock keeps a seek's interrupt from being undone.
    pub fn next_audio(
        &self,
        done: u64,
        source: Option<&dyn Source>,
        was_wanted: bool,
        timeout: Option<Duration>,
    ) -> NextAudio {
        let mut state = self.state.lock();
        if state.audio_starts == done && !state.closed {
            self.wait_in(&mut state, was_wanted, timeout);
        }
        if state.closed {
            return NextAudio::Closed;
        }
        if state.audio_starts == done {
            return NextAudio::Tend;
        }
        if let Some(source) = source {
            source.resume();
        }
        let location = state.audio_location.take();
        let place = (!state.is_going_live).then_some(state.target);
        let (epoch, start, speed) = (state.audio_starts, state.target, state.speed);
        NextAudio::Job(AudioJob { epoch, place, start, speed, location })
    }

    pub fn next_video(&self, done: u64, source: &dyn Source) -> Option<VideoJob> {
        let mut state = self.state.lock();
        self.changed.wait_while(&mut state, |state| state.seeks == done && !state.closed && !source.is_closed());
        if state.closed || source.is_closed() {
            return None;
        }
        source.resume();
        let place = (!state.is_going_live).then(|| self.position_of(&state));
        Some(VideoJob { epoch: state.seeks, place })
    }

    pub fn set_audio_source(&self, source: &Arc<dyn Source>, epoch: u64) {
        let mut state = self.state.lock();
        state.audio_source = Arc::downgrade(source);
        if state.closed {
            source.close();
        } else if state.audio_starts != epoch {
            source.interrupt();
        }
    }

    pub fn add_video_source(&self, source: &Arc<dyn Source>) {
        let mut state = self.state.lock();
        state.video_sources.push(Arc::downgrade(source));
        if state.closed {
            source.close();
        }
    }

    pub fn is_current_audio(&self, epoch: u64) -> bool {
        let state = self.state.lock();
        state.audio_starts == epoch && !state.closed
    }

    pub fn is_current_video(&self, epoch: u64) -> bool {
        let state = self.state.lock();
        state.seeks == epoch && !state.closed
    }

    // `None` when the job is already over.
    pub fn begin_segment(&self, job: &AudioJob, output: &mut Output) -> Option<Segment> {
        let mut state = self.state.lock();
        if state.audio_starts != job.epoch || state.closed {
            return None;
        }
        let frame = output.discard();
        state.segment = Some(Segment { frame, start: job.start, speed: job.speed, rate: output.rate() });
        state.segment
    }

    pub fn end_segment(&self, epoch: u64, end: u64) {
        let state = self.state.lock();
        if state.audio_starts == epoch {
            self.control.finish(end);
        }
    }

    // Without an end, the last bit of sound would wait for more to come.
    pub fn end_before_gap(&self, epoch: u64, end: u64) {
        let mut state = self.state.lock();
        if state.audio_starts == epoch {
            state.is_before_gap = true;
            self.control.finish(end);
        }
    }

    pub fn wait(&self, was_wanted: bool, timeout: Duration) {
        self.wait_in(&mut self.state.lock(), was_wanted, Some(timeout));
    }
}
