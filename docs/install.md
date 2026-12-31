# Installing FerrisTube

Download the file for your device from the [newest release](https://github.com/Deftu/FerrisTube/releases/latest), under "Assets".

FerrisTube doesn't look for new versions. To update, install the new version over the old one.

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

## iPhone and iPad

You need iOS 15 or later. FerrisTube isn't in the App Store, and iOS only opens apps that are signed with an Apple Account. A tool on your computer can do that with a free account. These steps are for [Sideloadly](https://sideloadly.io), which runs on Windows and Mac and isn't made by us:

1. Install Sideloadly. On Windows, it also needs iTunes from Apple's website.
2. Connect the iPhone with a cable, unlock it and tap "Trust".
3. Drag the `.ipa` into Sideloadly, enter your Apple Account and press "Start". Some people use a second account for this.
4. On iOS 16 or later, open Settings, Privacy & Security on the iPhone and turn on Developer Mode. The phone restarts.
5. Open Settings, General, VPN & Device Management, tap your account and then "Trust".

With a free account, the app stops opening after 7 days. Install it again the same way, and your data stays. AltStore and SideStore also work and can renew the app for you.
