# Themes

A theme changes colours, letters, corners, sizes, shadows and motion. It can't move, hide or rename anything, and nothing in it runs. Themes need FerrisTube 0.3.0.

A theme is one file that ends in `.ferristube-theme`. It's either a single text or a [package with fonts](#fonts).

- [A small theme](#a-small-theme)
- [Colours](#colours)
- [Tones](#tones)
- [Letters, space, shadows and motion](#letters-space-shadows-and-motion)
- [Parts](#parts)
- [Phones](#phones)
- [Fonts](#fonts)
- [Check your theme](#check-your-theme)
- [Limits](#limits)

## A small theme

Write it in any text editor and save it as UTF-8:

```json
{
  "theme": 1,
  "app": "0.3.0",
  "id": "quiet-sea",
  "name": "Quiet sea",
  "author": "Example author",
  "version": "1.0.0",
  "description": "Blue, with softer corners.",
  "license": "CC0-1.0",
  "website": "https://example.org/quiet-sea",
  "palette": { "from": "#1f6f8b", "choice": true },
  "colors": {
    "light": {
      "page": "neutral-98", "link": "primary-40",
      "main": "primary-40", "on-main": "#ffffff",
      "control": "primary-40", "on-control": "#ffffff"
    },
    "dark": {
      "page": "neutral-6", "link": "primary-80",
      "main": "primary-80", "on-main": "primary-20",
      "control": "primary-80", "on-control": "primary-20"
    }
  },
  "parts": { "picture": { "corner": 20 }, "button": { "corner": 12 } }
}
```

Whatever you leave out looks as it does without a theme. [`youtube.json`](../crates/ferristube-theme/themes/youtube.json) has every name there is, with its usual value. [`material.json`](../crates/ferristube-theme/themes/material.json) is a theme that changes a lot.

| Name | What it says |
| --- | --- |
| `theme` | The number of this format. Always `1`. |
| `app` | The oldest FerrisTube that knows all the names you use |
| `id` | 3 to 40 small letters, digits and hyphens, with a letter first. Never change it, or an update becomes a second theme. |
| `name`, `author` | One line each, up to 200 characters |
| `version` | Three numbers, such as `"1.0.0"` |
| `description` | Up to 2000 characters |
| `license` | The [SPDX name](https://spdx.org/licenses/) of its licence |
| `website` | Optional. Starts with `https://`. |

## Colours

`colors` has up to three groups: `light`, `dark` and `black`. People can only choose the ones that your theme has. `black` starts from your `dark`, so it only needs what differs. If you leave out `colors`, your theme keeps the usual ones.

| Names | For |
| --- | --- |
| `page`, `bar`, `rail` | Behind everything, the top bar, the guide |
| `box`, `box-strong` | A box on the page, such as the description, and a part of it that stands out |
| `menu`, `field` | Menus and dialogs, text fields |
| `text`, `quiet`, `link` | Words |
| `line`, `line-strong` | Dividers, the outline of a control |
| `main`, `on-main` | The most important button, and the words on it |
| `soft`, `soft-strong`, `on-soft` | Other buttons, the same with the mouse on them, and their words |
| `chosen`, `on-chosen` | A chosen chip |
| `control`, `on-control` | Switches, sliders and ticks |
| `mark`, `on-mark` | The count on the bell |
| `error`, `on-error` | Something went wrong |
| `notice`, `on-notice` | The short message at the bottom |
| `played`, `played-end` | Where the played line of a video starts and ends |
| `focus`, `shade` | The ring of the keyboard, and what lies behind a dialog |
| `phone-ground`, `phone-card` | Behind the videos on a phone's Home, and below their titles |

You can write a colour in four ways:

| Way | Example |
| --- | --- |
| A code | `"#3ea6ff"`, or `"#3ea6ff80"` with transparency |
| Another name from `colors` | `"text"` |
| A tone | `"primary-40"` |
| One of these with a share | `"text 30%"` |

`null` means that there is no colour.

- If you set a colour such as `main`, set `on-main` too.
- `page`, `bar`, `rail`, `menu` and `notice` can't be transparent.
- Words need a contrast of 4.5 to 1, and signs and controls 3 to 1. FerrisTube refuses a theme with less, and tells you a colour that works.

## Tones

With `palette`, FerrisTube makes groups of matching colours from the one in `from`: `primary`, `secondary`, `tertiary`, `neutral`, `variant` and `error`. Each has tones from 0 (black) to 100 (white). If two tones are 50 apart, you can read one on the other.

With `"choice": true`, people can pick another colour for `from`. Only tones follow it, so use codes for what has to stay.

## Letters, space, shadows and motion

`type` has nine kinds of text: `page-title`, `headline`, `heading`, `video` (the title of the open video), `title`, `body`, `small`, `label` (buttons and chips) and `mark` (times and counts).

```json
"type": {
  "text-font": "roboto",
  "display-font": "serif",
  "title": { "font": "display", "size": 17, "line": 24, "weight": 500, "spacing": 0.1 }
}
```

The fonts are `roboto`, `roboto-condensed` (only comes in one weight), `system`, `serif`, `mono` and those of your package.

`space` has the distances. `shadows` is a list with four levels, which parts name by their number. `motion` has three durations in milliseconds, the curves for coming and leaving, and `press`, which is `fade`, `ripple`, `shrink` or `none`.

`states` says how much of the text's colour lies over a button while somebody points at it or presses it.

## Parts

| Names | |
| --- | --- |
| `button`, `icon-button`, `chip`, `tick`, `switch`, `slider` | Things to press |
| `picture`, `card`, `box`, `label` | Videos in lists, and boxes on pages |
| `menu`, `dialog`, `field`, `entry`, `tabs`, `notice`, `focus` | `entry` is a row of the guide |
| `player-bar` | The played line |
| `phone-card`, `phone-bar`, `phone-tabs` | The cards, the bar at the bottom and the feeds above Home on a phone |

A corner is a number or `"full"`. Buttons, chips and the entries of a menu have `hover` and `press`. With `null`, they follow `states`.

A few things stay the same in every theme: the controls that lie on a video, the colours of SponsorBlock and ads, captions, and the words that ask for permission, delete something or belong to signing in.

## Phones

Everything in `phone` only counts on phones and goes on top of the rest. It can have `states`, `type`, `space`, `shadows`, `motion` and `parts`:

```json
"phone": { "parts": { "picture": { "corner": 0 } } }
```

Some usual sizes differ on phones. If you set one outside of `phone`, it counts for both.

## Fonts

To bring fonts, make a zip file with these files and change its ending to `.ferristube-theme`:

| File | Limit |
| --- | --- |
| `theme.json`, the text from above | 64 KB |
| `fonts/`, with `.ttf` files | 1 MB each, 6 files |
| `licenses/`, with the licence of each font as text | 256 KB each |

The whole package can have 8 MB and 20 files. Anything else in it is an error, and so is a hidden file such as `.DS_Store`.

Name each font in `theme.json`, and then use it like the others:

```json
"fonts": {
  "sea": {
    "files": ["fonts/Sea-Regular.ttf", "fonts/Sea-Bold.ttf"],
    "name": "Sea",
    "author": "Example foundry",
    "license": "OFL-1.1",
    "license-file": "licenses/Sea.txt",
    "website": "https://example.org/sea"
  }
},
"type": { "text-font": "sea" }
```

Only use fonts whose licence lets you pass them on. People can read the licence in the settings.

- Each file is one upright weight. Variable fonts, `.otf`, `.woff2` and italics don't work. Google Fonts has the right files in a folder called `static`.
- If a weight is missing, FerrisTube takes the nearest one you have.
- Every font needs A to Z, a to z and 0 to 9. Letters that it lacks come from Roboto or the system.
- FerrisTube takes Latin, Greek, Cyrillic, Armenian, Georgian, Chinese, Japanese and Korean letters. Arabic, Hebrew, Hindi, Thai and other scripts always use the system's font, and so do emojis.
- FerrisTube writes each font anew before the system sees it. Letters and their spacing stay. Ligatures, alternative shapes, colours and programs for small sizes are left out.

## Check your theme

You need [Rust](https://rustup.rs) and FerrisTube's source code, but none of the other things for building FerrisTube. Run this in its folder:

```sh
cargo run -p ferristube-theme -- check my.ferristube-theme
```

It lists everything that's wrong, with the line:

```text
Line 14: "parts" has no "buton". Did you mean "button"?
Line 22: "parts.menu.corner" can be 0 to 48, and this says 80.
Line 31: "quiet" is too faint on "box" in "dark": 1.7 to 1, and it needs 4.5. "#a5a4d9" would be readable.
```

## Limits

| What | Limit |
| --- | --- |
| The text | 64 KB, 6 levels of brackets, 64 names in a group |
| Corners and margins | 0 to 48 |
| Gaps | 0 to 32 |
| Lines | 0 to 4 |
| Height of buttons, chips, fields and entries | 32 to 64 |
| Tracks and thumbs | 2 to 48 |
| Size of letters | 80 % to 150 % of the usual size, and at least 11 |
| Height of a line of text | 1 to 2 times the size of its letters |
| Weight | 400 to 700 |
| Space between letters | -0.5 to 2 |
| Shadows | 4 levels with 3 layers each, blur up to 32 |
| Motion | 0 to 600 milliseconds, curves from 0 to 1 |
| `hover`, `press`, `focus` and `drag` in `states` | 0 to 0.3 |

New names can come with any version of FerrisTube. Older themes get the usual value for them, so they go on working.
