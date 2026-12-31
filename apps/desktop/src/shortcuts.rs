use ferristube_gpui_sys::SYSTEM;
use gpui::Keystroke;

use crate::key_press::{ADD, DIGITS, Held, KeyPress, SUBTRACT};
use crate::keymap::Keymap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    PlayPause,
    PlayFast,
    Back10,
    Forward10,
    Back5,
    Forward5,
    Start,
    End,
    Part,
    PreviousVideo,
    NextVideo,
    PreviousFrame,
    NextFrame,
    Slower,
    Faster,
    PreviousChapter,
    NextChapter,
    FullScreen,
    Theater,
    Miniplayer,
    AmbientLight,
    Mute,
    Louder,
    Quieter,
    Search,
    Find,
    FindNext,
    FindPrevious,
    VoiceSearch,
    GoBack,
    GoForward,
    Reload,
    Close,
    Shortcuts,
    Captions,
    CaptionOpacity,
    CaptionWindow,
    LargerCaptions,
    SmallerCaptions,
    NextShort,
    PreviousShort,
    Loop,
    LoopFrom,
    LoopUntil,
    StopLooping,
    MostReplayed,
    PictureInPicture,
    Screenshot,
    Stats,
    Extensions,
    LargerSize,
    SmallerSize,
    UsualSize,
    StreamerMode,
    LookUp,
    LookLeft,
    LookDown,
    LookRight,
    LookCloser,
    LookWider,
}

pub struct Group {
    pub name: &'static str,
    pub entries: &'static [Entry],
}

pub struct Entry {
    pub shortcut: Shortcut,
    // In the settings file. It must never change.
    pub id: &'static str,
    pub name: &'static str,
    usual_keys: &'static [Key],
}

type Key = (Held, &'static str);

const fn entry(shortcut: Shortcut, id: &'static str, name: &'static str, usual_keys: &'static [Key]) -> Entry {
    Entry { shortcut, id, name, usual_keys }
}

const fn key(key: &'static str) -> Key {
    (Held::NOTHING, key)
}

const fn with(held: Held, key: &'static str) -> Key {
    (held, key)
}

// In the website's order and words, where it has the same one.
pub const GROUPS: &[Group] = &[
    Group {
        name: "Playback",
        entries: &[
            entry(Shortcut::PlayPause, "play_pause", "Toggle play/pause", &[key("k"), key("space")]),
            entry(Shortcut::PlayFast, "play_fast", "Play at 2x speed while you hold the key", &[key("space")]),
            entry(Shortcut::Back10, "back_10", "Rewind 10 seconds", &[key("j")]),
            entry(Shortcut::Forward10, "forward_10", "Fast forward 10 seconds", &[key("l")]),
            entry(Shortcut::Back5, "back_5", "Rewind 5 seconds", &[key("left")]),
            entry(Shortcut::Forward5, "forward_5", "Fast forward 5 seconds", &[key("right")]),
            entry(Shortcut::PreviousVideo, "previous_video", "Previous video", &[with(Held::SHIFT, "p")]),
            entry(Shortcut::NextVideo, "next_video", "Next video", &[with(Held::SHIFT, "n")]),
            entry(Shortcut::PreviousFrame, "previous_frame", "Previous frame (while paused)", &[key(",")]),
            entry(Shortcut::NextFrame, "next_frame", "Next frame (while paused)", &[key(".")]),
            entry(Shortcut::Slower, "slower", "Decrease playback rate", &[key("<")]),
            entry(Shortcut::Faster, "faster", "Increase playback rate", &[key(">")]),
            entry(
                Shortcut::Part,
                "part",
                "Seek to specific point in the video (7 advances to 70% of duration)",
                &[key(DIGITS)],
            ),
            entry(
                Shortcut::PreviousChapter,
                "previous_chapter",
                "Seek to previous chapter",
                &[with(Held::CONTROL, "left")],
            ),
            entry(Shortcut::NextChapter, "next_chapter", "Seek to next chapter", &[with(Held::CONTROL, "right")]),
            entry(Shortcut::Loop, "loop", "Toggle loop", &[]),
            entry(Shortcut::LoopFrom, "loop_from", "Loop a section from this moment", &[]),
            entry(Shortcut::LoopUntil, "loop_until", "Loop a section until this moment", &[]),
            entry(Shortcut::StopLooping, "stop_looping", "Stop looping a section or chapter", &[]),
            entry(Shortcut::MostReplayed, "most_replayed", "Go to the most replayed part", &[]),
            entry(Shortcut::Start, "start", "Go to the start of the video", &[key("home")]),
            entry(Shortcut::End, "end", "Go to the end of the video", &[key("end")]),
        ],
    },
    Group {
        name: "General",
        entries: &[
            entry(Shortcut::FullScreen, "full_screen", "Toggle full screen", &[key("f")]),
            entry(Shortcut::Theater, "theater", "Toggle theater mode", &[key("t")]),
            entry(Shortcut::Miniplayer, "miniplayer", "Toggle miniplayer", &[key("i")]),
            entry(Shortcut::PictureInPicture, "picture_in_picture", "Open picture in picture", &[]),
            entry(Shortcut::Close, "close", "Close miniplayer or current dialog", &[key("escape")]),
            entry(Shortcut::Mute, "mute", "Toggle mute", &[key("m")]),
            entry(Shortcut::Louder, "louder", "Increase volume 5%", &[key("up")]),
            entry(Shortcut::Quieter, "quieter", "Decrease volume 5%", &[key("down")]),
            entry(Shortcut::AmbientLight, "ambient_light", "Toggle ambient light", &[key("g")]),
            entry(Shortcut::Search, "search", "Go to search box", &[key("/")]),
            entry(Shortcut::Find, "find", "Find on the page", &[with(Held::CONTROL, "f")]),
            entry(Shortcut::FindNext, "find_next", "Find the next place", &[key("f3")]),
            entry(Shortcut::FindPrevious, "find_previous", "Find the previous place", &[with(Held::SHIFT, "f3")]),
            entry(Shortcut::VoiceSearch, "voice_search", "Search with your voice", &[]),
            entry(Shortcut::Screenshot, "screenshot", "Take a screenshot of the video", &[]),
            entry(Shortcut::Stats, "stats", "Toggle stats for nerds", &[]),
            entry(Shortcut::Extensions, "extensions", "Show or hide extensions on the video", &[]),
            entry(
                Shortcut::LargerSize,
                "larger_size",
                "Make everything larger",
                &[with(Held::CONTROL, "+"), with(Held::CONTROL, "=")],
            ),
            entry(Shortcut::SmallerSize, "smaller_size", "Make everything smaller", &[with(Held::CONTROL, "-")]),
            entry(Shortcut::UsualSize, "usual_size", "Go back to the usual size", &[with(Held::CONTROL, "0")]),
            entry(Shortcut::StreamerMode, "streamer_mode", "Turn Streamer mode on or off", &[]),
            entry(Shortcut::GoBack, "go_back", "Go back to the last page", &[with(Held::ALT, "left")]),
            entry(Shortcut::GoForward, "go_forward", "Go forward again", &[with(Held::ALT, "right")]),
            entry(Shortcut::Reload, "reload", "Reload the page", &[key("f5"), with(Held::CONTROL, "r")]),
            entry(Shortcut::Shortcuts, "shortcuts", "Show keyboard shortcuts", &[key("?")]),
        ],
    },
    Group {
        name: "Subtitles and closed captions",
        entries: &[
            entry(
                Shortcut::Captions,
                "captions",
                "If the video supports captions, toggle captions ON/OFF",
                &[key("c")],
            ),
            entry(
                Shortcut::CaptionOpacity,
                "caption_opacity",
                "Rotate through different text opacity levels",
                &[key("o")],
            ),
            entry(
                Shortcut::CaptionWindow,
                "caption_window",
                "Rotate through different window opacity levels",
                &[key("w")],
            ),
            entry(Shortcut::LargerCaptions, "larger_captions", "Increase font size", &[key("+"), key("=")]),
            entry(Shortcut::SmallerCaptions, "smaller_captions", "Decrease font size", &[key("-"), key("_")]),
        ],
    },
    Group {
        name: "Spherical videos",
        entries: &[
            entry(Shortcut::LookUp, "look_up", "Pan up", &[key("w")]),
            entry(Shortcut::LookLeft, "look_left", "Pan left", &[key("a")]),
            entry(Shortcut::LookDown, "look_down", "Pan down", &[key("s")]),
            entry(Shortcut::LookRight, "look_right", "Pan right", &[key("d")]),
            entry(Shortcut::LookCloser, "look_closer", "Zoom in", &[key("]"), key(ADD)]),
            entry(Shortcut::LookWider, "look_wider", "Zoom out", &[key("["), key(SUBTRACT)]),
        ],
    },
    SHORTS,
];

const SHORTS: Group = Group {
    name: "Shorts",
    entries: &[
        entry(Shortcut::NextShort, "next_short", "Next Short", &[key("down"), key("pagedown"), with(Held::SHIFT, "n")]),
        entry(
            Shortcut::PreviousShort,
            "previous_short",
            "Previous Short",
            &[key("up"), key("pageup"), with(Held::SHIFT, "p")],
        ),
    ],
};

impl Shortcut {
    // Everywhere but in Shorts, which give some keys another meaning.
    pub fn of(keystroke: &Keystroke) -> Option<Self> {
        Keymap::active().find(keystroke)
    }

    pub fn in_shorts(keystroke: &Keystroke) -> Option<Self> {
        Keymap::active().find_in_shorts(keystroke)
    }

    // While a video goes all around the person, which gives some keys another meaning too.
    pub fn in_sphere(keystroke: &Keystroke) -> Option<Self> {
        Keymap::active().find_in_sphere(keystroke)
    }

    // The same key can start the video with a press and play it faster while it's held.
    pub fn is_held_to_play_fast(keystroke: &Keystroke) -> bool {
        Keymap::active().is_held_to_play_fast(keystroke)
    }
}

impl Entry {
    pub fn all() -> impl Iterator<Item = &'static Self> {
        GROUPS.iter().flat_map(|group| group.entries)
    }

    pub fn is_offered(&self) -> bool {
        match self.shortcut {
            Shortcut::AmbientLight => SYSTEM.has_glow,
            _ => SYSTEM.has_spheres || !self.is_for_sphere(),
        }
    }

    // Until the person chooses others.
    pub fn usual_keys(&self) -> Vec<KeyPress> {
        self.usual_keys.iter().map(|(held, key)| KeyPress::new(*held, key)).collect()
    }

    // Escape always closes what is open.
    pub fn is_fixed(&self) -> bool {
        self.shortcut == Shortcut::Close
    }

    pub fn can_have(&self, press: &KeyPress) -> bool {
        let has_right_kind = (self.shortcut == Shortcut::Part) == (press.key == DIGITS);
        !self.is_fixed() && has_right_kind && press.fixed_use().is_none()
    }

    pub fn is_used_with(&self, other: &Self) -> bool {
        use Shortcut::{CaptionWindow, PlayFast, PlayPause};
        let is_for_sphere = self.is_for_sphere() || other.is_for_sphere();
        match (self.is_for_shorts(), other.is_for_shorts()) {
            _ if matches!((self.shortcut, other.shortcut), (PlayPause, PlayFast) | (PlayFast, PlayPause)) => false,
            (true, false) | (false, true) if is_for_sphere => false,
            // The website gives this key away as well.
            _ if is_for_sphere && (self.shortcut == CaptionWindow || other.shortcut == CaptionWindow) => false,
            (true, false) => other.works_in_shorts(),
            (false, true) => self.works_in_shorts(),
            _ => self.shortcut != other.shortcut,
        }
    }

    pub fn is_for_shorts(&self) -> bool {
        matches!(self.shortcut, Shortcut::NextShort | Shortcut::PreviousShort)
    }

    pub fn is_for_sphere(&self) -> bool {
        use Shortcut::{LookCloser, LookDown, LookLeft, LookRight, LookUp, LookWider};
        matches!(self.shortcut, LookUp | LookLeft | LookDown | LookRight | LookCloser | LookWider)
    }

    fn works_in_shorts(&self) -> bool {
        use Shortcut::{
            Back5, Back10, CaptionOpacity, CaptionWindow, Captions, Close, Faster, Find, FindNext, FindPrevious,
            Forward5, Forward10, FullScreen, GoBack, GoForward, LargerCaptions, LargerSize, Mute, Part, PlayPause,
            Reload, Search, Shortcuts, Slower, SmallerCaptions, SmallerSize, StreamerMode, UsualSize, VoiceSearch,
        };
        matches!(
            self.shortcut,
            PlayPause
                | Back5
                | Back10
                | Forward5
                | Forward10
                | Slower
                | Faster
                | Part
                | FullScreen
                | Mute
                | Close
                | Search
                | Find
                | FindNext
                | FindPrevious
                | VoiceSearch
                | GoBack
                | GoForward
                | Reload
                | LargerSize
                | SmallerSize
                | UsualSize
                | Shortcuts
                | StreamerMode
                | Captions
                | CaptionOpacity
                | CaptionWindow
                | LargerCaptions
                | SmallerCaptions
        )
    }
}
