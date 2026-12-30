use ferristube_innertube::OnWebsite;
use ferristube_tidy::{Part, Parts};
use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful};

use super::WatchPage;
use super::details::Details;
use crate::browser::open_in_browser;
use crate::buttons::{pill, round};
use crate::context_menu::ContextMenu;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

// Below this, the buttons are in the menu.
const BUTTONS_FROM: f32 = 560.0;

// What YouTube offers with a video and only its website can do. Each opens there.
pub struct SiteActions {
    buttons: Vec<SiteAction>,
    report: Option<SiteAction>,
    join: Option<SiteAction>,
}

struct SiteAction {
    id: &'static str,
    part: Option<Part>,
    icon: Icon,
    label: SharedString,
    // "Clip (opens in browser)"
    hint: SharedString,
    url: SharedString,
}

impl SiteAction {
    fn new(id: &'static str, icon: Icon, label: Option<String>, url: &str) -> Option<Self> {
        let label = label?;
        Some(Self {
            id,
            part: None,
            icon,
            hint: format!("{label} (opens in browser)").into(),
            label: label.into(),
            url: url.to_owned().into(),
        })
    }

    fn part(self, part: Part) -> Self {
        Self { part: Some(part), ..self }
    }

    fn is_hidden(&self, hidden: Parts) -> bool {
        self.part.is_some_and(|part| hidden.has(part))
    }
}

impl SiteActions {
    pub fn new(video_id: &str, channel_id: &str, offered: OnWebsite) -> Self {
        let video = format!("https://www.youtube.com/watch?v={video_id}");
        let thanks = SiteAction::new("thanks", Icon::HeartOutline, offered.thanks, &video);
        let hype = SiteAction::new("hype", Icon::Trending, offered.hype, &video);
        let clip = SiteAction::new("clip", Icon::Cut, offered.clip, &video);
        let join = offered.join.filter(|_| !channel_id.is_empty());
        let memberships = format!("https://www.youtube.com/channel/{channel_id}/join");
        Self {
            buttons: [
                hype.map(|hype| hype.part(Part::HypeButton)),
                thanks.map(|thanks| thanks.part(Part::ThanksButton)),
                clip.map(|clip| clip.part(Part::ClipButton)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            report: SiteAction::new("report", Icon::ReportHistory, offered.report, &video),
            join: SiteAction::new("join", Icon::External, join, &memberships).map(|join| join.part(Part::JoinButton)),
        }
    }

    pub fn has_buttons(&self, width: f32, hidden: Parts) -> bool {
        width >= BUTTONS_FROM && self.buttons.iter().any(|action| !action.is_hidden(hidden))
    }

    pub fn buttons(&self, width: f32, hidden: Parts, theme: &Theme) -> impl Iterator<Item = Stateful<Div>> {
        let shown = self.buttons.iter().filter(move |action| width >= BUTTONS_FROM && !action.is_hidden(hidden));
        shown.map(|action| {
            let url = action.url.clone();
            round(action.id, action.icon, action.hint.clone(), theme)
                .on_click(move |_, _, cx| open_in_browser(&url, cx))
        })
    }

    // Adds what has no button of its own.
    pub fn add_to(&self, menu: ContextMenu, width: f32, hidden: Parts) -> ContextMenu {
        let folded = self.buttons.iter().filter(|action| width < BUTTONS_FROM && !action.is_hidden(hidden));
        folded
            .chain(&self.report)
            .fold(menu, |menu, action| menu.with_on_website(action.icon, action.label.clone(), action.url.to_string()))
    }
}

impl WatchPage {
    pub(super) fn render_join(&self, details: &Details, hidden: Parts, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let join = details.site.join.as_ref().filter(|join| !join.is_hidden(hidden))?;
        let theme = cx.global::<Theme>();
        let url = join.url.clone();
        Some(
            pill(join.id, theme)
                .aria_label(join.hint.clone())
                .tooltip(tooltip(join.hint.clone()))
                .child(join.label.clone())
                .on_click(move |_, _, cx| open_in_browser(&url, cx)),
        )
    }
}
