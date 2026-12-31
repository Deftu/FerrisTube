// Changed for FerrisTube. See PATCHES.md.
use super::{
    dispatcher::AndroidDispatcher,
    display::AndroidDisplay,
    environment::{self, Environment},
    host::Host,
    native_window::NativeWindow,
    surface::{Destroyed, SurfaceOwner, ViewId},
    touch::{Phase, Position},
    window::{AndroidWindow, KeyInput, WindowInner},
};
use anyhow::{Context as _, Result, anyhow, ensure};
use futures::channel::oneshot;
use gpui::{
    ActivityGuard, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, ClipboardItem, CursorStyle, DevicePixels,
    DummyKeyboardMapper, ForegroundExecutor, GestureTuning, Keymap, Menu, MenuItem, OperatingSystem, PathPromptOptions,
    Pixels, Platform, PlatformDisplay, PlatformGestures, PlatformInfo, PlatformKeyboardLayout, PlatformKeyboardMapper,
    PlatformTarget, PlatformTextSystem, PlatformWindow, ScrollPhysics, Size, Task, TextSizes, ThermalState,
    WindowAppearance, WindowInsets, WindowParams, px,
};
use gpui_renderer_wgpu::{CosmicTextSystem, GpuContext};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

thread_local! {
    /// Lives as long as the process: its threads and its place in the main loop are never taken down.
    static CURRENT: RefCell<Option<Rc<PlatformState>>> = const { RefCell::new(None) };
}

/// How many parts of the app want the screen to stay on.
static AWAKE: AtomicUsize = AtomicUsize::new(0);

/// Whether the screen should stay on.
pub(crate) fn is_awake() -> bool {
    AWAKE.load(Ordering::SeqCst) > 0
}

/// Runs `use_state` with the platform, if this is the main thread and there is one.
pub(crate) fn with_current<R>(use_state: impl FnOnce(&Rc<PlatformState>) -> R) -> Option<R> {
    let state = CURRENT.with_borrow(Clone::clone)?;
    Some(use_state(&state))
}

/// Light or dark, as the app wants it, or else as the system has it.
pub(crate) fn appearance() -> WindowAppearance {
    with_current(|state| state.appearance_override.get())
        .flatten()
        .unwrap_or_else(|| environment::current().appearance())
}

/// The platform of this process, for `Application::with_platform`. Only works on the main thread.
pub fn current_platform() -> Result<Rc<dyn Platform>> {
    if let Some(state) = CURRENT.with_borrow(Clone::clone) {
        return Ok(Rc::new(AndroidPlatform(state)));
    }
    let state = Rc::new(PlatformState::new()?);
    CURRENT.set(Some(state.clone()));
    Ok(Rc::new(AndroidPlatform(state)))
}

struct AndroidPlatform(Rc<PlatformState>);

/// A view's surface.
#[derive(Clone)]
pub(crate) struct Attached {
    pub(crate) native: NativeWindow,
    /// What Android said last. The native window can still have the size from before a rotation.
    pub(crate) size: Size<DevicePixels>,
    pub(crate) scale_factor: f32,
    pub(crate) host: Host,
}

#[derive(Default)]
struct Callbacks {
    lifecycle: Option<Box<dyn FnMut(AppLifecyclePhase)>>,
    memory_warning: Option<Box<dyn FnMut()>>,
    displays_changed: Option<Box<dyn FnMut()>>,
    text_scale_changed: Option<Box<dyn FnMut()>>,
}

pub(crate) struct PlatformState {
    background_executor: BackgroundExecutor,
    foreground_executor: ForegroundExecutor,
    text_system: Arc<dyn PlatformTextSystem>,
    /// Logged at launch, because there is no logger before it.
    fonts_took: Duration,
    gpu_context: GpuContext,
    display_size: Rc<Cell<Size<Pixels>>>,
    display: Rc<AndroidDisplay>,
    surface_owner: RefCell<SurfaceOwner<Attached>>,
    launch: RefCell<Option<Box<dyn FnOnce()>>>,
    window: RefCell<Weak<WindowInner>>,
    window_handle: Cell<Option<AnyWindowHandle>>,
    insets: RefCell<WindowInsets>,
    /// Of the last surface, with its density.
    last_size: Cell<Option<(Size<DevicePixels>, f32)>>,
    appearance_override: Cell<Option<WindowAppearance>>,
    // What the mouse looks like.
    pointer: Cell<i32>,
    has_mouse: Cell<bool>,
    callbacks: RefCell<Callbacks>,
}

/// Calls a callback without holding on to its place, since it may come back here.
macro_rules! call_back {
    ($state:expr, $field:ident $(, $argument:expr)?) => {{
        let taken = $state.callbacks.borrow_mut().$field.take();
        if let Some(mut callback) = taken {
            callback($($argument)?);
            $state.callbacks.borrow_mut().$field.get_or_insert(callback);
        }
    }};
}

impl PlatformState {
    fn new() -> Result<Self> {
        let dispatcher = Arc::new(AndroidDispatcher::new()?);
        let display_size = Rc::new(Cell::new(Size::default()));
        let started = Instant::now();
        let text_system = Arc::new(CosmicTextSystem::new("Roboto"));
        let fonts_took = started.elapsed();
        Ok(Self {
            background_executor: BackgroundExecutor::new(dispatcher.clone()),
            foreground_executor: ForegroundExecutor::new(dispatcher),
            text_system,
            fonts_took,
            gpu_context: GpuContext::default(),
            display: Rc::new(AndroidDisplay::new(display_size.clone())),
            display_size,
            surface_owner: RefCell::new(SurfaceOwner::default()),
            launch: RefCell::new(None),
            window: RefCell::new(Weak::new()),
            window_handle: Cell::new(None),
            insets: RefCell::new(WindowInsets::default()),
            last_size: Cell::new(None),
            appearance_override: Cell::new(None),
            pointer: Cell::new(ARROW),
            has_mouse: Cell::new(false),
            callbacks: RefCell::new(Callbacks::default()),
        })
    }

    pub(crate) fn window(&self) -> Option<Rc<WindowInner>> {
        self.window.borrow().upgrade()
    }

    /// The window, if this view is the one that shows it.
    pub(crate) fn window_of(&self, view: ViewId) -> Option<Rc<WindowInner>> {
        let owns = self.surface_owner.borrow().owns(view);
        owns.then(|| self.window()).flatten()
    }

    pub(crate) fn host(&self) -> Option<Host> {
        let owner = self.surface_owner.borrow();
        owner.current().map(|attached| attached.host.clone())
    }

    /// The view has a surface, or its surface has another size.
    pub(crate) fn attach(&self, view: ViewId, attached: Attached) {
        let owner_changed = !self.surface_owner.borrow().owns(view);
        self.surface_owner.borrow_mut().changed(view, attached.clone());
        let Attached { native, size, scale_factor, host } = attached;
        self.last_size.set(Some((size, scale_factor)));
        self.display_size.set(Size {
            width: px(size.width.0 as f32 / scale_factor),
            height: px(size.height.0 as f32 / scale_factor),
        });
        call_back!(self, displays_changed);
        if let Some(window) = self.window() {
            if owner_changed {
                window.cancel_touches();
                window.back_ended(false);
                window.view_changed(&host);
            }
            window.surface_changed(native, size, scale_factor);
            window.set_insets(self.insets.borrow().clone());
            return;
        }
        // Taken out first: launching opens a window, which comes back here.
        let launch = self.launch.borrow_mut().take();
        if let Some(launch) = launch {
            log::info!("read the system's fonts in {:?}", self.fonts_took);
            launch();
        }
    }

    pub(crate) fn surface_destroyed(&self, view: ViewId) {
        let destroyed = self.surface_owner.borrow_mut().destroyed(view);
        let Destroyed::Owner { next } = destroyed else {
            return;
        };
        if let Some(window) = self.window() {
            // The view's last events don't reach the window any more.
            window.cancel_touches();
            window.back_ended(false);
            window.surface_destroyed();
        }
        // Another view still shows its surface, and Android won't report it again.
        if let Some((next_view, attached)) = next {
            self.attach(next_view, attached);
        }
    }

    pub(crate) fn environment_changed(&self, before: Environment) {
        let now = environment::current();
        if before.is_dark != now.is_dark
            && self.appearance_override.get().is_none()
            && let Some(window) = self.window()
        {
            window.appearance_changed();
        }
        if before.font_scale != now.font_scale || before.text_sizes != now.text_sizes {
            call_back!(self, text_scale_changed);
        }
        if before.refresh_rate != now.refresh_rate {
            call_back!(self, displays_changed);
            if let Some(window) = self.window() {
                window.display_changed();
            }
        }
    }

    pub(crate) fn lifecycle(&self, phase: AppLifecyclePhase) {
        if let Some(window) = self.window() {
            window.set_active(phase == AppLifecyclePhase::Active);
        }
        call_back!(self, lifecycle, phase);
    }

    pub(crate) fn memory_warning(&self) {
        call_back!(self, memory_warning);
    }

    /// Kept for a window that opens later, or for the surface that is still to come.
    pub(crate) fn set_insets(&self, view: ViewId, insets: WindowInsets) {
        self.insets.replace(insets.clone());
        if let Some(window) = self.window_of(view) {
            window.set_insets(insets);
        }
    }

    pub(crate) fn touch(&self, view: ViewId, phase: Phase, pointer_id: i32, position: Position, time: Instant) {
        if let Some(window) = self.window_of(view) {
            window.touch(phase, pointer_id, position, time);
        }
    }

    pub(crate) fn scroll(&self, view: ViewId, position: Position, notches: (f32, f32), notch: f32) {
        if let Some(window) = self.window_of(view) {
            window.scroll(position, notches, notch);
        }
    }

    pub(crate) fn hover(&self, view: ViewId, is_inside: bool, position: Position) {
        self.has_mouse.set(is_inside);
        if let Some(window) = self.window_of(view) {
            window.hover(is_inside, position);
        }
    }

    pub(crate) fn key(&self, view: ViewId, key: KeyInput) -> bool {
        self.window_of(view).is_some_and(|window| window.key(key))
    }
}

/// A swipe from the screen's edge that begins in this area belongs to the app, and not to the system's back gesture. The
/// sides are left, top, right and bottom, in pixels. Android only allows a part of each edge. For the main thread.
pub fn keep_gestures(area: Option<[i32; 4]>) {
    if let Some(host) = with_current(|state| state.host()).flatten() {
        host.keep_gestures(area.unwrap_or_default());
    }
}

const ARROW: i32 = 1000;

// One of `android.view.PointerIcon`.
fn pointer(style: CursorStyle) -> i32 {
    match style {
        CursorStyle::PointingHand => 1002,
        CursorStyle::IBeam => 1008,
        _ => ARROW,
    }
}

struct AndroidGestures;

impl PlatformGestures for AndroidGestures {
    // The values of ViewConfiguration.
    fn tuning(&self) -> GestureTuning {
        GestureTuning {
            touch_slop: px(8.),
            multi_tap_interval: Duration::from_millis(300),
            multi_tap_slop: px(100.),
            long_press_duration: environment::current().long_press,
            scroll_physics: ScrollPhysics::android(),
            min_fling_velocity: 50.,
        }
    }
}

struct AndroidKeyboardLayout;

impl PlatformKeyboardLayout for AndroidKeyboardLayout {
    fn id(&self) -> &str {
        "android"
    }

    fn name(&self) -> &str {
        "Android"
    }
}

fn unsupported<T: 'static>(what: &str) -> oneshot::Receiver<Result<T>> {
    let (sender, receiver) = oneshot::channel();
    sender.send(Err(anyhow!("{what} isn't there on Android yet"))).ok();
    receiver
}

impl Platform for AndroidPlatform {
    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo { os: OperatingSystem::Android, target: PlatformTarget::Native }
    }

    fn background_executor(&self) -> BackgroundExecutor {
        self.0.background_executor.clone()
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        self.0.foreground_executor.clone()
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.0.text_system.clone()
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        if self.0.host().is_some() {
            on_finish_launching();
        } else {
            *self.0.launch.borrow_mut() = Some(on_finish_launching);
        }
    }

    fn quit(&self) {
        if let Some(host) = self.0.host() {
            host.leave();
        }
    }

    fn restart(&self, _binary_path: Option<PathBuf>, _arguments: Vec<std::ffi::OsString>) {}

    fn activate(&self, _ignoring_other_apps: bool) {}

    fn hide(&self) {}

    fn hide_other_apps(&self) {}

    fn unhide_other_apps(&self) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        vec![self.0.display.clone()]
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.0.display.clone())
    }

    fn on_displays_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().displays_changed = Some(callback);
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.0.window_handle.get()
    }

    fn open_window(&self, handle: AnyWindowHandle, _options: WindowParams) -> Result<Box<dyn PlatformWindow>> {
        ensure!(self.0.window().is_none(), "Android has only one window");
        let attached = self.0.surface_owner.borrow().current().cloned();
        let Some(attached) = attached else {
            let (size, scale_factor) = self.0.last_size.get().context("there was no surface yet")?;
            let (display, gpu_context) = (self.0.display.clone(), self.0.gpu_context.clone());
            let insets = self.0.insets.borrow().clone();
            let window = AndroidWindow::hidden(handle, size, scale_factor, display, gpu_context, insets)?;
            *self.0.window.borrow_mut() = Rc::downgrade(&window.0);
            self.0.window_handle.set(Some(handle));
            return Ok(Box::new(window));
        };
        let window = AndroidWindow::new(
            handle,
            attached.native,
            attached.size,
            attached.scale_factor,
            self.0.display.clone(),
            self.0.gpu_context.clone(),
            self.0.insets.borrow().clone(),
        )?;
        window.0.view_changed(&attached.host);
        *self.0.window.borrow_mut() = Rc::downgrade(&window.0);
        self.0.window_handle.set(Some(handle));
        Ok(Box::new(window))
    }

    fn window_appearance(&self) -> WindowAppearance {
        self.0.appearance_override.get().unwrap_or_else(|| environment::current().appearance())
    }

    fn set_window_appearance(&self, appearance: Option<WindowAppearance>) {
        self.0.appearance_override.set(appearance);
        // The callback goes back into the app, which is busy with this call.
        let state = Rc::downgrade(&self.0);
        self.0
            .foreground_executor
            .spawn(async move {
                if let Some(window) = state.upgrade().and_then(|state| state.window()) {
                    window.appearance_changed();
                }
            })
            .detach();
    }

    fn text_scale_factor(&self) -> f32 {
        environment::current().font_scale
    }

    fn text_sizes(&self) -> TextSizes {
        environment::current().text_sizes
    }

    fn on_text_scale_factor_change(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().text_scale_changed = Some(callback);
    }

    fn open_url(&self, url: &str) {
        if let Some(host) = self.0.host() {
            host.open_url(url);
        }
    }

    fn on_open_urls(&self, _callback: Box<dyn FnMut(Vec<String>)>) {}

    fn register_url_scheme(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(Err(anyhow!("links are declared in the manifest on Android")))
    }

    fn prompt_for_paths(&self, _options: PathPromptOptions) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        unsupported("choosing files")
    }

    fn prompt_for_new_path(
        &self,
        _directory: &Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        unsupported("saving files")
    }

    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }

    fn reveal_path(&self, _path: &Path) {}

    fn open_with_system(&self, _path: &Path) {}

    fn on_quit(&self, _callback: Box<dyn FnMut() -> bool>) {}

    fn on_reopen(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_sleep(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_wake(&self, _callback: Box<dyn FnMut()>) {}

    fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.0.callbacks.borrow_mut().lifecycle = Some(callback);
    }

    fn on_memory_warning(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().memory_warning = Some(callback);
    }

    fn gestures(&self) -> Option<Rc<dyn PlatformGestures>> {
        Some(Rc::new(AndroidGestures))
    }

    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {}

    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {}

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn gpui::Action)>) {}

    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}

    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn gpui::Action) -> bool>) {}

    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }

    fn on_thermal_state_change(&self, _callback: Box<dyn FnMut()>) {}

    fn prevent_idle_sleep(&self, _reason: &str) -> Task<Result<ActivityGuard>> {
        let host = self.0.host();
        // Without a view it counts too, and the next one hears of it.
        if AWAKE.fetch_add(1, Ordering::SeqCst) == 0
            && let Some(host) = &host
        {
            host.set_awake(true);
        }
        Task::ready(Ok(ActivityGuard::new(move || {
            if AWAKE.fetch_sub(1, Ordering::SeqCst) != 1 {
                return;
            }
            // Another view can be there by now, which only the main thread knows.
            if let Some(host) = with_current(|state| state.host()).flatten().or(host) {
                host.set_awake(false);
            }
        })))
    }

    fn app_path(&self) -> Result<PathBuf> {
        Err(anyhow!("an Android app has no path"))
    }

    fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf> {
        Err(anyhow!("an Android app can't bring {name} along"))
    }

    fn set_cursor_style(&self, style: CursorStyle) {
        // A finger moves GPUI's mouse as well, and the system needn't hear of that.
        let kind = pointer(style);
        if self.0.has_mouse.get()
            && self.0.pointer.replace(kind) != kind
            && let Some(host) = self.0.host()
        {
            host.set_pointer(kind);
        }
    }

    fn hide_cursor_until_mouse_moves(&self) {}

    fn is_cursor_visible(&self) -> bool {
        false
    }

    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        let text = self.0.host()?.read_clipboard()?;
        Some(ClipboardItem::new_string(text))
    }

    fn write_to_clipboard(&self, item: ClipboardItem) {
        if let (Some(host), Some(text)) = (self.0.host(), item.text()) {
            host.write_clipboard(&text);
        }
    }

    fn write_credentials(&self, _url: &str, _username: &str, _password: &[u8]) -> Task<Result<()>> {
        Task::ready(Err(anyhow!("secrets aren't kept on Android yet")))
    }

    fn read_credentials(&self, _url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Ok(None))
    }

    fn delete_credentials(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(AndroidKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }

    fn on_keyboard_layout_change(&self, _callback: Box<dyn FnMut()>) {}
}
