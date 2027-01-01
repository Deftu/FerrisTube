use std::time::Duration;

pub const MEMORY: usize = 64 << 20;
pub const TABLE_ENTRIES: usize = 100_000;
// What one call can hand over. Without it, a list that repeats one long text fills the computer's memory.
pub const COPIED: usize = 4 << 20;

// All three are for a computer, and longer on a phone. Generous, because it's counted by the clock, and other programs can keep the processor busy.
pub const START: Duration = Duration::from_secs(5);
pub const CALL: Duration = Duration::from_secs(1);
// How long a video waits for an answer. The call itself can go on until `CALL`.
pub const HOOK: Duration = Duration::from_millis(100);
pub const TICK: Duration = Duration::from_millis(10);
// After each call it rests for this many times as long, so it never takes more than a fifth of one core.
pub const REST: u32 = 4;

pub const FAILURES: usize = 3;
pub const FAILURES_WITHIN: Duration = Duration::from_secs(10 * 60);
pub const FIRST_PAUSE: Duration = Duration::from_secs(1);

// Calls to FerrisTube: per second, and at once.
pub const CALLS: (f64, f64) = (2000.0, 5000.0);
pub const CARD_CHANGES: (f64, f64) = (10.0, 20.0);
pub const CONTROLS: (f64, f64) = (2.0, 5.0);
pub const REFRESHES: (f64, f64) = (0.2, 2.0);
pub const REQUESTS: (f64, f64) = (1.0, 10.0);
pub const WATCHES: (f64, f64) = (5.0, 10.0);

pub const REQUESTS_AT_ONCE: usize = 4;
pub const REQUEST_TIME: Duration = Duration::from_secs(15);
pub const REQUEST_BODY: usize = 256 << 10;
pub const ADDRESS: usize = 4096;
pub const HEADERS: usize = 20;
pub const ANSWER: usize = 4 << 20;
pub const REDIRECTS: usize = 5;

pub const CARDS: usize = 3;
pub const PARTS: usize = 20;
pub const ROWS: usize = 500;
pub const LABEL: usize = 200;
pub const TEXT: usize = 2000;
pub const PICTURE: usize = 512 << 10;
pub const PICTURE_SIDE: usize = 2048;
// Of all pictures in a card. Unpacked, each takes four bytes, however small the file is.
pub const PICTURE_PIXELS: usize = 4 << 20;
// In a corner of the picture, and for a spot.
pub const SMALL_PARTS: usize = 6;
pub const SMALL_ROWS: usize = 8;
pub const SMALL_TEXT: usize = 300;
pub const SPOTS: usize = 50;
// Of all spots together.
pub const WAYPOINTS: usize = 5000;
// A larger one would take the clicks that pause the video.
pub const SPOT_SHARE: f64 = 0.25;
pub const MARKERS: usize = 200;

pub const WATCHED_AREAS: usize = 16;
pub const CUT_OUT_SIDE: usize = 256;
// In seconds of the video.
pub const SHORTEST_PAUSE: f64 = 0.2;
pub const LONGEST_PAUSE: f64 = 60.0;
pub const LONGEST_AGAIN: f64 = 1.0;

pub const LOG_LINES: usize = 200;
pub const LOG_LINE: usize = 500;

pub const STORE_KEYS: usize = 1000;
pub const STORE_KEY: usize = 200;
pub const STORE: usize = 1 << 20;
pub const STORE_PAUSE: Duration = Duration::from_secs(5);

pub const PACKAGE: u64 = 16 << 20;
pub const PACKAGE_FILES: usize = 40;
pub const MANIFEST: usize = 64 << 10;
// Compiling can't be interrupted. The worst code of this size can take half a minute.
pub const CODE: usize = 4 << 20;
pub const ICON: usize = 256 << 10;
pub const ICON_SIDES: (u32, u32) = (64, 512);
pub const LICENSE: usize = 256 << 10;
pub const SITES: usize = 10;
// To the request for a video. The depth is below `playbackContext`.
pub const ADDITIONS: usize = 8;
pub const ADDED_DEPTH: usize = 4;
pub const ADDED_NAME: usize = 64;
pub const ADDED_TEXT: usize = 100;
pub const SETTINGS: usize = 50;
pub const CHOICES: usize = 50;
