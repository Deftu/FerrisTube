use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

#[cfg(target_os = "android")]
use ferristube_android_sys::Argument::Bool;
#[cfg(target_os = "android")]
use ferristube_android_sys::{Topic, call_static, call_static_bool, listen};
use futures::Stream;
use futures::task::AtomicWaker;

#[cfg(target_os = "ios")]
use crate::ios::feel;
#[cfg(target_os = "ios")]
pub use crate::ios::knows_facing;

// No direction is written like this.
const NOTHING: u64 = 1 << 63;
const PARTS_OF_A_DEGREE: f64 = 1e6;

// It comes up to a hundred times a second, so only the newest one is kept, and nothing is allocated for it.
static NEWEST: AtomicU64 = AtomicU64::new(NOTHING);
static READER: AtomicWaker = AtomicWaker::new();

// Where the back of the phone points to, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    // To the right of where it pointed at some time before. Means nothing while the phone points straight up or down.
    pub yaw: f32,
    // Up from the horizon.
    pub pitch: f32,
}

impl Facing {
    // Both as whole numbers, the first one in the upper half.
    fn read(packed: u64) -> Self {
        let degrees = |half: u64| (f64::from(half as u32 as i32) / PARTS_OF_A_DEGREE) as f32;
        Self { yaw: degrees(packed >> 32), pitch: degrees(packed) }
    }
}

// The phone's sensors run as long as this is kept. There's never more than one.
pub struct Facings(());

impl Facings {
    pub fn watch() -> Self {
        NEWEST.store(NOTHING, Ordering::Relaxed);
        feel(true);
        Self(())
    }
}

impl Drop for Facings {
    fn drop(&mut self) {
        feel(false);
    }
}

impl Stream for Facings {
    type Item = Facing;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Facing>> {
        READER.register(cx.waker());
        match NEWEST.swap(NOTHING, Ordering::Relaxed) {
            NOTHING => Poll::Pending,
            packed => Poll::Ready(Some(Facing::read(packed))),
        }
    }
}

#[cfg(target_os = "ios")]
pub(crate) fn tell(yaw: f64, pitch: f64) {
    let part = |degrees: f64| u64::from(((degrees * PARTS_OF_A_DEGREE).round() as i32).cast_unsigned());
    NEWEST.store(part(yaw) << 32 | part(pitch), Ordering::Relaxed);
    READER.wake();
}

// Whether the phone can say it at all.
#[cfg(target_os = "android")]
pub fn knows_facing() -> bool {
    call_static_bool("Facing", "isKnown", &[]).unwrap_or_else(|error| {
        log::warn!("the phone's sensors: {error:#}");
        false
    })
}

#[cfg(target_os = "android")]
fn feel(is_wanted: bool) {
    if is_wanted {
        listen(Topic::Facing, |event| {
            NEWEST.store(event.number.cast_unsigned(), Ordering::Relaxed);
            READER.wake();
        });
    }
    if let Err(error) = call_static("Facing", "watch", &[Bool(is_wanted)]) {
        log::warn!("the phone's sensors: {error:#}");
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn knows_facing() -> bool {
    false
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn feel(_: bool) {}
