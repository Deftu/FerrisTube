# What extensions can do

An extension adds something to FerrisTube's video page. It's a single `.ferristube` file with a small WebAssembly program inside. The program decides what to show, and FerrisTube draws it.

[Your first extension](first-extension.md) walks you through building one in Rust in about 15 minutes. If you'd rather use something else, [Other languages](languages.md) lists what we've tried.

## What they can show

Cards sit beside the video, below it if the window is narrow, or in a corner of the picture. A card can hold text, pictures, lists, progress bars, buttons and links.

![A card with two bookmarks beside a video](images/card.webp)

Spots are areas of the picture that show a note when you point at them. A spot can follow something that moves in the video.

![A spot around a ferry, with a short text beside it](images/spot.webp)

Marks highlight moments or longer stretches on the progress bar.

![Purple marks on the progress bar, with a label over one of them](images/marks.webp)

If your extension has options, FerrisTube puts them on its settings page.

![The options of an extension in the settings](images/options.webp)

[Showing things](showing.md) covers all four.

## What they can find out

With permission, an extension knows which video is playing and how far along it is. It can read the video's chapters, captions and description, and on Windows it can also [see parts of the picture](events.md#seeing-parts-of-the-video). It can contact the websites listed in its manifest and save data on the device. FerrisTube lists the permissions and the websites before anyone installs it.

## Controlling playback

An extension can pause, seek, mute or skip to the next video. It can also decide what happens to a video or an ad that's about to play. The user's own actions always take priority. See [Controlling what plays](events.md#controlling-what-plays).

## What they can't do

- See the account, cookies, watch history, comments or anything the user types.
- Draw their own interface. There's no HTML and no canvas.
- Read files, start programs or reach the local network.
- Change the home page, search results or any page other than the video page.
- Hear the video's sound. They can see its picture, though: the [permission](permissions.md#can-see-parts-of-the-video) for that gives an extension enough to follow the whole video.
- Get any information about Shorts or downloads. Private and unlisted videos are hidden from them too, unless the user allows it.

The interface already defines functions for changing lists of videos, but no version of FerrisTube supports them yet. It refuses to install an extension that asks for them.

## What works on each system

The same file works on computers and phones, with a few differences:

| | Windows | macOS and Linux | Android | iPhone |
| --- | --- | --- | --- | --- |
| Cards | Beside the video or on it | Beside the video or on it | Below the video | Below the video |
| Spots | Yes | Yes | No | No |
| Marks on the progress bar | Yes | Yes | Yes | Yes |
| Following and controlling playback | Yes | Yes | Yes | Yes |
| Websites, options and the store | Yes | Yes | Yes | Yes |
| Options of the kind `secret` | Yes | Yes | Always empty | Always empty |
| Seeing parts of the video | Yes, with Direct3D 11 | No | No | No |

Where an extension can't see the video, `picture::now()` returns `unsupported`. On a phone, FerrisTube tells people what won't work before they install the extension, but they can still install it. Your code has to cope with the missing parts.

If a card only has a look for the corner of the video, phones show that look below the video.

Code runs slower on phones, and slowest on iPhones. Apple doesn't let apps generate machine code, so FerrisTube has to interpret your extension there. Phones get longer [time limits](limits.md#all-limits) to make up for it.

---

The video in the pictures is [Stegeborgsleden](https://commons.wikimedia.org/wiki/File:Stegeborgsleden.webm) by Jan Ainali, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). [`THIRD-PARTY.md`](https://github.com/Deftu/FerrisTube/blob/main/THIRD-PARTY.md#videos-in-the-pictures-of-the-documentation) lists the others.
