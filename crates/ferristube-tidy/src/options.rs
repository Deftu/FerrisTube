use std::sync::Arc;

use ferristube_extension::Options;

use crate::hiding::Hiding;
use crate::part::{Part, Parts};
use crate::types::Types;
use crate::{ALL_SHORTS, INFO, PICTURES, SHORTS, SHORTS_AS_VIDEOS, SWITCHES};

// The options in the form the app reads them. The default hides nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tidy {
    pub hiding: Option<Arc<Hiding>>,
    pub types: Types,
    parts: Parts,
    pub opens_shorts_as_videos: bool,
    pub frame: Option<Frame>,
}

// Where in the video a thumbnail comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Start,
    Middle,
    End,
}

impl Tidy {
    pub fn read(options: &Options) -> Self {
        let mut parts = Parts::default();
        let hides_all_shorts = options.is_on(&INFO, ALL_SHORTS);
        if hides_all_shorts {
            parts.add(Part::ShortsElsewhere);
        }
        let shorts = SHORTS.iter().filter(|(id, _)| hides_all_shorts || options.is_on(&INFO, id));
        let others = SWITCHES.iter().filter(|(id, _)| options.is_on(&INFO, id));
        shorts.chain(others).for_each(|(_, part)| parts.add(*part));
        let pictures = options.choice(&INFO, PICTURES);
        if pictures == "none" {
            parts.add(Part::Thumbnails);
        }
        Self {
            hiding: Hiding::read(options).map(Arc::new),
            types: Types::read(options),
            parts,
            opens_shorts_as_videos: options.is_on(&INFO, SHORTS_AS_VIDEOS),
            frame: match pictures {
                "start" => Some(Frame::Start),
                "middle" => Some(Frame::Middle),
                "end" => Some(Frame::End),
                _ => None,
            },
        }
    }

    pub const fn parts(&self) -> Parts {
        self.parts
    }

    pub const fn hides(&self, part: Part) -> bool {
        self.parts.has(part)
    }
}

impl Frame {
    pub fn address(self, video_id: &str) -> String {
        format!("https://i.ytimg.com/vi/{video_id}/hq{}.jpg", self.number())
    }

    // Shorts have theirs in the shape of the video too.
    pub fn tall_address(self, video_id: &str) -> String {
        format!("https://i.ytimg.com/vi/{video_id}/oar{}.jpg", self.number())
    }

    fn number(self) -> u8 {
        match self {
            Self::Start => 1,
            Self::Middle => 2,
            Self::End => 3,
        }
    }
}
