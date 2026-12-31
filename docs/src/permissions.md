# Permissions

An extension gets nothing that isn't in its manifest. FerrisTube checks this against the code: an extension that uses `web` but names no site can't be installed.

## What the person reads

| In the manifest | In the window before installing |
| --- | --- |
| `"playing": true` | Can see what you watch, with its chapters and captions |
| `"picture": true` | Can see parts of the video |
| `"control": true` | Can see and control what plays: pause, seek, mute, and skip or replace what comes next |
| `"video"` in `slots` | Can show things on the video |
| `"api.example.org"` in `sites` | Can connect to api.example.org |
| Only `"beside"` or `"bar"` | Nothing. If there are no other lines either, it says "It can only show cards and keep its own data." |

With `control`, a note says what comes next: "What comes next can be a video or an ad. The extension hears of each one before it plays, and can keep it from playing."

With `playing` or `control` and at least one site, there's a warning too: "The sites it connects to can find out what you watch." With `picture` too, it goes on: "It could also send them the parts of the video that it sees."

Below that, FerrisTube always says that it hasn't checked the extension.

![The window for an update that wants more](images/update.webp)

### Can see parts of the video

This permission goes further than its name sounds. The extension picks the areas itself, and together they can cover the whole picture. It gets small copies of them, up to 5 a second for each area. All 16 areas at their largest size add up to 1024 by 1024 pixels. That's a small and jerky copy of the video, but it's enough to follow what happens in it.

If the manifest has a site too, the extension could send those copies there.

It never sees ads, Shorts, downloads or 360° videos, and it never gets the sound. Private and unlisted videos stay hidden until the person allows them for this extension. People can't see which areas you watch, so say in the description what you look at, and what for.

### Can see and control what plays

`control` doesn't need `playing`. An extension with only this one hears what is about to play, but not where the video is, its chapters or its captions. [Controlling what plays](events.md#controlling-what-plays) says how it works.

Without the person's switch for [private and unlisted videos](events.md#private-and-unlisted-videos), your extension is still asked before one plays, but isn't told which one it is.

## Which part needs what

| Interface | Needs |
| --- | --- |
| `cards`, `settings`, `store`, `clock`, `log` | Nothing |
| `playing` | `playing` |
| `picture`, `picture-hooks` | `playing` and `picture` |
| `markers` | `playing`, and `bar` in `slots` |
| `spots` | `playing`, and `video` in `slots` |
| The `corner` look of a card | `video` in `slots` |
| The `beside` look of a card | `beside` in `slots` |
| `web` | At least one site |
| `control`, `playback-hooks` | `control` |
| `pages`, `page-hooks` | Not possible yet |

## Ask for little

- Leave out `video` if your cards are fine beside the video. That's one line less to agree to.
- Name only the site that you really ask. If your server can pass on what another site says, you need one site instead of two.
- Without `playing` you only learn when somebody presses something or changes an option. That's enough for a card with links and buttons.
- Leave out `picture` if the captions or the chapters tell you enough. Many people will think twice about an extension that looks at the video. If yours does, say in the description what it looks for.
- Without a site, nothing that you learn about the person can leave their computer. If that's true for your extension, say so in the description.

Sites are whole names. `example.org` doesn't include `api.example.org`, and `*` doesn't work.

## Updates

An update is a file with the same `id` and a higher version. When somebody opens it, FerrisTube asks again and marks each new line with "New". The old version keeps running until they agree, and goes on if they don't.

FerrisTube also points out when an update names another author.

If the person allowed your extension to hear about private videos or to see them, they have to allow it again after an update with a new site or a new author.

## What the person can change later

In the settings of each extension, people can move the cards or hide them, let cards on the video come and go with the controls, turn off spots, and allow private and unlisted videos. There are two switches for that: one lets your extension know what plays, and the other lets it see the picture. They can't take away one permission and keep the others. On a phone, they can hide the cards, and there's only the first of the two switches.
