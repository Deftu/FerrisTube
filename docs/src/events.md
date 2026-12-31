# Hearing about the video

FerrisTube calls `start` once and then calls `handle` with one event at a time. You can call `now()`, `chapters()` and `captions()` whenever you need more detail.

Most of this page needs `"playing": true`. The exceptions are `settings-changed`, `pressed` and `response`, which need no permission of their own, and [controlling what plays](#controlling-what-plays), which has a separate one.

If you want to look at the video itself, go to [Seeing parts of the video](#seeing-parts-of-the-video).

## The events

| Event | When it comes |
| --- | --- |
| `playing-changed` | A different video is playing, or none. It also comes when the state, speed, title or length changes, when chapters or captions have loaded, and when `picture::now()` has a new answer. |
| `position-changed` | About once for every second of the video, and after a jump. It contains the position in seconds. |
| `pressed` | Someone pressed something with the action `tell` |
| `settings-changed` | Someone changed an option |
| `response` | A website has answered, or a request has failed |

`playing-changed` doesn't say what has changed. Call `playing::now()` and compare the fields you care about. The recipe [Do something once for each video](recipes.md#do-something-once-for-each-video) does this by remembering the last ID.

## The order

When someone opens a video, events usually arrive in this order:

1. `playing-changed`, with `now()` returning nothing, because the last video is gone.
2. `playing-changed` for the new video. If the chapters loaded quickly, they're already there.
3. `position-changed`, about once a second from here on.
4. `playing-changed` again once the captions have loaded, if you asked for them.

A few rules apply:

- `playing-changed` always comes before a video's first `position-changed`.
- While your code is busy, events of the same kind merge into one. You might get a single `playing-changed` for a new video and its chapters, or miss a few positions. The latest one always arrives.
- If several events are waiting, they arrive in this order: `pressed`, `response`, `settings-changed`, `playing-changed`, cut-outs of the video, `position-changed`. If your code is slow, cut-outs and `position-changed` take turns.
- Up to 8 presses can wait. FerrisTube drops any beyond that.

After a crash, FerrisTube starts your extension again. It calls `start`, and `playing-changed` follows if a video is playing. Your variables are reset, and your cards, marks, spots and watched areas are gone.

## What `now()` returns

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

`now()` returns nothing if no video is open, or if you aren't allowed to know about the current one.

## Special cases

### Seeking

After a jump you get `position-changed` with the new position, even if the video is paused. You may get a `playing-changed` as well, because the video has to load for a moment.

### Speed

Events follow the video's own time. At double speed, `position-changed` comes about twice a second.

### Ads

While an ad plays, the video counts as `paused`, or as `ended` if the ad comes after it. No other field changes, and nothing in `playing` tells you there's an ad. Cards beside the video stay visible. Everything on the video is hidden until the ad is over.

### Private and unlisted videos

By default you get no events for these. `now()` returns nothing, and your cards, spots and marks are hidden. Users can allow them with "Tell it about private and unlisted videos" on your extension's settings page. Streamer mode can still hide them from you after that.

To see the picture of such a video, you also need "Let it see private and unlisted videos". It's off by default and only works if the first switch is on. Until both are on, `picture::now()` returns `nothing` while the video plays. If the user turns the switch off halfway through a video, you get that answer again and the cut-outs stop.

With `control`, FerrisTube still asks you [before one plays](#before-something-plays), but `id`, `title`, the channel and the length are empty, and `advert-for` is nothing. The same can happen for a public video if its page loads slowly.

You can't tell that a private video is playing, so avoid messages like "Nothing is playing".

### Live streams

`is-live` is `true` and `length` is nothing. `position` counts from the earliest point you can rewind to. Marks don't show. So far we've only tested live streams with made-up data.

### Shorts and downloads

You get no events for them.

### Miniplayer and picture-in-picture

Events keep coming. Your cards return when the large player does.

## Chapters and captions

`chapters()` is empty until the page has loaded, and stays empty for videos without chapters. A `playing-changed` follows when they arrive.

`captions()` returns nothing the first time, because calling it is what loads them. After the next `playing-changed`, it returns the whole list. The list is empty if the video has no captions or they failed to load. You get the captions FerrisTube would pick for the user, whether or not they have captions turned on.

Loading captions costs one extra file per video, so only ask if you need them.

## The description and the date

`playing::description()` returns the text below the video as plain text. `playing::published()` returns the day the video came out, such as `2026-03-05`. Both return nothing until the page has loaded. Some videos never get a date, for example live streams that are still running.

## Seeing parts of the video

Your extension can watch areas of the picture and get a small copy of one whenever it changes. That's enough to read a score, notice a new slide or recognize an icon.

You need `"playing": true` and `"picture": true` in the manifest, and the world `extension-with-picture` instead of `extension`:

```rust
wit_bindgen::generate!({ path: "wit", world: "extension-with-picture" });
```

Then list the areas you want to watch. You can do this in `start`, because the list applies to every video from then on:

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

Cut-outs arrive in a separate function, `see` in `picture-hooks`. The recipe [Notice when a corner of the video changes](recipes.md#notice-when-a-corner-of-the-video-changes) has the full code, and the example `slide-finder` uses it to find the slides of a talk.

### What counts as a change

FerrisTube splits each area into squares of about 10 by 10 pixels in a 1080p video and compares every frame with the last cut-out you got. If one square differs by `threshold` or more, you get a new cut-out.

That size holds for areas up to about a twentieth of the picture. Larger areas have larger squares, up to about 45 by 45 pixels if you watch the whole picture, so small changes can go unnoticed. Watching several small areas works better than watching one large one.

- A threshold of 24 out of 255 works well for text and icons on a plain background. Compression alone changes less than that.
- If something moves behind your area, it changes constantly. You then get a cut-out after every `pause`, and your code has to sort them out.
- With a threshold of 0, you always get one after every `pause`.
- `pause` and `again` are measured in the video's own time. At double speed, everything comes twice as often.

Many things fade or slide in, so the first cut-out may show them halfway. Set `again` to get a second one a moment later.

### What you get

| Field | What to expect |
| --- | --- |
| `id` | The one you gave the area |
| `cause` | `first`, `changed` or `again`. `first` means there was nothing to compare with. You get one for every area after a jump, when the quality changes, when the window comes back from being minimized, and when you call `watch` with a different list, even for areas that were in the old list. |
| `time` | The time of the frame, in seconds |
| `area` | The area you asked for, in fractions of the picture |
| `columns`, `rows` | The size you asked for |

Don't shrink a large area into a tiny cut-out. If one of its pixels covers more than about 16 by 16 pixels of the video, FerrisTube only samples some of them, and fine details may be missing.

The pixels are bytes for red, green and blue, row by row from the top left. The example above gets 128 × 36 × 3 = 13,824 bytes.

FerrisTube decodes slightly ahead, so a cut-out usually arrives about six frames before its frame is on the screen. That's a tenth of a second at 60 frames a second and a quarter at 24. A card you show in response appears that much too early. If it matters, compare `time` with `playing::now().position`.

HDR videos arrive in the colors a display without HDR would show. At lower quality the same area has less detail, so allow for some difference when you compare.

### When nothing comes

`picture::now()` tells you whether there's anything to see. You get `playing-changed` when the answer changes:

| Answer | What it means |
| --- | --- |
| `ready` | Cut-outs come when something changes |
| `nothing` | No video is playing, or it's one you can't see. That includes 360° videos, and [private or unlisted](#private-and-unlisted-videos) ones that the user hasn't allowed. |
| `unsupported` | It doesn't work on this device. It currently needs Windows and a graphics card with Direct3D 11. |

Handle `unsupported`, for example with a short message. Otherwise people on Linux, macOS and phones won't know why your extension does nothing.

You get no cut-outs while the video is paused, the window is minimized or an ad is playing. Extensions never see ads or Shorts.

### Performance

Every watched area costs the graphics card a little work on each frame. Watch only what you need, and call `watch` with an empty list when you're done. Smaller cut-outs also help your own code: after each one, your extension [rests](limits.md#all-limits) for four times as long as it took to handle it.

While your code is busy, changes to the same area merge, and you get the newest picture.

## Controlling what plays

This needs `"control": true`. The example `playback-rules` uses everything in this section.

### The current video

Use `control::pause()`, `control::seek(position)`, `control::skip()` and `control::set_muted(is_muted)`. `control::play()` resumes after a `pause` of your own.

The user's actions take priority:

- For 10 seconds after someone has used the player, `pause`, `seek` and `skip` do nothing.
- `play` never resumes a video that the user paused.
- `set_muted` doesn't change the user's own volume. If they turn the sound back on, it stays on for this video.

FerrisTube doesn't return an error when it ignores a call. If you need to know, check `playing::now()`, which also needs `playing`. To decide when to act, use the events above. This code pauses at the end of each chapter:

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

Use the world `extension-with-playback`. FerrisTube then calls `before_play` in `playback-hooks` once for everything that's about to play, and follows your answer:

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

You get:

| Field | What to expect |
| --- | --- |
| `video` | What's about to play. Fields that aren't known yet are empty, and that can include the `id`. |
| `video.is-advert` | Whether it's an ad. If not, it's a video. |
| `advert-for` | The `id` of the video that an ad belongs to |

You can answer with:

| Field | What it does |
| --- | --- |
| `verdict` | `play` plays it. `skip` leaves it out. `replace` plays another video instead. |
| `start` | Where the video starts, in seconds. If the user opened a link with a time, that time counts. |
| `is-muted` | Whether it starts without sound |

- You have a tenth of a second to answer, and slightly longer on a phone. After that the video plays anyway, so don't do anything slow here.
- FerrisTube may ask long before something is due, and about several things in a row. If it asked about something without an `id`, it can ask again once it knows more.
- `skip` and `replace` only work on videos that start by themselves, such as the next one in a playlist. A video the user picked always plays, and so does one that nothing follows. `start` and `is-muted` work for every video.
- After a `replace`, the playlist or queue continues as it would have otherwise.
- Autoplay announces the next video before FerrisTube asks you about it. If you skip it, the next suggestion plays right away. If the user presses "Play now", that counts as picking it.
- FerrisTube doesn't ask again when a video repeats.
- If several extensions want different things, the first answer other than a plain `play` wins.
- After a `skip`, the next video can take a few seconds to load. YouTube decides how soon it can be fetched, and FerrisTube respects that.
- After 10 skipped or replaced videos in a row, the next one plays.
- FerrisTube never asks about Shorts or downloads.
- When FerrisTube starts, it waits up to 2 seconds for your extension before it plays the first video.

## There are no timers

Extensions can't wait or schedule anything. While a video plays, `position-changed` arrives about once a second, and `clock::now()` tells you how much time has passed. `break-reminder` works this way. While nothing plays, your extension sleeps.
