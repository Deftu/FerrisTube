// Changed for FerrisTube. See PATCHES.md.
//! The methods of `dev.deftu.gpui.Native`. Java calls all of them on the main thread.

use super::{
    environment::{self, Environment},
    headroom,
    host::{self, Host},
    logging,
    native_window::NativeWindow,
    platform::{self, Attached},
    surface::ViewId,
    text_edits,
    text_session::TextSession,
    touch::Phase,
    window::{KeyInput, WindowInner},
};
use gpui::{
    AppLifecyclePhase, ApplicationHandle, Corners, DevicePixels, Edges, Pixels, TextSizes, WindowInsets, px, size,
};
use jni::{
    JNIEnv, JavaVM, NativeMethod,
    objects::{JClass, JFloatArray, JIntArray, JObject, JString},
    sys::{JNI_ERR, JNI_VERSION_1_6, jboolean, jfloat, jint, jintArray, jlong, jstring},
};
use std::{
    cell::RefCell,
    ffi::{c_int, c_void},
    ptr::null_mut,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

const CLASS: &str = "dev/deftu/gpui/Native";

static MAIN: OnceLock<fn() -> ApplicationHandle> = OnceLock::new();

thread_local! {
    static APP: RefCell<Option<ApplicationHandle>> = const { RefCell::new(None) };
}

/// The body of the `JNI_OnLoad` that [`crate::android_main`] makes.
///
/// # Safety
///
/// `vm` must be the `JavaVM` pointer that Android passed to this library's `JNI_OnLoad`.
#[doc(hidden)]
pub unsafe fn on_load(vm: *mut c_void, main: fn() -> ApplicationHandle) -> i32 {
    logging::init_panic_hook();
    MAIN.set(main).ok();
    // SAFETY: the caller passes Android's JavaVM pointer.
    match unsafe { register(vm) } {
        Ok(()) => JNI_VERSION_1_6,
        Err(error) => {
            // There is no logger yet.
            logging::write(
                ndk_sys::android_LogPriority::ANDROID_LOG_ERROR.0 as c_int,
                &format!("could not register the methods of {CLASS}: {error:#}"),
            );
            JNI_ERR
        }
    }
}

/// # Safety
///
/// As for [`on_load`].
unsafe fn register(vm: *mut c_void) -> anyhow::Result<()> {
    // SAFETY: the caller passes Android's JavaVM pointer.
    let vm = unsafe { JavaVM::from_raw(vm.cast()) }?;
    let mut env = vm.get_env()?;
    let method = |name: &str, signature: &str, function: *mut c_void| NativeMethod {
        name: name.into(),
        sig: signature.into(),
        fn_ptr: function,
    };
    env.register_native_methods(
        CLASS,
        &[
            method("start", "(Landroid/content/Context;)V", start as *mut c_void),
            method("environment", "(ZF[FFI)V", environment as *mut c_void),
            method("lifecycle", "(I)V", lifecycle as *mut c_void),
            method("headroom", "(IF)V", display_headroom as *mut c_void),
            method("memoryWarning", "()V", memory_warning as *mut c_void),
            method(
                "surfaceChanged",
                "(Ldev/deftu/gpui/GpuiView;ILandroid/view/Surface;IIF)V",
                surface_changed as *mut c_void,
            ),
            method("surfaceDestroyed", "(I)V", surface_destroyed as *mut c_void),
            method("frame", "(IJ)Z", frame as *mut c_void),
            method("drawNow", "(I)Z", draw_now as *mut c_void),
            method("touch", "(IIIFFI)V", touch as *mut c_void),
            method("scroll", "(IFFFFF)V", scroll as *mut c_void),
            method("hover", "(IZFF)V", hover as *mut c_void),
            method("key", "(IZIIIIZ)Z", key as *mut c_void),
            method("insets", "(IFIIIII[I)V", insets as *mut c_void),
            method("accessibility", "(Z)V", accessibility as *mut c_void),
            method("backStarted", "(IFF)Z", back_started as *mut c_void),
            method("backProgressed", "(IF)V", back_progressed as *mut c_void),
            method("backEnded", "(IZ)V", back_ended as *mut c_void),
            method("inputConfiguration", "()[I", input_configuration as *mut c_void),
            method("inputState", "()[I", input_state as *mut c_void),
            method("inputText", "(II)Ljava/lang/String;", input_text as *mut c_void),
            method("inputCommit", "(Ljava/lang/String;I)V", input_commit as *mut c_void),
            method("inputCompose", "(Ljava/lang/String;I)V", input_compose as *mut c_void),
            method("inputComposeRegion", "(II)V", input_compose_region as *mut c_void),
            method("inputFinishComposing", "()V", input_finish_composing as *mut c_void),
            method("inputDelete", "(IIZ)V", input_delete as *mut c_void),
            method("inputSelect", "(II)V", input_select as *mut c_void),
        ],
    )?;
    host::set_vm(vm);
    Ok(())
}

fn window(view_id: jint) -> Option<Rc<WindowInner>> {
    platform::with_current(|state| state.window_of(ViewId(view_id))).flatten()
}

fn with_text<R>(use_text: impl FnOnce(&TextSession) -> R) -> Option<R> {
    let window = platform::with_current(|state| state.window()).flatten()?;
    Some(use_text(&window.text))
}

extern "system" fn start(mut env: JNIEnv<'_>, _class: JClass<'_>, context: JObject<'_>) {
    // The app outlives its activities.
    if APP.with_borrow(Option::is_some) {
        return;
    }
    let Some(main) = MAIN.get() else {
        return;
    };
    if let Err(error) = share_context(&mut env, &context) {
        log::error!("keeping the app's context: {error:#}");
        return;
    }
    let app = main();
    logging::init_logger_unless_set();
    APP.set(Some(app));
}

/// Other crates find Java and the app's context through `ndk-context`.
fn share_context(env: &mut JNIEnv<'_>, context: &JObject<'_>) -> anyhow::Result<()> {
    let context = env.new_global_ref(context)?;
    // SAFETY: both pointers stay valid, because the reference is never given up. This runs once.
    unsafe {
        ndk_context::initialize_android_context(
            env.get_java_vm()?.get_java_vm_pointer().cast(),
            context.as_obj().as_raw().cast(),
        );
    }
    std::mem::forget(context);
    Ok(())
}

extern "system" fn environment(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    is_dark: jboolean,
    font_scale: jfloat,
    text_sizes: JFloatArray<'_>,
    refresh_rate: jfloat,
    long_press_millis: jint,
) {
    let mut sizes = TextSizes::SAMPLES;
    let text_sizes = match env.get_float_array_region(&text_sizes, 0, &mut sizes) {
        // The way through the display's density doesn't bring back quite the same numbers.
        Ok(()) if font_scale != 1.0 => TextSizes::new(sizes),
        Ok(()) => TextSizes::USUAL,
        Err(error) => {
            log::warn!("the sizes of text: {error}");
            env.exception_clear().ok();
            TextSizes::linear(font_scale)
        }
    };
    let before = environment::replace(Environment {
        is_dark: is_dark != 0,
        font_scale,
        text_sizes,
        refresh_rate,
        long_press: Duration::from_millis(long_press_millis.max(0) as u64),
    });
    platform::with_current(|state| state.environment_changed(before));
}

extern "system" fn lifecycle(_env: JNIEnv<'_>, _class: JClass<'_>, phase: jint) {
    let phase = match phase {
        0 => AppLifecyclePhase::Active,
        1 => AppLifecyclePhase::Inactive,
        2 => AppLifecyclePhase::Background,
        3 => AppLifecyclePhase::Foreground,
        _ => AppLifecyclePhase::Disconnected,
    };
    platform::with_current(|state| state.lifecycle(phase));
}

extern "system" fn display_headroom(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint, headroom: jfloat) {
    headroom::report((headroom >= 1.0).then_some(headroom));
    if let Some(window) = window(view_id) {
        window.headroom_changed();
    }
}

extern "system" fn memory_warning(_env: JNIEnv<'_>, _class: JClass<'_>) {
    platform::with_current(|state| state.memory_warning());
}

extern "system" fn surface_changed(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    view: JObject<'_>,
    view_id: jint,
    surface: JObject<'_>,
    width: jint,
    height: jint,
    scale_factor: jfloat,
) {
    // SAFETY: `env` and `surface` are valid during this call. The result is a reference of our own.
    let native = unsafe { ndk_sys::ANativeWindow_fromSurface(env.get_raw().cast(), surface.as_raw().cast()) };
    let Some(native) = NativeWindow::from_owned(native) else {
        log::error!("the surface has no native window");
        return;
    };
    match Host::new(&env, &view) {
        Ok(host) => {
            let attached =
                Attached { native, size: size(DevicePixels(width), DevicePixels(height)), scale_factor, host };
            platform::with_current(|state| state.attach(ViewId(view_id), attached));
        }
        Err(error) => log::error!("keeping the view: {error:#}"),
    }
}

extern "system" fn surface_destroyed(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint) {
    platform::with_current(|state| state.surface_destroyed(ViewId(view_id)));
}

extern "system" fn frame(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint, vsync_nanos: jlong) -> jboolean {
    window(view_id).is_some_and(|window| window.frame(vsync_nanos)).into()
}

extern "system" fn draw_now(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint) -> jboolean {
    window(view_id).is_some_and(|window| window.draw_now()).into()
}

extern "system" fn touch(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    view_id: jint,
    phase: jint,
    pointer_id: jint,
    x: jfloat,
    y: jfloat,
    // In milliseconds, as Java's clock isn't this one.
    age: jint,
) {
    let phase = Phase::from_code(phase);
    let now = Instant::now();
    let time = now.checked_sub(Duration::from_millis(age.max(0) as u64)).unwrap_or(now);
    platform::with_current(|state| state.touch(ViewId(view_id), phase, pointer_id, (x, y), time));
}

extern "system" fn scroll(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    view_id: jint,
    x: jfloat,
    y: jfloat,
    right: jfloat,
    up: jfloat,
    notch: jfloat,
) {
    platform::with_current(|state| state.scroll(ViewId(view_id), (x, y), (right, up), notch));
}

extern "system" fn hover(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    view_id: jint,
    is_inside: jboolean,
    x: jfloat,
    y: jfloat,
) {
    platform::with_current(|state| state.hover(ViewId(view_id), is_inside != 0, (x, y)));
}

extern "system" fn key(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    view_id: jint,
    is_down: jboolean,
    code: jint,
    meta_state: jint,
    character: jint,
    plain_character: jint,
    is_repeat: jboolean,
) -> jboolean {
    let key =
        KeyInput { is_down: is_down != 0, code, meta_state, character, plain_character, is_repeat: is_repeat != 0 };
    let is_used = platform::with_current(|state| state.key(ViewId(view_id), key));
    is_used.unwrap_or(false).into()
}

extern "system" fn insets(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    view_id: jint,
    scale_factor: jfloat,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
    keyboard: jint,
    corner_radii: JIntArray<'_>,
) {
    let mut radii = [0; 4];
    if let Err(error) = env.get_int_array_region(&corner_radii, 0, &mut radii) {
        log::error!("reading the corners: {error:#}");
    }
    let logical = |pixels: jint| -> Pixels { px(pixels as f32 / scale_factor) };
    let insets = WindowInsets {
        safe_area: Edges { top: logical(top), right: logical(right), bottom: logical(bottom), left: logical(left) },
        ime: Edges { bottom: logical(keyboard), ..Edges::default() },
        corner_radii: Corners {
            top_left: logical(radii[0]),
            top_right: logical(radii[1]),
            bottom_right: logical(radii[2]),
            bottom_left: logical(radii[3]),
        },
    };
    platform::with_current(|state| state.set_insets(ViewId(view_id), insets));
}

extern "system" fn accessibility(_env: JNIEnv<'_>, _class: JClass<'_>, is_on: jboolean) {
    let state = platform::with_current(|state| (state.window(), state.host()));
    if let Some((Some(window), host)) = state
        && is_on == 0
    {
        window.screen_reader.stop(host.as_ref());
    }
}

extern "system" fn back_started(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint, x: jfloat, y: jfloat) -> jboolean {
    window(view_id).is_some_and(|window| window.back_started(x, y)).into()
}

extern "system" fn back_progressed(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint, progress: jfloat) {
    if let Some(window) = window(view_id) {
        window.back_progressed(progress);
    }
}

extern "system" fn back_ended(_env: JNIEnv<'_>, _class: JClass<'_>, view_id: jint, is_committed: jboolean) {
    if let Some(window) = window(view_id) {
        window.back_ended(is_committed != 0);
    }
}

fn int_array(env: &JNIEnv<'_>, numbers: Option<&[jint]>) -> jintArray {
    let Some(numbers) = numbers else {
        return null_mut();
    };
    let array = env.new_int_array(numbers.len() as jint).and_then(|array| {
        env.set_int_array_region(&array, 0, numbers)?;
        Ok(array.into_raw())
    });
    array.unwrap_or(null_mut())
}

extern "system" fn input_configuration(env: JNIEnv<'_>, _class: JClass<'_>) -> jintArray {
    let settings = with_text(TextSession::settings_for_keyboard).flatten();
    int_array(&env, settings.as_ref().map(|settings| settings.as_slice()))
}

extern "system" fn input_state(env: JNIEnv<'_>, _class: JClass<'_>) -> jintArray {
    let state = with_text(TextSession::state).flatten();
    int_array(&env, state.as_ref().map(|state| state.as_slice()))
}

extern "system" fn input_text(env: JNIEnv<'_>, _class: JClass<'_>, start: jint, end: jint) -> jstring {
    let text =
        with_text(|text| text.with_field(|field| text_edits::text(field, start, end))).flatten().unwrap_or_default();
    env.new_string(text).map_or(null_mut(), |text| text.into_raw())
}

fn edit_with(env: &mut JNIEnv<'_>, text: &JString<'_>, edit: impl FnOnce(&TextSession, String)) {
    match env.get_string(text) {
        Ok(text) => {
            let text = String::from(text);
            with_text(|session| edit(session, text));
        }
        Err(error) => log::error!("reading the keyboard's text: {error:#}"),
    }
}

extern "system" fn input_commit(mut env: JNIEnv<'_>, _class: JClass<'_>, text: JString<'_>, cursor: jint) {
    edit_with(&mut env, &text, |session, text| {
        session.edit(|field| text_edits::commit(field, &text, cursor));
    });
}

extern "system" fn input_compose(mut env: JNIEnv<'_>, _class: JClass<'_>, text: JString<'_>, cursor: jint) {
    edit_with(&mut env, &text, |session, text| {
        session.edit(|field| text_edits::compose(field, &text, cursor));
    });
}

extern "system" fn input_compose_region(_env: JNIEnv<'_>, _class: JClass<'_>, start: jint, end: jint) {
    with_text(|session| session.edit(|field| text_edits::compose_region(field, start, end)));
}

extern "system" fn input_finish_composing(_env: JNIEnv<'_>, _class: JClass<'_>) {
    with_text(|session| session.edit(|field| field.unmark_text()));
}

extern "system" fn input_delete(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    before: jint,
    after: jint,
    in_code_points: jboolean,
) {
    with_text(|session| {
        session.edit(|field| text_edits::delete_around(field, before, after, in_code_points != 0));
    });
}

extern "system" fn input_select(_env: JNIEnv<'_>, _class: JClass<'_>, start: jint, end: jint) {
    with_text(|session| session.edit(|field| text_edits::select(field, start, end)));
}
