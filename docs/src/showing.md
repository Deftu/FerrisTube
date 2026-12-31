# Showing things

An extension describes what to show, and FerrisTube draws it in its own look. There are three places, called slots. Name the ones you use in the [manifest](package.md#permissions).

| Slot | What goes there | Where the person sees it |
| --- | --- | --- |
| `beside` | Cards with the look `beside` | At the top of the right column, or below the video in a narrow window and in theater mode. In full screen, a button in the player opens them. |
| `video` | Cards with the look `corner`, and spots | On the picture, also in theater mode and full screen |
| `bar` | Marks | On the progress bar |

On a phone, cards for both slots show below the video, and spots don't show.

Nothing shows on the video during ads, in the miniplayer, in picture-in-picture, or once the video has ended.

## Cards

A card has an `id`, a title and one look for each place that it can go to:

```rust
let card = Card {
    id: "notes".to_owned(),
    title: "Notes".to_owned(),
    looks: vec![Look::Beside(large), Look::Corner(small)],
};
cards::show(&card)
```

Calling `cards::show` with the same `id` replaces the card. `cards::hide` takes it away. You can have three at once.

People can move your cards between the slots in your manifest. If a card has no look for the place where they are, it isn't there. So send both looks each time if you name both slots, unless you leave one out on purpose. `break-reminder` does that: its card only comes to the corner of the video when it's time for a break.

Each card can also have a place of its own. `cards::show_in(&card, CardPlace::Corner)` puts one on the video, and `CardPlace::Beside` puts one beside it, whatever comes first in your manifest. The card needs a look for that place. Once somebody has moved your cards, all of them go where that person wants them.

A card stays when the next video starts. It's hidden while your extension has `playing` but nothing plays that it may hear about.

### Parts

Each look is a list of parts, from top to bottom:

| Part | What it is |
| --- | --- |
| `text` | A paragraph, in one of three styles: `normal`, `strong` or `quiet`. It wraps, and `\n` starts a new line. |
| `picture` | A PNG, JPEG or WebP. It's in the middle of the card, 160 pixels high, or 64 on the video. A very wide one is lower, because it has to fit. |
| `rows` | A list. Each row has a title, and can have a detail at its end and an action. More than 12 rows scroll. |
| `progress` | A bar from 0 to 1, with an optional label. Without a value, it's empty. |
| `button` | A button with an action |
| `link` | A link, with the name of its site beside it |

### Actions

Only a press runs an action. None of them needs a permission.

| Action | What it does |
| --- | --- |
| `tell` | Sends your extension `pressed`, with the text that you chose and the `id` of the card or spot |
| `go-to` | Jumps to a time in the video, in seconds |
| `open` | Opens an `https://` address in the browser |

### How much fits

| | Beside the video | In a corner, and in a spot |
| --- | --- | --- |
| Parts | 20 | 6 |
| Rows, in all lists together | 500 | 8 |
| Characters in a text | 2000 | 300 |
| Characters in a title, label or row | 200 | 200 |

The pictures of a card can have 512 KB and about 4 million pixels together, and 2048 pixels on a side. Animated ones don't work.

If something is too big, FerrisTube refuses the whole card and doesn't cut it. So shorten texts that come from somewhere else.

### On the video

All cards on the video together get 15% of the picture. Each extension has one corner for all its cards, so there's room for four extensions. Cards make way for captions, controls and end cards. If there isn't enough room, a card folds to your icon, and people can unfold it.

Keep a corner look to a line or two. People can always move the card beside the video for more.

## Spots

A spot is an area of the picture. Its outline shows together with the controls. What it says shows when somebody points at it, and stays after a click.

You need `playing` and the slot `video`. Places are shares of the picture, from 0 to 1, and `x` and `y` are the top left corner. Black bars don't count, so the numbers fit any window:

```rust
Area { x: 0.25, y: 0.5, width: 0.1, height: 0.2 }
```

A spot that moves has a path: places with their times. Send the whole path at once. FerrisTube moves the spot evenly from each place to the next, also at double speed and after a jump. [One of the recipes](recipes.md#a-spot-that-follows-something) follows a balloon that way.

- With one place, the spot is there from that time until the end of the video.
- With more, it's there from the first until the last.
- A spot can cover a quarter of the picture. All spots at one moment share another limit of a quarter, and the small ones go first.
- You can have 50 spots, with 5000 places together. `spots::set` replaces all of them.

## Marks

```rust
markers::set(&[
    Marker { start: 14.0, end: None, label: "Take-off".to_owned(), colour: 0xffb74d },
    Marker { start: 58.0, end: Some(83.0), label: "The mill".to_owned(), colour: 0x81c784 },
])
```

A mark without an end is a moment, as high as the bar. One with an end fills the lower half of the bar, so SponsorBlock's segments stay visible above it. The label shows over the bar when somebody points there, or holds a finger on it. There's only room for a few words.

You need `playing` and the slot `bar`. You can have 200 marks, and `markers::set` replaces all of them. Live streams have none.

Marks and spots belong to a video. They go away when another one starts, so set them again after `playing-changed`. Setting them in `start` does nothing.

## Colors

Only marks have a color of yours, written as `0xRRGGBB`. Everything else follows the person's light or dark theme. The bar is dark and see-through in both themes, and what has played is red. Light, strong colors are easy to see there.

Your icon shows at 18 pixels on cards and at 40 in the settings. It should work with one simple shape.

## Right-to-left pages

In Arabic, Hebrew, Persian and Urdu, FerrisTube turns its pages around, and your cards with them. You don't have to do anything. The details of rows go to the left, and text aligns to the right.

![A card on a page that goes from right to left](images/right-to-left.webp)

Three things stay as they are: the picture, the places of spots, and the progress bar.

FerrisTube takes characters out of your text that change its direction, such as U+200F and U+202E. It also takes out control characters. Don't build a line from pieces in two languages if the order matters. Put them into the title and the detail of a row.

## How often

Cards, spots and marks can change 10 times a second together, or 20 times at once after a pause. After that you get `too-often`, and the change is lost. The window draws all extensions at most 10 times a second.

Showing the same card again costs one of those changes, but nothing is drawn.
