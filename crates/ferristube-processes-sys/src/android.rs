use anyhow::Result;

// Android doesn't tell apps about each other.
pub const IS_SUPPORTED: bool = false;

pub fn is_running(_: &[&str]) -> Result<bool> {
    Ok(false)
}
