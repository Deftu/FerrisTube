use anyhow::Result;
use ferristube_android_sys::{call_static, call_static_bool};

use crate::Problem;

// The question shows above the app. Once the person has answered it, they can try again.
pub fn ask() -> Result<(), Problem> {
    let is_allowed = call_static_bool("Phone", "mayUseMicrophone", &[]).map_err(Problem::Other)?;
    if is_allowed {
        return Ok(());
    }
    call_static("Phone", "askForMicrophone", &[]).map_err(Problem::Other)?;
    Err(Problem::NoPermission)
}
