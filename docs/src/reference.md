# Reference

<!-- Written by examples/extensions/docs from crates/ferristube-wasm/wit/extension.wit. Change it there. -->

This page is generated from [`extension.wit`](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/wit/extension.wit), the file that defines the interface, and uses its names. Rust writes them differently: `playing-changed` is `Event::PlayingChanged`, and `is-live` is `is_live`.

Package `ferristube:extension@1.0.0`.

What a FerrisTube extension can see and do.

We can add functions and interfaces within version 1. Records and variants never change.

All text is UTF-8. FerrisTube removes control characters, including the ones that change the direction of text.

## What you can call

### `cards`

Cards beside the video or in a corner of it. Needs no permission.

- `show(card: card) -> result<_, refusal>`

  Shows a card. An extension can have 3 at once. They stay until `hide`, even when another video starts.

  This shares a limit with `spots.set` and `markers.set`: 10 calls a second, or 20 at once after a pause.

- `show-in(card: card, place: card-place) -> result<_, refusal>`

  Shows a card in a certain place. With `show`, it goes to the first slot in the manifest.

  Once the user has moved the extension's cards, all of them go where the user put them.

- `hide(id: string)`

  Does nothing if there is no card with this id.

#### enum `card-place`

Where a card goes. Each place has its own look.

- `beside`

  Beside or below the video. Needs the slot "beside".

- `corner`

  In the corner of the picture that all cards of the extension share. Needs the slot "video".

### `spots`

Spots on the current video, which disappear with it. Needs the permission "playing" and the slot "video".

- `set(spots: list<spot>) -> result<_, refusal>`

  Replaces all spots. Up to 50, with 5000 waypoints in total. An empty list removes them.

  Does nothing before the first `playing-changed` of a video.

### `markers`

Marks on the progress bar of the current video, which disappear with it. Needs the permission "playing" and the
slot "bar".

- `set(markers: list<marker>) -> result<_, refusal>`

  Replaces all marks. Up to 200. An empty list removes them.

  Does nothing before the first `playing-changed` of a video.

### `settings`

What the user chose for the options in the manifest.

- `get(id: string) -> option<setting>`

  Returns the default until the user changes it. Returns nothing for an unknown id, a heading, or a secret
  without a value.

### `store`

Saves text on the device until the extension is removed. Holds 1000 keys and 1 MB.

- `get(key: string) -> option<string>`
- `set(key: string, value: string) -> result<_, refusal>`

  A key can have 200 bytes.

- `remove(key: string)`
- `keys() -> list<string>`

  In alphabetical order.

### `clock`

The current time. There are no timers, so use the events for anything that repeats.

- `now() -> u64`

  Whole seconds since 1970, in UTC.

### `log`

Messages for the developer of the extension. Users can find them in the settings, under "Log".

- `write(line: string)`

  Adds a line. The log keeps the last 200, with 500 characters each.

### `playing`

Needs the permission "playing".

- `now() -> option<now-playing>`

  Returns nothing if no video is playing, or if the extension isn't allowed to know about it.

- `chapters() -> list<chapter>`

  Empty if the video has none, or until they have loaded.

- `captions() -> option<list<caption>>`

  The first call loads the captions and returns nothing. `playing-changed` follows when they arrive. An empty
  list means there are none.

- `description() -> option<string>`

  The text below the video, without formatting. Returns nothing without a video or until the page has loaded.
  Empty if the video has no description.

- `published() -> option<string>`

  The day the video was published or streamed, such as `2026-03-05`. Returns nothing if YouTube doesn't give a
  date.

### `picture`

Lets an extension see parts of the current video. Needs the permissions "playing" and "picture", and
`picture-hooks`, which receives the cut-outs.

FerrisTube checks the areas in every frame and only sends the ones that have changed. It never does so during
adverts or for 360° videos. For private and unlisted videos, the user has to allow it. Nothing arrives while the
video is paused or the window is minimized.

- `now() -> availability`

  `playing-changed` follows when the answer changes.

- `watch(areas: list<watched-area>) -> result<_, refusal>`

  Replaces the list of watched areas, for this video and all later ones. Up to 16. An empty list stops watching,
  and sending the same list again changes nothing.

  Works 5 times a second, or 10 times at once after a pause. Cut-outs of areas that are no longer in the list
  stop arriving.

#### enum `availability`

- `ready`

  Cut-outs arrive while the video plays.

- `nothing`

  There is nothing to see right now, because no video is playing or the extension isn't allowed to see it.

- `unsupported`

  This device can't do it. It currently only works on Windows.

#### record `watched-area`

- `id`: `u32`

  Arrives with each cut-out. Every area needs a different one.

- `area`: `area`

  Can be larger than the area of a spot. The areas can add up to the size of the whole picture.

- `columns`: `u32`

  The size of the cut-out, from 1 to 256 pixels on a side. FerrisTube scales the area to it.

- `rows`: `u32`
- `threshold`: `f64`

  How much the area has to change, from 0 to 255. Start with 24. FerrisTube compares small squares, about 10
  by 10 pixels in a picture with 1080 rows. If one of them differs by this much from the last cut-out, it
  sends a new one. With 0, it sends one after every pause. Areas larger than about a twentieth of the picture
  have larger squares and can miss small changes.

- `pause`: `f64`

  The shortest time between two cut-outs, from 0.2 to 60 seconds of the video.

- `again`: `option<f64>`

  Asks for a second cut-out this many seconds after a change, from 0 to 1, for something that fades or slides
  in. It arrives even if nothing has changed since, and another pause follows it.

#### enum `cause`

- `first`

  There is nothing to compare it with. This happens after `watch` with a different list, after a jump, when
  the quality changes, and when the window comes back from being minimized. Every area gets one.

- `changed`
- `again`

  The second one after a change.

- `asked`

  The extension asked for it. No version of FerrisTube supports this yet.

#### record `cut-out`

- `id`: `u32`

  The id of the area.

- `cause`: `cause`
- `time`: `f64`

  The time of the frame in seconds. The screen is about six frames behind it.

- `area`: `area`

  The part of the picture that was cut out.

- `columns`: `u32`
- `rows`: `u32`

### `web`

Requests to websites. Needs a site in the manifest.

- `send(request: request) -> result<u32, refusal>`

  Returns a number right away. The answer arrives later in `response`, with the same number.

  Allows one request a second, or 10 at once after a pause. Up to 4 can wait for an answer.

### `control`

Changes what plays now. Needs the permission "control".

The user's actions take priority. For 10 seconds after they have used the player, `pause`, `seek` and `skip` do
nothing. They don't return an error then, or when something isn't possible right now. All of these functions share
a limit of 2 calls a second, or 5 at once after a pause. They do nothing for Shorts and downloads.

- `play() -> result<_, refusal>`

  Resumes after an extension's `pause`. It doesn't resume a video that the user paused.

- `pause() -> result<_, refusal>`
- `seek(position: f64) -> result<_, refusal>`

  In seconds. Only works in a video, and not in an advert.

- `skip() -> result<_, refusal>`

  Goes to the next video, like the button in the player. Only works in a video, and not in an advert.

- `set-muted(is-muted: bool) -> result<_, refusal>`

  Mutes the video until another one opens, or unmutes it. It doesn't change the user's own choice. If they muted
  the sound, it stays muted, and if they turn it back on, it stays on for this video.

### `pages`

Needs the permission "pages", which no version of FerrisTube supports yet.

- `refresh() -> result<_, refusal>`

  Asks `page-hooks` about everything on the page again, because its answers have changed.

## What FerrisTube calls

### `events`

Every extension has to export this.

- `start()`

  Called once before anything else, and again after a crash. It can take 5 seconds.

- `handle(event: event)`

  Called for each event, one at a time. It can take a second.

### `playback-hooks`

Decides what plays next. Needs the permission "control".

- `before-play(upcoming: upcoming) -> decision`

  Called once for everything that is about to play, as soon as FerrisTube knows about it and before it loads
  anything. That can be long before it's due.

  FerrisTube waits up to a tenth of a second for the answer and then plays the video. A video that the user
  picked always plays, and so does one that nothing follows. For those, only `start` and `is-muted` count.

### `page-hooks`

Needs the permission "pages", which no version of FerrisTube supports yet.

- `look-at(place: place, items: list<page-item>) -> list<item-change>`

  Items that aren't in the answer stay the same.

### `picture-hooks`

Receives the cut-outs. Needs the permission "picture".

- `see(cut-out: cut-out, pixels: list<u8>)`

  Called when an area has changed. It can take a second, but the extension then rests for four times as long as
  it took. While the extension is busy, changes to the same area merge, and it gets the newest picture.

  The pixels go row by row from the top left. Each has three bytes for red, green and blue. HDR videos arrive in
  the colors that a display without HDR would show.

## Types

### enum `state`

What the player is doing.

- `loading`

  More of the video has to load before it can continue.

- `playing`
- `paused`

  Also used during an advert and after an error.

- `ended`

### record `video`

- `id`: `string`

  The 11 characters after `watch?v=`. Empty in `upcoming` if FerrisTube doesn't know it yet or the extension
  isn't allowed to.

- `title`: `string`
- `channel-id`: `string`

  Empty until the page has loaded, like `channel-name`.

- `channel-name`: `string`
- `length`: `option<f64>`

  In seconds. Not set for a live stream, or until the video has loaded.

- `is-live`: `bool`
- `is-short`: `bool`

  Always false in `playing.now`, because extensions don't get events for Shorts.

- `is-advert`: `bool`

  Always false in `playing.now`, because it never reports adverts.

### record `now-playing`

- `video`: `video`
- `state`: `state`
- `position`: `f64`

  In seconds.

- `speed`: `f64`

  1 is normal speed.

### record `chapter`

A chapter ends where the next one starts. The last one ends with the video.

- `title`: `string`
- `start`: `f64`

  In seconds.

### record `caption`

What is said between `start` and `end`, both in seconds.

- `start`: `f64`
- `end`: `f64`
- `text`: `string`

  Can have several lines.

### enum `text-style`

- `normal`
- `strong`

  Slightly bolder.

- `quiet`

  In a paler color.

### record `text`

- `text`: `string`

  Up to 2000 characters, or 300 in a corner or a spot. Long text wraps, and it can have several lines.

- `style`: `text-style`

### record `picture`

PNG, JPEG or WebP, not animated, and at most 2048 pixels on a side.

All pictures in a card can have 512 KB and 4 million pixels in total. The same limit applies to the pictures of
all spots.

- `data`: `list<u8>`
- `description`: `string`

  For people who can't see the picture.

### record `progress`

- `label`: `string`

  Can be empty.

- `value`: `option<f64>`

  From 0 to 1. Leave it out while the value is unknown.

### record `link`

- `label`: `string`
- `address`: `string`

  Has to start with https://

### variant `action`

What happens when the user presses something. Only a press can trigger it.

- `tell`: `string`

  Sends `pressed` with this text. The user doesn't see it. Up to 2000 bytes.

- `go-to`: `f64`

  Jumps to a time in the video, in seconds.

- `open`: `string`

  Opens an https:// address in the browser. FerrisTube shows the name of the site next to it.

### record `row`

One line of a list. Text that doesn't fit is cut off. Each text can have 200 characters.

- `title`: `string`
- `detail`: `option<string>`

  At the end of the line, in a paler color.

- `action`: `option<action>`

  What happens when the user presses the row.

- `is-current`: `bool`

  Whether to highlight the row.

### record `button`

- `label`: `string`
- `action`: `action`

### variant `part`

One piece of a card or a spot. FerrisTube shows them from top to bottom.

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

FerrisTube draws it in its own style.

- `id`: `string`

  Up to 200 characters. A card with the same id replaces the one before it.

- `title`: `string`

  Up to 200 characters.

- `looks`: `list<look>`

  What the card shows in each place it can go to, with at most one look for each. The user picks the place.

### record `marker`

A moment or a span on the progress bar.

- `start`: `f64`

  In seconds.

- `end`: `option<f64>`

  Leave it out for a single moment.

- `label`: `string`

  Appears when someone points at the mark. Without a label, only the color shows.

- `colour`: `u32`

  0xRRGGBB

### record `area`

In fractions of the picture, from 0 to 1, measured from its top left corner without the black bars. A spot can
cover at most a quarter of the picture.

- `x`: `f64`
- `y`: `f64`
- `width`: `f64`
- `height`: `f64`

### record `waypoint`

- `time`: `f64`

  A time in the video, in seconds.

- `area`: `area`

### record `spot`

An area of the picture that shows a note when someone points at it.

- `id`: `string`

  Arrives as the `source` of a press.

- `title`: `string`
- `parts`: `list<part>`

  The content of the note, up to 6 parts with 8 rows.

- `path`: `list<waypoint>`

  Where the spot is, in order of time. FerrisTube moves it evenly from one place to the next. It's visible
  from the first until the last, or until the end of the video if there is only one.

### variant `setting`

What the user chose for an option.

- `switch`: `bool`
- `number`: `f64`
- `text`: `string`

  The id of a choice, or the text the user typed.

- `words`: `list<string>`

  The entries of a list.

### enum `method`

- `get`
- `post`

### record `request`

- `method`: `method`
- `address`: `string`

  Has to start with https:// and belong to a site in the manifest.

- `headers`: `list<tuple<string, string>>`

  Up to 20, each with a name and a value. FerrisTube sets `host`, `cookie`, `content-length` and some others
  itself and refuses them here.

- `body`: `list<u8>`

  Up to 256 KB. Only `post` sends it.

### record `answer`

- `status`: `u16`

  For example 200. An error such as 404 is an answer too, and not a `web-problem`.

- `body`: `list<u8>`

  Up to 4 MB, already decompressed.

### enum `web-problem`

- `unreachable`

  There was no connection, or the site didn't answer in time.

- `left-the-site`

  The site redirected to one that isn't in the manifest, or redirected more than 5 times.

- `too-big`

  The answer has more than 4 MB.

### record `response`

- `request`: `u32`

  The number that `web.send` returned.

- `outcome`: `result<answer, web-problem>`

### record `press`

- `source`: `string`

  The id of the card or the spot.

- `text`: `string`

  The text of the `tell` action.

### variant `refusal`

Why FerrisTube refused a call.

- `invalid`: `string`

  Says what is wrong.

- `too-big`: `string`

  Says what is too big, and the limit.

- `too-often`

  Try again later. FerrisTube doesn't retry by itself.

- `unknown-site`: `string`

  The manifest doesn't list this site.

### variant `event`

While the extension is busy, events of the same kind merge into one. Presses don't merge, and up to 8 can wait.

- `playing-changed`

  The video or its state has changed, or chapters or captions have loaded.

- `position-changed`: `f64`

  Comes about once for every second of the video, and after a jump. Contains the position in seconds.

- `settings-changed`
- `pressed`: `press`
- `response`: `response`

### record `upcoming`

A video or an advert that is about to play. Fields that aren't known yet are empty.

- `video`: `video`
- `advert-for`: `option<string>`

  The video that an advert belongs to. Not set if the extension isn't allowed to know it.

### variant `verdict`

- `play`
- `skip`

  Leaves it out. FerrisTube doesn't load it and plays what comes after it.

- `replace`: `string`

  Plays the video with this id instead. Only works for a video. For an advert, it means the same as `play`.

### record `decision`

- `verdict`: `verdict`
- `start`: `option<f64>`

  Where to start, in seconds. Only for a video. If the user opened it at a certain time, that time counts
  instead.

- `is-muted`: `bool`

  Starts it without sound. The user can turn the sound back on.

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

  Not set for anything that isn't a video.

- `title`: `string`
- `channel-id`: `option<string>`
- `channel-name`: `option<string>`
- `is-sponsored`: `bool`
- `is-live`: `bool`
- `is-short`: `bool`

### variant `change`

- `hide`
- `rename`: `string`

  Shows a different title.

- `label`: `string`

  Adds a short word to the item.

### record `item-change`

- `item`: `u32`

  The item's position in the list that FerrisTube sent.

- `change`: `change`

## Worlds

### `extension`

For every extension. Only import what you need.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`

### `with-picture-hooks`

Include it with `extension` to see parts of the video.

- Imports: `types`, `picture`
- Exports: `picture-hooks`

### `extension-with-picture`

For an extension that sees parts of the video. Combines `extension` and `with-picture-hooks`.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`, `picture-hooks`

### `with-playback-hooks`

Include it with `extension` to decide what plays.

- Imports: `types`
- Exports: `playback-hooks`

### `extension-with-playback`

For an extension that decides what plays. Combines `extension` and `with-playback-hooks`.

- Imports: `types`, `cards`, `spots`, `markers`, `settings`, `store`, `clock`, `log`, `playing`, `picture`, `web`, `control`, `pages`
- Exports: `events`, `playback-hooks`

### `with-page-hooks`

Include it with `extension` to change lists of videos.

- Imports: `types`
- Exports: `page-hooks`
