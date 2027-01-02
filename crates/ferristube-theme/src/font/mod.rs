mod build;
mod characters;
mod fault;
mod kerning;
mod outline;

use std::sync::Arc;

pub use build::rebuild;
pub use fault::FontFault;

// A file with one weight of a family, in which every byte was written by us.
#[derive(Clone, Debug)]
pub struct Font {
    // What the text system finds it by. Comes from its contents, so two themes never mean different fonts by it.
    pub family: Arc<str>,
    pub weight: u16,
    pub data: Arc<[u8]>,
    // In the package.
    pub file: String,
    pub characters: usize,
}

// Who made a family of a theme.
#[derive(Clone, Debug)]
pub struct Credit {
    pub name: String,
    pub author: String,
    // By its SPDX name.
    pub license: String,
    pub license_text: String,
    pub website: Option<String>,
}
