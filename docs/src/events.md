# Hearing about the video

FerrisTube calls `start` once, and then `handle` with one event at a time. `now()`, `chapters()` and `captions()` tell you more, whenever you ask.

You need `"playing": true` for all of this but `settings-changed`, `pressed` and `response`.

## The events

| Event | When it comes |
| --- | --- |
| `playing-changed` | Another video plays, or none. The state, the speed, the title or the length has changed. Chapters or captions have loaded. |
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
- If several things wait, `pressed` goes first, then `response`, `settings-changed`, `playing-changed` and `position-changed`.
- Up to 8 presses wait. More are lost.

After a crash, FerrisTube starts your extension again. `start` runs, and `playing-changed` follows if a video plays. Everything you kept in variables is gone, and so are your cards, marks and spots.

## What `now()` says

| Field | What to expect |
| --- | --- |
| `video.id` | The 11 characters from the address |
| `video.length` | In seconds. Nothing for a live stream, and wrong during an [ad](#ads). |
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

During an ad, the video counts as `paused`, and the position stays where it is. Nothing tells you directly that there's an ad, but `length` can be the length of the ad until it's over. If you need the length, read it again when the state is `playing`. Your cards beside the video stay, and everything on the video hides until the ad is over.

### Private and unlisted videos

You hear nothing about them. `now()` returns nothing, and your cards, spots and marks are hidden. The person can allow it with "Tell it about private and unlisted videos" in the settings of your extension. Even then, Streamer mode can still keep them from you.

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

## There are no timers

Nothing in the interface waits or repeats. While a video plays, `position-changed` is a clock that ticks about once a second, and `clock::now()` says how much time has passed. The example `break-reminder` works that way. While nothing plays, your extension sleeps.
