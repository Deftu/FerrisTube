# Using FerrisTube

FerrisTube is laid out like YouTube, so most of it should be familiar. This page explains what works differently and what YouTube doesn't have.

- [Signing in](#signing-in)
- [Downloads](#downloads)
- [Built-in extensions](#built-in-extensions)
- [Extensions by other people](#extensions-by-other-people)
- [Your other devices](#your-other-devices)
- [Playing on a TV](#playing-on-a-tv)
- [On your phone](#on-your-phone)
- [Voice search](#voice-search)
- [Tools in the player](#tools-in-the-player)
- [Animations for likes](#animations-for-likes)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [The window](#the-window)
- [Updates](#updates)
- [If something goes wrong](#if-something-goes-wrong)

## Signing in

You can sign in with several Google accounts and switch between them and their channels in the menu under your picture. There are two ways to sign in on a computer. Both show Google's own page.

**In FerrisTube's window.** The "Sign in" button opens it. Passkeys don't work here on macOS and Linux. On Windows, they may.

**In your browser.** Use this if you sign in with a passkey, your phone or a security key. Choose "Use Firefox" (or whichever browser you have) next to the sign-in window, or "Sign in with your browser" in the menu with the three dots. FerrisTube opens the browser with an empty profile and closes it once you're signed in. Your extensions and saved passwords aren't in that profile, so a passkey stored in Bitwarden, for example, won't work. Pick another of Google's options in that case.

This works with browsers based on Firefox or Chromium, such as Chrome, Edge, Brave, Vivaldi, Opera, Zen and LibreWolf. We've tested Firefox, Chrome and Edge on Windows. Safari, Tor Browser, Mullvad Browser, portable browsers, Snaps and browsers from the Microsoft Store don't work. The Flatpak version of FerrisTube can't open your browser.

On a phone, tap "Sign in" on the "You" page. Passkeys don't work there. Choose "Try another way" and use your password, or [sign in with your computer](#signing-in-on-a-phone-with-your-computer).

Some actions open youtube.com in your browser, including uploading, YouTube Studio, Super Chat and joining a channel. The [privacy page](privacy.md#your-sign-in) explains how FerrisTube stores your sign-in.

## Downloads

You can download a video or only its sound, and watch it without a connection. Captions, the description and chapters are saved with it, and up to 100 comments if you want them. On a computer, you can export a download as an MP4, MKV, M4A or Opus file.

> YouTube doesn't authorize downloads made with FerrisTube. You're responsible for what you download and how you use it.

You can't download films with copy protection. Live streams can only be downloaded once they're over. Watching a download doesn't count as a view, and YouTube doesn't add it to your history.

On a phone, downloads are on the "You" page and wait for Wi-Fi unless you change that. Android 15 and later stop them after six hours in the background, and they continue when you open FerrisTube again. Removing the app deletes its downloads. "Save to Movies" and "Save to Music" put a copy in the phone's own folders, which stays. The phone app can't download whole playlists or comments yet.

## Built-in extensions

Each one has its own page in the settings.

| Extension | What it does | At first |
| --- | --- | --- |
| Context | Shows the video's links, who runs the channel, and published fact-checks about the topic | On |
| Return YouTube Dislike | Shows an estimate of the dislikes, and sends your own likes and dislikes to its service | On |
| SponsorBlock | Skips or marks sponsors and other parts that viewers have reported | Off |
| DeArrow | Replaces clickbait titles and thumbnails | Off |
| Tidy up | Hides things you don't want to see, such as Shorts, certain channels, view counts, buttons or comments | Off |
| Ambient Light | Lets the colors at the edges of the video glow onto the page | Off |
| Discord status | Shows what you're watching on your Discord profile, except for private and unlisted videos | Off |
| Streamer mode | Hides your account and personal pages while you stream or record | Off |
| OBS overlay | Shows the current video's title, channel, picture and progress in OBS | Off |

The phone app has Return YouTube Dislike, SponsorBlock, DeArrow, Tidy up and Ambient Light.

### Streamer mode

Streamer mode replaces your name, handle, email and picture with "You". It covers Home, Subscriptions, history, playlists and downloads until you click "Show", and hides private titles, search suggestions and notifications. You can choose what it hides before you turn it on. You can switch it by hand or have it turn on while OBS or Streamlabs is running. To notice that, FerrisTube checks the names of running programs every few seconds.

It doesn't cover Google's sign-in page, so don't add an account while you're live.

### OBS overlay

In OBS, add a "Browser" source and paste the address from the overlay's settings. The page only works on your own computer. The address contains a secret key, so don't share it. The overlay never shows ads, private or unlisted videos, or Shorts that you opened from a link.

FerrisTube can also write the title to a text file for other programs.

## Extensions by other people

An extension can add cards beside the video, mark moments on the progress bar or control what plays. It comes as a `.ferristube` file. To install one, open "Your extensions" in the settings and pick the file. On a computer, you can also drop it onto that page. If you used the Windows installer, double-clicking the file works too. On a phone, you can open it from your files app.

FerrisTube first shows what the extension is allowed to do and which websites it can contact. An update that wants more has to ask you again.

We don't check these extensions, so only install files from people you trust. They run in a sandbox and can't see your account or what you type. They also don't find out about your private and unlisted videos unless you allow it. If an extension keeps crashing, FerrisTube turns it off and tells you why.

On a phone, cards appear below the video. Extensions that need to see the video's picture only work on Windows so far.

To write your own, start with [Your first extension](https://deftu.github.io/FerrisTube/first-extension.html).

## Your other devices

You can pair FerrisTube on several computers and phones in the same network. A button in the player then moves the video to another device, at the same second and with your queue. The device you started from becomes its remote control.

To pair two computers, open Settings, Devices, "Pair a device" on both. Click the other computer's name and check that both show the same number. If they don't find each other, type a code instead.

To pair a phone, open "Pair a device" on the computer and choose "Type a code". On the phone, open You, tap the gear and "Your computers", and type the code.

A phone stays connected while FerrisTube is on the screen, or while it plays in the background. It never uses mobile data for this. Every device plays videos with its own account.

This part is new, and we've tested it very little between real devices.

### Signing in on a phone with your computer

A paired computer can sign in for your phone, which lets you use a passkey:

1. On the phone, tap "Sign in with your computer" and choose the computer.
2. Both show a number with six digits. If it's the same on both, say yes on both.
3. Sign in to Google in the browser window that opens on the computer.
4. The browser closes, and the phone is signed in.

The computer creates a new session for the phone and keeps no copy of it. Your computer's own session isn't shared.

Only say yes if you started this yourself a moment ago. Whoever gets the session can use your YouTube account. If the connection breaks right after you've signed in, remove the unused session from the list of devices in your Google account.

## Playing on a TV

The devices button in the player can also send a video to the YouTube app on a TV, console, streaming box or Chromecast. We haven't tried this with a real TV yet.

If the TV is on the same network, it shows up in the list after a moment. Otherwise, open YouTube on the TV and choose "Link with TV code" in its settings. Choose the same in FerrisTube and type the code. iPhones always need the code.

The video continues on the TV with your queue, and FerrisTube becomes the remote control. "Play here" brings the video back. If you disconnect, the TV keeps playing.

The TV uses its own account and shows YouTube's ads. You can't send downloads or private videos to it, and SponsorBlock doesn't work there. FerrisTube asks before it sends an unlisted video for the first time.

## On your phone

Double-tap the video to jump 10 seconds, hold a finger on it to play at double speed, and pinch to zoom. You can choose different qualities for Wi-Fi and mobile data. To keep a video playing after you leave the app, turn on "Play in the background" or the small window in the settings. You can change the app's icon there too.

To open a YouTube link on Android, share it to FerrisTube. If you want links to open there directly, go to FerrisTube's page in Android's settings and turn them on under "Open by default".

HDR on Android needs version 15 or later. The phone app doesn't have voice search, the settings backup, the "Clean up" page or Restricted Mode yet.

On an iPhone, a few things are different:

- YouTube links can't open FerrisTube, and it isn't in the share menu.
- Extensions by other people run slower.
- Before iOS 26, downloads pause about half a minute after you leave the app. They continue when you open it again.
- Photos only accepts the video formats that iPhones record. Other files go to the "FerrisTube" folder in Files.

## Voice search

Click the microphone next to the search box and say what you're looking for. The first time, FerrisTube downloads a 57 MB file. After that, your computer turns speech into text by itself, and FerrisTube neither saves the recording nor sends it anywhere.

It expects the language you've set for YouTube. You can choose another under Settings, General. Your processor needs AVX2, which most have had since about 2015. Without it, the button doesn't appear.

## Tools in the player

| Tool | Where to find it |
| --- | --- |
| Screenshot without controls or captions | The camera button |
| Volume up to 300% | Pull the volume slider past its stop. The next video starts at 100% again. |
| Loop a section | Right-click the progress bar or the video |
| Brightness, contrast, saturation and sharpness | "Picture" in the player's settings menu |
| A speed for each channel | "Playback speed" in the same menu |
| Keep the window on top | The same menu |

"Tidy up" can hide any of them.

## Animations for likes

When you like a video about music, cooking, cats or another topic that YouTube has an animation for, the button plays it, as on YouTube. Shorts don't have one. It doesn't play if animations are turned off in FerrisTube or on your device. FerrisTube loads the animation from YouTube together with the video's page.

## Keyboard shortcuts

Press `?` in FerrisTube to see all shortcuts. You can change them under Settings, Shortcuts.

| Key | Action |
| --- | --- |
| `Space` or `K` | Play or pause. Hold `Space` to play at double speed. |
| `Left` / `Right` | Go back or forward 5 seconds |
| `J` / `L` | Go back or forward 10 seconds |
| `0` to `9` | Jump to 0% to 90% of the video |
| `Home` / `End` | Jump to the start or end |
| `Ctrl` + `Left` / `Right` | Go to the previous or next chapter |
| `,` / `.` | Go back or forward one frame while paused |
| `Shift` + `,` / `Shift` + `.` | Slow down or speed up by 0.25x |
| `Shift` + `P` / `N` | Previous video in a playlist or queue, or the next video |
| `Up` / `Down` | Change the volume by 5%. In Shorts, go to the previous or next one. |
| `M` | Mute or unmute |
| `C` | Captions on or off |
| `+` / `-` | Larger or smaller captions |
| `O` / `W` | Change how solid the caption text or its window is |
| `F` | Full screen |
| `T` | Theater mode |
| `I` | Miniplayer, or back to the video page |
| `G` | Turn Ambient Light on or off |
| `W` / `A` / `S` / `D` | Look around in a 360-degree video |
| `]` / `[`, or `+` / `-` on the number pad | Zoom in or out in a 360-degree video |
| `Enter` | Press SponsorBlock's skip or undo button |
| `/` | Go to the search box |
| `Ctrl` + `F` | Find words in lists of videos, on channels, playlists and posts, and below a video. `Enter` or `F3` goes to the next place, and `Shift` with either of them goes back. |
| `Ctrl` + `+` / `-` | Make everything larger or smaller |
| `Ctrl` + `0` | Go back to the usual size |
| `Alt` + `Left` / `Right` | Go back to the last page, or forward again. The arrows beside the search field do the same. Hold one of them, or right-click it, to see the last pages. |
| `F5` or `Ctrl` + `R` | Reload the page. A video keeps playing. |
| `Esc` | Leave full screen, or close the miniplayer or a dialog |

Some actions have no key until you give them one, including looping, picture in picture, screenshots, voice search and Streamer mode.

## The window

FerrisTube opens where you left it, with the same size and on the same screen. If that screen is gone, it opens on another one. Picture in picture and a live chat in its own window do the same. On Linux, your desktop decides where windows open, so only their size comes back.

If you'd rather have the same size each time, or a maximized window, choose that under Settings, Look and feel.

## Updates

FerrisTube tells you when there's a new version, but never while you're watching something. Press "Update" to install it, or "Later" to close the card. You can find the update again under Settings, About.

The [installation guide](install.md#updates) explains what happens on each system and how to turn this off.

## If something goes wrong

Save a report and attach it to a bug report. That's often enough for us to find the fault.

1. Do what went wrong once more, if you can.
2. Open Settings, About and choose "Save a report". On a phone, it's in the settings under "About". If FerrisTube crashed, it also offers this the next time you open it.
3. Open the file and read through it. It has [no account, searches or titles](privacy.md#logs) in it, but you decide what you share.
4. [Report the bug](https://github.com/Deftu/FerrisTube/issues/new/choose), say what you did and what happened, and drop the file into the text field.

If we ask for more details, turn on "Detailed logging" below it, do it again and save a new report. That one also says which videos and channels you opened.

If FerrisTube doesn't open at all, take the newest file from the [log folder](privacy.md#logs).
