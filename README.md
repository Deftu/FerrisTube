<img src="apps/desktop/assets/logo.svg" alt="" width="96">

# FerrisTube

FerrisTube is a YouTube app for your computer and your phone, written in Rust. It looks and behaves like youtube.com, and it plays the ads in videos. It draws its own interface with [GPUI](https://github.com/zed-industries/gpui) and only opens a web view when you sign in.

FerrisTube is not affiliated with YouTube or Google.

## Status

This is an early version. Windows is where it's used and tested. A few people have started to try it on macOS and Linux, so expect faults there. The [phone app](#on-your-phone) is newer. On Android a few people have tried it so far, and on an iPhone only one.

You can use most of it without an account. Live streams and ads during a video were only tested with recorded or made-up data, so they may fail on the real YouTube.

## Installing

Take the file for your device from the [newest release](https://github.com/Deftu/FerrisTube/releases/latest), under "Assets".

| You have | Take the file that ends with |
| --- | --- |
| Windows 10 or 11 | `x64-setup.exe`, or `x64-portable.zip` to use it without installing it |
| A Mac with Apple silicon | `apple-silicon.dmg` |
| Linux | `linux-x86_64.AppImage`, or `linux-x86_64.tar.gz` |
| An Android phone or tablet | `android-arm64.apk` |
| An iPhone or iPad | `ios-unsigned.ipa` |

FerrisTube doesn't look for new versions by itself. To update, install the new version over the old one. Your settings, downloads and sign-in stay. With the portable version, keep its `data` folder.

### Windows

You need 64-bit Windows 10 (version 1809 or later) or Windows 11. The packages aren't signed by a publisher that Windows knows, so it may stop you with a blue window. Choose "More info" and then "Run anyway".

The installer doesn't need an administrator. It installs FerrisTube for the current user, and uninstalling leaves your settings, downloads and sign-in on the PC. The portable version keeps its settings, cache and downloads in a `data` folder next to the program. Your sign-in stays in Windows Credential Manager, so you have to sign in again on another PC.

Everything is in the packages except WebView2, which FerrisTube only uses when you sign in. Windows normally has it already.

### Mac

You need a Mac with Apple silicon and macOS 15 or later. Open the DMG and drag FerrisTube into "Applications".

Apple doesn't know who made the app, so macOS doesn't open it the first time. Go to System Settings, Privacy & Security, scroll down and choose "Open Anyway".

### Linux

You need a 64-bit x86 processor and a system as new as Ubuntu 24.04. Make the AppImage executable and open it:

```sh
chmod +x FerrisTube-*.AppImage
./FerrisTube-*.AppImage
```

Or unpack the `.tar.gz` and start `ferristube/bin/ferristube`. To build a Flatpak, put `dev.deftu.FerrisTube.yml` beside it. The command is in its first line.

### Android

You need Android 10 or later and a 64-bit ARM processor. FerrisTube isn't in the Play Store.

Open the release on your phone, download the APK and tap it. The first time, Android asks whether your browser may install apps.

If you had a test version from before the first release, remove it first. Android doesn't update from that one, because it has another key. Removing it also deletes its downloads, its settings and your sign-in on the phone. "Save to Movies" keeps a copy of a download.

### iPhone

You need iOS 15 or later. FerrisTube isn't in the App Store, and an iPhone only opens apps that are signed with an Apple Account. A tool on your computer does that, and a free account is enough. This is how it works with [Sideloadly](https://sideloadly.io), on Windows or a Mac:

1. Install Sideloadly. On Windows, it also needs iTunes from Apple's website.
2. Connect the iPhone with a cable, unlock it and tap "Trust".
3. Drag the `.ipa` into Sideloadly, enter your Apple Account and press "Start". Sideloadly isn't ours. Some people use a second account for this, not their main one.
4. On the iPhone, open Settings, Privacy & Security, and turn on Developer Mode. The phone restarts. Before iOS 16, there's no such switch.
5. Open Settings, General, VPN & Device Management, tap your account and then "Trust".

With a free account, the app stops opening after 7 days. Install it again the same way, and everything in it stays. AltStore and SideStore can install it too, and renew it by themselves.

## What it can do

### Finding videos

- Home, search with filters and suggestions, channels, playlists, and the Explore pages such as Music, Gaming and Live. Signed out, YouTube leaves Home empty until you've watched something.
- Your past searches, in the empty search box. FerrisTube keeps the list on your computer, and adds nothing to it while your YouTube history is paused.
- Search by voice
- Search inside one channel, with the magnifier beside its tabs
- Videos that play without sound when you point at them
- Subscriptions, watch history, your playlists, Watch later and your own videos, when you're signed in. "You" shows the start of each.
- A "Clean up" page that sorts and filters Watch later and your subscriptions, so you can remove many at once. The bells of your channels are there too.
- Comments and posts, translated by YouTube if they're in another language
- YouTube's notifications, also on your desktop if you turn that on

### Watching

- H.264, VP9 and AV1 video. The graphics card decodes it, or the processor if the card can't.
- HDR on a display in HDR mode, if the graphics card can decode it. You can also turn on HDR qualities for other displays, and FerrisTube then fits the colors to them.
- Live streams and premieres. You can go back in a stream where YouTube allows it, and read the live chat and write in it. The chat can also have a window of its own, which stays open while you watch something else.
- 360-degree videos. Drag the picture to look around, and turn the mouse wheel to zoom. 3D ones show the picture for the left eye.
- Captions, translated captions and other audio tracks
- Chapters, preview pictures while you seek, the most replayed graph, info cards and end cards
- YouTube's volume rules. Loud videos are turned down and quiet ones are left alone. Stable volume is on at first, and Voice boost is there for videos that have it.
- YouTube's warnings before videos on sensitive topics. The video only loads once you agree.
- Theater mode, full screen, a miniplayer, and picture in picture in a small window of its own
- A queue that you can reorder and save as a playlist
- A sleep timer, looping, repeating a chapter, and "Stats for nerds"
- Ads before, during and after a video. FerrisTube lets you skip one only when YouTube allows it, and the "i" beside "Sponsored" says why you see it. It doesn't show the ads between videos on Home, in search and beside a video.
- Videos start where you left off
- The media keys on your keyboard or headset, and your system's own media controls, once something has played. Streamer mode covers private titles there too. You can turn this off in Settings, under Playback.

### Tools in the player

| Tool | Where it is |
| --- | --- |
| Screenshot | The camera button. It copies or saves the picture without captions and controls. |
| Volume above 100% | Pull the volume slider past its stop, up to 300%. The next video starts at 100% again. |
| Loop a section | Right-click the progress bar or the video. You can drag the two ends on the bar. |
| Picture | The settings menu of the player. It changes brightness, contrast, saturation and sharpness. |
| Speed for each channel | Under "Playback speed" in the same menu |
| Keep window on top | The same menu. A pin in the title bar shows that it's on, and turns it off. |
| Most replayed part | The label on the graph above the progress bar |

"Tidy up" can hide each of them.

### Shorts

Shorts have their own player, with likes, comments, descriptions, captions and other audio tracks. "Shorts mode" turns the whole window into a tall player.

### Taking part

- Like, dislike and subscribe
- Write, edit, delete, rate and report comments
- Report messages in a live chat, and block people there
- Like posts, and vote in polls and quizzes
- Create, sort, change and delete playlists, and search for videos to put in them

All of this needs an account. Some things open on youtube.com in your browser: uploading, YouTube Studio, Clip, Hype, Thanks, Super Chat, joining a channel, the creator's shop, remixing a Short, and Playables.

### Settings

- A default quality, speed and picture for every video, the original audio instead of auto-dubs, the time left at your speed, and the volume on the mouse wheel
- Light, dark or black theme, a see-through window on Linux, the size of everything, how many videos are in a row, animations, scrolling and a limit for the frame rate
- A start page, your own keyboard shortcuts, and three app icons
- Language and location for what YouTube sends, and Restricted Mode
- Pages that start on the right for Arabic, Hebrew, Persian and Urdu, or for any language if you want
- "Open YouTube links in FerrisTube", for links that you click in other programs. Windows then asks you to make FerrisTube your default browser. It passes all other links on to the browser you choose.
- "Keep running in the background", which leaves an icon beside the clock when you close the window
- A backup of your settings and subscriptions as a file. It also lists the extensions you installed, with their options, but you have to install those again yourself. It never contains your sign-in or your keys. You can also bring in subscriptions from Google Takeout or NewPipe.

## Downloads

You can save videos or only their sound, and watch them without a connection. FerrisTube also saves the captions, the description and the chapters, and up to 100 comments if you want them. It can export a download as an MP4, MKV, M4A or Opus file without encoding it again. An exported 360-degree video is flat in other players.

Films with copy protection can't be downloaded, and live streams only once they're over. Watching a download doesn't count as a view, and it isn't added to your history. FerrisTube only asks YouTube about the video if you're signed in, "Continue where you left off" is on and it doesn't know yet where you stopped.

On a phone, downloads are on the "You" page. They wait for Wi-Fi until you turn that off, and a shared connection from another phone counts as mobile data. While something downloads, a notification keeps FerrisTube running after you leave it. Android 15 and later end that after six hours in the background, and the download goes on when you open FerrisTube again. "Save to Movies" and "Save to Music" copy a download into the phone's own folders, where other apps find it. Whole playlists and comments can't be downloaded there yet. Removing the app also removes its downloads, but not those copies.

> YouTube doesn't authorize downloads made with FerrisTube. You're responsible for what you download and how you use it.

## What's missing

- Films and series with copy protection
- Other languages for FerrisTube's own buttons and menus, which are in English

If YouTube asks you to confirm that you're not a bot while you're signed out, FerrisTube shows a sign-in button. It doesn't try to get around the check.

## On your phone

The phone app has its own pages, laid out like YouTube's app: Home, Shorts and You at the bottom, your subscriptions at the top of Home, and a video that shrinks into a small player. It plays the ads in videos too.

It can do this:

- Search with filters, and open channels, playlists, hashtags and posts
- Play videos, live streams, premieres, clips and Shorts, with captions, other audio tracks, chapters and the transcript. HDR needs Android 15 or later, and a screen that can show it.
- Go back or forward 10 seconds with a double tap, play at double speed while you hold a finger on the video, and zoom with two fingers
- Loop a video, a chapter or a part of it, change the picture, turn the volume up to 300%, remember a speed for each channel, and save screenshots to your pictures. A sleep timer is there too.
- Use one quality on Wi-Fi and another on mobile data
- Give the app another icon, in Settings under "App icon"
- Keep playing when you leave the app or lock the phone, with buttons in a notification, or go on in a small window. Both are off at first.
- Read and write in the live chat
- Look around in 360-degree videos with a finger, or by turning the phone
- Queue videos, and move them between your phone and [your computers](#your-other-devices)
- [Play videos on a TV](#play-on-a-tv), and control it from the phone
- Like, subscribe, vote in polls, write, edit and delete comments, and make, sort and edit your playlists
- Show YouTube's notifications behind the bell. They don't come up as notifications of your phone.
- [Download videos](#downloads)
- Copy the video's link, also with the time where you are, with two buttons in the player
- [Install extensions by other people](#extensions-by-other-people)
- SponsorBlock, DeArrow, Return YouTube Dislike, Tidy up and Ambient Light

It also works on tablets and foldable phones, follows Android's font size, and can be used with a mouse and a keyboard.

These are still missing: voice search, a backup of your settings, the "Clean up" page, Restricted Mode, and the other built-in extensions.

### What's different on an iPhone

This version is new, and hardly anyone has used it on a real iPhone yet. If the picture, the sound or the small window acts up, please [tell us](https://github.com/Deftu/FerrisTube/issues).

- YouTube links that you tap can't open FerrisTube, and it isn't in the share menu.
- [Extensions by other people](#extensions-by-other-people) run slower. Apple doesn't let apps turn them into fast code.
- It can't find TVs by itself. [Link a TV with the code](#play-on-a-tv) that it shows.
- When you leave the app, downloads pause after about half a minute and go on once you open it again. From iOS 26 on, they keep going.
- Photos only takes videos in the formats that iPhones record. Everything else you save goes to the "FerrisTube" folder in Files.
- iOS asks before FerrisTube may add pictures and videos to Photos, and before it looks for your other devices.

### Opening links

To open a YouTube link in FerrisTube on Android, share it from any app and pick FerrisTube. It can also open the links that you tap. Android leaves that off until you turn it on in its settings, on FerrisTube's page, under "Open by default".

## Extensions

These are built in, and each one has its own page in the settings. You can also [install extensions by other people](#extensions-by-other-people).

| Extension | What it does | At first |
| --- | --- | --- |
| Context | Adds a row below the description with the video's links, who is behind the channel, and published fact-checks about the topic. It never says whether a video is right. | On |
| Return YouTube Dislike | Shows about how many dislikes a video has, and shares your own likes and dislikes with its service | On |
| SponsorBlock | Skips sponsors and other marked parts of a video, or only marks them | Off |
| DeArrow | Replaces clickbait titles and thumbnails, and tidies the ones nobody has replaced | Off |
| Tidy up | Hides what you don't want to see, such as Shorts, channels, words in titles, counts, buttons and comments | Off |
| Ambient Light | Makes the colors at the edges of a video glow onto the page | Off |
| Discord status | Shows on your Discord profile what you're watching. It leaves out private and unlisted videos. | Off |
| Streamer mode | Keeps your account and your personal pages off the screen while you stream or record | Off |
| OBS overlay | Shows the title, channel, picture and progress of your video in OBS | Off |

### Streamer mode

Streamer mode replaces your name, handle, email and picture with "You". It covers Home, Subscriptions, your history, playlists and downloads until you click "Show". It also hides private titles, search suggestions and notifications.

Once the extension is on, you can switch the mode by hand, or let it turn on while OBS or Streamlabs is running. For that, FerrisTube looks at the names of running programs every few seconds. It doesn't cover Google's sign-in page, so don't add an account while you're live.

### OBS overlay

The overlay is a small web page that FerrisTube serves on your own computer. In OBS, add a "Browser" source and paste the address from the settings. Other computers can't reach it. The address has a random key in it, so keep it to yourself.

It never shows private or unlisted videos, ads, or Shorts that you opened from a link. For other programs, FerrisTube can also write the title to a text file.

### Extensions by other people

An extension can show cards beside the video or in a corner of it, point out things in the picture, and mark moments on the progress bar. It comes as a `.ferristube` file. Open "Your extensions" in the settings, then pick the file or drop it on the page. If you used the installer, you can also double-click the file. On a phone, pick it on the same page, or open it from your files or your browser's downloads.

Before FerrisTube installs one, it shows you what the extension may do, such as "Can see what you watch" or "Can connect to example.org". An update that wants more has to ask again, and the old version runs until you agree.

- FerrisTube doesn't check these extensions. Only install files from people you trust.
- They run in a sandbox. They can't see your account or what you type, and they only reach the sites that FerrisTube showed you.
- They aren't told which private and unlisted videos you watch unless you allow it for that extension.
- Some ask for "Can see and control what plays". They can pause, seek and mute, and skip or replace what comes next. What you do in the player goes first.
- Some ask for "Can see parts of the video". They get small cut-outs of the picture, often enough to follow the video. They never see ads, Shorts or downloads, and private and unlisted videos only if you allow that too. This only works on Windows so far.
- On a phone, their cards show below the video, and nothing shows on the video itself. They can't have keys there yet.
- FerrisTube turns off an extension that keeps crashing or takes too long, and tells you why.

To write one yourself, start with [Your first extension](https://deftu.github.io/FerrisTube/first-extension.html). [`examples/extensions`](examples/extensions) has a template and complete examples.

## Privacy

FerrisTube collects nothing itself. It talks to these services:

| Who | What they're told | When |
| --- | --- | --- |
| YouTube | What you watch, what you search for and which ads you see, as on the website. With search suggestions on, also what you type in the search box. When you're signed in, this goes to your account. | Always |
| Return YouTube Dislike | Every video you open, and your likes and dislikes | While the extension is on |
| SponsorBlock | The start of a hash that many videos share | While the extension is on |
| DeArrow | The same kind of hash for titles. Its thumbnail service is told which videos it makes pictures for. | While the extension is on |
| Wikidata and Wikipedia | The channel of the video | When you open Context |
| Google Fact Check | The title of the video, or what you search for | When you open Context, and only if you added a Google key |
| Discord | The video you're watching, or only that you're watching something | While Discord status is on |
| Hugging Face | That you download the file for voice search | Once |
| YouTube, for a TV | Which videos you play on the TV, what you press, and the name "FerrisTube". Not your account. | While FerrisTube is connected to the TV |
| The sites of an extension that you installed | What the extension sends, which can include the video you're watching, and parts of its picture if you allowed that. The install window names the sites. | While that extension is on |

All of them see your IP address, as any website does. Discord gets the status from the Discord app on your computer.

Return YouTube Dislike counts your ratings under a random ID, which is saved next to the settings file. It keeps that ID with your IP address, but it isn't told your name or which YouTube account is yours. You can turn off "Share your likes and dislikes" and keep the count.

All of this is the same on a phone, for the extensions that the phone app has. The switches are on the "You" page, behind the gear.

Context can also load for every video you open. That's off at first.

Your searches go to YouTube. The list of past searches under the search box is FerrisTube's own. It's in a file next to the settings, separately for each account. "Remove" and "Clear all" change only that file, and signing out deletes what belongs to that account. Streamer mode hides the list.

## Signing in

Signing in is optional, and there are two ways. Both show Google's own sign-in page.

- **In a window of FerrisTube.** The "Sign in" button opens it. On Windows, passkeys and security keys may work there. On macOS and Linux they don't. Apple only lets browsers use the passkeys of any website, and Linux's web view has none.
- **With your browser.** Passkeys, your phone and security keys work as they always do there. Choose "Use Firefox" (or whichever browser you have) next to the sign-in window, or "Sign in with your browser" in the menu with the three dots. FerrisTube starts your browser with an empty profile and closes it once you're signed in.

On a phone, "Sign in" on the "You" page opens Google's page inside FerrisTube. Passkeys don't work there, so choose "Try another way" and use your password, or [let your computer sign in for the phone](#signing-in-on-a-phone-with-your-computer). The cookies stay out of the phone's backups. Android keeps them in encrypted files, with the key in its Keystore, and an iPhone in its Keychain.

On Linux, FerrisTube's window needs WebKitGTK 4.1. The package is called `libwebkit2gtk-4.1-0` on Debian and Ubuntu, `webkit2gtk4.1` on Fedora, and `webkit2gtk-4.1` on Arch. Without it, FerrisTube uses your browser instead. Nothing else in FerrisTube needs it, and the Flatpak brings it along.

Your everyday profile isn't touched, so your extensions and saved passwords aren't there. If your passkey is in an extension like Bitwarden, use another way that Google offers.

This works with browsers based on Firefox or Chromium, such as Zen, LibreWolf, Chrome, Edge, Brave, Vivaldi and Opera, also as Flatpaks. It was tested with Firefox, Chrome and Edge on Windows. It doesn't work with Safari, Tor Browser, Mullvad Browser, portable browsers, Snaps, or browsers from the Microsoft Store. If you only have Safari, install one of the others, or sign in with your password in FerrisTube's window. If FerrisTube itself is a Flatpak, it can't start your browser.

Either way, FerrisTube copies the YouTube cookies and deletes the temporary profile. It also deletes the profile if you cancel.

FerrisTube keeps the cookies in Windows Credential Manager, in entries whose names contain `ferristube`. The names, email addresses and channels in the account menu are there too. So are the cookies that YouTube gives you while you're signed out, and your Google key for fact-checks. None of this is in the settings file.

On a Mac, all of this is in an encrypted file, and only its key is in the Keychain. After an update, macOS may ask once whether FerrisTube may use that key. That's because the Mac version isn't signed by a registered developer yet.

FerrisTube sends the cookies only to `youtube.com` and its subdomains, over HTTPS. While it runs, it renews them every 10 minutes for the account you're using, and for the others when you switch to them. You can add several Google accounts and switch between them and their channels in the menu under your picture.

Google can tie a session to the browser it was made in. FerrisTube turns that off for both ways, because a tied session would stop working in FerrisTube after a few hours. Treat the saved cookies like a password. Anyone who can read them can use your YouTube session.

"Sign out" deletes the current account's cookies from your computer, and "Sign out of all accounts" deletes the cookies of every account. Neither ends the session on Google's side. You can do that from your Google account's list of devices.

## Your other devices

You can pair FerrisTube with FerrisTube on another computer in the same network. A button in the player then moves the video there, at the same second and with the queue, or brings it back. You can also control what the other one plays, or start a video there from the right-click menu. This was only tested on one computer so far, not between two.

To pair two computers, open Settings, Devices, "Pair a device" on both. Click the other one's name and check that both show the same number. If they don't find each other, type a code instead.

To pair a phone, choose "Type a code" in that window on the computer. On the phone, open You, tap the gear and "Your computers", and type the code there. The QR code in the window holds the same code. Some phones open it from their camera app, but we haven't tried any.

A paired phone is in the same list as your computers, so you can move a video to it, bring it back or control it from the computer. It works the other way round too: in the phone app, "Play on ..." moves a video to a computer, and the phone is its remote control until you bring the video back.

A phone is connected while FerrisTube is on its screen, and while it plays with "Play in the background" on. Otherwise it lets go at once. It only does this on Wi-Fi or a cable, never over mobile data, and the two find each other again by themselves when their addresses change. Android doesn't ask you for a permission for that. This was only tested on one computer and with a phone that doesn't exist, not with a real one.

Paired devices talk to each other directly over an encrypted connection. They tell each other their names, which video plays and where it is, your queue, and the buttons you press for the other one. When a video moves, the new device loads it first, and the old one plays until then. They never send the account that's signed in on them, and each one plays videos with its own sign-in. The list of paired devices is in Windows Credential Manager.

FerrisTube doesn't listen for other devices until you open the pairing window. Windows may ask then whether you want to allow it.

After that, a computer tells its network that FerrisTube is there whenever one of your paired devices isn't connected. Everyone on that network can see this, but not your name, what you watch or how many devices you have. Only your paired devices can tell whose computer it is, and it doesn't answer calls from any other. A phone never tells a network that it's there. While it looks for your computer, others on the network can see that something looks for FerrisTube.

### Signing in on a phone with your computer

Passkeys don't work in the phone app, but they do in your computer's browser. So a paired computer can sign in for the phone:

1. On the phone, tap "Sign in with your computer" and choose the computer.
2. Both show a number with six digits. If it's the same, say yes on both.
3. Your browser opens on the computer with an empty profile. Sign in to Google there.
4. The browser closes, and the phone is signed in.

In step 4, the computer sends the cookies of this new session to the phone, over the encrypted connection between the two. That's the only time a device sends anything of an account. The session is made for the phone, and the one your computer uses never leaves it.

Your computer keeps nothing of the phone's session. It doesn't save the cookies, use them or write them to a log, and it deletes the browser's profile afterwards, also if you cancel.

Only say yes if you started this yourself a moment ago. If the numbers differ, or the phone in your hand shows none, say no. Whoever gets the session can use your YouTube account. A question that nobody answers goes away after two minutes, and the sign-in ends after five. A device that keeps asking has to wait longer each time, up to an hour.

If the connection breaks right after you've signed in, the session can get lost on the way. Nobody has it then, but it may still be in your Google account's list of devices, where you can remove it.

This was only tested with made-up accounts on one computer, not with a real phone or with Google.

## Play on a TV

The devices button in the player also plays videos in the YouTube app of a TV, a console, a streaming box or a Chromecast. It works on your computer and on your phone. **Nobody has tried it with a real TV yet**, only with a stand-in that we wrote.

- **On the same network:** open the list, and pick the TV once it shows up. FerrisTube only searches the network while the list is open.
- **Anywhere else:** open YouTube on the TV, and choose "Link with TV code" in its settings. Choose the same in FerrisTube, and type the code. The TV stays in the list. You can rename or remove it under Settings, Devices.

Once the TV is connected, the video stops here and goes on there, with your queue. A bar at the bottom of the window controls it, and "Play here" brings the video back. If you disconnect, the TV plays on.

On a phone, a remote control takes the place of the video. Swipe it down and it becomes a line above the tabs. You can put the phone away: the TV plays on, and FerrisTube connects again when you come back. A TV code also works on mobile data. FerrisTube doesn't use Google Play services for any of this, and needs no extra permission.

The TV plays the video with its own account and shows YouTube's ads. It can't play your downloads, and private videos never go there. The first time you send an unlisted video, FerrisTube asks whether you really want that, because everyone in the room can see it. Until you've said yes once, unlisted videos in your queue are left out. You can't change the quality from here, and SponsorBlock doesn't skip anything on the TV.

Your commands go through YouTube, as they do on the website. The list of linked TVs is in Windows Credential Manager, or in an encrypted file on a phone.

## Voice search

The microphone next to the search box listens to what you say and searches for it. The first time, it downloads a 57 MB file. After that, your computer turns speech into words without a connection.

FerrisTube doesn't save the sound or send it anywhere, and YouTube only gets the words you search for. The microphone turns off when you stop talking or close the window. So far it was only tested with recordings, not with a real microphone.

It listens for YouTube's language unless you pick another one under Settings, General. Common languages work best. Your processor needs AVX2, which most have had since about 2015. Without it, the button isn't there.

## Keyboard shortcuts

Press `?` in the app to see all of them. You can change them under Settings, Shortcuts. They don't work while you type, and you can't seek during an ad.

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
| `Alt` + `Left` / `Right` | Go back to the last page, or forward again |
| `F5` or `Ctrl` + `R` | Reload the page. A video keeps playing. |
| `Esc` | Leave full screen, or close the miniplayer or a dialog |

Looping, looping a section or stopping that, the most replayed part, picture in picture, screenshots, "Stats for nerds", "Show or hide extensions on the video", voice search and Streamer mode have no key until you give them one.

## Building

[CONTRIBUTING.md](CONTRIBUTING.md) says how to report a bug or change the code.

You need:

- Windows and the stable Rust toolchain, recent enough for edition 2024
- Visual Studio's C++ build tools and the Windows SDK, which provides the `fxc.exe` shader compiler
- A shared development build of FFmpeg, with headers, import libraries and DLLs
- libclang, which bindgen uses to read FFmpeg's headers
- [CMake](https://cmake.org), which builds the voice recognizer

Use FFmpeg 6.1.1 if you can, because it is the only version FerrisTube has been tested with. The Rust bindings cover 3.4 to 9.1. FFmpeg needs `libdav1d` to play AV1 without a GPU that can decode it.

Set these before you build:

| Variable | Value |
| --- | --- |
| `FFMPEG_DIR` | The FFmpeg folder that contains `bin`, `include` and `lib` |
| `LIBCLANG_PATH` | The folder that contains `libclang.dll` |

Then build and run it:

```sh
cargo run --release -p ferristube -- <link>
```

You can leave the link out and search or paste one into the window instead. The build puts FFmpeg's DLLs next to the program.

On Linux, the sign-in window is a program of its own: `cargo build --release -p ferristube-sign-in-sys` puts it beside the app. Without it, signing in uses your browser.

## Packaging

This builds an installer and a portable zip in `target/dist`:

```sh
cargo run -p ferristube-packager
```

It needs two more tools:

- [Inno Setup](https://jrsoftware.org/isinfo.php) 6 or 7: `winget install JRSoftware.InnoSetup`. If it's in an unusual folder, set `INNO_SETUP_DIR` to it.
- [cargo-about](https://github.com/EmbarkStudios/cargo-about), which collects the crates' licences: `cargo install cargo-about`

The FFmpeg folder also has to contain FFmpeg's `LICENSE` and `README.txt`, because the packages include them.

### For Android

This builds an APK of the [phone app](#on-your-phone). It works on Windows, and should on Linux and macOS.

```sh
cargo run -p ferristube-packager -- android
```

It needs Rust's `aarch64-linux-android` target, `cargo-about` and these:

| Variable | Value |
| --- | --- |
| `ANDROID_HOME` | Android's SDK, with a platform, the build tools and the NDK |
| `ANDROID_NDK_HOME` | The NDK, if it isn't in the SDK's `ndk` folder |
| `JAVA_HOME` | A JDK, version 17 or later |
| `FFMPEG_DIR` | What `crates/ferristube-build-sys/android/ffmpeg.sh` has built. The script says how to run it. |
| `FERRISTUBE_KEYSTORE`, `FERRISTUBE_KEYSTORE_PASSWORD` | The key to sign with. Without them it's one for tests, and Android only updates an app with a package that has the same key. |

### For iPhones

This builds an app that nobody has signed yet, as an `.ipa`. It needs a Mac with Xcode, Rust's `aarch64-apple-ios` target and `cargo-about`. `FFMPEG_DIR` has to name what `crates/ferristube-build-sys/ios/ffmpeg.sh` has built.

```sh
cargo run -p ferristube-packager -- ios
```

### On GitHub

GitHub Actions builds the packages too, for Windows, Linux, Macs with Apple silicon, Android and iPhones. They're under "Artifacts" in each run of the "Packages" workflow for two weeks, and you can start a run by hand. The Linux and macOS versions have hardly been tried so far.

To make a release, set the version in `Cargo.toml` and push a tag with the same number, such as `v0.1.0`. GitHub then builds all packages and puts them into a draft. Nobody sees it until you publish it. If a job fails, choose "Re-run failed jobs".

Only a release signs the APK with the real key. The workflow takes it from two secrets of the environment `android-signing`: `ANDROID_KEYSTORE`, the key file as Base64, and `ANDROID_KEYSTORE_PASSWORD`. Without them, it stops before it builds anything. The APK of the "Packages" workflow has a test key and says so in its name. Don't publish that one, because nobody could update from it.

## Folder layout

| Folder | Contents |
| --- | --- |
| `apps/desktop` | The app: window, pages and player controls |
| `apps/mobile` | The app for phones |
| `crates/ferristube-ui` | What both apps look like: colours, icons, fonts and motion |
| `crates/ferristube-backend` | Runs work beside the window and loads the videos that both apps play |
| `crates/ferristube-player` | Downloading, decoding, audio and timing |
| `crates/ferristube-innertube` | YouTube's internal API: pages, streams, ads and reports |
| `crates/ferristube-challenge` | Solves the JavaScript challenges in stream links |
| `crates/ferristube-account` | Sign-in sessions and request signing |
| `crates/ferristube-downloads` | Saves videos and exports them as files |
| `crates/ferristube-link` | Pairing with your other devices, and handing videos over |
| `crates/ferristube-cast` | Finding TVs and playing videos on them |
| `crates/ferristube-extension` | The interface that every built-in extension uses |
| `crates/ferristube-sign-in-page`, `-sign-in-sys` | The sign-in window. On Linux it's a program of its own, `ferristube-sign-in`. |
| `crates/ferristube-enhancer` | Screenshots, picture filters and the speeds of channels |
| `crates/ferristube-context`, `-return-dislike`, `-sponsorblock`, `-dearrow`, `-tidy`, `-ambient`, `-discord`, `-streamer`, `-overlay` | The built-in extensions |
| `crates/ferristube-wasm` | Runs extensions by other people in a sandbox |
| `crates/ferristube-packager` | Builds the packages for all systems |
| `crates/ferristube-*-sys` | Code that depends on the operating system or graphics API |
| `vendor` | Patched copies of eight GPUI crates |
| `licenses` | Licence texts for third-party code |

## Support

If you like FerrisTube, you can [support it on Ko-fi](https://ko-fi.com/deftu).

## Licence

FerrisTube is licensed under [GPL-3.0-only](LICENSE). The [template for extensions](examples/extensions/template) and [their interface](crates/ferristube-wasm/wit/extension.wit) are under the [MIT licence](examples/extensions/template/LICENSE), so that extensions can have any licence. Code and artwork from other projects are listed in [THIRD-PARTY.md](THIRD-PARTY.md).
