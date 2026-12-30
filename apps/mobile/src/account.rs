// What only works with an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Like,
    Dislike,
    Save,
    Subscribe,
    Comment,
    RateComment,
    // YouTube wants to know who watches this video.
    Watch,
}

impl Deed {
    // What to say to someone who is signed out.
    pub fn answer(self) -> &'static str {
        match self {
            Self::Like => "Sign in to like videos. That isn't here yet.",
            Self::Dislike => "Sign in to dislike videos. That isn't here yet.",
            Self::Save => "Sign in to save videos. That isn't here yet.",
            Self::Subscribe => "Sign in to subscribe. That isn't here yet.",
            Self::Comment => "Sign in to comment. That isn't here yet.",
            Self::RateComment => "Sign in to rate comments. That isn't here yet.",
            Self::Watch => "Signing in isn't here yet.",
        }
    }
}
