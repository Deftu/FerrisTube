use gpui::{App, TextSpot};

use super::Texts;
use crate::cards::{CardView, VideoCard};
use crate::streamer::{channel_label, is_hidden_channel, without_handles};

// What a card says about itself, the way that others may see it.
pub fn tell_card(card: &CardView, spot: TextSpot, texts: &mut Texts, cx: &App) {
    if card.state().is_some_and(|state| state.is_gone()) {
        return;
    }
    match card {
        CardView::Video(video) => {
            tell_video(video, spot, texts, cx);
            if let Some(snippet) = &video.snippet {
                texts.add_at(spot, &without_handles(snippet, cx));
            }
        }
        CardView::Short(short) => texts.add_at(spot, &short.label(cx)),
        CardView::Playlist(playlist) => {
            texts.add_at(spot, &playlist.title);
            if let Some(channel) = &playlist.channel {
                texts.add_at(spot, &channel_label(channel, playlist.channel_id.as_ref(), cx));
            }
        }
        CardView::Channel(channel) => {
            texts.add_at(spot, &channel.label(cx));
            if let Some(snippet) = channel.snippet.as_ref().filter(|_| !is_hidden_channel(Some(&channel.id), cx)) {
                texts.add_at(spot, &without_handles(snippet, cx));
            }
        }
        CardView::Game(game) => texts.add_at(spot, &game.name),
        CardView::Post(post) => post.tell(spot, texts, cx),
    }
}

// Its title and its channel.
pub fn tell_video(video: &VideoCard, spot: TextSpot, texts: &mut Texts, cx: &App) {
    texts.add_at(spot, &video.look(cx).0);
    if let Some(channel) = &video.channel {
        texts.add_at(spot, &channel_label(channel, video.channel_id.as_ref(), cx));
    }
}
