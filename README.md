<img src="apps/desktop/assets/logo.svg" alt="" width="96">

# FerrisTube

FerrisTube is a YouTube app for Windows, macOS, Linux, Android and iPhone. It's written in Rust and draws its own interface, so there's no browser running behind it. The one web page it opens is Google's sign-in.

![A video of a yellow ferry playing in FerrisTube, with other videos beside it](docs/screenshot.webp)

FerrisTube is not affiliated with YouTube or Google.

## What it does

- Plays videos, Shorts, live streams and premieres, in HDR if your screen supports it
- Shows your subscriptions, history and playlists once you sign in, and lets you like, comment and chat. You can watch without an account too.
- [Downloads videos](docs/guide.md#downloads) to watch offline
- Keeps a video playing in a miniplayer, in picture in picture, or in the background on your phone
- [Moves a video](docs/guide.md#your-other-devices) between your computer and your phone, or [plays it on a TV](docs/guide.md#playing-on-a-tv)
- Comes with SponsorBlock, DeArrow, Return YouTube Dislike, a streamer mode and [other extensions](docs/guide.md#built-in-extensions)
- Runs [extensions by other people](docs/guide.md#extensions-by-other-people), and you can [write your own](https://deftu.github.io/FerrisTube/)

It plays the ads in videos, as the website does.

FerrisTube is made for videos. For YouTube Music, we recommend [Aeri](https://github.com/grapedjuice/aeri), formerly called ytm-rs. It's a native app for Windows, macOS and Linux.

## Installing

Download the file for your device from the [newest release](https://github.com/Deftu/FerrisTube/releases/latest).

| Device | File |
| --- | --- |
| Windows 10 or 11 | `x64-setup.exe` |
| Mac with Apple silicon, macOS 15 or later | `apple-silicon.dmg` |
| Linux, 64-bit | `linux-x86_64.AppImage` |
| Android 10 or later | `android-arm64.apk` |
| iPhone or iPad, iOS 15 or later | `ios-unsigned.ipa` |

The first time you open it, Windows or macOS will warn you that it doesn't know the developer. An iPhone needs a few extra steps, because the app isn't in the App Store. The [installation guide](docs/install.md) covers all of this, along with the portable version for Windows.

FerrisTube tells you when there's a new version and [installs it](docs/install.md#updates) if you want. On a Mac, on an iPhone, in a Flatpak and with the portable version for Windows, you do the last step yourself.

## Status

This is an early version. It gets the most use on Windows. Only a few people have tried it on macOS, Linux and Android so far, and just one on an iPhone, so expect some bugs there. If you find one, please [report it](https://github.com/Deftu/FerrisTube/issues).

It can't play films and series with copy protection, and its menus are only in English.

## Privacy

FerrisTube collects no data. It talks to YouTube, to the services behind some extensions while those are on, and to GitHub to look for new versions. Return YouTube Dislike is on from the start, so its service learns which videos you open until you turn it off. The [privacy page](docs/privacy.md) lists every service and what it gets.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to report a bug, build FerrisTube and send a change.

If you like FerrisTube, you can [support it on Ko-fi](https://ko-fi.com/deftu).

## Licence

FerrisTube is licensed under [GPL-3.0-only](LICENSE). The [extension template](examples/extensions/template) and the [extension interface](crates/ferristube-wasm/wit/extension.wit) use the [MIT licence](examples/extensions/template/LICENSE), so your own extension can have any licence you like. [THIRD-PARTY.md](THIRD-PARTY.md) lists code and artwork from other projects, and the videos in the screenshot.
