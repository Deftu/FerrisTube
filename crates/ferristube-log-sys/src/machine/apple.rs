use std::ffi::CStr;
use std::ptr::null_mut;

pub fn name() -> String {
    let system = if cfg!(target_os = "ios") { "iOS" } else { "macOS" };
    let text = |name| text(name).unwrap_or_default();
    format!("{system} {} ({}), {}", text(c"kern.osproductversion"), text(c"kern.osversion"), model())
}

// On an iPhone, `hw.model` is the name of the board inside.
fn model() -> String {
    text(if cfg!(target_os = "ios") { c"hw.machine" } else { c"hw.model" }).unwrap_or_default()
}

pub fn processor() -> Option<String> {
    text(c"machdep.cpu.brand_string")
}

pub fn memory() -> Option<u64> {
    let bytes = value(c"hw.memsize")?;
    Some(u64::from_ne_bytes(bytes.try_into().ok()?))
}

fn text(name: &CStr) -> Option<String> {
    let bytes = value(name)?;
    let text = CStr::from_bytes_until_nul(&bytes).ok()?.to_string_lossy().into_owned();
    Some(text).filter(|text| !text.is_empty())
}

fn value(name: &CStr) -> Option<Vec<u8>> {
    let mut len = 0;
    // SAFETY: without a place for the value, it only says how long it is.
    let asked = unsafe { libc::sysctlbyname(name.as_ptr(), null_mut(), &mut len, null_mut(), 0) };
    if asked != 0 {
        return None;
    }
    let mut value = vec![0_u8; len];
    // SAFETY: it writes at most `len` bytes, which is how many there are.
    let asked = unsafe { libc::sysctlbyname(name.as_ptr(), value.as_mut_ptr().cast(), &mut len, null_mut(), 0) };
    value.truncate(len);
    (asked == 0).then_some(value)
}
