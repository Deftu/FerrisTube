use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, Hsla, SharedString, Styled, Svg, px, svg};

pub struct Assets;

macro_rules! icons {
    ($($name:ident = $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name,)* }

        impl Icon {
            const fn path(self) -> &'static str {
                match self { $(Self::$name => $file,)* }
            }
        }

        fn load(path: &str) -> Option<&'static [u8]> {
            match path {
                $($file => Some(include_bytes!(concat!("../assets/icons/", $file))),)*
                _ => None,
            }
        }
    };
}

icons! {
    Account = "account.svg",
    Add = "add.svg",
    AddAccount = "add-account.svg",
    AddToQueue = "add-to-queue.svg",
    AmbientLight = "ambient-light.svg",
    ArrowBack = "arrow-back.svg",
    ArrowForward = "arrow-forward.svg",
    AudioTrack = "audio-track.svg",
    Autoscroll = "autoscroll.svg",
    Back = "back.svg",
    Bug = "bug.svg",
    Captions = "captions.svg",
    Check = "check.svg",
    Close = "close.svg",
    Comment = "comment.svg",
    Context = "context.svg",
    Copy = "copy.svg",
    Country = "country.svg",
    Cut = "cut.svg",
    DarkMode = "dark-mode.svg",
    Delete = "delete.svg",
    Devices = "devices.svg",
    DevicesFilled = "devices-filled.svg",
    Dislike = "dislike.svg",
    Disliked = "disliked.svg",
    DontRecommend = "dont-recommend.svg",
    Down = "down.svg",
    Download = "download.svg",
    DownloadDone = "download-done.svg",
    DragHandle = "drag-handle.svg",
    Edit = "edit.svg",
    Embed = "embed.svg",
    Emoji = "emoji.svg",
    Expand = "expand.svg",
    ExpandLess = "expand-less.svg",
    ExpandMore = "expand-more.svg",
    Extension = "extension.svg",
    External = "external.svg",
    FastForward = "fast-forward.svg",
    Feedback = "feedback.svg",
    Filters = "filters.svg",
    Folder = "folder.svg",
    Forum = "forum.svg",
    Forward = "forward.svg",
    Fullscreen = "fullscreen.svg",
    FullscreenExit = "fullscreen-exit.svg",
    Gaming = "gaming.svg",
    GridView = "grid-view.svg",
    Heart = "heart.svg",
    HeartOutline = "heart-outline.svg",
    Help = "help.svg",
    History = "history.svg",
    Home = "home.svg",
    HomeFilled = "home-filled.svg",
    Info = "info.svg",
    JumpBack = "jump-back.svg",
    JumpForward = "jump-forward.svg",
    Keyboard = "keyboard.svg",
    Kids = "kids.svg",
    Like = "like.svg",
    Liked = "liked.svg",
    Link = "link.svg",
    LinkTime = "link-time.svg",
    ListView = "list-view.svg",
    Live = "live.svg",
    Lock = "lock.svg",
    Logo = "logo.svg",
    Loop = "loop.svg",
    LoopOne = "loop-one.svg",
    Memberships = "memberships.svg",
    Menu = "menu.svg",
    Microphone = "microphone.svg",
    Miniplayer = "miniplayer.svg",
    Moderator = "moderator.svg",
    More = "more.svg",
    MoreHorizontal = "more-horizontal.svg",
    MoveToBottom = "move-to-bottom.svg",
    MoveToTop = "move-to-top.svg",
    Music = "music.svg",
    Next = "next.svg",
    Notifications = "notifications.svg",
    NotificationsLight = "notifications-light.svg",
    NotificationsActive = "notifications-active.svg",
    NotificationsOff = "notifications-off.svg",
    NotInterested = "not-interested.svg",
    Overlay = "overlay.svg",
    Paste = "paste.svg",
    Pause = "pause.svg",
    People = "people.svg",
    PictureInPicture = "picture-in-picture.svg",
    Pin = "pin.svg",
    Play = "play.svg",
    Playables = "playables.svg",
    PlayCircle = "play-circle.svg",
    PlayNext = "play-next.svg",
    PlayOutline = "play-outline.svg",
    Playlist = "playlist.svg",
    Podcasts = "podcasts.svg",
    Previous = "previous.svg",
    Purchases = "purchases.svg",
    Quality = "quality.svg",
    Refresh = "refresh.svg",
    Remix = "remix.svg",
    Replay = "replay.svg",
    ReportHistory = "report-history.svg",
    RestrictedMode = "restricted-mode.svg",
    Save = "save.svg",
    Saved = "saved.svg",
    Screenshot = "screenshot.svg",
    Search = "search.svg",
    SearchLight = "search-light.svg",
    SelectAll = "select-all.svg",
    Rewind = "rewind.svg",
    Send = "send.svg",
    Settings = "settings.svg",
    SettingsOutline = "settings-outline.svg",
    Share = "share.svg",
    Shorts = "shorts.svg",
    ShortsFilled = "shorts-filled.svg",
    ShortsMode = "shorts-mode.svg",
    Shuffle = "shuffle.svg",
    SignOut = "sign-out.svg",
    SleepTimer = "sleep-timer.svg",
    Sort = "sort.svg",
    Speed = "speed.svg",
    Spinner = "spinner.svg",
    StableVolume = "stable-volume.svg",
    Streamer = "streamer.svg",
    Subscriptions = "subscriptions.svg",
    SubscriptionsFilled = "subscriptions-filled.svg",
    Summary = "summary.svg",
    SwitchAccount = "switch-account.svg",
    Theater = "theater.svg",
    Title = "title.svg",
    Translate = "translate.svg",
    Trending = "trending.svg",
    Unsubscribe = "unsubscribe.svg",
    Up = "up.svg",
    Verified = "verified.svg",
    VisibilityOff = "visibility-off.svg",
    VolumeHigh = "volume-high.svg",
    VolumeLow = "volume-low.svg",
    VolumeOff = "volume-off.svg",
    WatchLater = "watch-later.svg",
    Website = "website.svg",
    YouTube = "youtube.svg",
    YouTubePlay = "youtube-play.svg",
    YourData = "your-data.svg",
    YourVideos = "your-videos.svg",
}

impl Icon {
    pub fn view(self, size: f32, color: impl Into<Hsla>) -> Svg {
        let icon = svg().path(self.path()).size(px(size)).flex_none().text_color(color);
        let has_direction =
            matches!(self, Self::ArrowBack | Self::ArrowForward | Self::Back | Self::Forward | Self::Send);
        if has_direction { icon.follow_direction() } else { icon }
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(load(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
