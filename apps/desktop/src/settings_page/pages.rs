use ferristube_ambient::INFO as AMBIENT;
use ferristube_extension::Info;
use gpui::App;

use crate::extensions::Extensions;
use crate::icons::Icon;

#[derive(Clone, Copy)]
pub enum Page {
    General,
    Playback,
    Feel,
    Downloads,
    Devices,
    Shortcuts,
    Extension(&'static Info),
    // The ones that the person installed.
    UserExtensions,
    About,
}

impl Page {
    pub fn all(cx: &App) -> Vec<Self> {
        let extensions = cx.global::<Extensions>().infos().map(Self::Extension);
        let pages = [Self::General, Self::Playback, Self::Feel, Self::Downloads, Self::Devices, Self::Shortcuts];
        pages.into_iter().chain(extensions).chain([Self::UserExtensions, Self::About]).collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Playback => "Playback",
            Self::Feel => "Look and feel",
            Self::Downloads => "Downloads",
            Self::Devices => "Devices",
            Self::Shortcuts => "Shortcuts",
            Self::Extension(info) => info.name,
            Self::UserExtensions => "Your extensions",
            Self::About => "About",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Settings,
            Self::Playback => Icon::PlayCircle,
            Self::Feel => Icon::DarkMode,
            Self::Downloads => Icon::Download,
            Self::Devices => Icon::Devices,
            Self::Shortcuts => Icon::Keyboard,
            Self::UserExtensions => Icon::Extension,
            Self::About => Icon::Info,
            Self::Extension(info) if info.id == AMBIENT.id => Icon::AmbientLight,
            Self::Extension(info) => match info.id {
                "sponsorblock" => Icon::FastForward,
                "return-dislike" => Icon::Dislike,
                "dearrow" => Icon::Title,
                "context" => Icon::Context,
                "discord" => Icon::Share,
                "overlay" => Icon::Overlay,
                "streamer" => Icon::Streamer,
                "tidy" => Icon::VisibilityOff,
                _ => Icon::Settings,
            },
        }
    }

    pub fn is_user_extensions(self) -> bool {
        matches!(self, Self::UserExtensions)
    }

    pub fn extension(self) -> Option<&'static Info> {
        match self {
            Self::Extension(info) => Some(info),
            _ => None,
        }
    }
}
