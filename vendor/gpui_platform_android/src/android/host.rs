use accesskit_android::InjectingAdapter;
use anyhow::{Context as _, Result};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JString, JValue},
};
use std::sync::OnceLock;

static VM: OnceLock<JavaVM> = OnceLock::new();

pub(crate) fn set_vm(vm: JavaVM) {
    VM.set(vm).ok();
}

/// The `GpuiView` on screen, for what only Java can do. For the main thread. None of its methods calls back
/// into Rust before it returns.
#[derive(Clone)]
pub(crate) struct Host(GlobalRef);

impl Host {
    pub(crate) fn new(env: &JNIEnv<'_>, view: &JObject<'_>) -> Result<Self> {
        Ok(Self(env.new_global_ref(view)?))
    }

    fn with_env<R>(run: impl FnOnce(&mut JNIEnv<'_>) -> jni::errors::Result<R>) -> Result<R> {
        let vm = VM.get().context("the library isn't loaded by Java")?;
        let mut env = vm.attach_current_thread_permanently()?;
        // Local references would otherwise pile up until Java gets the main thread back.
        let mut result = None;
        let framed = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
            result = Some(run(env));
            Ok(())
        });
        if env.exception_check()? {
            env.exception_describe()?;
            env.exception_clear()?;
        }
        framed?;
        Ok(result.context("the call never ran")??)
    }

    fn call(&self, name: &str, signature: &str, arguments: &[JValue<'_, '_>]) {
        let called = Self::with_env(|env| env.call_method(&self.0, name, signature, arguments).map(|_| ()));
        if let Err(error) = called {
            log::error!("GpuiView.{name}: {error:#}");
        }
    }

    pub(crate) fn request_frame(&self) {
        self.call("requestFrame", "()V", &[]);
    }

    /// At the first refresh after this time, unless another request brings a frame sooner.
    pub(crate) fn request_frame_after(&self, millis: i64) {
        self.call("requestFrameAfter", "(J)V", &[millis.into()]);
    }

    pub(crate) fn show_keyboard(&self) {
        self.call("showKeyboard", "()V", &[]);
    }

    pub(crate) fn hide_keyboard(&self) {
        self.call("hideKeyboard", "()V", &[]);
    }

    pub(crate) fn restart_input(&self) {
        self.call("restartInput", "()V", &[]);
    }

    pub(crate) fn sync_input(&self) {
        self.call("syncInput", "()V", &[]);
    }

    pub(crate) fn set_back_enabled(&self, is_enabled: bool) {
        self.call("setBackEnabled", "(Z)V", &[is_enabled.into()]);
    }

    pub(crate) fn set_bars(&self, are_hidden: bool, has_dark_content: bool) {
        self.call("setBars", "(ZZ)V", &[are_hidden.into(), has_dark_content.into()]);
    }

    /// From any thread, unlike the others.
    pub(crate) fn set_awake(&self, is_awake: bool) {
        self.call("setAwake", "(Z)V", &[is_awake.into()]);
    }

    pub(crate) fn keep_gestures(&self, [left, top, right, bottom]: [i32; 4]) {
        let sides = [left.into(), top.into(), right.into(), bottom.into()];
        self.call("keepGestures", "(IIII)V", &sides);
    }

    /// The adapter puts itself into the view.
    pub(crate) fn screen_reader_adapter(
        &self,
        activation: impl accesskit::ActivationHandler + Send + 'static,
        action: impl accesskit::ActionHandler + Send + 'static,
    ) -> Result<InjectingAdapter> {
        Self::with_env(|env| Ok(InjectingAdapter::new(env, &self.0, activation, action)))
    }

    pub(crate) fn set_pointer(&self, kind: i32) {
        self.call("setPointer", "(I)V", &[kind.into()]);
    }

    pub(crate) fn leave(&self) {
        self.call("leave", "()V", &[]);
    }

    fn call_with_text(&self, name: &str, text: &str) {
        let called = Self::with_env(|env| {
            let text = env.new_string(text)?;
            env.call_method(&self.0, name, "(Ljava/lang/String;)V", &[(&text).into()]).map(|_| ())
        });
        if let Err(error) = called {
            log::error!("GpuiView.{name}: {error:#}");
        }
    }

    pub(crate) fn open_url(&self, url: &str) {
        self.call_with_text("openUrl", url);
    }

    pub(crate) fn write_clipboard(&self, text: &str) {
        self.call_with_text("writeClipboard", text);
    }

    pub(crate) fn read_clipboard(&self) -> Option<String> {
        let read = Self::with_env(|env| {
            let text = env.call_method(&self.0, "readClipboard", "()Ljava/lang/String;", &[])?.l()?;
            if text.is_null() {
                return Ok(None);
            }
            env.get_string(&JString::from(text)).map(|text| Some(text.into()))
        });
        read.inspect_err(|error| log::error!("GpuiView.readClipboard: {error:#}")).ok().flatten()
    }
}

/// Runs `use_manager` with the app's asset manager. On any thread, once the first activity is there.
pub(crate) fn with_asset_manager<R>(use_manager: impl FnOnce(*mut ndk_sys::AAssetManager) -> R) -> Result<R> {
    Host::with_env(|env| {
        // SAFETY: a global reference to the app's context, which is kept before the app starts and never deleted.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        let assets = env.call_method(&context, "getAssets", "()Landroid/content/res/AssetManager;", &[])?.l()?;
        // SAFETY: both pointers are valid here, and the Java object outlives the use of its native half.
        let manager = unsafe { ndk_sys::AAssetManager_fromJava(env.get_raw().cast(), assets.as_raw().cast()) };
        Ok(use_manager(manager))
    })
}
