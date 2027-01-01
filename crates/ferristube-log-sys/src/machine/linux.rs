#[cfg(target_os = "linux")]
use std::env::var;
use std::fs::read_to_string;

#[cfg(target_os = "linux")]
pub fn name() -> String {
    // In a Flatpak, the usual one is about the runtime.
    let about = ["/run/host/os-release", "/etc/os-release"].iter().find_map(|path| read_to_string(path).ok());
    let pretty = about.as_deref().and_then(|about| value(about, "PRETTY_NAME", '='));
    let pretty = pretty.unwrap_or("Linux").trim_matches('"').to_owned();
    let kernel = read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let desktop = var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown desktop".into());
    let session = var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown session".into());
    format!("{pretty}, kernel {}, {desktop}, {session}", kernel.trim())
}

#[cfg(target_os = "android")]
pub fn name() -> String {
    let property = |name| property(name).unwrap_or_default();
    let (version, level) = (property(c"ro.build.version.release"), property(c"ro.build.version.sdk"));
    let (maker, model) = (property(c"ro.product.manufacturer"), property(c"ro.product.model"));
    format!("Android {version} (API {level}), {maker} {model}")
}

#[cfg(target_os = "android")]
fn property(name: &std::ffi::CStr) -> Option<String> {
    let mut value = [0_u8; libc::PROP_VALUE_MAX as usize];
    // SAFETY: the name ends with a zero, and no value is longer than this.
    let len = unsafe { libc::__system_property_get(name.as_ptr(), value.as_mut_ptr().cast()) };
    let value = value.get(..usize::try_from(len).ok()?)?;
    Some(String::from_utf8_lossy(value).into_owned())
}

#[cfg(target_os = "linux")]
pub fn processor() -> Option<String> {
    let about = read_to_string("/proc/cpuinfo").ok()?;
    value(&about, "model name", ':').map(str::to_owned)
}

#[cfg(target_os = "android")]
pub fn processor() -> Option<String> {
    let parts = [c"ro.soc.manufacturer", c"ro.soc.model"].map(|name| property(name).unwrap_or_default());
    Some(parts.join(" ")).filter(|name| !name.trim().is_empty()).or_else(|| property(c"ro.board.platform"))
}

pub fn memory() -> Option<u64> {
    let about = read_to_string("/proc/meminfo").ok()?;
    let kilobytes: u64 = value(&about, "MemTotal", ':')?.split(' ').next()?.parse().ok()?;
    Some(kilobytes << 10)
}

fn value<'a>(text: &'a str, name: &str, between: char) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(between)?;
        (key.trim() == name).then(|| value.trim())
    })
}
