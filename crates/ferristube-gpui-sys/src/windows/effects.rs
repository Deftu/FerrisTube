use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
use windows::core::BOOL;

// Windows' own switch: Settings, Accessibility, Visual effects, Animation effects.
pub fn are_animations_on() -> bool {
    let mut is_on = BOOL::from(true);
    // SAFETY: this parameter writes one BOOL, and `is_on` outlives the call.
    let result = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut is_on).cast()), Default::default())
    };
    result.is_err() || is_on.as_bool()
}
