// What only works with an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Like,
    Dislike,
    Save,
    SavePlaylist,
    Subscribe,
    Comment,
    RateComment,
    LikePost,
    DislikePost,
    Vote,
    Notifications,
    // Saying that something is of no interest.
    Dismiss,
    // Writing in a live chat.
    Chat,
    // Hearing of a stream or premiere when it starts.
    Remind,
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
            Self::SavePlaylist => "Sign in to save playlists",
            Self::Subscribe => "Sign in to subscribe",
            Self::Comment => "Sign in to comment",
            Self::RateComment => "Sign in to rate comments",
            Self::LikePost => "Sign in to like posts",
            Self::DislikePost => "Sign in to dislike posts",
            Self::Vote => "Sign in to vote",
            Self::Notifications => "Sign in to see notifications",
            Self::Dismiss => "Sign in to hide Shorts",
            Self::Chat => "Sign in to chat",
            Self::Remind => "Sign in to get notified",
            Self::Watch => "Sign in to watch this video",
        }
    }
}
