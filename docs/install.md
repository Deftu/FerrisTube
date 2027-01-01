# Installing FerrisTube

Download the file for your device from the [newest release](https://github.com/Deftu/FerrisTube/releases/latest), under "Assets".

## Updates

FerrisTube looks for a new version each time you start it, and every 6 hours while it's running. If there is one, a card tells you. FerrisTube only downloads it once you press "Update", and checks our signature before it installs anything. You keep your settings, downloads and sign-in.

| System | What "Update" does |
| --- | --- |
| Windows | Installs the new version and restarts FerrisTube. If you use the portable version, it opens the download page instead. |
| AppImage, `.tar.gz` | Installs the new version and restarts FerrisTube. If the new version crashes when it starts, you get the old one back. |
| Mac | Opens the new `.dmg`. Drag FerrisTube into "Applications" again. |
| Android | Installs the new version, which closes FerrisTube. If you allow notifications, one tells you when it's done. Tap it to open FerrisTube again. |
| iPhone, Flatpak | FerrisTube can't replace itself there. It only tells you, and you install the new version the way you did before. |

To stop it from looking, turn off "Look for new versions" under Settings, About. "Check now" still works.

If a new version doesn't start on Windows, download the one before it from the [releases](https://github.com/Deftu/FerrisTube/releases) and install it over the new one. Your settings stay.

Versions before 0.2.0 can't update themselves. Install the new version over them once.

## Windows

You need 64-bit Windows 10 (version 1809 or later) or Windows 11.

- `x64-setup.exe` installs FerrisTube for your user account and doesn't need an administrator. Uninstalling it leaves your settings, downloads and sign-in on the PC.
- `x64-portable.zip` runs without installing. Settings, cache and downloads go into a `data` folder next to the program, so keep that folder when you update. Your sign-in stays in Windows Credential Manager, which means you have to sign in again on another PC.

Windows may stop you with a blue window, because it doesn't know the publisher. Choose "More info" and then "Run anyway".

Signing in needs WebView2, which Windows normally has already.

## Mac

You need a Mac with Apple silicon and macOS 15 or later. Open the `.dmg` and drag FerrisTube into "Applications".

The app isn't signed by a registered developer, so macOS blocks it the first time. Go to System Settings, Privacy & Security, scroll down and choose "Open Anyway".

## Linux

You need a 64-bit x86 processor and a system at least as new as Ubuntu 24.04. Make the AppImage executable and open it:

```sh
chmod +x FerrisTube-*.AppImage
./FerrisTube-*.AppImage
```

You can also unpack `linux-x86_64.tar.gz` and start `ferristube/bin/ferristube`. To build a Flatpak, put `dev.deftu.FerrisTube.yml` next to the `.tar.gz` and run the command in its first line.

The sign-in window needs WebKitGTK 4.1. The package is `libwebkit2gtk-4.1-0` on Debian and Ubuntu, `webkit2gtk4.1` on Fedora and `webkit2gtk-4.1` on Arch. Without it, FerrisTube signs you in through your browser. The Flatpak includes it.

## Android

You need Android 10 or later and a 64-bit ARM processor. FerrisTube isn't in the Play Store.

Open the release on your phone, download the `.apk` and tap it. The first time, Android asks whether your browser may install apps.

If you get your apps through [Obtainium](https://github.com/ImranR98/Obtainium), add `https://github.com/Deftu/FerrisTube` there.

### Updating on Android

The first time you update, FerrisTube opens the page "Install unknown apps" in Android's settings. Turn on "Allow from this source" and go back. Some phones use other words for this.

Android 10 and 11 also ask each time whether you want to update the app. Newer versions rarely ask.

### If Android says the developer isn't verified

Google wants every developer to register with an ID. We haven't, and [during 2027](https://developer.android.com/developer-verification/guides/faq) Android will start to block apps like ours unless you allow them. There are two ways to do that.

**On the phone.** You do this once, and it takes a day. [Google's page](https://support.google.com/android/answer/17588095) has every step:

1. Turn on Android's developer settings.
2. Open Settings, System, Developer options, and turn on "Allow apps from unverified developers". Follow the steps.
3. Wait 24 hours, then confirm it. Choose to allow these apps indefinitely. If you only allow them for seven days, later updates won't install.
4. Install FerrisTube. Android still warns you, so tap "Install anyway".

**From a computer.** This works right away:

1. Download Google's [Platform Tools](https://developer.android.com/studio/releases/platform-tools) and unzip them.
2. In the phone's Developer options, turn on "USB debugging". Connect the phone with a cable and allow the computer on its screen.
3. Open a terminal in the folder with the tools and run this, with the path to the file you downloaded:

```sh
./adb install -r FerrisTube-0.2.0-android-arm64.apk
```

If you only use this way, install updates like this too.

## iPhone and iPad

You need iOS 15 or later. FerrisTube isn't in the App Store, and iOS only opens apps that are signed with an Apple Account. A tool on your computer can do that with a free account. These steps are for [Sideloadly](https://sideloadly.io), which runs on Windows and Mac and isn't made by us:

1. Install Sideloadly. On Windows, it also needs iTunes from Apple's website.
2. Connect the iPhone with a cable, unlock it and tap "Trust".
3. Drag the `.ipa` into Sideloadly, enter your Apple Account and press "Start". Some people use a second account for this.
4. On iOS 16 or later, open Settings, Privacy & Security on the iPhone and turn on Developer Mode. The phone restarts.
5. Open Settings, General, VPN & Device Management, tap your account and then "Trust".

With a free account, the app stops opening after 7 days. Install it again the same way, and your data stays.

### With AltStore or SideStore

[AltStore](https://altstore.io) and [SideStore](https://sidestore.io) can renew the app for you, and they show you new versions. In one of them, open "Sources", tap "+" and enter this address:

```text
https://github.com/Deftu/FerrisTube/releases/latest/download/altstore.json
```

## Checking a download

GitHub can prove that a file was built from our source code. With [its command-line tool](https://cli.github.com), run this in the folder with the file:

```sh
gh attestation verify FerrisTube-0.2.0-x64-setup.exe --repo Deftu/FerrisTube
```
