# Patches to `gpui_platform_linux`

A copy of [gpui_platform_linux 0.3.0](https://crates.io/crates/gpui_platform_linux/0.3.0) (Apache-2.0) with what FerrisTube
needs from a window and GPUI has no function for.

- `src/linux/wayland/frame.rs`: the shadow around a window that the desktop draws no frame for, as on GNOME. It's made of
  eight surfaces below the window's own. The part next to the window takes the mouse and resizes it. A side that touches
  the edge of the screen has neither.
- `src/linux/wayland/window.rs`: places the frame, and tells the renderer to round the window's corners. `set_hidden` takes
  a window off the screen by taking its buffer away, and tells the desktop everything again when it comes back.
- `src/linux/wayland/window.rs`: the blurred region has the frame's round corners, also with KDE's old protocol, which had no
  region at all. In full screen, an opaque window keeps a surface that could be seen through, because another one needs new
  pipelines. Its opaque region says that nothing shows through.
- `src/linux/wayland/window.rs`, `src/linux/x11/window.rs`: `can_show_backdrop`. X11 needs a compositor for it.
- `src/linux/wayland/frame.rs`: no shadow below the window itself, where it would show through.
- `src/linux/wayland/client.rs`: binds `wl_subcompositor`, and gives the mouse to the frame.
- `src/linux/window_control.rs`: `set_window_hidden`, `is_window_hidden`, `close_window`, `button_layout` and `title_click`,
  for the program.
- `src/linux/xdg_desktop_portal.rs`: reads what clicks on a title bar do. A new order of the buttons lays the window out again.
- `src/linux/platform.rs`: if the desktop can't show windows, because a part of Wayland is missing for example, the program says
  so and ends instead of panicking.
- `src/gpui_platform_linux.rs`, `src/linux.rs`, `src/linux/wayland.rs`: declare and export the new modules.

The test entries in `Cargo.toml` are as upstream left them.
