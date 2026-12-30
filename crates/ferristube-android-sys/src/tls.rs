use anyhow::Result;
use jni_of_tls::objects::JObject;
use jni_of_tls::{Env, JavaVM};

pub fn prepare() -> Result<()> {
    let context = ndk_context::android_context();
    // SAFETY: the pointers are Android's own, and live as long as the process.
    let vm = unsafe { JavaVM::from_raw(context.vm().cast()) };
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), jni_of_tls::errors::Error> {
        // SAFETY: as above. It's a global reference, so nothing is deleted with this one.
        let app = unsafe { JObject::from_raw(env, context.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, app)
    })?;
    Ok(())
}
