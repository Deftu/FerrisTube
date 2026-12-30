// A part of a page or of the player that the user can hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Part {
    // Shorts, by the place they are in. Hiding them everywhere hides them in each of these.
    ShortsElsewhere,
    ShortsOnHome,
    ShortsInSubscriptions,
    ShortsInSearch,
    ShortsOnChannels,
    ShortsInGuide,

    HomeVideos,
    FeedChips,
    FeedShelves,
    // What channels write, between the videos of a feed and between search results.
    Posts,
    // The video at the top of a channel's page.
    ChannelTrailer,

    GuideSubscriptions,
    GuideYou,
    GuideExplore,
    GuideMore,
    GuideLinks,
    Bell,
    BellCount,
    CreateButton,
    VoiceButton,
    DownloadsButton,

    SearchSuggestions,
    SearchShelves,

    Related,
    LiveChat,
    LikeButtons,
    ShareButton,
    DownloadButton,
    SaveButton,
    MoreButton,
    Description,
    Chapters,
    Transcript,
    Summaries,
    Subjects,
    CreatorLinks,
    InfoCards,
    ClipButton,
    ThanksButton,
    HypeButton,
    JoinButton,
    Shop,

    EndCards,
    EndVideos,
    Watermark,
    ReplayGraph,
    AutoplaySwitch,
    TheaterButton,
    DevicesButton,
    ScreenshotButton,
    // Without it, the volume ends at 100%.
    VolumeBoost,
    SectionLoop,
    // Hiding it also stops the speeds that were saved.
    ChannelSpeed,
    PictureMenu,
    MostReplayed,
    OnTopSwitch,

    Comments,
    Replies,
    CommentPictures,
    CommentOrder,
    // Beside the names of a channel's members, in comments and posts.
    MemberBadges,

    Counts,
    Thumbnails,
    ChannelPictures,
}

// The hidden ones, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts(u128);

impl Parts {
    pub fn add(&mut self, part: Part) {
        self.0 |= part.bit();
    }

    pub const fn has(self, part: Part) -> bool {
        self.0 & part.bit() != 0
    }
}

impl Part {
    const fn bit(self) -> u128 {
        1 << self as u8
    }
}
