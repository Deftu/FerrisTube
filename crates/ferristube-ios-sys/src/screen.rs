use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{UIApplication, UIViewController, UIWindowScene};

// Never right away, not even on the main thread: UIKit can lay out the window during a call, and GPUI, which most calls
// come from, isn't ready for that before it's done.
pub fn on_main(work: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        work(MainThreadMarker::new().expect("the main queue runs on the main thread"));
    });
}

pub fn window_scene(main: MainThreadMarker) -> Option<Retained<UIWindowScene>> {
    let scenes = UIApplication::sharedApplication(main).connectedScenes();
    scenes.iter().find_map(|scene| scene.downcast::<UIWindowScene>().ok())
}

// GPUI's own, which has the app in it.
pub fn root_controller(main: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let windows = window_scene(main)?.windows();
    let window = windows.iter().find(|window| window.isKeyWindow()).or_else(|| windows.firstObject())?;
    window.rootViewController()
}

// What lies over everything else, and the only one that can show something more.
pub fn top_controller(main: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let mut top = root_controller(main)?;
    while let Some(over) = top.presentedViewController().filter(|over| !over.isBeingDismissed()) {
        top = over;
    }
    Some(top)
}

pub fn present(controller: &UIViewController, main: MainThreadMarker) -> bool {
    let Some(top) = top_controller(main) else {
        log::warn!("the app has no window to show something over");
        return false;
    };
    top.presentViewController_animated_completion(controller, true, None);
    true
}
