use std::sync::Arc;

use jiff::ZonedDateTime;

pub type Clock = Arc<dyn Fn() -> ZonedDateTime + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(ZonedDateTime::now)
}
