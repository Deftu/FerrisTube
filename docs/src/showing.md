# Showing things

An extension describes what it wants to show, and FerrisTube draws it to match the rest of the app. There are three places for it, called slots. List the ones you use in the [manifest](package.md#permissions).

| Slot | What goes there | Where it appears |
| --- | --- | --- |
| `beside` | Cards with the look `beside` | At the top of the right column, or below the video in a narrow window and in theater mode. In full screen, a button in the player opens them. |
| `video` | Cards with the look `corner`, and spots | On the picture, including in theater mode and full screen |
| `bar` | Marks | On the progress bar |

On a phone, cards from both slots appear below the video, and spots don't appear at all.

Nothing shows on the video during ads, in the miniplayer, in picture-in-picture or after the video has ended.

## Cards

A card has an `id`, a title and one look for each place it can go:

```rust
let card = Card {
    id: "notes".to_owned(),
    title: "Notes".to_owned(),
    looks: vec![Look::Beside(large), Look::Corner(small)],
};
cards::show(&card)
```

If you call `cards::show` again with the same `id`, it replaces the card. `cards::hide` removes it. You can have up to three cards at once.

Users can move your cards between the slots in your manifest. A card without a look for its current place doesn't show, so if you list both slots, send both looks every time. You can also leave one out on purpose. `break-reminder` does this to keep its card off the video until it's time for a break.

To give a single card its own place, use `cards::show_in(&card, CardPlace::Corner)` or `CardPlace::Beside`. This overrides the order in your manifest, and the card needs a look for that place. Once a user has moved your cards, all of them go where the user put them.

Cards stay when the next video starts. If your extension has `playing`, FerrisTube hides them while no video is playing, or while a video is playing that you aren't allowed to know about.

### Parts

A look is a list of parts, shown from top to bottom:

| Part | What it is |
| --- | --- |
| `text` | A paragraph, in one of three styles: `normal`, `strong` or `quiet`. It wraps, and `\n` starts a new line. |
| `picture` | A PNG, JPEG or WebP. It's centered and 160 pixels high, or 64 on the video. Very wide pictures are scaled down further to fit. |
| `rows` | A list. Each row has a title, and can have a detail at its end and an action. More than 12 rows scroll. |
| `progress` | A bar from 0 to 1 with an optional label. It's empty if you don't give it a value. |
| `button` | A button with an action |
| `link` | A link with the name of its site next to it |

### Actions

An action only runs when the user presses something. None of them needs a permission.

| Action | What it does |
| --- | --- |
| `tell` | Sends your extension a `pressed` event with a text you chose and the `id` of the card or spot |
| `go-to` | Jumps to a time in the video, in seconds |
| `open` | Opens an `https://` address in the browser |

### How much fits

| | Beside the video | In a corner, and in a spot |
| --- | --- | --- |
| Parts | 20 | 6 |
| Rows, in all lists together | 500 | 8 |
| Characters in a text | 2000 | 300 |
| Characters in a title, label or row | 200 | 200 |

The pictures in one card can have 512 KB and about 4 million pixels in total, and each can be up to 2048 pixels on a side. Animated pictures don't work.

FerrisTube never shortens content to make it fit. If anything is over the limit, it refuses the whole card, so shorten text that comes from somewhere else before you show it.

### On the video

All cards on the video together can cover 15% of the picture. Each extension gets one corner for all its cards, so at most four extensions fit. Cards move out of the way of captions, controls and end cards. When there isn't enough room, a card folds into your icon, and the user can unfold it.

Keep a corner look to a line or two. Anyone who wants more can move the card beside the video.

## Spots

A spot is an area of the picture. Its outline appears together with the player's controls. Pointing at it shows the text, and clicking keeps the text open.

Spots need `playing` and the slot `video`. Positions are fractions of the picture from 0 to 1, and `x` and `y` give the top left corner. Black bars don't count, so the same numbers work at any window size:

```rust
Area { x: 0.25, y: 0.5, width: 0.1, height: 0.2 }
```

To make a spot move, give it a path, which is a list of areas with times. Send the whole path at once. FerrisTube moves the spot evenly from one to the next, and it stays in step at double speed and after a jump. The recipe [A spot that follows something](recipes.md#a-spot-that-follows-something) does this with a ferry.

- A spot with one place appears at that time and stays until the end of the video.
- A spot with several places is there from the first one until the last.
- One spot can cover up to a quarter of the picture. All spots visible at the same time share another quarter, and smaller ones go first.
- You can have 50 spots with 5000 places between them. `spots::set` replaces them all.

## Marks

```rust
markers::set(&[
    Marker { start: 30.0, end: None, label: "Crossing the water".to_owned(), colour: 0xffb74d },
    Marker { start: 90.0, end: Some(132.0), label: "The near shore".to_owned(), colour: 0x81c784 },
])
```

A mark without an end is a single moment and is as tall as the bar. A mark with an end fills only the lower half of the bar, so that SponsorBlock's segments stay visible above it. The label appears when someone points at the mark or holds a finger on it. It only has room for a few words.

Marks need `playing` and the slot `bar`. You can have up to 200, and `markers::set` replaces them all. Live streams don't show marks.

Marks and spots belong to one video and disappear when another starts. Set them again after `playing-changed`. Setting them in `start` does nothing.

## Colors

Only marks have a color that you choose, written as `0xRRGGBB`. Everything else follows the user's light or dark theme. The progress bar is dark and see-through in both themes, and the played part is red. Light, strong colors are easiest to see on it.

Your icon is 18 pixels wide on cards and 40 in the settings, so a single simple shape works best.

## Right-to-left languages

In Arabic, Hebrew, Persian and Urdu, FerrisTube mirrors its pages and your cards with them. Text aligns to the right, and the details of rows move to the left. You don't have to do anything for this.

![A card on a page that goes from right to left](images/right-to-left.webp)

The video, the positions of spots and the progress bar aren't mirrored.

FerrisTube removes control characters from your text, including ones that change its direction, such as U+200F and U+202E. If a row combines two languages, put them into the title and the detail separately. In a single line, their order can change.

## How often you can update

Cards, spots and marks share a limit of 10 changes a second, or 20 at once after a pause. Beyond that you get `too-often` and the change is lost. The window redraws extensions at most 10 times a second.

Showing an identical card counts toward the limit, but FerrisTube doesn't redraw it.
