# `gpui_platform_android`

GPUI has no crate for Android yet. This one began as the draft
[zed-industries/gpui#581](https://github.com/zed-industries/gpui/pull/581) (Apache-2.0), commit
`bd5122df376387caa6017597e2e598a99d864fc1`. Its tests, scripts and example are left out.

## From the draft

- Only without their tests, and with longer lines: `backoff.rs`, `dispatcher.rs`, `log_chunks.rs`, `logging.rs`, `main_pass.rs`,
  `timer_queue.rs`, `touch.rs`.
- Changed: `surface.rs`, `window.rs`, `display.rs`, `native_window.rs` (was in `window.rs`), `platform.rs`, `jni_bridge.rs`,
  `GpuiActivity.java`, `GpuiView.java`, `android.rs`, `gpui_platform_android.rs`, `Cargo.toml`.

## Added

- The system's start screen stays until the first frame is there (`GpuiView.surfaceRedrawNeededAsync`), so nothing black shows
  between them. An app that gets no window to draw into calls `GpuiActivity.giveUpDrawing`. Until then, Android wouldn't
  show a dialog either.
- Frames only when GPUI asks for one, up to the display's fastest rate while something moves (`GpuiView.setFast`). One for the
  next picture of a video waits until that is due (`GpuiView.requestFrameAfter`).
- The keyboard with composition: `GpuiInputConnection.java`, `text_session.rs`, `text_edits.rs`, `input_settings.rs`. The text
  stays in the GPUI field, and the keyboard asks for it.
- The wheel, a trackpad and the pointer of a mouse (`GpuiView.onGenericMotionEvent`, `onHoverEvent`, `setPointer`). Its
  buttons come as touches, as Android sends them.
- The back gesture as GPUI's `BackGestureEvent`: `BackHandler.java`.
- Bars, cutouts, corners and the keyboard's height while it moves: `InsetsReporter.java`.
- What becomes of text in each size (`GpuiView.textSizes`), as Android lets large text grow less than small text.
- Dark and light, font size, display rate, keys, clipboard, links, full screen, lifecycle, low memory.
- Screen readers: `screen_reader.rs`, with AccessKit's adapter for Android. Its Java class is in the library (`embedded-dex`).
  Its events are dropped once the last reader is off (`GpuiActivity.Frame`), as Android throws at them.
- A window can open while the app isn't on the screen (`stand_in.rs`), the screen can be kept on, and other crates find the
  app through `ndk-context`.
- How many times as bright as white the display gets, and a wish for as much as HDR videos need: `HeadroomReporter.java`,
  `headroom.rs`. From Android 15 on, because an older `SurfaceView` can't ask for it. The window's color mode stays as it
  is: it's only about what the window draws itself, and all of ours is in the `SurfaceView`.
- Each touch has the time at which the finger was there, and after a late frame also the movements in between
  (`GpuiView.sendHistory`). Else a throw after a late frame would count as a stop.
- Areas at the edges that the back gesture leaves to the app: `keep_gestures`, `GpuiView.keepGestures`.
- A lost surface is made anew, as Android doesn't always say that it's gone (`window.rs`).
- `Logcat` is public, so that the app's own logger can pass records on to it.
- `log_privacy.rs`: logcat only gets the hosts of web addresses, and no paths of files. A bug report has all of logcat in it.
- `host.rs` calls the view, `app_file.rs` opens files in the APK, and `frame_times.rs` measures frames.

The Java files have to be compiled into the app. Its manifest needs `dev.deftu.gpui.GpuiActivity` with the meta-data
`dev.deftu.gpui.lib_name`, `configChanges` for everything that `onConfigurationChanged` handles, and
`android:enableOnBackInvokedCallback="true"`.
