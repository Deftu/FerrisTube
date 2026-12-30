// What only works with an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Like,
    Dislike,
    Save,
    Subscribe,
    Comment,
    RateComment,
    // Saying that something is of no interest.
    Dismiss,
    // YouTube wants to know who watches this video.
    Watch,
}

impl Deed {
    // What stands above the ways to sign in.
    pub fn question(self) -> &'static str {
        match self {
            Self::Like => "Sign in to like videos",
            Self::Dislike => "Sign in to dislike videos",
            Self::Save => "Sign in to save videos",
            Self::Subscribe => "Sign in to subscribe",
            Self::Comment => "Sign in to comment",
            Self::RateComment => "Sign in to rate comments",
            Self::Dismiss => "Sign in to hide Shorts",
            Self::Watch => "Sign in to watch this video",
        }
    }
}
