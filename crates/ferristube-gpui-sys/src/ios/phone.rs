use objc2::MainThreadMarker;
use objc2_ui_kit::{UIAccessibilityIsReduceMotionEnabled, UIDevice, UIDeviceBatteryState};

// iOS only says it on the main thread.
pub fn is_on_battery() -> bool {
    let Some(main) = MainThreadMarker::new() else { return true };
    let device = UIDevice::currentDevice(main);
    device.setBatteryMonitoringEnabled(true);
    !matches!(device.batteryState(), UIDeviceBatteryState::Charging | UIDeviceBatteryState::Full)
}

// Settings, Accessibility, Motion, Reduce Motion.
pub fn are_animations_on() -> bool {
    !UIAccessibilityIsReduceMotionEnabled()
}
