use objc2_app_kit::NSWorkspace;

// The system's own switch: System Settings, Accessibility, Display, Reduce motion.
pub fn are_animations_on() -> bool {
    !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
