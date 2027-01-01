use std::fmt::{Display, Formatter, Result};
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

use crate::logger::is_detailed;

// Another one for each start, so nobody can find out an ID by trying all of them.
static SALT: LazyLock<RandomState> = LazyLock::new(RandomState::new);

// An ID of YouTube's. In the log, it's a short mark that is the same for the same ID until the app ends, as what somebody
// watches is nobody's business. Only "Detailed logging" writes the ID.
macro_rules! ids {
    ($($kind:ident $name:literal)*) => {$(
        #[derive(Clone, Copy)]
        pub struct $kind<'a>(pub &'a str);

        impl Display for $kind<'_> {
            fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
                write(formatter, $name, self.0)
            }
        }
    )*};
}

ids! {
    Video "video"
    Channel "channel"
    Playlist "playlist"
}

fn write(formatter: &mut Formatter<'_>, name: &str, id: &str) -> Result {
    if is_detailed() {
        write!(formatter, "{name} {id}")
    } else {
        write!(formatter, "{name} #{:04x}", SALT.hash_one(id) as u16)
    }
}
