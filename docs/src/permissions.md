# Permissions

An extension can only use what its manifest asks for. FerrisTube compares the manifest with the code when someone installs the extension. For example, it refuses one that uses `web` but doesn't list any sites.

## What the user sees

| In the manifest | In the window before installing |
| --- | --- |
| `"playing": true` | Can see what you watch, with its chapters and captions |
| `"picture": true` | Can see parts of the video |
| `"control": true` | Can see and control what plays: pause, seek, mute, and skip or replace what comes next |
| Anything in `request` | Can add to what FerrisTube sends YouTube for each video |
| `"video"` in `slots` | Can show things on the video |
| `"api.example.org"` in `sites` | Can connect to api.example.org |
| Only `"beside"` or `"bar"` | Nothing. If the list would be empty, it says "It can only show cards and keep its own data." |

With `control`, FerrisTube adds an explanation: "What comes next can be a video or an ad. The extension hears of each one before it plays, and can keep it from playing."

With `request`, it names what you add: "It adds someName = true. YouTube sees this, together with your account if you're signed in, and can answer differently or refuse a video."

If the manifest has at least one site as well as `playing` or `control`, there's a warning: "The sites it connects to can find out what you watch." With `picture`, the warning continues: "It could also send them the parts of the video that it sees."

Below that, FerrisTube always says that it hasn't checked the extension.

![The window for an update that wants more](images/update.webp)

### Can see parts of the video

This permission covers more than its name suggests. The extension chooses the areas, and together they can cover the whole picture. It gets small copies of them, up to 5 a second for each area. All 16 areas at full size add up to 1024 by 1024 pixels. That makes a small, jerky copy of the video, which is enough to follow what happens in it.

An extension that also has a site could send those copies there.

Extensions never see ads, Shorts, downloads or 360° videos, and they never get sound. Private and unlisted videos stay hidden until the user allows them for that extension. Users can't tell which areas you're watching, so say in your description what you look at and why.

### Can see and control what plays

`control` works without `playing`. An extension that only has `control` learns what's about to play, but it can't read the position, the chapters or the captions. [Controlling what plays](events.md#controlling-what-plays) explains how to use it.

FerrisTube also asks your extension before a private or unlisted video plays. Unless the user has [allowed those videos](events.md#private-and-unlisted-videos), it doesn't tell you which video it is.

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

`request` isn't in this table because it needs no code. [Adding to the request for a video](package.md#adding-to-the-request-for-a-video) explains it.

## Ask for little

- Leave out `video` if your cards work beside the video. That's one line less for users to agree to.
- Only list sites that you contact yourself. If your own server can fetch the data from another site, list your server alone.
- Without `playing`, you only get an event when someone presses something or changes an option. A card with links and buttons doesn't need more than that.
- Leave out `picture` if captions or chapters tell you enough. Many people will hesitate to install an extension that looks at the video.
- Without a site, your extension has no way to send anything off the device. Mention that in the description, because users care about it.

Sites are exact names. `example.org` doesn't include `api.example.org`, and `*` doesn't work.

## Updates

An update is a file with the same `id` and a higher version. When someone opens it, FerrisTube asks before it installs anything and marks each new permission with "New". The old version keeps running until the user agrees, and stays if they don't.

FerrisTube also points out when an update has a different author.

If the user had allowed your extension to know about or see private videos, an update with a new site or a new author resets that. They have to allow it again.

## What the user can change later

On each extension's settings page, users can move or hide its cards, let cards on the video appear and disappear with the controls, turn off spots, and allow private and unlisted videos. Private videos have two switches, one for knowing what plays and one for seeing the picture. Phones only have the switches for hiding cards and for knowing about private videos.

There's no way to take away one permission and keep the others.
