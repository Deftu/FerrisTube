# Reference

<!-- Written by examples/extensions/docs from crates/ferristube-wasm/wit/extension.wit. Change it there. -->

This page is made from [`extension.wit`](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/wit/extension.wit), the file that defines the interface. The names are the ones in that file. In Rust, `playing-changed` is `Event::PlayingChanged` and `is-live` is `is_live`.

Package `ferristube:extension@1.0.0`.

SPDX-License-Identifier: MIT
Copyright (c) 2026 Deftu
What a FerrisTube extension can see and do.

Within version 1, functions and interfaces can be added. Records and variants never change.

All text is UTF-8. FerrisTube takes out control characters and the ones that turn the direction of text.

## What you can call

### `cards`

What an extension shows beside the video or in a corner of it. Needs no permission.

- `show(card: card) -> result<_, refusal>`

  Up to 3 at once. They stay until `hide`, also when another video starts.

  Together with `spots.set` and `markers.set`, this works 10 times a second, and 20 times at once after a pause.

- `hide(id: string)`

  Does nothing if there is no card with this id.

### `spots`

Needs the permission "playing" and the slot "video". For the video that plays now. They go away with it.

- `set(spots: list<spot>) -> result<_, refusal>`

  Replaces all of them. Up to 50, with 5000 places in their paths together. An empty list takes them away.

  Before the first `playing-changed` of a video, this does nothing.

### `markers`

Needs the permission "playing" and the slot "bar". For the video that plays now. They go away with it.

- `set(markers: list<marker>) -> result<_, refusal>`

  Replaces all of them. Up to 200. An empty list takes them away.

  Before the first `playing-changed` of a video, this does nothing.

### `settings`

What the person chose for the settings in the manifest.

- `get(id: string) -> option<setting>`

  The default until the person changes it. Nothing for an unknown id, a heading, and a secret without a value.

### `store`

Stays on this computer until the extension is removed. Holds 1000 keys and 1 MB.

- `get(key: string) -> option<string>`
- `set(key: string, value: string) -> result<_, refusal>`

  A key can have 200 bytes.

- `remove(key: string)`
- `keys() -> list<string>`

  In alphabetical order.

### `clock`

There is nothing that waits or repeats. Use the events for that.

- `now() -> u64`

  Whole seconds since 1970, in UTC.

### `log`

Lines for the person who writes the extension. They're in the settings, under "Log".

- `write(line: string)`

  Keeps the last 200 lines, with 500 characters each.

### `playing`

Needs the permission "playing".

- `now() -> option<now-playing>`

  Nothing without a video, and while one plays that the extension may not hear about.

- `chapters() -> list<chapter>`

  Empty if the video has none, and until they have loaded.

- `captions() -> option<list<caption>>`

  Asking for the first time loads them. `playing-changed` follows when they're here. An empty list says that
  there are none.

### `web`

Needs a site in the manifest.

- `send(request: request) -> result<u32, refusal>`

  Never waits. The answer comes as `response`, with the number that this returns.

  One request a second, 10 at once after a pause, and 4 that wait for their answer.

### `control`

Needs the permission "control", which no FerrisTube gives yet.

- `play() -> result<_, refusal>`
- `pause() -> result<_, refusal>`
- `seek(position: f64) -> result<_, refusal>`
- `skip() -> result<_, refusal>`

  Ends what plays now, a video or an advert.

- `set-muted(is-muted: bool) -> result<_, refusal>`

### `pages`

Needs the permission "pages", which no FerrisTube gives yet.

- `refresh() -> result<_, refusal>`

  Asks `page-hooks` again for everything on the page, because its answers have changed.

## What FerrisTube calls

### `events`

What every extension has.

- `start()`

  Once, before anything else, and again after a crash. It can take 5 seconds.

- `handle(event: event)`

  For every event, one after the other. It can take a second.

### `playback-hooks`

Needs the permission "control", which no FerrisTube gives yet.

- `before-play(upcoming: upcoming) -> decision`

  FerrisTube waits for a tenth of a second at most, and then plays it.

### `page-hooks`

Needs the permission "pages", which no FerrisTube gives yet.

- `look-at(place: place, items: list<page-item>) -> list<item-change>`

  Items that aren't in the answer stay as they are.

## Types

### enum `state`

What the player is doing.

- `loading`

  It has to load more before it can go on.

- `playing`
- `paused`

  Also during an advert, and after a failure.

- `ended`

### record `video`

- `id`: `string`

  The 11 characters after `watch?v=`.

- `title`: `string`
- `channel-id`: `string`

  Empty until the page has loaded, like `channel-name`.

- `channel-name`: `string`
- `length`: `option<f64>`

  In seconds. Unknown for a live stream, and until the video has loaded. During an advert, it can be the length
  of that.

- `is-live`: `bool`
- `is-short`: `bool`

  Always false in `playing.now`, because extensions don't hear about Shorts.

- `is-advert`: `bool`

  Always false in `playing.now`, because extensions don't hear about adverts there.

### record `now-playing`

- `video`: `video`
- `state`: `state`
- `position`: `f64`

  In seconds.

- `speed`: `f64`

  1 is the usual speed.

### record `chapter`

It ends where the next one starts, and the last one at the end of the video.

- `title`: `string`
- `start`: `f64`

  In seconds.

### record `caption`

What is said between two moments of the video, in seconds.

- `start`: `f64`
- `end`: `f64`
- `text`: `string`

  Can have several lines.

### enum `text-style`

- `normal`
- `strong`

  A little bolder.

- `quiet`

  In a paler color.

### record `text`

- `text`: `string`

  Up to 2000 characters, or 300 in a corner and for a spot. It wraps, and can have several lines.

- `style`: `text-style`

### record `picture`

PNG, JPEG or WebP, not animated, and at most 2048 pixels on a side.

All pictures of a card can have 512 KB and 4 million pixels together, and so can all pictures of the spots.

- `data`: `list<u8>`
- `description`: `string`

  For people who can't see it.

### record `progress`

- `label`: `string`

  Can be empty.

- `value`: `option<f64>`

  From 0 to 1. Nothing while it's unknown.

### record `link`

- `label`: `string`
- `address`: `string`

  Has to start with https://

### variant `action`

What happens when a person presses something. Only a press can do it.

- `tell`: `string`

  Sends `pressed` with this text, which nobody sees. Up to 2000 bytes.

- `go-to`: `f64`

  Goes to a time in the video, in seconds.

- `open`: `string`

  Opens an https:// address in the browser. FerrisTube shows the name of the site beside it.

### record `row`

One line of a list. What doesn't fit is cut off. The texts can have 200 characters.

- `title`: `string`
- `detail`: `option<string>`

  At the end of the line, in a paler color.

- `action`: `option<action>`

  What pressing the row does.

- `is-current`: `bool`

  Whether it stands out from the others.

### record `button`

- `label`: `string`
- `action`: `action`

### variant `part`

One piece of a card or a spot. They go below each other.

- `text`: `text`
- `picture`: `picture`
- `rows`: `list<row>`
- `progress`: `progress`
- `button`: `button`
- `link`: `link`

### variant `look`

- `beside`: `list<part>`

  Beside or below the video, with room for lists: 20 parts and 500 rows. Needs the slot "beside".

- `corner`: `list<part>`

  Small, in a corner of the picture: 6 parts and 8 rows. Needs the slot "video".

### record `card`

FerrisTube draws it, in its own look.

- `id`: `string`

  Up to 200 characters. A card with the same id replaces the one before it.

- `title`: `string`

  Up to 200 characters.

- `looks`: `list<look>`

  What it shows in each place it can go to, each of them once. The person picks the place.

### record `marker`

Something to point out on the progress bar.

- `start`: `f64`

  In seconds.

- `end`: `option<f64>`

  Nothing for a single moment.

- `label`: `string`

  Shows when someone points at that place of the bar. Without one, only the color shows.

- `colour`: `u32`

  0xRRGGBB

### record `area`

In shares of the picture without its black bars, from 0 to 1, from its top left corner. A quarter of the
picture is the most that one can cover.

- `x`: `f64`
- `y`: `f64`
- `width`: `f64`
- `height`: `f64`

### record `waypoint`

- `time`: `f64`

  Of the video, in seconds.

- `area`: `area`

### record `spot`

An area of the picture that says something when someone points at it.

- `id`: `string`

  Comes back as the `source` of a press.

- `title`: `string`
- `parts`: `list<part>`

  What it says, up to 6 parts with 8 rows.

- `path`: `list<waypoint>`

  Where it is, in order of time. FerrisTube moves it evenly from one to the next. It's there from the
  first until the last, and until the end of the video if there is only one.

### variant `setting`

What the person chose for one of the settings.

- `switch`: `bool`
- `number`: `f64`
- `text`: `string`

  The id of a choice, or what the person typed.

- `words`: `list<string>`

  The entries of a list.

### enum `method`

- `get`
- `post`

### record `request`

- `method`: `method`
- `address`: `string`

  Has to start with https://, and has to be on a site that the manifest names.

- `headers`: `list<tuple<string, string>>`

  Up to 20, each with its name and its value. FerrisTube sets `host`, `cookie`, `content-length` and some
  others itself, and refuses them here.

- `body`: `list<u8>`

  Up to 256 KB. Only `post` sends it.

### record `answer`

- `status`: `u16`

  Such as 200. One like 404 is an answer too, and not a `web-problem`.

- `body`: `list<u8>`

  Up to 4 MB, already unpacked.

### enum `web-problem`

- `unreachable`

  No connection, or the site didn't answer in time.

- `left-the-site`

  It sent the request on to a site that the manifest doesn't name, or more than 5 times.

- `too-big`

  The answer has more than 4 MB.

### record `response`

- `request`: `u32`

  What `web.send` returned.

- `outcome`: `result<answer, web-problem>`

### record `press`

- `source`: `string`

  The id of the card or the spot.

- `text`: `string`

  The text of the `tell` action.

### variant `refusal`

Why FerrisTube didn't do something.

- `invalid`: `string`

  Says what is wrong.

- `too-big`: `string`

  Says what is too big, and the limit.

- `too-often`

  Try again later. FerrisTube doesn't do it by itself.

- `unknown-site`: `string`

  The manifest doesn't name this site.

### variant `event`

Several of the same kind become one while the extension is busy, but every `pressed` counts, up to 8 at once.

- `playing-changed`

  Another video, no video, another state, or chapters or captions that have loaded.

- `position-changed`: `f64`

  About once for every second of the video, and after a jump.

- `settings-changed`
- `pressed`: `press`
- `response`: `response`

### record `upcoming`

Something that is about to play, a video or an advert.

- `video`: `video`
- `advert-for`: `option<string>`

  The video that an advert belongs to.

### variant `verdict`

- `play`
- `skip`
- `replace`: `string`

  Plays the video with this id instead.

### record `decision`

- `verdict`: `verdict`
- `start`: `option<f64>`

  Where to start, in seconds.

- `is-muted`: `bool`

### enum `place`

The page that a list of videos is on.

- `home`
- `subscriptions`
- `search`
- `channel`
- `playlist`
- `related`
- `shorts`
- `other`

### record `page-item`

- `video-id`: `option<string>`

  Nothing for something that isn't a video.

- `title`: `string`
- `channel-id`: `option<string>`
- `channel-name`: `option<string>`
- `is-sponsored`: `bool`
- `is-live`: `bool`
- `is-short`: `bool`

### variant `change`

- `hide`
- `rename`: `string`

  Another title.

- `label`: `string`

  A short word on the item.

### record `item-change`

- `item`: `u32`

  Where the item is in the list that FerrisTube sent.

- `change`: `change`

## Worlds

### `extension`

For every extension. It only has to use the imports that it needs.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `web`, `control`, `pages`
- Exports: `events`

### `with-playback-hooks`

Include it beside `extension` to decide what plays.

- Imports: `types`
- Exports: `playback-hooks`

### `with-page-hooks`

Include it beside `extension` to change lists of videos.

- Imports: `types`
- Exports: `page-hooks`
