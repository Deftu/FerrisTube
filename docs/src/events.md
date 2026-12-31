# Hearing about the video

FerrisTube calls `start` once, and then `handle` with one event at a time. `now()`, `chapters()` and `captions()` tell you more, whenever you ask.

You need `"playing": true` for all of this but `settings-changed`, `pressed` and `response`, and for [controlling what plays](#controlling-what-plays).

To see the video itself, go to [Seeing parts of the video](#seeing-parts-of-the-video).

## The events

| Event | When it comes |
| --- | --- |
| `playing-changed` | Another video plays, or none. The state, the speed, the title or the length has changed. Chapters or captions have loaded. The answer of `picture::now()` has changed. |
| `position-changed` | About once for every second of the video, and after a jump. Its number is the position in seconds. |
| `pressed` | Somebody pressed something with the action `tell` |
| `settings-changed` | Somebody changed an option |
| `response` | A website has answered, or a request has failed |

`playing-changed` doesn't say what has changed. Ask `playing::now()` and look at what you care about. The recipe [Do something once for each video](recipes.md#do-something-once-for-each-video) keeps the last ID for that.

## The order

After you open a video, the events usually come like this:

1. `playing-changed`, and `now()` returns nothing. The last video is gone.
2. `playing-changed` with the new video. If the chapters came quickly, they're there already.
3. `position-changed`, about once a second from here on.
4. `playing-changed` again when the captions are there, if you asked for them.

- `playing-changed` always comes before the first `position-changed` of a video.
- Events of the same kind become one while your code is busy. You may get one `playing-changed` for a new video and its chapters, or miss a few positions. You never miss the last one.
- If several things wait, `pressed` goes first, then `response`, `settings-changed`, `playing-changed`, cut-outs of the video, and `position-changed`. If your code is slow, cut-outs and `position-changed` take turns.
- Up to 8 presses wait. More are lost.

After a crash, FerrisTube starts your extension again. `start` runs, and `playing-changed` follows if a video plays. Everything you kept in variables is gone, and so are your cards, marks, spots and the areas you watched.

## What `now()` says

| Field | What to expect |
| --- | --- |
| `video.id` | The 11 characters from the address |
| `video.length` | In seconds. Nothing for a live stream. |
| `video.channel-id`, `video.channel-name` | Can be empty |
| `video.is-live` | `true` while it's live |
| `video.is-short`, `video.is-advert` | Always `false` here |
| `state` | `loading`, `playing`, `paused` or `ended` |
| `position` | In seconds, at this moment |
| `speed` | `1` is the usual speed |

`now()` returns nothing if no video is open, or if one plays that you may not hear about.

## Special cases

### Seeking

A jump gives you `position-changed` with the new position, also while the video is paused. There may be a `playing-changed` too, because the video loads for a moment.

### Speed

The events follow the video's own time. At double speed, `position-changed` comes about twice a second.

### Ads

During an ad, the video counts as `paused`, or as `ended` if the ad comes after it. Everything else stays as it is, and `playing` doesn't tell you that there's an ad. Your cards beside the video stay, and everything on the video hides until the ad is over.

### Private and unlisted videos

You hear nothing about them. `now()` returns nothing, and your cards, spots and marks are hidden. The person can allow it with "Tell it about private and unlisted videos" in the settings of your extension. Even then, Streamer mode can still keep them from you.

To see parts of them, your extension needs a second switch, "Let it see private and unlisted videos". It's off at first too, and only works together with the first one. Until both are on, `picture::now()` says `nothing` while such a video plays. If somebody turns it off in the middle of one, you get that answer again and no more cut-outs.

With `control`, your extension is still asked [before one plays](#before-something-plays), but `id`, `title`, the channel and the length are empty, and `advert-for` is nothing. They're empty for a public video too if its page loads slowly.

There's no way to know that such a video plays, so don't tell people that nothing does.

### Live streams

`is-live` is `true` and `length` is nothing. `position` counts from the start of what can be rewound. Marks don't show. Live streams were only tested with made-up data so far.

### Shorts and downloads

You hear nothing about them.

### Miniplayer and picture-in-picture

The events go on. Your cards come back with the large player.

## Chapters and captions

`chapters()` is empty until the page has loaded, and for videos without chapters. A `playing-changed` follows when they come.

`captions()` returns nothing the first time, because that question loads them. A `playing-changed` follows, and then you get the whole list. If the video has no captions, or they don't load, the list is empty. They're the captions that FerrisTube would pick for the person, and it doesn't matter whether they're turned on.

Only ask for captions if you need them. Each video then loads one more file.

## The description and the date

`playing::description()` is the text below the video, as plain text. `playing::published()` is the day it came out, such as `2026-03-05`. Both return nothing until the page has loaded. The date can also stay away, for example during a live stream.

## Seeing parts of the video

Your extension can name areas of the picture, and gets a small copy of one whenever it changes. That's enough to read a score, to notice a new slide, or to recognize an icon.

You need `"playing": true` and `"picture": true` in the manifest, and the world `extension-with-picture` instead of `extension`:

```rust
wit_bindgen::generate!({ path: "wit", world: "extension-with-picture" });
```

Then say what you want to see. This can go into `start`, because it counts for every video from then on:

```rust
picture::watch(&[WatchedArea {
    id: 1,
    area: Area { x: 0.8, y: 0.0, width: 0.2, height: 0.1 },
    columns: 128,
    rows: 36,
    threshold: 24.0,
    pause: 0.5,
    again: Some(0.3),
}])
```

The cut-outs arrive in a function of their own, `see` of `picture-hooks`. [One of the recipes](recipes.md#notice-when-a-corner-of-the-video-changes) has all of it, and the example `slide-finder` finds the slides of a talk.

### What counts as a change

FerrisTube compares each frame with the last cut-out you got, in squares of about 10 by 10 pixels in a 1080p video. One square that differs by `threshold` is enough.

That's only true for areas up to about a twentieth of the picture. Larger ones have larger squares, about 45 by 45 pixels if you watch the whole picture, and something small can change without being noticed. Name several small areas instead of a large one.

- 24 of 255 works well for text and icons on a plain background. Compression alone changes less than that.
- If something moves behind your area, it changes all the time. Then you get a cut-out after each `pause`, and your code has to look for itself.
- With a threshold of 0 you get one after each `pause` in any case.
- `pause` and `again` count in the video's own time. At double speed, everything comes twice as often.

Many things fade or slide in, and the first cut-out then shows them half done. `again` asks for a second one a moment later.

### What you get

| Field | What to expect |
| --- | --- |
| `id` | The one that you gave the area |
| `cause` | `first`, `changed` or `again`. `first` means that there was nothing to compare it with. It comes for every area after a jump, when another quality begins, when the window is back after it was minimized, and each time you call `watch` with another list, even for areas that were in the old one. |
| `time` | The time of the frame, in seconds |
| `area` | What was cut out, in shares of the picture. It's the area that you asked for. |
| `columns`, `rows` | The size that you asked for |

Don't squeeze a large area into a tiny cut-out. If one of its pixels stands for more than about 16 by 16 pixels of the video, FerrisTube only looks at some of them, and fine details are left to chance.

The pixels are bytes for red, green and blue, row by row from the top left. The example above gets 128 × 36 × 3 = 13,824 bytes.

FerrisTube decodes a little ahead, so a cut-out usually arrives about six frames before its own shows. That's a tenth of a second at 60 frames a second, and a quarter at 24. If you show a card for it, that card is early by that much. Compare `time` with `playing::now().position` if it matters.

HDR videos come in the colors that a display without HDR shows. In a lower quality the same area has less detail, so compare with some tolerance.

### When nothing comes

`picture::now()` says whether there's anything to see, and `playing-changed` follows when that changes:

| Answer | What it means |
| --- | --- |
| `ready` | Cut-outs come when something changes |
| `nothing` | No video plays, or one that you can't see: a 360° video, or a [private or unlisted](#private-and-unlisted-videos) one that the person hasn't allowed. |
| `unsupported` | It doesn't work on this device. For now, only Windows can do it, and it needs a graphics card with Direct3D 11. |

Handle `unsupported`, or people on Linux, macOS and phones will wonder why your extension does nothing.

No cut-outs come while the video is paused, while the window is minimized, or during an ad. You never see an ad or a Short.

### Keep it cheap

Watching costs the graphics card a little for every frame, so watch only what you need, and call `watch` with an empty list when you're done. Small cut-outs are also quicker for your own code: after each one, your extension [rests](limits.md#all-limits) for four times as long as it took.

While your code is busy, changes of the same area become one, and you get the newest picture.

## Controlling what plays

You need `"control": true` for this. The example `playback-rules` uses all of it.

### What plays now

`control::pause()`, `control::seek(position)`, `control::skip()` and `control::set_muted(is_muted)` do what their names say. `control::play()` goes on after your own `pause`.

The person always goes first:

- For 10 seconds after somebody has used the player, `pause`, `seek` and `skip` do nothing.
- `play` never starts what the person has paused.
- `set_muted` leaves the person's own volume alone. If they turn the sound on again, it stays on for this video.

You get no error if nothing happens. Look at `playing::now()` if you need to know, which takes `playing` too. To know when to act, use the events above: this pauses at the end of each chapter, for example.

<!-- from examples/extensions/playback-rules/src/lib.rs | // Pauses at the end of each chapter. | } -->
```rust
// Pauses at the end of each chapter.
fn pause_after_chapter(last: f64, position: f64) {
    let is_passed = |start: f64| start > 0.0 && last < start && start <= position;
    let has_ended = position - last < STEP && playing::chapters().iter().any(|chapter| is_passed(chapter.start));
    if has_ended && let Err(refusal) = control::pause() {
        log::write(&format!("The video wasn't paused: {refusal:?}"));
    }
}
```

### Before something plays

Use the world `extension-with-playback`. FerrisTube then calls `before_play` of `playback-hooks` once for everything that is about to play, and does what you answer:

<!-- from examples/extensions/playback-rules/src/lib.rs | impl PlaybackHooks for PlaybackRules { | } -->
```rust
impl PlaybackHooks for PlaybackRules {
    fn before_play(upcoming: Upcoming) -> Decision {
        let is_too_short = is_too_short(&upcoming.video);
        Decision {
            verdict: if is_too_short { Verdict::Skip } else { Verdict::Play },
            start: None,
            is_muted: !upcoming.video.is_advert && is_on("muted"),
        }
    }
}
```

What you get about it:

| Field | What to expect |
| --- | --- |
| `video` | What is about to play. Everything that isn't known yet is empty, also the `id`. |
| `video.is-advert` | Whether it's an ad. All the others are videos. |
| `advert-for` | The `id` of the video that an ad belongs to |

What you can answer:

| Field | What it does |
| --- | --- |
| `verdict` | `play` plays it. `skip` goes on as if it had never been there. `replace` plays another video. |
| `start` | Where a video starts, in seconds. A link with a time goes first. |
| `is-muted` | Whether it starts without sound |

- You have a tenth of a second, and a bit more on a phone. After that it plays, so don't do anything slow here.
- The question can come long before something is due, and for several things in a row. Something without an `id` can come again once FerrisTube knows more about it.
- A video that somebody has picked themselves always plays, and so does one that nothing follows. `skip` and `replace` are for videos that come by themselves, such as the next one of a playlist. `start` and `is-muted` always count.
- After a `replace`, the playlist or the queue goes on as it would have without it.
- Autoplay announces a video before you're asked about it. If you skip it, the next suggestion plays right away. If somebody presses "Play now", they have picked it.
- A video that repeats isn't a new one, so you aren't asked again.
- If several extensions want something, the first one that doesn't just say `play` gets its way.
- After a `skip`, the video can take a few seconds to load. YouTube decides how soon it can be fetched, and FerrisTube keeps to that.
- After 10 videos in a row that were skipped or replaced, the next one plays.
- You're never asked about Shorts and downloads.
- When FerrisTube starts, it waits up to 2 seconds for your extension before the first video.

## There are no timers

Nothing in the interface waits or repeats. While a video plays, `position-changed` is a clock that ticks about once a second, and `clock::now()` says how much time has passed. The example `break-reminder` works that way. While nothing plays, your extension sleeps.
