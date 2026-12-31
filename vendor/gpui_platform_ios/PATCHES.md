# Patches to `gpui_platform_ios`

A copy of [gpui_platform_ios 0.3.0](https://crates.io/crates/gpui_platform_ios/0.3.0) (Apache-2.0). Its tests and its
example are left out. It draws with `gpui_platform_apple` from this folder.

- `src/ios/application.rs`: frames only when GPUI asks for one, up to 120 times a second. Upstream asks for one at every
  refresh, and iPhones give no more than 60 then. The app's `Info.plist` needs `CADisableMinimumFrameDurationOnPhone`.
  `later` runs what makes UIKit call back at once after the app is done with its own call.
  Files that other apps hand over can be read while `on_open_urls` runs.
- `src/ios/window.rs`:
  - Each touch has the time at which the finger was there, and the movements between two frames come too. Every touch has
    a number of its own, as UIKit uses its objects again.
  - `schedule_frame_after`, for the next picture of a video, and `frame_waker`.
  - Full screen hides the status bar and the line at the bottom. The status bar's color follows the app's appearance,
    in place of `set_status_bar_style`. The insets count that bar in, also when UIKit forgets it after a turn.
  - What the display can show above white goes to the renderer before each frame, for HDR videos.
  - While the phone turns, a picture with the new size is there in the same moment.
  - `keep_gestures`: an area where the way back can't start. At the lower edge, switching to another app takes a second
    swipe.
- `src/ios/keyboard.rs`: the keyboard's height while it moves. Upstream only says where it ends.
- `src/ios/text_input.rs`: the keyboard's key for search, done and so on presses Enter in a field that gave it one of these
  actions. Upstream puts a line break into the text. The first keyboard waits until its page has opened,
  as loading it stops everything for a moment.
- `src/ios/orientation.rs`: `hold_orientation` turns the app until the person holds the phone that way. Before iOS 16 in
  the way that worked there.
- `src/ios/screen_reader.rs`: VoiceOver, with AccessKit's adapter for iOS.
- `src/ios/text_sizes.rs`: what becomes of text in each size, from Dynamic Type. Up to twice as large.
- `src/ios/platform.rs`: `set_window_appearance`, the appearance and the sizes of text before there is a window,
  `prevent_idle_sleep` and `active_window`.
- `src/ios/events.rs`: without `touch_id`.
- `src/ios.rs`, `src/gpui_platform_ios.rs`: declare and export the new parts.
- `Cargo.toml`: written anew, with AccessKit and more parts of UIKit.
