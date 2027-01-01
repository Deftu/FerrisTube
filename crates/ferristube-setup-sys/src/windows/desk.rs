use std::slice::from_raw_parts_mut;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{
    GetLocaleInfoW, GetUserDefaultUILanguage, LOCALE_IREADINGLAYOUT, LOCALE_RETURN_NUMBER,
};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SW_HIDE, SW_SHOW, ShowWindowAsync, SystemParametersInfoW,
};
use windows::core::BOOL;

use crate::{Contrast, Desk};

// Windows' own slider ends here.
const LARGEST_TEXT: f64 = 2.25;
const RIGHT_TO_LEFT: u32 = 1;

pub fn desk() -> Desk {
    let settings = UISettings::new();
    let text_scale = settings.as_ref().ok().and_then(|settings| settings.TextScaleFactor().ok()).unwrap_or(1.0);
    // Light text means a dark theme.
    let text = settings.ok().and_then(|settings| settings.GetColorValue(UIColorType::Foreground).ok());
    Desk {
        text_scale: text_scale.clamp(1.0, LARGEST_TEXT) as f32,
        is_dark: text.is_some_and(|text| text.G > 127),
        has_motion: has_motion(),
        is_right_to_left: is_right_to_left(),
        contrast: has_contrast_theme().then(contrast),
    }
}

// Settings, Accessibility, Visual effects, Animation effects.
fn has_motion() -> bool {
    let mut is_on = BOOL::from(true);
    // SAFETY: this parameter writes one BOOL, and `is_on` outlives the call.
    let result = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut is_on).cast()), Default::default())
    };
    result.is_err() || is_on.as_bool()
}

fn is_right_to_left() -> bool {
    let mut layout = 0_u32;
    // SAFETY: with `LOCALE_RETURN_NUMBER`, the buffer is a u32, whose size is counted in UTF-16 units.
    let written = unsafe {
        let language = u32::from(GetUserDefaultUILanguage());
        let buffer = from_raw_parts_mut((&raw mut layout).cast::<u16>(), 2);
        GetLocaleInfoW(language, LOCALE_IREADINGLAYOUT | LOCALE_RETURN_NUMBER, Some(buffer))
    };
    written > 0 && layout == RIGHT_TO_LEFT
}

fn has_contrast_theme() -> bool {
    let mut theme = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: this parameter writes one HIGHCONTRASTW, which has its size in it and outlives the call.
    let result = unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, theme.cbSize, Some((&raw mut theme).cast()), Default::default())
    };
    result.is_ok() && theme.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn contrast() -> Contrast {
    Contrast {
        background: color(COLOR_WINDOW),
        text: color(COLOR_WINDOWTEXT),
        quiet_text: color(COLOR_GRAYTEXT),
        button: color(COLOR_BTNFACE),
        button_text: color(COLOR_BTNTEXT),
        chosen: color(COLOR_HIGHLIGHT),
        chosen_text: color(COLOR_HIGHLIGHTTEXT),
        link: color(COLOR_HOTLIGHT),
    }
}

// Windows has them as 0xBBGGRR.
fn color(index: SYS_COLOR_INDEX) -> u32 {
    // SAFETY: takes a number and gives one back.
    let [red, green, blue, _] = unsafe { GetSysColor(index) }.to_le_bytes();
    u32::from_be_bytes([0, red, green, blue])
}

// Doesn't wait for the window, which may be in the middle of something.
pub fn set_window_shown(window: &impl HasWindowHandle, is_shown: bool) {
    let Ok(handle) = window.window_handle() else { return };
    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
        let window = HWND(handle.hwnd.get() as *mut _);
        // SAFETY: the handle is borrowed from a living window.
        let _ = unsafe { ShowWindowAsync(window, if is_shown { SW_SHOW } else { SW_HIDE }) };
    }
}
