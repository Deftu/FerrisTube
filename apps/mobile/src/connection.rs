use ferristube_phone_sys::{Network, is_on_mobile_data, networks};
use futures::StreamExt;
use gpui::{App, Global};

use crate::settings::{ByItself, Settings};

// What the phone is connected to, and what the person allows there.
#[derive(Default)]
pub struct Connection {
    // Nothing until the phone has said.
    network: Option<Network>,
    // Stays as it was while there's no network.
    costs_money: Option<bool>,
}

impl Global for Connection {}

impl Connection {
    pub fn start(cx: &mut App) {
        cx.set_global(Self::default());
        let mut networks = networks();
        cx.spawn(async move |cx| {
            while let Some(network) = networks.next().await {
                cx.update(|cx| cx.global_mut::<Self>().change(network));
            }
        })
        .detach();
    }

    fn change(&mut self, network: Network) {
        self.network = Some(network);
        match network {
            Network::None => {}
            Network::CostsMoney => self.costs_money = Some(true),
            Network::Free => self.costs_money = Some(false),
        }
    }

    pub fn network(cx: &App) -> Option<Network> {
        cx.global::<Self>().network
    }

    pub fn costs_money(cx: &App) -> bool {
        cx.global::<Self>().costs_money.unwrap_or_else(is_on_mobile_data)
    }

    // What videos start with here. Nothing means Auto.
    pub fn quality(cx: &App) -> Option<u32> {
        let settings = cx.global::<Settings>();
        if Self::costs_money(cx) { settings.on_phone.mobile_quality } else { settings.playback.quality }
    }

    // The most that anything may take that goes by the screen otherwise, such as Shorts and trailers.
    pub fn limit(cx: &App) -> Option<u32> {
        cx.global::<Settings>().on_phone.mobile_quality.filter(|_| Self::costs_money(cx))
    }

    pub fn plays_trailers(cx: &App) -> bool {
        match cx.global::<Settings>().on_phone.trailers {
            ByItself::Always => true,
            ByItself::OnWifi => !Self::costs_money(cx),
            ByItself::Never => false,
        }
    }

    pub fn limited(rows: u32, cx: &App) -> u32 {
        Self::limit(cx).map_or(rows, |most| rows.min(most))
    }
}
