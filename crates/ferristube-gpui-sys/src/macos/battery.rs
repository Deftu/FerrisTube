use objc2_io_kit::{IOPSCopyPowerSourcesInfo, IOPSGetProvidingPowerSourceType};

// What IOKit calls it.
const BATTERY: &str = "Battery Power";

pub fn is_on_battery() -> bool {
    let sources = IOPSCopyPowerSourcesInfo();
    // SAFETY: it takes exactly what the call above gives.
    let source = unsafe { IOPSGetProvidingPowerSourceType(sources.as_deref()) };
    source.is_some_and(|source| source.to_string() == BATTERY)
}
