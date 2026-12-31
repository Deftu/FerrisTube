use std::cell::OnceCell;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_core_motion::{CMAttitudeReferenceFrame, CMDeviceMotion, CMMotionManager};
use objc2_foundation::{NSError, NSOperationQueue};

use crate::facing::tell;

// In seconds: about as often as the display shows another picture.
const EVERY: f64 = 0.01;

thread_local! {
    // An app should only have one. It measures nothing before it's asked to.
    static SENSORS: OnceCell<Sensors> = const { OnceCell::new() };
}

struct Sensors {
    manager: Retained<CMMotionManager>,
    queue: Retained<NSOperationQueue>,
}

fn with_sensors<R>(run: impl FnOnce(&Sensors) -> R) -> R {
    SENSORS.with(|sensors| {
        run(sensors.get_or_init(|| {
            let queue = NSOperationQueue::new();
            queue.setMaxConcurrentOperationCount(1);
            // SAFETY: it has no conditions.
            Sensors { manager: unsafe { CMMotionManager::new() }, queue }
        }))
    })
}

pub fn knows_facing() -> bool {
    // SAFETY: it has no conditions.
    with_sensors(|sensors| unsafe { sensors.manager.isDeviceMotionAvailable() })
}

pub fn feel(is_wanted: bool) {
    with_sensors(|Sensors { manager, queue }| {
        if !is_wanted {
            // SAFETY: it has no conditions.
            return unsafe { manager.stopDeviceMotionUpdates() };
        }
        let moved = RcBlock::new(|motion: *mut CMDeviceMotion, _: *mut NSError| {
            // SAFETY: the system passes a measurement that lives until the call is over, or nothing.
            let Some(motion) = (unsafe { motion.as_ref() }) else { return };
            // SAFETY: neither has any conditions.
            let turned = unsafe { motion.attitude().rotationMatrix() };
            // The matrix turns directions of the room into those of the phone. So its last row is where the screen
            // points to in the room, and the back points the other way.
            let (right, ahead, up) = (-turned.m31, -turned.m32, (-turned.m33).clamp(-1.0, 1.0));
            tell(right.atan2(ahead).to_degrees(), up.asin().to_degrees());
        });
        // Without the compass, as magnets and metal around the phone would turn the picture.
        let frame = CMAttitudeReferenceFrame::XArbitraryZVertical;
        // SAFETY: the block is valid, has the type that the system documents, and can run on any thread. The system
        // keeps a copy of it.
        unsafe {
            manager.setDeviceMotionUpdateInterval(EVERY);
            manager.startDeviceMotionUpdatesUsingReferenceFrame_toQueue_withHandler(
                frame,
                queue,
                RcBlock::as_ptr(&moved),
            );
        }
    });
}
