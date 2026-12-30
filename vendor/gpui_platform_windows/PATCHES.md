# Patches to `gpui_platform_windows`

This is a copy of [gpui_platform_windows 0.3.0](https://crates.io/crates/gpui_platform_windows/0.3.0)
(Apache-2.0). The examples, tests and docs are left out. These are the changes:

- `src/platform.rs`, `src/vsync.rs`: upstream's thread that follows the display's refresh rate asks every
  window to paint at every refresh, also a hidden or idle one. Here it only asks windows that show and
  wait for a frame. While none does, it rests, and looks 4 times a second for what Windows doesn't tell:
  a cloaked window and a lost device. While a hidden window waits for a frame, it looks 20 times a second.
  The first frame after a rest comes at once instead of at the next refresh.
- `src/frame_demand.rs`, exported in `src/gpui_platform_windows.rs`: `FrameDemand`, whether a window waits for a frame, now or later, and
  `RefreshAlarm`, which ends the thread's rest.
- `src/window.rs`: `frame_waker`, `schedule_frame` and `schedule_frame_after` ask for a frame.
- `src/events.rs`, `src/direct_manipulation.rs`: a touchpad gesture asks for frames until it ends, because
  Direct Manipulation only moves on when it's updated.
- `src/events.rs`: the plus and minus keys of the number pad are `add` and `subtract`, as on Linux, so that they
  can have another use than the ones beside the letters.
