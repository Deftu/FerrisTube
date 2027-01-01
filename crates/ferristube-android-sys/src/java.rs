use std::collections::HashMap;

use anyhow::{Context, Result, anyhow};
use jni::errors::{Error, Result as JniResult};
use jni::objects::{GlobalRef, JClass, JIntArray, JObject, JString, JThrowable, JValue, JValueOwned};
use jni::{JNIEnv, JavaVM};
use parking_lot::Mutex;

const PACKAGE: &str = "dev.deftu.ferristube";
// References that a call can leave behind before they're cleaned up.
const REFERENCES: i32 = 16;

// Looked up once: a thread that Rust started only sees Android's own classes, so the app's class loader finds them.
static CLASSES: Mutex<Option<HashMap<&'static str, GlobalRef>>> = Mutex::new(None);

pub enum Argument<'a> {
    Text(&'a str),
    // Null without a text.
    MaybeText(Option<&'a str>),
    Bytes(&'a [u8]),
    Int(i32),
    Long(i64),
    Float(f32),
    Bool(bool),
}

impl Argument<'_> {
    fn signature(&self) -> &'static str {
        match self {
            Self::Text(_) | Self::MaybeText(_) => "Ljava/lang/String;",
            Self::Bytes(_) => "[B",
            Self::Int(_) => "I",
            Self::Long(_) => "J",
            Self::Float(_) => "F",
            Self::Bool(_) => "Z",
        }
    }

    fn value<'local>(&self, env: &mut JNIEnv<'local>) -> JniResult<JValueOwned<'local>> {
        Ok(match *self {
            Self::Text(text) => JValueOwned::Object(env.new_string(text)?.into()),
            Self::MaybeText(None) => JValueOwned::Object(JObject::null()),
            Self::MaybeText(Some(text)) => JValueOwned::Object(env.new_string(text)?.into()),
            Self::Bytes(bytes) => JValueOwned::Object(env.byte_array_from_slice(bytes)?.into()),
            Self::Int(number) => JValueOwned::Int(number),
            Self::Long(number) => JValueOwned::Long(number),
            Self::Float(number) => JValueOwned::Float(number),
            Self::Bool(is_so) => JValueOwned::Bool(is_so.into()),
        })
    }
}

// Runs this with Java's environment for the thread and the app's context. What Java throws becomes an error.
pub fn with_env<R>(run: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> JniResult<R>) -> Result<R> {
    let android = ndk_context::android_context();
    // SAFETY: Android's own pointer, which lives as long as the process.
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }?;
    let mut env = vm.attach_current_thread_permanently()?;
    // SAFETY: a global reference that is never deleted.
    let app = unsafe { JObject::from_raw(android.context().cast()) };
    let mut result = None;
    let framed = env.with_local_frame(REFERENCES, |env| -> JniResult<()> {
        result = Some(run(env, &app));
        Ok(())
    });
    if let Some(thrown) = thrown(&mut env)? {
        return Err(anyhow!(thrown));
    }
    framed?;
    Ok(result.context("the call never ran")??)
}

fn thrown(env: &mut JNIEnv<'_>) -> JniResult<Option<String>> {
    if !env.exception_check()? {
        return Ok(None);
    }
    let thrown: JThrowable<'_> = env.exception_occurred()?;
    env.exception_clear()?;
    let text = env.call_method(&thrown, "toString", "()Ljava/lang/String;", &[])?.l()?;
    Ok(Some(env.get_string(&JString::from(text))?.into()))
}

pub fn class(env: &mut JNIEnv<'_>, app: &JObject<'_>, name: &'static str) -> JniResult<GlobalRef> {
    if let Some(class) = CLASSES.lock().as_ref().and_then(|classes| classes.get(name)) {
        return Ok(class.clone());
    }
    let loader = env.call_method(app, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let full = env.new_string(format!("{PACKAGE}.{name}"))?;
    let class = env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[(&full).into()])?;
    let class = env.new_global_ref(class.l()?)?;
    CLASSES.lock().get_or_insert_default().insert(name, class.clone());
    Ok(class)
}

fn call<R>(
    class_name: &'static str,
    method: &str,
    returns: &str,
    arguments: &[Argument<'_>],
    read: impl FnOnce(&mut JNIEnv<'_>, JValueOwned<'_>) -> JniResult<R>,
) -> Result<R> {
    let signature = arguments.iter().map(Argument::signature).collect::<String>();
    with_env(|env, app| {
        let class = class(env, app, class_name)?;
        let context = JValueOwned::Object(env.new_local_ref(app)?);
        let mut owned = vec![context];
        for argument in arguments {
            owned.push(argument.value(env)?);
        }
        let values: Vec<JValue<'_, '_>> = owned.iter().map(JValueOwned::borrow).collect();
        let signature = format!("(Landroid/content/Context;{signature}){returns}");
        let class: &JClass<'_> = class.as_obj().into();
        let value = env.call_static_method(class, method, signature, &values)?;
        read(env, value)
    })
    .with_context(|| format!("{class_name}.{method}"))
}

// Calls a static method of a class in our own package. All of them take the app's context first.
pub fn call_static(class: &'static str, method: &str, arguments: &[Argument<'_>]) -> Result<()> {
    call(class, method, "V", arguments, |_, _| Ok(()))
}

pub fn call_static_bool(class: &'static str, method: &str, arguments: &[Argument<'_>]) -> Result<bool> {
    call(class, method, "Z", arguments, |_, value| value.z())
}

pub fn call_static_long(class: &'static str, method: &str, arguments: &[Argument<'_>]) -> Result<i64> {
    call(class, method, "J", arguments, |_, value| value.j())
}

pub fn call_static_text(class: &'static str, method: &str, arguments: &[Argument<'_>]) -> Result<Option<String>> {
    call(class, method, "Ljava/lang/String;", arguments, |env, value| {
        let text = value.l()?;
        if text.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(text))?.into()))
    })
}

pub fn call_static_bytes(class: &'static str, method: &str, arguments: &[Argument<'_>]) -> Result<Option<Vec<u8>>> {
    call(class, method, "[B", arguments, |env, value| {
        let bytes = value.l()?;
        if bytes.is_null() {
            return Ok(None);
        }
        env.convert_byte_array(jni::objects::JByteArray::from(bytes)).map(Some)
    })
}

pub fn call_static_ints(class: &'static str, method: &str) -> Result<Vec<i32>> {
    call(class, method, "[I", &[], |env, value| {
        let numbers = JIntArray::from(value.l()?);
        if numbers.is_null() {
            return Err(Error::NullPtr("the numbers"));
        }
        let mut found = vec![0; env.get_array_length(&numbers)? as usize];
        env.get_int_array_region(&numbers, 0, &mut found)?;
        Ok(found)
    })
}
