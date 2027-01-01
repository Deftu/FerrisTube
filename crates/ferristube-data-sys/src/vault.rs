#[cfg(target_os = "linux")]
#[path = "vault/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "vault/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "vault/windows.rs"]
mod system;

use anyhow::Result;

// Where the sign-ins are, the keys of the extensions, and the paired devices. Every copy of the app on the computer has
// the same ones. Everything here blocks.
pub trait Vault: Send + Sync {
    fn count(&self) -> Result<usize>;

    // Also what no list has any more. Can be called again after it was stopped in the middle.
    fn clear(&self) -> Result<()>;
}

// The system's own.
pub struct SystemVault {
    service: &'static str,
}

impl SystemVault {
    // For entries under another name, to try it without touching real ones.
    pub const fn named(service: &'static str) -> Self {
        Self { service }
    }
}

impl Default for SystemVault {
    fn default() -> Self {
        Self::named(system::SERVICE)
    }
}

impl Vault for SystemVault {
    fn count(&self) -> Result<usize> {
        system::count(self.service)
    }

    fn clear(&self) -> Result<()> {
        system::clear(self.service)
    }
}
