use ferristube_backend::normalization;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Window, div, px};

use super::view::PlayerView;
use crate::feel::FrameMeter;
use crate::icons::Icon;
use crate::theme::{black, white};

impl PlayerView {
    pub(super) fn render_stats(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = FrameMeter::read(window, cx);
        let content = self.content.as_ref()?;
        let screen = self.screen()?;
        let (stats, status) = (screen.playback.stats(), screen.playback.status());
        let loudness = content.audio.loudness_db;
        let volume = Self::volume(cx) * 100.0;
        let decoder = if stats.is_hardware { "GPU" } else { "CPU" };
        let audio = if content.audio.is_opus { "Opus" } else { "AAC" };
        let lines = [
            ("Video ID", content.player.video_id.clone()),
            ("Frames", format!("{} dropped of {}", stats.dropped, stats.shown + stats.dropped)),
            ("Resolution", format!("{}x{}@{:.0}", stats.width, stats.height, stats.frame_rate)),
            ("FerrisTube", shown.to_string()),
            ("Display scale", format!("{:.2}", window.scale_factor())),
            (
                "Volume / Normalized",
                format!(
                    "{volume:.0}% / {:.0}% (content loudness {:.1}dB)",
                    volume * normalization(loudness),
                    loudness.unwrap_or(0.0)
                ),
            ),
            ("Codecs", format!("{} ({decoder}) / {audio}, {} kbps", stats.codec, content.audio.bitrate / 1000)),
            ("Stable volume", if content.audio.is_stable_volume { "On" } else { "Off" }.into()),
            ("Voice boost", if content.audio.is_voice_boost { "On" } else { "Off" }.into()),
            ("Buffer health", format!("{:.1} s", (status.buffered - status.position).max(0.0))),
        ];
        let color = (!stats.transfer.is_empty() || !stats.primaries.is_empty()).then(|| {
            let known = |name: &'static str| if name.is_empty() { "unknown" } else { name };
            let kind = match stats.transfer {
                "smpte2084" => " (PQ)",
                "arib-std-b67" => " (HLG)",
                _ => "",
            };
            ("Color", format!("{}{kind} / {}", known(stats.transfer), known(stats.primaries)))
        });
        let rows = lines.into_iter().chain(color).map(|(name, value)| {
            div().flex().gap_3().child(div().w(px(130.0)).flex_none().text_color(white(0.7)).child(name)).child(value)
        });
        Some(
            div()
                .selectable(true)
                .absolute()
                .top(px(12.0))
                .left(px(12.0))
                .p_3()
                .pr(px(36.0))
                .rounded(px(8.0))
                .bg(black(0.75))
                .text_size(px(12.0))
                .children(rows)
                .child(
                    div()
                        .id("close-stats")
                        .absolute()
                        .top(px(4.0))
                        .right(px(4.0))
                        .size(px(24.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|style| style.bg(white(0.2)))
                        .child(Icon::Close.view(16.0, white(1.0)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.are_stats_open = false;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}
