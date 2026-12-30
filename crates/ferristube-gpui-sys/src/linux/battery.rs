use std::fs::{read_dir, read_to_string};
use std::path::Path;

const SUPPLIES: &str = "/sys/class/power_supply";

pub fn is_on_battery() -> bool {
    let Ok(supplies) = read_dir(SUPPLIES) else { return false };
    let mut discharges = false;
    for supply in supplies.flatten().map(|supply| supply.path()) {
        let is = |file: &str, value: &str| read(&supply, file).is_some_and(|text| text.trim() == value);
        // Any charger counts, also one that is too weak to charge.
        if is("online", "1") && !is("type", "Battery") {
            return false;
        }
        // Mice and headphones have batteries too, which say that they belong to a device.
        discharges |= is("type", "Battery") && !is("scope", "Device") && is("status", "Discharging");
    }
    discharges
}

fn read(supply: &Path, file: &str) -> Option<String> {
    read_to_string(supply.join(file)).ok()
}
