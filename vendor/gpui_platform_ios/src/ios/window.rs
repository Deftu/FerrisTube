// Changed for FerrisTube. See PATCHES.md.
//! iOS Window implementation using UIWindow and UIViewController.
//!
//! iOS windows are fundamentally different from desktop windows:
//! - Always fullscreen (or split-screen on iPad)
//! - No title bar or window chrome
//! - Touch-based input
//! - Safe area insets for notch/home indicator
//!
//! The window is backed by a UIWindow containing a UIViewController
//! whose view hosts a CAMetalLayer.

use super::application::{current_platform, later};
use super::events::*;
use super::keyboard::{Keyboard, Move};
use super::orientation;
use super::screen_reader::ScreenReader;
use super::text_input::TextInputView;
use super::{CallbackSlot, IosDisplay, platform::IosPlatformState};
use gpui::{
    A11yCallbacks, AnyWindowHandle, BackGestureEvent, BackGesturePhase, Bounds, Capslock, Corners,
    DevicePixels, DispatchEventResult, DisplayId, DisplayLight, Edges, GpuSpecs, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, Pixels, PlatformAtlas, PlatformDisplay, PlatformInput,
    PlatformInputHandler, PlatformWindow, Point, PromptButton, PromptLevel, RequestFrameOptions,
    Scene, Size, TextInputConfiguration, TextInputStateChange, TouchEvent, TouchId, TouchPhase,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowInsets,
    WindowParams, WindowVisibility, px, size,
};
use gpui_platform_apple::{
    display_light,
    display_link::DisplayLinkFrames,
    main_thread_marker,
    metal_renderer::{Context as MetalContext, MetalRenderer},
    set_display_light,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send,
    sel,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectNSDelayedPerforming,
    NSObjectProtocol, NSProcessInfo, NSSet,
};
use objc2_quartz_core::CAMetalLayer;
use objc2_ui_kit::{
    UICornerConfiguration, UICornerRadius, UIEvent, UIGestureRecognizer,
    UIGestureRecognizerDelegate, UIPanGestureRecognizer, UIRectCorner, UIRectEdge, UIScreen,
    UIScreenEdgePanGestureRecognizer, UIScrollTypeMask, UITouch, UITraitCollection,
    UITraitEnvironment, UIUserInterfaceLayoutDirection, UIUserInterfaceStyle, UIView,
    UIViewAutoresizing, UIViewController, UIViewControllerTransitionCoordinator,
    UIViewControllerTransitionCoordinatorContext, UIWindow, UIWindowScene,
};
use objc2_ui_kit::{
    UIDevice, UIDeviceOrientationDidChangeNotification, UIInterfaceOrientationMask,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification, UIStatusBarStyle,
    UITouchPhase,
};
use parking_lot::Mutex;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, UiKitDisplayHandle, UiKitWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::NonNull,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

const KEYBOARD_DISMISS_DISTANCE: Pixels = px(24.);

#[derive(Clone, Copy)]
struct KeyboardDismissTouch {
    id: TouchId,
    start_position: Point<Pixels>,
}

/// Where white is in an HDR video, in nits, as ITU-R BT.2408 puts it. The system doesn't say how bright a display is, only
/// how many times brighter than white it can get.
const WHITE: f32 = 203.;
/// How far up from the lower edge a swipe can switch to another app, in points.
const HOME_EDGE: f32 = 40.;
/// Below this, HDR would hardly look different.
const LEAST_HEADROOM: f64 = 1.1;

#[derive(Default)]
pub(super) struct WindowReference(pub(super) RefCell<Weak<IosWindowState>>);

impl WindowReference {
    pub(super) fn with_window<R>(&self, callback: impl FnOnce(&IosWindowState) -> R) -> Option<R> {
        let window = self.0.borrow().upgrade()?;
        // Keep callback storage and native objects alive even if the callback
        // synchronously closes the platform window.
        Some(callback(&window))
    }
}

define_class!(
    #[unsafe(super = UIViewController)]
    #[thread_kind = MainThreadOnly]
    #[name = "GPUIViewController"]
    #[ivars = WindowReference]
    struct ViewController;

    impl ViewController {
        #[unsafe(method(preferredStatusBarStyle))]
        fn preferred_status_bar_style(&self) -> UIStatusBarStyle {
            match self.ivars().with_window(|window| window.shown_appearance()) {
                Some(WindowAppearance::Dark) => UIStatusBarStyle::LightContent,
                _ => UIStatusBarStyle::DarkContent,
            }
        }

        #[unsafe(method(prefersStatusBarHidden))]
        fn prefers_status_bar_hidden(&self) -> bool {
            self.is_full_screen()
        }

        #[unsafe(method(prefersHomeIndicatorAutoHidden))]
        fn prefers_home_indicator_auto_hidden(&self) -> bool {
            self.is_full_screen()
        }

        #[unsafe(method(supportedInterfaceOrientations))]
        fn supported_interface_orientations(&self) -> UIInterfaceOrientationMask {
            orientation::allowed()
        }

        #[unsafe(method(preferredScreenEdgesDeferringSystemGestures))]
        fn preferred_screen_edges_deferring_system_gestures(&self) -> UIRectEdge {
            let is_low = self.ivars().with_window(|window| window.keeps_lower_edge());
            if is_low.unwrap_or(false) {
                UIRectEdge::Bottom
            } else {
                UIRectEdge::empty()
            }
        }

        #[unsafe(method(viewDidAppear:))]
        fn view_did_appear(&self, animated: bool) {
            unsafe {
                let _: () = msg_send![super(self), viewDidAppear: animated];
            }
            self.ivars().with_window(|window| window.screen_reader.appeared());
        }

        #[unsafe(method(viewSafeAreaInsetsDidChange))]
        fn view_safe_area_insets_did_change(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewSafeAreaInsetsDidChange];
            }
            self.ivars().with_window(IosWindowState::notify_insets_changed);
        }

        // What changes about the bars in the middle of a turn doesn't always reach the insets.
        #[unsafe(method(viewWillTransitionToSize:withTransitionCoordinator:))]
        fn view_will_transition(
            &self,
            size: CGSize,
            coordinator: &ProtocolObject<dyn UIViewControllerTransitionCoordinator>,
        ) {
            unsafe {
                let _: () = msg_send![
                    super(self),
                    viewWillTransitionToSize: size,
                    withTransitionCoordinator: coordinator
                ];
            }
            let turned = block2::RcBlock::new(
                |_: NonNull<ProtocolObject<dyn UIViewControllerTransitionCoordinatorContext>>| {
                    later(|platform| {
                        platform
                            .application
                            .with_windows(IosWindowState::full_screen_changed)
                    });
                },
            );
            coordinator.animateAlongsideTransition_completion(None, Some(&turned));
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn view_did_layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidLayoutSubviews];
            }
            self.ivars().with_window(IosWindowState::handle_layout_change);
        }
    }
);

impl ViewController {
    fn new(main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(WindowReference::default());
        unsafe { msg_send![super(this), init] }
    }

    fn is_full_screen(&self) -> bool {
        self.ivars()
            .with_window(|window| window.is_full_screen.get())
            .unwrap_or(false)
    }
}

/// A swipe from the screen's edge that begins in this area belongs to the app, and is never the way back. The sides are
/// left, top, right and bottom, in pixels. For the main thread.
pub fn keep_gestures(area: Option<[i32; 4]>) {
    if let Some(platform) = current_platform() {
        platform
            .application
            .with_windows(|window| window.kept_area.set(area.unwrap_or_default()));
        later(|platform| {
            platform.application.with_windows(|window| {
                window
                    .view_controller
                    .setNeedsUpdateOfScreenEdgesDeferringSystemGestures();
            });
        });
    }
}

define_class!(
    #[unsafe(super = UIView)]
    #[thread_kind = MainThreadOnly]
    #[name = "GPUIMetalView"]
    #[ivars = WindowReference]
    struct MetalView;

    unsafe impl NSObjectProtocol for MetalView {}

    impl MetalView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static AnyClass {
            CAMetalLayer::class()
        }

        // This callback also covers iOS 15/16, before UIKit's trait-registration API.
        #[unsafe(method(traitCollectionDidChange:))]
        fn trait_collection_did_change(&self, previous: Option<&UITraitCollection>) {
            unsafe {
                let _: () = msg_send![super(self), traitCollectionDidChange: previous];
                if self
                    .traitCollection()
                    .hasDifferentColorAppearanceComparedToTraitCollection(previous)
                {
                    self.ivars()
                        .with_window(IosWindowState::notify_appearance_changed);
                }
            }
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.handle_touches(touches, event);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.handle_touches(touches, event);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.handle_touches(touches, event);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.handle_touches(touches, event);
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            self.ivars()
                .with_window(|window| window.screen_reader.is_element())
                .unwrap_or(false)
        }

        #[unsafe(method(accessibilityElements))]
        fn accessibility_elements(&self) -> *mut AnyObject {
            self.ivars()
                .with_window(|window| window.screen_reader.elements())
                .unwrap_or(std::ptr::null_mut())
        }

        #[unsafe(method(accessibilityHitTest:))]
        fn accessibility_hit_test(&self, point: CGPoint) -> *mut AnyObject {
            self.ivars()
                .with_window(|window| window.screen_reader.hit_test(point))
                .unwrap_or(std::ptr::null_mut())
        }

        #[unsafe(method(wakeFrames))]
        fn wake_frames(&self) {
            self.ivars().with_window(IosWindowState::request_refresh);
        }

        #[unsafe(method(handleScroll:))]
        fn handle_scroll(&self, recognizer: &UIPanGestureRecognizer) {
            self.ivars()
                .with_window(|window| window.handle_scroll(recognizer));
        }

        #[unsafe(method(handleBackGesture:))]
        fn handle_back_gesture(&self, recognizer: &UIScreenEdgePanGestureRecognizer) {
            self.ivars()
                .with_window(|window| window.handle_back_gesture(recognizer));
        }
    }

    unsafe impl UIGestureRecognizerDelegate for MetalView {
        // Only the back-gesture recognizer uses this view as its delegate.
        #[unsafe(method(gestureRecognizerShouldBegin:))]
        fn gesture_recognizer_should_begin(&self, recognizer: &UIGestureRecognizer) -> bool {
            self.ivars()
                .with_window(|window| window.begin_back_gesture(recognizer))
                .unwrap_or(false)
        }
    }
);

impl MetalView {
    fn new(frame: CGRect, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(WindowReference::default());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn handle_touches(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
        for touch in touches {
            self.ivars()
                .with_window(|window| window.handle_touch(&touch, event));
        }
    }
}

pub(crate) struct IosWindow {
    state: Rc<IosWindowState>,
}

impl std::ops::Deref for IosWindow {
    type Target = IosWindowState;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

pub(crate) struct IosWindowState {
    platform: Weak<IosPlatformState>,
    keyboard_observers:
        RefCell<Vec<Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>>>,
    /// The UIWindow object
    window: Retained<UIWindow>,
    /// The UIViewController
    view_controller: Retained<ViewController>,
    /// The Metal-backed UIView
    view: Retained<MetalView>,
    /// The hidden text input view for keyboard input
    text_input_view: Retained<TextInputView>,
    /// Current bounds in pixels
    bounds: Cell<Bounds<Pixels>>,
    /// Scale factor
    scale_factor: Cell<f32>,
    /// Input handler for text input
    input_handler: CallbackSlot<PlatformInputHandler>,
    request_frame_callback: CallbackSlot<Box<dyn FnMut(RequestFrameOptions)>>,
    force_next_frame: Cell<bool>,
    /// Callback for input events
    input_callback: CallbackSlot<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    /// Callback for active status changes
    active_status_callback: CallbackSlot<Box<dyn FnMut(bool)>>,
    visibility: Cell<WindowVisibility>,
    visibility_callback: CallbackSlot<Box<dyn FnMut(WindowVisibility)>>,
    /// Callback for hover status changes (not really applicable on iOS)
    hover_status_callback: CallbackSlot<Box<dyn FnMut(bool)>>,
    /// Callback for resize events
    resize_callback: CallbackSlot<Box<dyn FnMut(Size<Pixels>, f32)>>,
    display_id: Cell<DisplayId>,
    display_changed_callback: CallbackSlot<Box<dyn FnMut()>>,
    /// Callback for move events (not applicable on iOS)
    moved_callback: CallbackSlot<Box<dyn FnMut()>>,
    /// Callback for should close
    should_close_callback: CallbackSlot<Box<dyn FnMut() -> bool>>,
    /// Callback for hit test
    hit_test_callback: CallbackSlot<Box<dyn FnMut() -> Option<WindowControlArea>>>,
    /// Callback for close
    close_callback: CallbackSlot<Box<dyn FnOnce()>>,
    /// Callback for appearance changes
    appearance_changed_callback: CallbackSlot<Box<dyn FnMut()>>,
    insets_changed_callback: CallbackSlot<Box<dyn FnMut(WindowInsets)>>,
    keyboard_dismiss_touch: Cell<Option<KeyboardDismissTouch>>,
    /// Where the back gesture an element claimed started, while it runs.
    back_gesture_start: Cell<Option<Point<Pixels>>>,
    /// Where a back gesture can't start, in pixels: left, top, right and bottom.
    kept_area: Cell<[i32; 4]>,
    /// UIKit uses its objects again for later touches, and GPUI must not take those for the same.
    touches: RefCell<Vec<(usize, TouchId)>>,
    next_touch: Cell<u64>,
    keyboard: Keyboard,
    keyboard_height: Cell<f32>,
    /// Current mouse position (from touch)
    mouse_position: Cell<Point<Pixels>>,
    /// Current modifiers
    modifiers: Cell<Modifiers>,
    is_full_screen: Cell<bool>,
    /// When the frame is due that somebody asked for ahead of time.
    next_frame: Cell<Option<Instant>>,
    screen_reader: ScreenReader,
    renderer: Mutex<MetalRenderer>,
}

impl IosWindow {
    #[allow(deprecated)] // Window construction can precede scene connection.
    pub fn new(
        _handle: AnyWindowHandle,
        _params: WindowParams,
        platform: &Rc<IosPlatformState>,
    ) -> anyhow::Result<Self> {
        // Create the window on the main screen
        let screen = IosDisplay::main();
        let screen_bounds = screen.bounds();
        let scale_factor = screen.scale();

        let main_thread = main_thread_marker().expect("UIKit requires the main thread");
        // Create UIWindow
        let window_scene = platform.application.window_scene();
        let window_scene = window_scene.as_deref();
        let (window, screen_bounds_cg, scale) = if let Some(scene) = window_scene {
            let screen = scene.screen();
            let bounds = screen.bounds();
            let window = UIWindow::initWithWindowScene(UIWindow::alloc(main_thread), scene);
            window.setFrame(bounds);
            (window, bounds, screen.scale())
        } else {
            let screen = UIScreen::mainScreen(main_thread);
            let bounds = screen.bounds();
            let window = UIWindow::initWithFrame(UIWindow::alloc(main_thread), bounds);
            (window, bounds, screen.scale())
        };

        let metal_frame = CGRect::new(CGPoint::ZERO, screen_bounds_cg.size);
        let view = MetalView::new(metal_frame, main_thread);

        let layer = view.layer();
        layer.setContentsScale(scale);
        let mut renderer = MetalRenderer::from_layer(
            MetalContext::default(),
            layer
                .downcast_ref::<CAMetalLayer>()
                .ok_or_else(|| anyhow::anyhow!("UIKit view must have a CAMetalLayer"))?,
            false,
        )?;
        let pixel_w = (screen_bounds_cg.size.width * scale) as i32;
        let pixel_h = (screen_bounds_cg.size.height * scale) as i32;
        renderer.update_drawable_size(size(DevicePixels(pixel_w), DevicePixels(pixel_h)));

        // Auto-resize the Metal view when the parent view changes size
        // (e.g. rotation). UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight
        view.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );

        // Enable user interaction on the Metal view for touch handling
        view.setUserInteractionEnabled(true);
        view.setMultipleTouchEnabled(true);

        // UIKit has no public API for the display's corner radius, but since
        // iOS 26 a view filling the window with a container-concentric corner
        // configuration resolves its radii to the display's. This only sets the
        // layer's corner radius; without `masksToBounds` the Metal drawable is
        // not clipped.
        if reports_corner_radii(&view) {
            view.setCornerConfiguration(&UICornerConfiguration::configurationWithRadius(
                &UICornerRadius::containerConcentricRadius(),
            ));
        }

        // Trackpad and mouse-wheel scrolling reaches UIKit apps only through a
        // pan recognizer that accepts scroll types. With no allowed touch types
        // it never claims finger touches, so those keep reaching `touchesBegan`
        // and GPUI's own recognizer.
        let scroll_target: &AnyObject = &view;
        // SAFETY: `MetalView` implements `handleScroll:` and owns the recognizer.
        let scroll_recognizer = unsafe {
            UIPanGestureRecognizer::initWithTarget_action(
                UIPanGestureRecognizer::alloc(main_thread),
                Some(scroll_target),
                Some(sel!(handleScroll:)),
            )
        };
        scroll_recognizer.setAllowedScrollTypesMask(UIScrollTypeMask::All);
        scroll_recognizer.setAllowedTouchTypes(&NSArray::new());
        scroll_recognizer.setCancelsTouchesInView(false);
        view.addGestureRecognizer(&scroll_recognizer);

        // The leading-edge swipe is iOS's back gesture. The delegate lets it
        // begin only when an element claims it; it then cancels the touches it
        // took over, so GPUI's own recognizer abandons any pan it had started.
        let back_target: &AnyObject = &view;
        // SAFETY: `MetalView` implements `handleBackGesture:` and owns the recognizer.
        let back_recognizer = unsafe {
            UIScreenEdgePanGestureRecognizer::initWithTarget_action(
                UIScreenEdgePanGestureRecognizer::alloc(main_thread),
                Some(back_target),
                Some(sel!(handleBackGesture:)),
            )
        };
        back_recognizer.setEdges(
            if view.effectiveUserInterfaceLayoutDirection()
                == UIUserInterfaceLayoutDirection::RightToLeft
            {
                UIRectEdge::Right
            } else {
                UIRectEdge::Left
            },
        );
        back_recognizer.setDelegate(Some(ProtocolObject::from_ref(&*view)));
        view.addGestureRecognizer(&back_recognizer);

        let view_controller = ViewController::new(main_thread);
        view_controller.setView(Some(&view));
        window.setRootViewController(Some(&view_controller));

        // Make the window visible
        window.makeKeyAndVisible();

        // Create a hidden text input view for keyboard handling.
        // Uses our custom GPUITextInputView which implements UIKeyInput
        // so iOS actually routes keyboard text to us.
        let text_input_frame = CGRect::new(CGPoint::ZERO, CGSize::new(1.0, 1.0));
        let text_input_view = TextInputView::new(text_input_frame, main_thread);
        text_input_view.setAlpha(0.01);
        text_input_view.setUserInteractionEnabled(true);
        view.addSubview(&text_input_view);
        let keyboard = Keyboard::new(&view, main_thread);

        let state = IosWindowState {
            platform: Rc::downgrade(platform),
            keyboard_observers: RefCell::default(),
            display_id: Cell::new(IosDisplay::from_screen(window.screen()).id()),
            display_changed_callback: CallbackSlot::default(),
            window,
            view_controller,
            view,
            text_input_view,
            bounds: Cell::new(screen_bounds),
            scale_factor: Cell::new(scale_factor),
            input_handler: CallbackSlot::default(),
            request_frame_callback: CallbackSlot::default(),
            force_next_frame: Cell::new(true),
            input_callback: CallbackSlot::default(),
            active_status_callback: CallbackSlot::default(),
            visibility: Cell::new(WindowVisibility::Visible),
            visibility_callback: CallbackSlot::default(),
            hover_status_callback: CallbackSlot::default(),
            resize_callback: CallbackSlot::default(),
            moved_callback: CallbackSlot::default(),
            should_close_callback: CallbackSlot::default(),
            hit_test_callback: CallbackSlot::default(),
            close_callback: CallbackSlot::default(),
            appearance_changed_callback: CallbackSlot::default(),
            insets_changed_callback: CallbackSlot::default(),
            keyboard_dismiss_touch: Cell::new(None),
            back_gesture_start: Cell::new(None),
            kept_area: Cell::default(),
            touches: RefCell::default(),
            next_touch: Cell::new(1),
            keyboard,
            keyboard_height: Cell::new(0.),
            mouse_position: Cell::new(Point::default()),
            modifiers: Cell::new(Modifiers::default()),
            is_full_screen: Cell::new(false),
            next_frame: Cell::new(None),
            screen_reader: ScreenReader::default(),
            renderer: Mutex::new(renderer),
        };

        Ok(Self {
            state: Rc::new(state),
        })
    }

    pub(crate) fn register(&self) {
        if let Some(platform) = self.platform.upgrade() {
            platform.application.register_window(&self.state);
        }

        let window = Rc::downgrade(&self.state);
        *self.view_controller.ivars().0.borrow_mut() = window.clone();
        *self.view.ivars().0.borrow_mut() = window.clone();
        self.text_input_view.set_window(window);

        self.state.register_observers();
        self.state.follow_display();
        self.state
            .view_controller
            .setNeedsStatusBarAppearanceUpdate();
    }
}

impl IosWindowState {
    pub(super) fn attach_to_scene(&self, scene: &UIWindowScene) {
        self.window.setWindowScene(Some(scene));
        self.window.makeKeyAndVisible();
        self.handle_layout_change();
    }

    fn register_observers(self: &Rc<Self>) {
        let center = NSNotificationCenter::defaultCenter();
        let mut observers = self.keyboard_observers.borrow_mut();
        // SAFETY: constants of UIKit, and without a queue the blocks run on the thread that posts these, which is the
        // main one.
        unsafe {
            for (name, is_leaving) in [
                (UIKeyboardWillChangeFrameNotification, false),
                (UIKeyboardWillHideNotification, true),
            ] {
                let window = Rc::downgrade(self);
                let heard = block2::RcBlock::new(move |notification: NonNull<NSNotification>| {
                    if let Some(window) = window.upgrade() {
                        let to = Move::read(notification.as_ref(), &window.view);
                        window.move_keyboard(match to {
                            Some(to) if !is_leaving || to.height == 0. => to,
                            _ => Move::away(),
                        });
                    }
                });
                observers.push(center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None,
                    None,
                    &heard,
                ));
            }
            let turned =
                block2::RcBlock::new(|_: NonNull<NSNotification>| orientation::device_turned());
            let name = UIDeviceOrientationDidChangeNotification;
            observers.push(center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &turned,
            ));
        }
        UIDevice::currentDevice(self.view.mtm()).beginGeneratingDeviceOrientationNotifications();
    }

    /// Delivers a UIKit touch through GPUI's platform-neutral touch API.
    pub fn handle_touch(&self, touch: &UITouch, event: Option<&UIEvent>) {
        let Some(id) = self.identify(touch) else {
            return;
        };
        // The display can refresh less often than the finger is looked at. Without what was in between, a throw would
        // have the wrong speed. The touch itself is the last of them.
        if touch.phase() == UITouchPhase::Moved
            && let Some(samples) = event.and_then(|event| event.coalescedTouchesForTouch(touch))
            && !samples.is_empty()
        {
            for sample in &samples {
                self.send_touch(&sample, id, TouchPhase::Moved);
            }
            return;
        }
        self.send_touch(touch, id, touch_phase(touch));
    }

    /// Nothing for a touch whose beginning never came.
    fn identify(&self, touch: &UITouch) -> Option<TouchId> {
        let object = touch as *const UITouch as usize;
        let mut touches = self.touches.borrow_mut();
        let known = touches.iter().position(|(of, _)| *of == object);
        match touch.phase() {
            UITouchPhase::Began => {
                let id = TouchId(self.next_touch.get());
                self.next_touch.set(id.0 + 1);
                if let Some(known) = known {
                    touches.swap_remove(known);
                }
                touches.push((object, id));
                Some(id)
            }
            UITouchPhase::Moved | UITouchPhase::Stationary => known.map(|known| touches[known].1),
            _ => known.map(|known| touches.swap_remove(known).1),
        }
    }

    fn send_touch(&self, touch: &UITouch, id: TouchId, phase: TouchPhase) {
        let position = touch_location_in_view(touch, &self.view);
        self.mouse_position.set(position);
        // Both count from when the phone was started, without the time that it slept.
        let age = NSProcessInfo::processInfo().systemUptime() - touch.timestamp();
        let now = Instant::now();
        let time = Duration::try_from_secs_f64(age)
            .ok()
            .and_then(|age| now.checked_sub(age))
            .unwrap_or(now);

        let event = TouchEvent {
            id,
            phase,
            position,
            predicted_position: None,
            force: touch_force(touch),
            time: Some(time),
        };
        self.handle_keyboard_dismiss_touch(&event);
        self.input_callback
            .with(|callback| callback(PlatformInput::Touch(event)));
    }

    /// Delivers one step of a trackpad or mouse-wheel scroll gesture.
    fn handle_scroll(&self, recognizer: &UIPanGestureRecognizer) {
        let Some(event) = scroll_event(recognizer, &self.view) else {
            return;
        };
        self.mouse_position.set(event.position);
        self.modifiers.set(event.modifiers);
        self.input_callback
            .with(|callback| callback(PlatformInput::Scroll(event)));
    }

    /// Offers a starting back gesture to GPUI, returning whether an element
    /// claimed it.
    fn begin_back_gesture(&self, recognizer: &UIGestureRecognizer) -> bool {
        let location = recognizer.locationInView(Some(&self.view));
        let start_position = Point::new(px(location.x as f32), px(location.y as f32));
        let scale = f64::from(self.scale_factor.get());
        let (x, y) = ((location.x * scale) as i32, (location.y * scale) as i32);
        let [left, top, right, bottom] = self.kept_area.get();
        if (left..right).contains(&x) && (top..bottom).contains(&y) {
            return false;
        }
        let claimed = self
            .input_callback
            .with(|callback| {
                callback(PlatformInput::BackGesture(BackGestureEvent {
                    phase: BackGesturePhase::Started,
                    start_position,
                    progress: 0.,
                }))
            })
            .is_some_and(|result| result.default_prevented);
        self.back_gesture_start
            .set(claimed.then_some(start_position));
        claimed
    }

    /// Delivers a step of a claimed back gesture.
    fn handle_back_gesture(&self, recognizer: &UIScreenEdgePanGestureRecognizer) {
        let Some(start_position) = self.back_gesture_start.get() else {
            return;
        };
        let Some(event) = back_event(recognizer, &self.view, start_position) else {
            return;
        };
        if matches!(
            event.phase,
            BackGesturePhase::Committed | BackGesturePhase::Cancelled
        ) {
            self.back_gesture_start.set(None);
        }
        self.input_callback
            .with(|callback| callback(PlatformInput::BackGesture(event)));
    }

    fn handle_keyboard_dismiss_touch(&self, event: &TouchEvent) {
        if self.keyboard_height.get() <= 0. {
            self.keyboard_dismiss_touch.set(None);
            return;
        }

        match event.phase {
            TouchPhase::Started if self.keyboard_dismiss_touch.get().is_none() => {
                self.keyboard_dismiss_touch.set(Some(KeyboardDismissTouch {
                    id: event.id,
                    start_position: event.position,
                }));
            }
            TouchPhase::Moved => {
                let Some(touch) = self
                    .keyboard_dismiss_touch
                    .get()
                    .filter(|touch| touch.id == event.id)
                else {
                    return;
                };
                let delta = event.position - touch.start_position;
                if delta.y >= KEYBOARD_DISMISS_DISTANCE && delta.y.abs() > delta.x.abs() * 1.25 {
                    self.keyboard_dismiss_touch.set(None);
                    self.hide_keyboard();
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self
                    .keyboard_dismiss_touch
                    .get()
                    .is_some_and(|touch| touch.id == event.id)
                {
                    self.keyboard_dismiss_touch.set(None);
                }
            }
            TouchPhase::Started => {}
        }
    }

    /// The display is about to refresh.
    pub(super) fn frame(&self) {
        if self.next_frame.take().is_some() {
            self.forget_timed_frame();
        }
        if self.visibility.get() != WindowVisibility::Visible {
            return;
        }
        if let Some(height) = self.keyboard.follow() {
            self.set_keyboard_height(height);
            if self.keyboard.is_moving() {
                self.request_refresh();
            }
        }
        self.render(false);
        self.screen_reader.tell();
    }

    fn render(&self, require_presentation: bool) {
        self.request_frame_callback.with(|callback| {
            let force_render = self.force_next_frame.replace(false);
            callback(RequestFrameOptions {
                force_render,
                require_presentation,
                ..Default::default()
            });
        });
    }

    /// Asks for a frame at the next refresh. Without that there is none.
    pub(super) fn request_refresh(&self) {
        if let Some(frames) = self.frames() {
            frames.wake();
        }
    }

    fn frames(&self) -> Option<Rc<DisplayLinkFrames>> {
        self.platform.upgrade()?.application.frames()
    }

    /// Asks for a frame once `wait` is over. False if nobody can say when that is.
    fn request_refresh_after(&self, wait: Duration) -> bool {
        if self.visibility.get() != WindowVisibility::Visible {
            return false;
        }
        let due = Instant::now() + wait;
        if self.next_frame.get().is_some_and(|next| next <= due) {
            return true;
        }
        self.forget_timed_frame();
        self.next_frame.set(Some(due));
        // SAFETY: the view has this method, which takes nothing.
        unsafe {
            self.view.performSelector_withObject_afterDelay(
                sel!(wakeFrames),
                None,
                wait.as_secs_f64(),
            );
        }
        true
    }

    fn forget_timed_frame(&self) {
        // SAFETY: the view has this method.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(
                &self.view,
                sel!(wakeFrames),
                None,
            );
        }
    }

    /// Tells the renderer what the display can show right now. While HDR shows, that grows within a second, and it falls
    /// when somebody makes the display brighter.
    fn follow_display(&self) {
        let light = if available!(ios = 16.0) {
            let screen = self.window.screen();
            (screen.potentialEDRHeadroom() >= LEAST_HEADROOM).then(|| DisplayLight {
                white: WHITE,
                peak: WHITE * screen.currentEDRHeadroom().max(1.) as f32,
            })
        } else {
            None
        };
        let layer = self.view.layer();
        if let Some(layer) = layer.downcast_ref::<CAMetalLayer>()
            && display_light(layer) != light
        {
            set_display_light(layer, light);
        }
    }

    /// Whether a swipe there would else switch to another app.
    fn keeps_lower_edge(&self) -> bool {
        let [_, top, _, bottom] = self.kept_area.get();
        let height = f32::from(self.bounds.get().size.height);
        bottom > top && bottom as f32 / self.scale_factor.get() > height - HOME_EDGE
    }

    pub(super) fn orientations_changed(&self) {
        self.view_controller
            .setNeedsUpdateOfSupportedInterfaceOrientations();
    }

    /// Light or dark, as the app wants it, or else as the system has it.
    fn shown_appearance(&self) -> WindowAppearance {
        let wanted = self
            .platform
            .upgrade()
            .and_then(|platform| platform.appearance.get());
        wanted.unwrap_or_else(|| appearance_of(&self.view.traitCollection()))
    }

    /// Nothing leaves it to the system.
    pub(super) fn override_appearance(&self, appearance: Option<WindowAppearance>) {
        self.window.setOverrideUserInterfaceStyle(match appearance {
            Some(WindowAppearance::Dark | WindowAppearance::VibrantDark) => {
                UIUserInterfaceStyle::Dark
            }
            Some(_) => UIUserInterfaceStyle::Light,
            None => UIUserInterfaceStyle::Unspecified,
        });
        self.view_controller.setNeedsStatusBarAppearanceUpdate();
        self.notify_appearance_changed();
    }

    fn full_screen_changed(&self) {
        self.view_controller.setNeedsStatusBarAppearanceUpdate();
        self.view_controller
            .setNeedsUpdateOfHomeIndicatorAutoHidden();
        self.notify_insets_changed();
    }

    fn move_keyboard(&self, to: Move) {
        if let Some(height) = self.keyboard.go(&to, self.view.mtm()) {
            self.set_keyboard_height(height);
        }
        self.request_refresh();
    }

    /// Query the safe area insets from the UIView.
    ///
    /// Returns `(top, bottom, left, right)` in logical points.
    /// These represent the areas occupied by system UI (status bar,
    /// home indicator, camera notch) that content should avoid.
    fn safe_area_insets(&self) -> (f32, f32, f32, f32) {
        let insets = self.view.safeAreaInsets();
        // UIKit can leave the bar out after a turn, on a phone without a notch. Its height is 0 while it's hidden.
        let bar = self
            .window
            .windowScene()
            .and_then(|scene| scene.statusBarManager())
            .map_or(0., |bar| bar.statusBarFrame().size.height);
        (
            insets.top.max(bar) as f32,
            insets.bottom as f32,
            insets.left as f32,
            insets.right as f32,
        )
    }

    fn current_insets(&self) -> WindowInsets {
        let (top, bottom, left, right) = self.safe_area_insets();
        WindowInsets {
            safe_area: Edges {
                top: px(top),
                right: px(right),
                bottom: px(bottom),
                left: px(left),
            },
            ime: Edges {
                bottom: px(self.keyboard_height.get()),
                ..Default::default()
            },
            corner_radii: self.display_corner_radii(),
        }
    }

    fn display_corner_radii(&self) -> Corners<Pixels> {
        if !reports_corner_radii(&self.view) {
            return Corners::default();
        }
        let radius = |corner| px(self.view.effectiveRadiusForCorner(corner) as f32);
        Corners {
            top_left: radius(UIRectCorner::TopLeft),
            top_right: radius(UIRectCorner::TopRight),
            bottom_right: radius(UIRectCorner::BottomRight),
            bottom_left: radius(UIRectCorner::BottomLeft),
        }
    }

    fn notify_insets_changed(&self) {
        self.insets_changed_callback
            .with(|callback| callback(self.current_insets()));
    }

    fn notify_appearance_changed(&self) {
        self.view_controller.setNeedsStatusBarAppearanceUpdate();
        self.appearance_changed_callback.with(|callback| callback());
    }

    fn set_keyboard_height(&self, height: f32) {
        let height = height.max(0.);
        if (self.keyboard_height.get() - height).abs() <= 0.5 {
            return;
        }
        self.keyboard_height.set(height);
        if height <= 0. {
            self.keyboard_dismiss_touch.set(None);
        }
        self.notify_insets_changed();
    }

    /// Returns whether something in the window used it.
    pub(super) fn press_enter(&self) -> bool {
        let keystroke = Keystroke {
            key: "enter".to_owned(),
            ..Keystroke::default()
        };
        let down = KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        let pressed = self
            .input_callback
            .with(|callback| callback(PlatformInput::KeyDown(down)));
        self.input_callback
            .with(|callback| callback(PlatformInput::KeyUp(KeyUpEvent { keystroke })));
        pressed.is_some_and(|result| !result.propagate)
    }

    pub fn show_keyboard(&self) {
        self.text_input_view.set_keyboard_visible(true);
    }

    pub fn hide_keyboard(&self) {
        self.text_input_view.set_keyboard_visible(false);
    }

    pub(super) fn with_input_handler<R>(
        &self,
        callback: impl FnOnce(&mut PlatformInputHandler) -> R,
    ) -> Option<R> {
        self.input_handler.with(callback)
    }

    /// Notify the window when its UIKit scene becomes active or inactive.
    pub fn notify_active_status_change(&self, is_active: bool) {
        self.active_status_callback
            .with(|callback| callback(is_active));
    }

    pub(crate) fn notify_visibility_change(&self, visibility: WindowVisibility) {
        if self.visibility.replace(visibility) != visibility {
            // What was drawn before can be gone.
            self.force_next_frame.set(true);
            self.visibility_callback
                .with(|callback| callback(visibility));
        }
    }

    pub fn handle_layout_change(&self) {
        let view_bounds = self.view.bounds();
        let display = IosDisplay::from_screen(self.window.screen());
        if self.display_id.replace(display.id()) != display.id() {
            self.display_changed_callback.with(|callback| callback());
        }
        let scale = display.scale() as f64;

        let width = view_bounds.size.width as f32;
        let height = view_bounds.size.height as f32;
        let new_scale = scale as f32;

        let old_bounds = self.bounds.get();
        let old_scale = self.scale_factor.get();

        let new_size = size(px(width), px(height));
        self.notify_insets_changed();

        if old_bounds.size == new_size && (old_scale - new_scale).abs() < 0.01 {
            return;
        }

        log::debug!(
            "GPUI iOS: Layout changed — {:?} @{:.1}x → {:?} @{:.1}x",
            old_bounds.size,
            old_scale,
            new_size,
            new_scale,
        );

        // Update stored bounds (in logical pixels, matching GPUI convention).
        let new_bounds = Bounds {
            origin: Default::default(),
            size: new_size,
        };
        self.bounds.set(new_bounds);
        self.scale_factor.set(new_scale);
        // Update the Metal layer's contentsScale so the drawable has the
        // correct pixel dimensions.
        self.view.layer().setContentsScale(scale);

        let pixel_width = (width * new_scale) as i32;
        let pixel_height = (height * new_scale) as i32;
        self.renderer
            .lock()
            .update_drawable_size(size(DevicePixels(pixel_width), DevicePixels(pixel_height)));

        self.resize_callback
            .with(|callback| callback(new_size, new_scale));
        self.draw_with_layout();
    }

    /// While the phone turns, UIKit stretches the last picture to the new size. One that belongs to it has to be there
    /// in the same moment.
    fn draw_with_layout(&self) {
        if self.visibility.get() != WindowVisibility::Visible {
            return;
        }
        self.renderer.lock().set_presents_with_transaction(true);
        self.force_next_frame.set(true);
        self.render(true);
        self.renderer.lock().set_presents_with_transaction(false);
    }
}

pub(super) fn appearance_of(traits: &UITraitCollection) -> WindowAppearance {
    match unsafe { traits.userInterfaceStyle() } {
        UIUserInterfaceStyle::Dark => WindowAppearance::Dark,
        _ => WindowAppearance::Light,
    }
}

/// Whether UIKit can resolve corner configurations, which arrived in iOS 26.
fn reports_corner_radii(view: &UIView) -> bool {
    view.respondsToSelector(sel!(effectiveRadiusForCorner:))
}

impl Drop for IosWindow {
    fn drop(&mut self) {
        if let Some(platform) = self.platform.upgrade() {
            platform.application.unregister_window(&self.state);
        }
        let observers = std::mem::take(&mut *self.keyboard_observers.borrow_mut());
        for observer in observers {
            unsafe { NSNotificationCenter::defaultCenter().removeObserver((&*observer).as_ref()) };
        }

        self.forget_timed_frame();
        if let Some(layer) = self.view.layer().downcast_ref::<CAMetalLayer>() {
            set_display_light(layer, None);
        }

        *self.view_controller.ivars().0.borrow_mut() = Weak::new();
        *self.view.ivars().0.borrow_mut() = Weak::new();
        self.text_input_view.set_window(Weak::new());
        self.text_input_view.removeFromSuperview();
    }
}

impl HasWindowHandle for IosWindow {
    fn window_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError>
    {
        let view = NonNull::new(Retained::as_ptr(&self.view).cast_mut().cast::<c_void>())
            .ok_or(raw_window_handle::HandleError::Unavailable)?;
        let handle = UiKitWindowHandle::new(view);
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for IosWindow {
    fn display_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError>
    {
        let handle = UiKitDisplayHandle::new();
        Ok(unsafe { raw_window_handle::DisplayHandle::borrow_raw(handle.into()) })
    }
}

impl PlatformWindow for IosWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    fn is_maximized(&self) -> bool {
        true // iOS windows are always "maximized"
    }

    fn window_bounds(&self) -> WindowBounds {
        if self.is_full_screen.get() {
            WindowBounds::Fullscreen(self.bounds.get())
        } else {
            WindowBounds::Maximized(self.bounds.get())
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        self.bounds.get().size
    }

    fn resize(&mut self, _size: Size<Pixels>) {
        // iOS windows cannot be resized programmatically
    }

    fn scale_factor(&self) -> f32 {
        self.scale_factor.get()
    }

    fn appearance(&self) -> WindowAppearance {
        self.shown_appearance()
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(Rc::new(IosDisplay::from_screen(self.window.screen())))
    }

    fn on_display_changed(&self, callback: Box<dyn FnMut()>) {
        self.display_changed_callback.set(callback);
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.mouse_position.get()
    }

    fn modifiers(&self) -> Modifiers {
        self.modifiers.get()
    }

    fn capslock(&self) -> Capslock {
        // Would need to check UIKeyModifierFlags
        Capslock { on: false }
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.text_input_view
            .set_input_field(input_handler.focus_id());
        self.input_handler.set(input_handler);
        self.text_input_view.refresh_keyboard();
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        let handler = self.input_handler.take();
        self.text_input_view.refresh_keyboard();
        handler
    }

    fn prompt(
        &self,
        _level: PromptLevel,
        _msg: &str,
        _detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> Option<futures::channel::oneshot::Receiver<usize>> {
        None
    }

    fn activate(&self) {
        self.window.makeKeyAndVisible();
    }

    fn is_active(&self) -> bool {
        self.window.isKeyWindow()
    }

    fn is_hovered(&self) -> bool {
        // Hover isn't really applicable on iOS
        false
    }

    fn set_title(&mut self, _title: &str) {
        // iOS apps don't have window titles
    }

    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }

    fn set_background_appearance(&self, _background_appearance: WindowBackgroundAppearance) {
        // Could adjust view background color
    }

    fn minimize(&self) {
        // iOS apps cannot be minimized
    }

    fn zoom(&self) {
        // iOS apps cannot be zoomed
    }

    fn toggle_fullscreen(&self) {
        self.is_full_screen.set(!self.is_full_screen.get());
        // UIKit lays the window out for it, which comes back into the app.
        later(|platform| {
            platform
                .application
                .with_windows(IosWindowState::full_screen_changed)
        });
    }

    /// Whether the bars of the system are hidden. An app always has the whole screen.
    fn is_fullscreen(&self) -> bool {
        self.is_full_screen.get()
    }

    fn a11y_init(&self, callbacks: A11yCallbacks) {
        self.screen_reader
            .start(&self.view.clone().into_super(), callbacks);
    }

    fn a11y_tree_update(&self, update: accesskit::TreeUpdate) {
        self.screen_reader.update(update);
        self.request_refresh();
    }

    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        // The window's own callbacks hold the waker.
        let window = Rc::downgrade(&self.state);
        Some(Rc::new(move || {
            if let Some(window) = window.upgrade() {
                window.request_refresh();
            }
        }))
    }

    fn schedule_frame(&self) {
        self.request_refresh();
    }

    fn schedule_frame_after(&self, wait: Duration) -> bool {
        self.request_refresh_after(wait)
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.request_frame_callback.set(callback);
        self.request_refresh();
    }

    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.input_callback.set(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.active_status_callback.set(callback);
    }

    fn visibility(&self) -> WindowVisibility {
        self.visibility.get()
    }

    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.visibility_callback.set(callback);
    }

    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.hover_status_callback.set(callback);
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.resize_callback.set(callback);
    }

    fn on_moved(&self, callback: Box<dyn FnMut()>) {
        self.moved_callback.set(callback);
    }

    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) {
        self.should_close_callback.set(callback);
    }

    fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {
        self.hit_test_callback.set(callback);
    }

    fn on_close(&self, callback: Box<dyn FnOnce()>) {
        self.close_callback.set(callback);
    }

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        self.appearance_changed_callback.set(callback);
    }

    fn draw(&self, scene: &Scene) {
        self.follow_display();
        self.renderer.lock().draw(scene);
        if let Some(frames) = self.frames() {
            frames.did_present();
        }
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.renderer.lock().sprite_atlas().clone()
    }

    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        None
    }

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {
        // iOS handles IME positioning automatically
    }

    fn insets(&self) -> WindowInsets {
        self.current_insets()
    }

    fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>) {
        self.insets_changed_callback.set(callback);
    }

    fn show_soft_keyboard(&self) {
        self.show_keyboard();
    }

    fn hide_soft_keyboard(&self) {
        self.hide_keyboard();
    }

    fn text_input_state_changed(&self, change: TextInputStateChange) {
        self.text_input_view.state_changed(change);
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        self.text_input_view.set_configuration(&configuration);
    }
}
