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

- `show-in(card: card, place: card-place) -> result<_, refusal>`

  The same, for a card with a place of its own. With `show`, it goes to the first slot of the manifest.

  Once the person has moved the cards of the extension, all of them go where the person wants them.

- `hide(id: string)`

  Does nothing if there is no card with this id.

#### enum `card-place`

Where a card goes, each with a look of its own.

- `beside`

  Beside or below the video. Needs the slot "beside".

- `corner`

  In the corner of the picture that all cards of the extension share. Needs the slot "video".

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

- `description() -> option<string>`

  What stands below the video, as plain text. Nothing without a video, and until the page has loaded. Empty if the
  video has none.

- `published() -> option<string>`

  The day it was published or streamed, such as `2026-03-05`. Nothing if YouTube doesn't say it.

### `picture`

Shows parts of the video that plays. Needs the permissions "playing" and "picture", and `picture-hooks`, where the
cut-outs arrive.

FerrisTube looks at the areas in every frame, and only sends the ones that have changed. Never during adverts
or for videos that go all around the person, and for private and unlisted videos only if the person allows it.
Nothing comes while the video is paused or the window is minimized.

- `now() -> availability`

  `playing-changed` follows when this changes.

- `watch(areas: list<watched-area>) -> result<_, refusal>`

  Watches these areas instead of the ones before, in this video and all that follow. Up to 16. An empty list stops
  it, and the same list again changes nothing.

  Works 5 times a second, and 10 times at once after a pause. Cut-outs of the areas before don't come any more.

#### enum `availability`

- `ready`

  Cut-outs come as soon as the video goes on.

- `nothing`

  There is nothing to see right now: no video, or one that the extension may not see.

- `unsupported`

  This FerrisTube can't do it on this computer. For now, only Windows can.

#### record `watched-area`

- `id`: `u32`

  Comes back with each cut-out. Every area needs another one.

- `area`: `area`

  It can be larger than the one of a spot. All areas together can be as large as the picture.

- `columns`: `u32`

  The size of the cut-out, from 1 to 256 pixels on a side. FerrisTube scales the area to it.

- `rows`: `u32`
- `threshold`: `f64`

  How much the area has to change, from 0 to 255. 24 is a good start. FerrisTube compares small squares, about
  10 by 10 pixels in a picture with 1080 rows, and one that differs by this much from the last cut-out is
  enough. With 0, there is a cut-out after every pause. In an area larger than about a twentieth of the
  picture, the squares are larger too, so it can miss small changes.

- `pause`: `f64`

  The least time between two cut-outs, from 0.2 to 60 seconds of the video.

- `again`: `option<f64>`

  Asks for a second cut-out so many seconds after a change, from 0 to 1, for something that fades or slides
  in. It comes even if nothing has changed since then, and is followed by a pause of its own.

#### enum `cause`

- `first`

  There is nothing to compare it with: after `watch` with another list, after a jump, when another quality
  begins, and when the window is back after it was minimized. Then it comes for every area.

- `changed`
- `again`

  The second one after a change.

- `asked`

  The extension has asked for it, which no FerrisTube can do yet.

#### record `cut-out`

- `id`: `u32`

  The one of the area.

- `cause`: `cause`
- `time`: `f64`

  Of the frame that it's from, in seconds. The screen is about six frames behind that one.

- `area`: `area`

  What was cut out.

- `columns`: `u32`
- `rows`: `u32`

### `web`

Needs a site in the manifest.

- `send(request: request) -> result<u32, refusal>`

  Never waits. The answer comes as `response`, with the number that this returns.

  One request a second, 10 at once after a pause, and 4 that wait for their answer.

### `control`

Changes what plays now. Needs the permission "control".

What the person does goes first. For 10 seconds after they have used the player, `pause`, `seek` and `skip` do
nothing. They return no error then, and neither for something that isn't possible right now. All of them together
work twice a second, and 5 times at once after a pause. They do nothing for Shorts and downloads.

- `play() -> result<_, refusal>`

  Goes on after a `pause` of an extension. It doesn't start what the person has paused.

- `pause() -> result<_, refusal>`
- `seek(position: f64) -> result<_, refusal>`

  In seconds. Only works in a video, and not in an advert.

- `skip() -> result<_, refusal>`

  Goes on to the next video, like the button in the player. Only works in a video, and not in an advert.

- `set-muted(is-muted: bool) -> result<_, refusal>`

  Takes the sound away until another video opens, or brings it back. It doesn't change what the person has chosen:
  what they have muted stays muted, and once they turn the sound on again, it stays on for this video.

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

Has a say in what comes next. Needs the permission "control".

- `before-play(upcoming: upcoming) -> decision`

  Comes once for everything that is about to play, as soon as FerrisTube knows of it and before anything of it
  loads. That can be long before it's due.

  FerrisTube waits for a tenth of a second at most, and then plays it. A video that the person has picked
  themselves always plays, and so does one that nothing follows. For those, only `start` and `is-muted` count.

### `page-hooks`

Needs the permission "pages", which no FerrisTube gives yet.

- `look-at(place: place, items: list<page-item>) -> list<item-change>`

  Items that aren't in the answer stay as they are.

### `picture-hooks`

Needs the permission "picture".

- `see(cut-out: cut-out, pixels: list<u8>)`

  One area has changed. It can take a second, but the extension then rests for four times as long. Changes of an
  area become one while the extension is busy, with the newest picture.

  The pixels go row by row from the top left. Each has three bytes, for red, green and blue. HDR videos come in
  the colors that a display without HDR shows.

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

  The 11 characters after `watch?v=`. Empty in `upcoming` if it isn't known yet, or if the extension may not
  know it.

- `title`: `string`
- `channel-id`: `string`

  Empty until the page has loaded, like `channel-name`.

- `channel-name`: `string`
- `length`: `option<f64>`

  In seconds. Unknown for a live stream, and until the video has loaded.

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
picture is the most that a spot can cover.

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

Something that is about to play, a video or an advert. What isn't known yet is empty.

- `video`: `video`
- `advert-for`: `option<string>`

  The video that an advert belongs to. Nothing if the extension may not know which one that is.

### variant `verdict`

- `play`
- `skip`

  As if it had never been there: nothing of it loads, and what comes after it plays.

- `replace`: `string`

  Plays the video with this id instead. Only for a video, and `play` for anything else.

### record `decision`

- `verdict`: `verdict`
- `start`: `option<f64>`

  Where to start, in seconds. Only for a video. If the person opened it at a certain time, that counts.

- `is-muted`: `bool`

  Starts it without sound. The person can turn that on again.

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

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`

### `with-picture-hooks`

Include it beside `extension` to see parts of the video.

- Imports: `types`, `picture`
- Exports: `picture-hooks`

### `extension-with-picture`

For an extension that sees parts of the video. It's `extension` and `with-picture-hooks` in one.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`, `picture-hooks`

### `with-playback-hooks`

Include it beside `extension` to decide what plays.

- Imports: `types`
- Exports: `playback-hooks`

### `extension-with-playback`

For an extension that decides what plays. It's `extension` and `with-playback-hooks` in one.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`, `playback-hooks`

### `with-page-hooks`

Include it beside `extension` to change lists of videos.

- Imports: `types`
- Exports: `page-hooks`
