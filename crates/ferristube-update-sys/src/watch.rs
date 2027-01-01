use std::fs::read_to_string;
use std::path::Path;
use std::process::{Child, ExitStatus};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::begin::{PASSED, WELL};

// A slow computer mustn't look like a crash.
pub const PATIENCE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq)]
pub enum End {
    Well,
    Crashed,
    // Still busy, or ended by somebody else.
    Unclear,
}

pub fn watch(child: &mut Child, sign: &Path, patience: Duration) -> End {
    let start = Instant::now();
    while start.elapsed() < patience {
        // Before the sign, which can come at the very end.
        let ended = child.try_wait();
        match read_to_string(sign).as_deref() {
            Ok(WELL) => return End::Well,
            Ok(PASSED) => return End::Unclear,
            _ => {}
        }
        match ended {
            Ok(Some(status)) if was_told_to_end(status) => return End::Unclear,
            Ok(Some(status)) => {
                log::error!("the new version ended: {status}");
                return End::Crashed;
            }
            Ok(None) => {}
            Err(error) => {
                log::error!("waiting for the new version: {error}");
                return End::Unclear;
            }
        }
        sleep(LOOK_INTERVAL);
    }
    End::Unclear
}

// As when the person signs out meanwhile.
#[cfg(unix)]
fn was_told_to_end(status: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    matches!(status.signal(), Some(libc::SIGTERM | libc::SIGHUP | libc::SIGINT))
}

#[cfg(not(unix))]
fn was_told_to_end(_: ExitStatus) -> bool {
    false
}
