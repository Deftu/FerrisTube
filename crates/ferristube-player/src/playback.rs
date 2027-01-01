use std::mem::take;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_video_sys::{CAN_WATCH, Texture, Viewer, Watch};
use ffmpeg_next::log::Level;
use parking_lot::Mutex;
use reqwest::Client;
use tokio::runtime::Handle;

use crate::audio;
use crate::clock::Clock;
use crate::control::Control;
use crate::fetch::Location;
use crate::live::{CATCH_UP_SPEED, LiveStatus, LiveTrack, LiveTracks, Timeline, keep};
use crate::source::{Origin, Place};
use crate::sphere::SphereFormat;
use crate::video::{Adapter, Frame, Stats, VideoTrack};

// Further than this, playing faster would take minutes.
const MOST_CAUGHT_UP: f64 = 3.0;
// The sound's clock corrects itself by a few milliseconds.
const EARLY: Duration = Duration::from_millis(5);
// The glow around a video and its captions move on in between two pictures that are far apart.
const LONGEST_REST: Duration = Duration::from_millis(30);
// Starting and seeking take less most of the time.
const LONG_WAIT: Duration = Duration::from_secs(2);

pub struct Tracks {
    pub video: Location,
    // Nothing for an ordinary video.
    pub sphere: Option<SphereFormat>,
    pub audio: Location,
}

// Saved on disk. Without a video, only the sound plays.
pub struct Files {
    pub video: Option<PathBuf>,
    pub sphere: Option<SphereFormat>,
    pub audio: PathBuf,
}

pub struct Options {
    pub start: f64,
    pub playing: bool,
    pub gain: f32,
    pub speed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    Paused,
    Buffering,
    Ended,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub phase: Phase,
    pub position: f64,
    pub duration: f64,
    pub buffered: f64,
    pub error: Option<String>,
    pub live: Option<LiveStatus>,
}

pub struct Playback {
    clock: Arc<Clock>,
    runtime: Handle,
    client: Client,
    adapter: Arc<Adapter>,
    watch: Arc<Watch>,
    videos: Mutex<Videos>,
}

struct Videos {
    current: Option<Arc<VideoTrack>>,
    // A new quality loads while the old one keeps playing.
    next: Option<Arc<VideoTrack>>,
    has_failed: bool,
    wait: Wait,
}

// For the log: since when somebody waits for the picture or the sound to go on.
#[derive(Default)]
struct Wait {
    since: Option<Instant>,
    is_told: bool,
}

impl Wait {
    // Runs for each frame, and only says something about a wait that is long.
    fn follow(&mut self, is_waiting: bool, position: f64) {
        match self.since {
            None if is_waiting => self.since = Some(Instant::now()),
            Some(since) if is_waiting => {
                if !self.is_told && since.elapsed() >= LONG_WAIT {
                    self.is_told = true;
                    log::info!("the video waits for more at {position:.0} s");
                }
            }
            Some(since) => {
                if self.is_told {
                    log::info!("the video goes on after {:.1?}", since.elapsed());
                }
                *self = Self::default();
            }
            None => {}
        }
    }
}

impl Videos {
    fn reset(&self, epoch: u64) {
        self.current.iter().chain(&self.next).for_each(|track| track.reset(epoch));
    }

    fn drop_failed(&mut self) {
        if let Some(failed) = self.next.take_if(|next| next.has_failed()) {
            failed.close();
            self.has_failed = true;
        }
    }
}

impl Playback {
    pub fn open(runtime: &Handle, client: Client, tracks: Tracks, options: &Options) -> Result<Self> {
        let place = |location, sphere| Place::Whole(Origin::Network(location), sphere);
        let (video, audio) = (place(tracks.video, tracks.sphere), place(tracks.audio, None));
        Self::start(runtime, client, Some(video), audio, Some(options.start), options, None)
    }

    // `options.start` doesn't count here, `tracks.start` does.
    pub fn open_live(runtime: &Handle, client: Client, tracks: LiveTracks, options: &Options) -> Result<Self> {
        let control = Arc::new(Control::new(options.playing, options.gain));
        let timeline = Arc::new(Timeline::new(control, &tracks.timing));
        let place = |track| Place::Live(track, timeline.clone());
        let (video, audio) = (place(tracks.video), place(tracks.audio));
        // A stream that's over has no live edge.
        let start = tracks.start.or(tracks.timing.is_over.then_some(0.0));
        let playback = Self::start(runtime, client, Some(video), audio, start, options, Some(timeline.clone()))?;
        runtime.spawn(keep(Arc::downgrade(&playback.clock), timeline));
        Ok(playback)
    }

    pub fn open_files(runtime: &Handle, client: Client, files: Files, options: &Options) -> Result<Self> {
        let place = |path, sphere| Place::Whole(Origin::File(path), sphere);
        let (video, audio) = (files.video.map(|path| place(path, files.sphere)), place(files.audio, None));
        Self::start(runtime, client, video, audio, Some(options.start), options, None)
    }

    fn start(
        runtime: &Handle,
        client: Client,
        video: Option<Place>,
        audio: Place,
        start: Option<f64>,
        options: &Options,
        live: Option<Arc<Timeline>>,
    ) -> Result<Self> {
        ffmpeg_next::init()?;
        ffmpeg_next::log::set_level(Level::Error);
        let control = match &live {
            Some(live) => live.control.clone(),
            None => Arc::new(Control::new(options.playing, options.gain)),
        };
        let clock = Arc::new(Clock::new(control, start, options.speed, audio, video.is_some(), live));
        let adapter = Arc::<Adapter>::default();
        audio::spawn(clock.clone(), runtime.clone(), client.clone())?;
        let watch = Arc::<Watch>::default();
        let open =
            |place| VideoTrack::open(runtime, client.clone(), place, clock.clone(), adapter.clone(), watch.clone());
        let current = video.map(open).transpose()?;
        match &current {
            Some(current) => current.activate(),
            None => clock.control.set_video_ready(true),
        }
        let videos = Mutex::new(Videos { current, next: None, has_failed: false, wait: Wait::default() });
        Ok(Self { clock, runtime: runtime.clone(), client, adapter, watch, videos })
    }

    pub fn play(&self) {
        self.return_to_live();
        self.clock.control.set_wanted(true);
        self.clock.wake();
    }

    // What a long pause stopped at may be gone, or there may be no going back at all.
    fn return_to_live(&self) {
        let Some(moment) = self.clock.live.as_ref().and_then(|live| live.moment()) else { return };
        if moment.is_over || self.clock.control.is_wanted() || self.clock.is_going_live() {
            return;
        }
        let position = self.clock.position();
        if !moment.can_seek && moment.edge - position > moment.latency + moment.segment {
            self.jump_to_live();
        } else if moment.can_seek && position < moment.seekable.start {
            self.seek(moment.seekable.start);
        }
    }

    // Jumps to the live edge, or plays a little faster if that's enough to get there.
    pub fn go_live(&self) {
        let Some(moment) = self.clock.live.as_ref().and_then(|live| live.moment()) else { return };
        if moment.is_over || self.clock.is_going_live() {
            return;
        }
        let surplus = moment.edge - self.clock.position() - moment.latency;
        let is_playing = self.clock.control.is_wanted() && self.clock.control.is_ready();
        if surplus > MOST_CAUGHT_UP || !is_playing {
            self.jump_to_live();
            return;
        }
        self.clock.follow();
        if surplus > 0.0 && self.clock.wanted_speed() == 1.0 {
            self.clock.set_pace(CATCH_UP_SPEED);
        }
    }

    fn jump_to_live(&self) {
        let epoch = self.clock.go_live();
        self.videos.lock().reset(epoch);
    }

    pub fn pause(&self) {
        self.clock.control.set_wanted(false);
    }

    pub fn seek(&self, position: f64) {
        let epoch = self.clock.seek(position);
        self.videos.lock().reset(epoch);
    }

    pub fn set_speed(&self, speed: f64) {
        self.clock.set_speed(speed);
    }

    pub fn set_gain(&self, gain: f32) {
        self.clock.control.set_gain(gain);
    }

    pub fn set_audio(&self, location: Location) {
        self.clock.set_audio(Place::Whole(Origin::Network(location), None));
    }

    pub fn set_video(&self, location: Location, sphere: Option<SphereFormat>) -> Result<()> {
        self.change_video(Place::Whole(Origin::Network(location), sphere))
    }

    // Only for a playback from `open_live`, as the next one.
    pub fn set_live_audio(&self, track: LiveTrack) {
        if let Some(live) = &self.clock.live {
            self.clock.set_audio(Place::Live(track, live.clone()));
        }
    }

    pub fn set_live_video(&self, track: LiveTrack) -> Result<()> {
        match &self.clock.live {
            Some(live) => self.change_video(Place::Live(track, live.clone())),
            None => Ok(()),
        }
    }

    // The sound goes on alone, and the last picture stays until the next `set_video` has another. A new quality that still
    // loads is given up.
    pub fn drop_video(&self) {
        let mut videos = self.videos.lock();
        if let Some(next) = videos.next.take() {
            next.close();
        }
        if let Some(current) = &videos.current {
            current.close();
            self.clock.drop_video();
        }
    }

    fn change_video(&self, place: Place) -> Result<()> {
        if self.clock.is_closed() {
            return Ok(());
        }
        let (clock, adapter, watch) = (self.clock.clone(), self.adapter.clone(), self.watch.clone());
        let next = VideoTrack::open(&self.runtime, self.client.clone(), place, clock, adapter, watch)?;
        let mut videos = self.videos.lock();
        videos.has_failed = false;
        // It may have been stopped in the meantime.
        let unused = if self.clock.is_closed() { Some(next) } else { videos.next.replace(next) };
        if let Some(unused) = unused {
            unused.close();
        }
        Ok(())
    }

    pub fn position(&self) -> f64 {
        self.clock.position()
    }

    pub fn status(&self) -> Status {
        let videos = self.videos.lock();
        let duration = self.clock.duration();
        let phase = if self.clock.has_ended() {
            Phase::Ended
        } else if !self.clock.control.is_wanted() {
            Phase::Paused
        } else if self.clock.control.is_ready() {
            Phase::Playing
        } else {
            Phase::Buffering
        };
        Status {
            phase,
            position: self.clock.position(),
            duration,
            buffered: videos.current.as_ref().map_or(duration, |current| current.buffered(duration)),
            error: self.clock.error(),
            live: self.live_status(),
        }
    }

    fn live_status(&self) -> Option<LiveStatus> {
        let moment = self.clock.live.as_ref()?.moment()?;
        let behind = (moment.edge - self.clock.position()).max(0.0);
        let is_going_live = self.clock.is_going_live();
        Some(LiveStatus {
            edge: moment.edge,
            behind,
            is_at_edge: !moment.is_over && (is_going_live || behind <= moment.latency + moment.segment),
            is_catching_up: self.clock.pace() > self.clock.wanted_speed(),
            can_seek: moment.can_seek,
            is_over: moment.is_over,
            seekable: moment.seekable,
        })
    }

    // Shows parts of the picture to all of these, and to nobody else. An empty list costs nothing.
    pub fn show_to(&self, viewers: Arc<[Viewer]>) {
        self.watch.set(viewers);
    }

    // False on a system that can't do it yet, or if the graphics card has refused.
    pub fn can_be_watched(&self) -> bool {
        CAN_WATCH && !self.watch.has_failed()
    }

    pub fn stats(&self) -> Stats {
        self.videos.lock().current.as_ref().map(|current| current.stats()).unwrap_or_default()
    }

    // Whether the picture goes all around the person.
    pub fn is_sphere(&self) -> bool {
        self.videos.lock().current.as_ref().is_some_and(|current| current.is_sphere())
    }

    // Moves on to the frame that is due, and says whether that changed the picture.
    pub fn poll(&self) -> bool {
        let position = self.clock.position();
        let mut videos = self.videos.lock();
        videos.wait.follow(self.clock.control.is_wanted() && !self.clock.control.is_ready(), position);
        videos.drop_failed();
        if let Some(next) = videos.next.take_if(|next| next.has_caught_up(position)) {
            if let Some(old) = &videos.current {
                old.close();
            }
            next.activate();
            videos.current = Some(next);
        }
        if videos.current.as_ref().is_some_and(|current| current.has_lost_picture()) {
            videos.reset(self.clock.restart_video());
        }
        videos.current.as_ref().is_some_and(|current| current.advance(position))
    }

    // For how long `poll` has nothing new. Zero if that can't be told.
    pub fn rest(&self) -> Duration {
        if !self.clock.control.is_wanted() || !self.clock.control.is_ready() {
            return Duration::ZERO;
        }
        let videos = self.videos.lock();
        let due = videos.current.as_ref().filter(|_| videos.next.is_none()).and_then(|current| current.next_due());
        drop(videos);
        let seconds = due.map_or(0.0, |due| (due - self.clock.position()) / self.clock.rate().max(0.01));
        // Too early costs nothing, but too late would show the picture a refresh late.
        Duration::try_from_secs_f64(seconds).unwrap_or_default().saturating_sub(EARLY).min(LONGEST_REST)
    }

    // A picture is still on its way: the first one after a seek, or a new quality.
    pub fn is_picture_pending(&self) -> bool {
        let videos = self.videos.lock();
        videos.current.as_ref().is_some_and(|current| current.is_picture_pending() || current.has_lost_picture())
            || videos.next.as_ref().is_some_and(|next| !next.has_failed())
    }

    // True once after `set_video` didn't work and the old quality stayed.
    pub fn take_failed_video(&self) -> bool {
        let mut videos = self.videos.lock();
        videos.drop_failed();
        take(&mut videos.has_failed)
    }

    // Ends sound and downloads now, even if something still holds the playback.
    pub fn stop(&self) {
        self.clock.close();
        let mut videos = self.videos.lock();
        let next = videos.next.take();
        videos.current.iter().chain(&next).for_each(|track| track.close());
        drop(videos);
        self.adapter.wake();
    }

    // Whether it would play at once, with picture and sound.
    pub fn is_ready(&self) -> bool {
        self.clock.control.is_ready()
    }

    // Begins to decode before anything draws it, on the graphics card that the window most likely has.
    pub fn prepare_unseen(&self) {
        self.adapter.guess();
    }

    // Lets a video that isn't on screen yet decode on the right graphics card.
    pub fn prepare_for(&self, adapter: i64) {
        self.adapter.report(adapter);
    }

    // For whoever shows it without a window of the app.
    pub fn shown(&self) -> Option<Arc<Texture>> {
        Some(self.videos.lock().current.as_ref()?.shown()?.texture)
    }

    pub fn frame(&self, adapter: i64) -> Option<Frame> {
        self.adapter.report(adapter);
        self.videos.lock().current.as_ref()?.shown()
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
    }
}
