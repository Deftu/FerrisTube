mod delete;
mod find;
mod left;
mod listing;
mod names;
mod places;
mod saved;
mod vault;
mod videos;

pub use delete::What;
pub use find::{Found, Part, Videos, find};
pub use left::{Left, Thing, Why};
pub use names::{CACHE, CHECKED_NAMES, DOWNLOADS, LOGS, SETTINGS, SIGN_IN, VOICE};
pub use places::{Own, Places};
pub use vault::{SystemVault, Vault};

// A Flatpak ends everything in it with the first program. Whoever needs a helper after its own end has to wait for it.
pub const HELPERS_END_WITH_APP: bool = cfg!(target_os = "linux");
