use windows::Win32::System::SystemInformation::{
    GlobalMemoryStatusEx, IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_ARM64, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
use windows_registry::LOCAL_MACHINE;

const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const PROCESSOR: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
// The registry goes on calling it Windows 10.
const FIRST_OF_WINDOWS_11: u32 = 22000;

pub fn name() -> String {
    let Ok(version) = LOCAL_MACHINE.open(VERSION) else { return "Windows".into() };
    let text = |name| version.get_string(name).unwrap_or_default();
    let build = text("CurrentBuildNumber");
    let mut product = text("ProductName");
    if build.parse().is_ok_and(|build: u32| build >= FIRST_OF_WINDOWS_11) {
        product = product.replace("Windows 10", "Windows 11");
    }
    let patch = version.get_u32("UBR").unwrap_or_default();
    let on_arm = if is_on_arm() { ", on ARM" } else { "" };
    format!("{product} {} ({build}.{patch}){on_arm}", text("DisplayVersion"))
}

fn is_on_arm() -> bool {
    let (mut process, mut machine) = (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
    // SAFETY: both are written by the call, and the process is this one.
    let asked = unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut machine)) };
    asked.is_ok() && machine == IMAGE_FILE_MACHINE_ARM64
}

pub fn processor() -> Option<String> {
    LOCAL_MACHINE.open(PROCESSOR).ok()?.get_string("ProcessorNameString").ok()
}

pub fn memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says how large it is.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.ullTotalPhys)
}
