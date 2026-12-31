# What extensions can do

An extension adds something to the video page of FerrisTube. It's one `.ferristube` file with a small WebAssembly program inside. The program says what to show, and FerrisTube draws it.

Want to try it? [Your first extension](first-extension.md) takes about 15 minutes. You need Rust and nothing else. [Other languages](languages.md) says what works besides Rust.

## Show things

Cards go beside the video, below it in a narrow window, or in a corner of the picture. They hold text, pictures, lists, progress bars, buttons and links.

![A card with two bookmarks beside a video](images/card.webp)

Spots are areas of the picture that say something when you point at them. They can move along with what's in the video.

![A spot around a balloon, with a short text beside it](images/spot.webp)

Marks point out moments and spans on the progress bar.

![Purple marks on the progress bar, with a label over one of them](images/marks.webp)

The settings show the options that an extension asks for. FerrisTube draws those too.

![The options of an extension in the settings](images/options.webp)

[Showing things](showing.md) has the details.

## Know things

An extension can know which video plays and where it is, with its chapters, captions and description. It can also [see parts of the video](events.md#seeing-parts-of-the-video), on Windows for now. It can ask websites that it named beforehand, and keep data on the person's device. The person sees all of this before they install it.

## Control what plays

An extension can pause, seek, mute and go on to the next video. It can also decide what happens with something that is about to play. What the person does always goes first. [Controlling what plays](events.md#controlling-what-plays) has the details.

## What they can't do

- See the account, the cookies, the history, comments, or what somebody types.
- Draw their own interface. There's no HTML and no canvas.
- Read files, start programs, or reach the local network.
- Change the home page, the search results or any other page.
- Hear the sound of the video. The picture is another matter: with the [permission](permissions.md#can-see-parts-of-the-video) for it, an extension sees enough to follow the whole video.
- Hear about Shorts and downloads. They hear and see nothing of private and unlisted videos either, unless the person allows it.

The interface already has a part for changing lists of videos. No version of FerrisTube connects it yet, and it refuses to install extensions that ask for it.

## On each system

The same file works on computers and phones. This is what you can count on:

| | Windows | macOS and Linux | Android | iPhone |
| --- | --- | --- | --- | --- |
| Cards | Beside the video or on it | Beside the video or on it | Below the video | Below the video |
| Spots | Yes | Yes | No | No |
| Marks on the progress bar | Yes | Yes | Yes | Yes |
| Hearing and controlling what plays | Yes | Yes | Yes | Yes |
| Websites, options and the store | Yes | Yes | Yes | Yes |
| Options of the kind `secret` | Yes | Yes | Stay empty | Stay empty |
| Seeing parts of the video | Yes, with Direct3D 11 | No | No | No |

Where an extension can't see the video, `picture::now()` says `unsupported`. On a phone, FerrisTube tells people what won't work before they install the extension. They can still install it, so handle what's missing.

If a card only has a look for the corner of the video, a phone shows that one below the video.

Your code runs slower on a phone, most of all on an iPhone. Apple doesn't let apps make machine code, so FerrisTube interprets yours there. The [time limits](limits.md#all-limits) are longer for that.
