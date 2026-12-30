use ferristube_extension::Options;
use ferristube_extension::capitals::shouts;

use crate::hiding::Listed;
use crate::{ARTISTS, CAPITALS, INFO, MUSIC, PODCASTS, PRODUCTS, TYPES_IN_SEARCH};

// Which types of videos to leave out of lists. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Types {
    music: bool,
    artists: bool,
    podcasts: bool,
    products: bool,
    capitals: bool,
    pub are_hidden_in_search: bool,
}

impl Types {
    pub fn read(options: &Options) -> Self {
        let is_on = |id| options.is_on(&INFO, id);
        Self {
            music: is_on(MUSIC),
            artists: is_on(ARTISTS),
            podcasts: is_on(PODCASTS),
            products: is_on(PRODUCTS),
            capitals: is_on(CAPITALS),
            are_hidden_in_search: is_on(TYPES_IN_SEARCH),
        }
    }

    pub fn is_empty(self) -> bool {
        !(self.music || self.artists || self.podcasts || self.products || self.capitals)
    }

    pub fn hides(self, video: &Listed) -> bool {
        (self.music && video.is_music)
            || (self.artists && video.is_from_artist)
            || (self.podcasts && video.is_podcast)
            || (self.products && video.has_products)
            || (self.capitals && shouts(video.title.split_whitespace()))
    }
}
