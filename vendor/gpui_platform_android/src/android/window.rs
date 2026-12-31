// Changed for FerrisTube. See PATCHES.md.
use super::{
    backoff::Backoff,
    display::AndroidDisplay,
    environment, frame_times, headroom,
    host::Host,
    keys,
    native_window::NativeWindow,
    platform,
    screen_reader::ScreenReader,
    stand_in::StandIn,
    surface::{Attach, SurfaceState},
    text_session::TextSession,
    touch::{Phase, Position, TouchIds},
};
use futures::channel::oneshot;
use gpui::{
    A11yCallbacks, AnyWindowHandle, BackGestureEvent, BackGesturePhase, Bounds, Capslock, DevicePixels,
    DispatchEventResult, KeyDownEvent, KeyUpEvent, Modifiers, MouseExitEvent, MouseMoveEvent, Pixels, PlatformAtlas,
    PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow, Point, PromptButton, PromptLevel,
    RequestFrameOptions, Scene, ScrollDelta, ScrollEvent, Size, TextInputConfiguration, TextInputStateChange,
    TouchEvent, TouchId, TouchPhase, WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowInsets, WindowVisibility, point, px,
};
use gpui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig, display_headroom, wgpu};
use raw_window_handle as rwh;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Callbacks {
    request_frame: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    input: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    active_status_change: Option<Box<dyn FnMut(bool)>>,
    visibility_change: Option<Box<dyn FnMut(WindowVisibility)>>,
    resize: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    appearance_changed: Option<Box<dyn FnMut()>>,
    insets_changed: Option<Box<dyn FnMut(WindowInsets)>>,
    display_changed: Option<Box<dyn FnMut()>>,
}

pub(crate) struct WindowInner {
    _handle: AnyWindowHandle,
    display: Rc<AndroidDisplay>,
    gpu_context: GpuContext,
    native: RefCell<NativeWindow>,
    /// The size of the surface last attached, read when Android reported it.
    /// Kept rather than queried, because a destroyed surface reports a negative
    /// error code as its size.
    size: Cell<Size<DevicePixels>>,
    renderer: RefCell<WgpuRenderer>,
    scale_factor: Cell<f32>,
    visibility: Cell<WindowVisibility>,
    surface: RefCell<SurfaceState>,
    /// GPU state was rebuilt (device loss) or cleared; the next frame must repaint everything.
    force_render: Cell<bool>,
    /// The next frame has to be shown, even if it has nothing new.
    needs_present: Cell<bool>,
    recovery: RefCell<Backoff>,
    /// Spaces out attempts to attach a surface after attaching it failed.
    attach_retry: RefCell<Backoff>,
    pub(crate) text: TextSession,
    pub(crate) screen_reader: ScreenReader,
    callbacks: RefCell<Callbacks>,
    touches: RefCell<TouchIds>,
    modifiers: Cell<Modifiers>,
    insets: RefCell<WindowInsets>,
    /// Where a back gesture that an element took started, while it runs.
    back_start: Cell<Option<Point<Pixels>>>,
    is_back_enabled: Cell<bool>,
    is_fullscreen: Cell<bool>,
    is_active: Cell<bool>,
    /// Whether the current frame has shown something.
    has_drawn: Cell<bool>,
}

pub(crate) struct AndroidWindow(pub(crate) Rc<WindowInner>);

/// The first surface's configuration. Mailbox keeps `get_current_texture` from
/// blocking across lifecycle changes; `WgpuRenderer::new` falls back to Fifo where
/// the device lacks it.
fn surface_config(size: Size<DevicePixels>) -> WgpuSurfaceConfig {
    WgpuSurfaceConfig { size, transparent: false, preferred_present_mode: Some(wgpu::PresentMode::Mailbox) }
}

/// A later surface's configuration. `replace_surface` applies a preferred present
/// mode without checking the device supports it, so none is given and the renderer
/// keeps the mode `WgpuRenderer::new` negotiated for the first surface.
fn replacement_surface_config(size: Size<DevicePixels>) -> WgpuSurfaceConfig {
    WgpuSurfaceConfig { preferred_present_mode: None, ..surface_config(size) }
}

impl AndroidWindow {
    pub(crate) fn new(
        handle: AnyWindowHandle,
        native: NativeWindow,
        size: Size<DevicePixels>,
        scale_factor: f32,
        display: Rc<AndroidDisplay>,
        gpu_context: GpuContext,
        insets: WindowInsets,
    ) -> anyhow::Result<Self> {
        let renderer = WgpuRenderer::new(gpu_context.clone(), &native, surface_config(size), None)?;
        headroom::tell(&renderer);
        Ok(Self(Rc::new(WindowInner {
            _handle: handle,
            display,
            gpu_context,
            size: Cell::new(size),
            native: RefCell::new(native),
            renderer: RefCell::new(renderer),
            scale_factor: Cell::new(scale_factor),
            visibility: Cell::new(WindowVisibility::Visible),
            surface: RefCell::new(SurfaceState::default()),
            force_render: Cell::new(false),
            needs_present: Cell::new(false),
            recovery: RefCell::new(Backoff::default()),
            attach_retry: RefCell::new(Backoff::default()),
            text: TextSession::default(),
            screen_reader: ScreenReader::default(),
            callbacks: RefCell::new(Callbacks::default()),
            touches: RefCell::new(TouchIds::default()),
            modifiers: Cell::new(Modifiers::default()),
            insets: RefCell::new(insets),
            back_start: Cell::new(None),
            is_back_enabled: Cell::new(false),
            is_fullscreen: Cell::new(false),
            is_active: Cell::new(true),
            has_drawn: Cell::new(false),
        })))
    }

    /// For an app that has already gone from the screen. The window shows once there is a surface again.
    pub(crate) fn hidden(
        handle: AnyWindowHandle,
        size: Size<DevicePixels>,
        scale_factor: f32,
        display: Rc<AndroidDisplay>,
        gpu_context: GpuContext,
        insets: WindowInsets,
    ) -> anyhow::Result<Self> {
        let stand_in = StandIn::new()?;
        let window = Self::new(handle, stand_in.window()?, size, scale_factor, display, gpu_context, insets)?;
        window.0.renderer.borrow_mut().unconfigure_surface();
        window.0.surface.borrow_mut().lost();
        window.0.visibility.set(WindowVisibility::Hidden);
        window.0.is_active.set(false);
        Ok(window)
    }
}

/// A key event of Android.
pub(crate) struct KeyInput {
    pub(crate) is_down: bool,
    pub(crate) code: i32,
    pub(crate) meta_state: i32,
    pub(crate) character: i32,
    pub(crate) plain_character: i32,
    pub(crate) is_repeat: bool,
}

fn back_event(phase: BackGesturePhase, start_position: Point<Pixels>, progress: f32) -> PlatformInput {
    PlatformInput::BackGesture(BackGestureEvent { phase, start_position, progress })
}

fn host() -> Option<Host> {
    platform::with_current(|state| state.host()).flatten()
}

/// Of text, for a notch of the wheel. GPUI takes three of them for the usual distance.
const LINES: f32 = 3.;

/// Takes a callback out of its slot, calls it, and puts it back unless it was replaced,
/// so a callback that re-enters the window does not hit a borrowed `RefCell`.
macro_rules! with_callback {
    ($inner:expr, $field:ident, |$callback:ident| $body:expr) => {{
        let taken = $inner.callbacks.borrow_mut().$field.take();
        taken.map(|mut $callback| {
            let result = $body;
            let mut callbacks = $inner.callbacks.borrow_mut();
            if callbacks.$field.is_none() {
                callbacks.$field = Some($callback);
            }
            result
        })
    }};
}

impl WindowInner {
    fn logical_size(&self) -> Size<Pixels> {
        let size = self.size.get();
        let scale = self.scale_factor.get();
        Size { width: px(size.width.0 as f32 / scale), height: px(size.height.0 as f32 / scale) }
    }

    /// The host view has a (possibly new) surface of the given size.
    pub(crate) fn surface_changed(&self, native: NativeWindow, size: Size<DevicePixels>, scale_factor: f32) {
        self.scale_factor.set(scale_factor);
        self.size.set(size);
        let same_window = self.native.borrow().ptr() == native.ptr();
        let attach = self.surface.borrow().attach(same_window);
        if attach == Attach::Resize {
            self.renderer.borrow_mut().update_drawable_size(size);
        } else {
            *self.native.borrow_mut() = native;
            *self.attach_retry.borrow_mut() = Backoff::default();
            self.attach_surface(Instant::now());
        }
        let logical = self.logical_size();
        with_callback!(self, resize, |callback| callback(logical, scale_factor));
        let visibility =
            if self.surface.borrow().is_live() { WindowVisibility::Visible } else { WindowVisibility::Hidden };
        self.set_visibility(visibility);
    }

    /// Attaches `self.native` to the renderer as a new surface, recording the outcome.
    fn attach_surface(&self, now: Instant) {
        let native = self.native.borrow().clone();
        let size = self.size.get();
        let replaced = if self.renderer.borrow().device_lost() {
            // A failed recovery released the renderer and the shared context, so
            // `replace_surface` cannot work: recover onto the new surface instead.
            let mut renderer = self.renderer.borrow_mut();
            renderer.recover(&native).map(|()| {
                renderer.update_drawable_size(size);
                self.recovery.borrow_mut().succeeded();
                self.force_render.set(true);
            })
        } else {
            let instance = self.gpu_context.borrow().as_ref().map(|context| context.instance.clone());
            instance.ok_or_else(|| anyhow::anyhow!("no wgpu context")).and_then(|instance| {
                self.renderer.borrow_mut().replace_surface(&native, replacement_surface_config(size), &instance)
            })
        };
        let mut retry = self.attach_retry.borrow_mut();
        match &replaced {
            Ok(()) => retry.succeeded(),
            Err(error) => {
                // The renderer may still hold the previous view's surface, which
                // Android is about to destroy: stop drawing into it.
                self.renderer.borrow_mut().unconfigure_surface();
                retry.failed(now);
                log::error!("could not attach the Android surface, will retry: {error:#}");
            }
        }
        self.surface.borrow_mut().replaced(replaced.is_ok());
    }

    /// The display gets brighter or darker above white, or another one shows the window.
    pub(crate) fn headroom_changed(&self) {
        let could_show = display_headroom().is_some();
        if !headroom::tell(&self.renderer.borrow()) {
            return;
        }
        if self.is_showing_hdr() {
            self.needs_present.set(true);
            self.request_refresh();
        }
        if could_show != display_headroom().is_some() {
            self.display_changed();
        }
    }

    pub(crate) fn is_showing_hdr(&self) -> bool {
        self.renderer.borrow().is_showing_hdr()
    }

    /// Asks Android for a frame at the next refresh. Without that there is none.
    pub(crate) fn request_refresh(&self) {
        if self.surface.borrow().has_surface()
            && let Some(host) = host()
        {
            host.request_frame();
        }
    }

    /// Asks for a frame once `wait` is over. False if that's no different from the next refresh.
    fn request_refresh_after(&self, wait: Duration) -> bool {
        let millis = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
        if millis == 0 || !self.surface.borrow().has_surface() {
            return false;
        }
        let Some(host) = host() else { return false };
        host.request_frame_after(millis);
        true
    }

    /// A new view has no idea of what the last one was told.
    pub(crate) fn view_changed(&self, host: &Host) {
        self.screen_reader.attach(Some(host));
        host.set_back_enabled(self.is_back_enabled.get());
        host.set_awake(platform::is_awake());
        self.update_bars(host);
    }

    fn update_bars(&self, host: &Host) {
        let is_light = platform::appearance() == WindowAppearance::Light;
        host.set_bars(self.is_fullscreen.get(), is_light);
    }

    /// Retries a failed attach on the frame path, so the window recovers without
    /// waiting for Android's next surface change.
    fn retry_attach(&self) {
        let now = Instant::now();
        if !self.surface.borrow().needs_retry() || !self.attach_retry.borrow().ready(now) {
            return;
        }
        self.attach_surface(now);
        if self.surface.borrow().is_live() {
            self.force_render.set(true);
            self.set_visibility(WindowVisibility::Visible);
        }
    }

    /// The host view's surface is gone (backgrounded or rotating).
    pub(crate) fn surface_destroyed(&self) {
        self.renderer.borrow_mut().unconfigure_surface();
        self.surface.borrow_mut().lost();
        self.set_visibility(WindowVisibility::Hidden);
    }

    fn set_visibility(&self, visibility: WindowVisibility) {
        if self.visibility.replace(visibility) != visibility {
            with_callback!(self, visibility_change, |callback| callback(visibility));
        }
    }

    pub(crate) fn set_active(&self, is_active: bool) {
        if self.is_active.replace(is_active) != is_active {
            with_callback!(self, active_status_change, |callback| callback(is_active));
        }
    }

    /// The display is about to refresh. Returns whether something was drawn.
    pub(crate) fn frame(&self, vsync_nanos: i64) -> bool {
        self.retry_attach();
        let started = Instant::now();
        self.has_drawn.set(false);
        self.render(self.needs_present.take());
        if self.has_drawn.get() {
            let refresh_rate = environment::current().refresh_rate;
            frame_times::record(vsync_nanos, started.elapsed(), refresh_rate);
        }
        if self.force_render.get() || self.needs_present.get() || self.surface.borrow().needs_retry() {
            self.request_refresh();
        }
        self.has_drawn.get()
    }

    /// Android waits for a frame before it shows the window with its new surface or size. Returns whether there is one.
    pub(crate) fn draw_now(&self) -> bool {
        self.force_render.set(true);
        self.has_drawn.set(false);
        self.render(true);
        if self.force_render.get() || self.needs_present.get() {
            self.request_refresh();
        }
        self.has_drawn.get()
    }

    fn render(&self, require_presentation: bool) {
        if self.visibility.get() != WindowVisibility::Visible {
            return;
        }
        let options = RequestFrameOptions {
            force_render: self.force_render.replace(false),
            require_presentation,
            ..RequestFrameOptions::default()
        };
        with_callback!(self, request_frame, |callback| callback(options));
    }

    pub(crate) fn appearance_changed(&self) {
        if let Some(host) = host() {
            self.update_bars(&host);
        }
        with_callback!(self, appearance_changed, |callback| callback());
    }

    pub(crate) fn display_changed(&self) {
        with_callback!(self, display_changed, |callback| callback());
    }

    pub(crate) fn set_insets(&self, insets: WindowInsets) {
        if *self.insets.borrow() != insets {
            self.insets.replace(insets.clone());
            with_callback!(self, insets_changed, |callback| callback(insets));
        }
    }

    fn send(&self, input: PlatformInput) -> Option<DispatchEventResult> {
        with_callback!(self, input, |callback| callback(input))
    }

    /// Offers a back gesture to the window, and says whether an element took it. The back button has no position.
    pub(crate) fn back_started(&self, x: f32, y: f32) -> bool {
        let size = self.logical_size();
        let scale = self.scale_factor.get();
        let place = |position: f32, length: Pixels| {
            if position.is_finite() { px(position / scale).clamp(px(0.), length - px(1.)) } else { length / 2. }
        };
        let start_position = point(place(x, size.width), place(y, size.height));
        let is_taken = self
            .send(back_event(BackGesturePhase::Started, start_position, 0.))
            .is_some_and(|result| result.default_prevented);
        self.back_start.set(is_taken.then_some(start_position));
        is_taken
    }

    pub(crate) fn back_progressed(&self, progress: f32) {
        if let Some(start) = self.back_start.get() {
            self.send(back_event(BackGesturePhase::Progressed, start, progress));
        }
    }

    pub(crate) fn back_ended(&self, is_committed: bool) {
        if let Some(start) = self.back_start.take() {
            self.send(if is_committed {
                back_event(BackGesturePhase::Committed, start, 1.)
            } else {
                back_event(BackGesturePhase::Cancelled, start, 0.)
            });
        }
    }

    /// A key of a keyboard, and whether the window used it.
    pub(crate) fn key(&self, key: KeyInput) -> bool {
        let Some(keystroke) = keys::keystroke(key.code, key.meta_state, key.character, key.plain_character) else {
            return false;
        };
        self.modifiers.set(keystroke.modifiers);
        if !key.is_down {
            let result = self.send(PlatformInput::KeyUp(KeyUpEvent { keystroke }));
            return result.is_some_and(|result| !result.propagate);
        }
        let typed = keystroke.key_char.clone().filter(|_| keystroke.modifiers.is_subset_of(&Modifiers::shift()));
        let event =
            PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: key.is_repeat, prefer_character_input: false });
        let result =
            if keys::is_deleting(key.code) { self.text.while_editing(|| self.send(event)) } else { self.send(event) };
        if result.is_some_and(|result| !result.propagate) {
            return true;
        }
        typed.is_some_and(|text| self.text.with_field(|field| field.replace_text_in_range(None, &text)).is_some())
    }

    /// One pointer of an Android `MotionEvent`, in physical pixels.
    /// `time` is when the finger was there.
    pub(crate) fn touch(&self, phase: Phase, pointer_id: i32, position: Position, time: Instant) {
        let resolved = self.touches.borrow_mut().resolve(phase, pointer_id, position);
        let Some(resolved) = resolved else {
            return;
        };
        if let Some((displaced, last_position)) = resolved.displaced {
            self.send_touch(displaced, TouchPhase::Cancelled, last_position, time);
        }
        let phase = match phase {
            Phase::Started => TouchPhase::Started,
            Phase::Moved => TouchPhase::Moved,
            Phase::Ended => TouchPhase::Ended,
            Phase::Cancelled => TouchPhase::Cancelled,
        };
        self.send_touch(resolved.id, phase, position, time);
    }

    /// `notches` go to the right and up. A trackpad sends parts of them.
    pub(crate) fn scroll(&self, position: Position, (right, up): (f32, f32), notch: f32) {
        let is_wheel = right.fract() == 0. && up.fract() == 0.;
        let delta = if is_wheel {
            ScrollDelta::Lines(point(-right * LINES, up * LINES))
        } else {
            let notch = notch / self.scale_factor.get();
            ScrollDelta::Pixels(point(px(-right * notch), px(up * notch)))
        };
        let modifiers = self.modifiers.get();
        let position = self.place(position);
        self.send(PlatformInput::Scroll(ScrollEvent { position, delta, modifiers, ..ScrollEvent::default() }));
    }

    pub(crate) fn hover(&self, is_inside: bool, position: Position) {
        let (position, modifiers) = (self.place(position), self.modifiers.get());
        self.send(if is_inside {
            PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers })
        } else {
            PlatformInput::MouseExited(MouseExitEvent { position, pressed_button: None, modifiers })
        });
    }

    fn place(&self, (x, y): Position) -> Point<Pixels> {
        let scale = self.scale_factor.get();
        point(px(x / scale), px(y / scale))
    }

    /// Cancels every touch in progress: another view now drives the window, so
    /// the old view's UP or CANCEL will not reach it.
    pub(crate) fn cancel_touches(&self) {
        let touches = self.touches.borrow_mut().cancel_all();
        for (id, last_position) in touches {
            self.send_touch(id, TouchPhase::Cancelled, last_position, Instant::now());
        }
    }

    fn send_touch(&self, id: u64, phase: TouchPhase, (x, y): Position, time: Instant) {
        let scale = self.scale_factor.get();
        let event = TouchEvent {
            id: TouchId(id),
            phase,
            position: Point::new(px(x / scale), px(y / scale)),
            time: Some(time),
            ..TouchEvent::default()
        };
        self.send(PlatformInput::Touch(event));
    }
}

impl rwh::HasWindowHandle for AndroidWindow {
    /// Android can destroy or replace the window's surface at any time. While it is
    /// gone this returns `HandleError::Unavailable`, as raw-window-handle specifies
    /// for Android, and a handle must not be kept across a surface change: get a new
    /// one after each.
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        if !self.0.surface.borrow().is_live() {
            return Err(rwh::HandleError::Unavailable);
        }
        let raw = self.0.native.borrow().raw_handle();
        // SAFETY: the surface is live, and the window holds its ANativeWindow until
        // Android replaces it.
        Ok(unsafe { rwh::WindowHandle::borrow_raw(raw) })
    }
}

impl rwh::HasDisplayHandle for AndroidWindow {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::android())
    }
}

impl PlatformWindow for AndroidWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds { origin: Point::default(), size: self.0.logical_size() }
    }

    fn is_maximized(&self) -> bool {
        true
    }

    fn window_bounds(&self) -> WindowBounds {
        if self.is_fullscreen() {
            WindowBounds::Fullscreen(self.bounds())
        } else {
            WindowBounds::Maximized(self.bounds())
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        self.0.logical_size()
    }

    fn resize(&mut self, _size: Size<Pixels>) {}

    fn scale_factor(&self) -> f32 {
        self.0.scale_factor.get()
    }

    fn appearance(&self) -> WindowAppearance {
        platform::appearance()
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.0.display.clone())
    }

    fn mouse_position(&self) -> Point<Pixels> {
        Point::default()
    }

    fn modifiers(&self) -> Modifiers {
        self.0.modifiers.get()
    }

    fn capslock(&self) -> Capslock {
        Capslock::default()
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.0.text.set_handler(input_handler, host().as_ref());
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.text.take_handler()
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        self.0.text.set_configuration(configuration, host().as_ref());
    }

    fn text_input_state_changed(&self, change: TextInputStateChange) {
        self.0.text.state_changed(change, host().as_ref());
    }

    fn show_soft_keyboard(&self) {
        if let Some(host) = host() {
            host.show_keyboard();
        }
    }

    fn hide_soft_keyboard(&self) {
        if let Some(host) = host() {
            host.hide_keyboard();
        }
    }

    fn insets(&self) -> WindowInsets {
        self.0.insets.borrow().clone()
    }

    fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>) {
        self.0.callbacks.borrow_mut().insets_changed = Some(callback);
    }

    fn set_back_enabled(&self, is_enabled: bool) {
        if self.0.is_back_enabled.replace(is_enabled) != is_enabled
            && let Some(host) = host()
        {
            host.set_back_enabled(is_enabled);
        }
    }

    fn a11y_init(&self, callbacks: A11yCallbacks) {
        self.0.screen_reader.set_callbacks(callbacks, host().as_ref());
    }

    fn a11y_tree_update(&self, update: accesskit::TreeUpdate) {
        self.0.screen_reader.update(update);
    }

    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        // The window's own callbacks hold the waker.
        let window = Rc::downgrade(&self.0);
        Some(Rc::new(move || {
            if let Some(window) = window.upgrade() {
                window.request_refresh();
            }
        }))
    }

    fn schedule_frame(&self) {
        self.0.request_refresh();
    }

    fn schedule_frame_after(&self, wait: Duration) -> bool {
        self.0.request_refresh_after(wait)
    }

    fn prompt(
        &self,
        _level: PromptLevel,
        _msg: &str,
        _detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>> {
        None
    }

    fn activate(&self) {}

    fn is_active(&self) -> bool {
        self.0.is_active.get()
    }

    fn visibility(&self) -> WindowVisibility {
        self.0.visibility.get()
    }

    fn is_hovered(&self) -> bool {
        false
    }

    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }

    fn set_title(&mut self, _title: &str) {}

    fn set_background_appearance(&self, _background_appearance: WindowBackgroundAppearance) {}

    fn minimize(&self) {}

    fn zoom(&self) {}

    fn toggle_fullscreen(&self) {
        self.0.is_fullscreen.set(!self.0.is_fullscreen.get());
        if let Some(host) = host() {
            self.0.update_bars(&host);
        }
    }

    fn is_fullscreen(&self) -> bool {
        self.0.is_fullscreen.get()
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.callbacks.borrow_mut().request_frame = Some(callback);
        self.0.request_refresh();
    }

    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.callbacks.borrow_mut().input = Some(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.callbacks.borrow_mut().active_status_change = Some(callback);
    }

    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.0.callbacks.borrow_mut().visibility_change = Some(callback);
    }

    fn on_hover_status_change(&self, _callback: Box<dyn FnMut(bool)>) {}

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.callbacks.borrow_mut().resize = Some(callback);
    }

    fn on_moved(&self, _callback: Box<dyn FnMut()>) {}

    fn on_display_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().display_changed = Some(callback);
    }

    fn on_should_close(&self, _callback: Box<dyn FnMut() -> bool>) {}

    fn on_hit_test_window_control(&self, _callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {}

    /// The window lives as long as the process, so it never closes.
    fn on_close(&self, _callback: Box<dyn FnOnce()>) {}

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().appearance_changed = Some(callback);
    }

    fn draw(&self, scene: &Scene) {
        let mut renderer = self.0.renderer.borrow_mut();
        // Android loses the GPU device more often than desktops (GLES context loss, a
        // driver reset in the background). Rebuild it, as the Wayland backend does,
        // and repaint everything on the next frame. Failed attempts are spaced out,
        // since each one can block the main thread.
        if renderer.device_lost() {
            let now = Instant::now();
            let mut backoff = self.0.recovery.borrow_mut();
            if backoff.ready(now) {
                let native = self.0.native.borrow().clone();
                match renderer.recover(&native) {
                    Ok(()) => backoff.succeeded(),
                    Err(error) => {
                        backoff.failed(now);
                        log::warn!("GPU recovery failed, will retry: {error:#}");
                    }
                }
            }
            self.0.force_render.set(true);
            return;
        }
        let is_shown = renderer.draw(scene);
        if renderer.take_lost_surface() {
            log::warn!("the surface was lost, making a new one");
            renderer.unconfigure_surface();
            self.0.surface.borrow_mut().replaced(false);
        }
        self.0.has_drawn.set(is_shown);
        if renderer.is_switching_hdr() {
            self.0.needs_present.set(true);
        }
        if renderer.needs_redraw() || !is_shown {
            self.0.force_render.set(true);
        }
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.renderer.borrow().sprite_atlas().clone()
    }

    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }

    fn gpu_specs(&self) -> Option<gpui::GpuSpecs> {
        self.0.renderer.borrow().gpu_specs()
    }

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {}
}
