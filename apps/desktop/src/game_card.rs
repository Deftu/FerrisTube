use std::rc::Rc;

use ferristube_innertube::{ExplorePage, FoundGame};
use gpui::{ImageSource, SharedString};

use crate::card_state::CardState;

pub struct GameCard {
    pub name: SharedString,
    pub details: Option<SharedString>,
    pub picture: Option<ImageSource>,
    pub page: Rc<ExplorePage>,
    pub state: Rc<CardState>,
}

impl From<FoundGame> for GameCard {
    fn from(game: FoundGame) -> Self {
        Self {
            name: game.name.into(),
            details: game.details.map(Into::into),
            picture: game.picture.map(Into::into),
            page: Rc::new(game.page),
            state: Rc::default(),
        }
    }
}
